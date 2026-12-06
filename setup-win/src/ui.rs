use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::result::Result::Ok;
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows_sys::Win32::UI::Shell::{
    SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::engine::{
    action_for, detect_existing, run_install, run_uninstall, Action, InstallPlan, APP_NAME,
    APP_VERSION,
};

const WM_PROGRESS: u32 = WM_APP + 1;
const WM_FINISHED: u32 = WM_APP + 2;

const WIN_W: i32 = 580;
const WIN_H: i32 = 360;
const RAIL_W: i32 = 196;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Working,
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    None,
    TitleDrag,
    MinBtn,
    CloseBtn,
    Browse,
    CheckStartMenu,
    CheckDesktop,
    CheckLaunch,
    PrimaryBtn,
    CancelBtn,
}

struct UiState {
    hwnd: isize,
    dpi: i32,
    action: Action,
    existing_version: Option<String>,
    dir: PathBuf,
    start_menu: bool,
    desktop_shortcut: bool,
    launch_after: bool,
    phase: Phase,
    progress: f32,
    status_text: String,
    error_text: String,
    hover: Hit,
}

impl UiState {
    fn s(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }
    fn sf(&self, v: f32) -> f32 {
        v * (self.dpi as f32 / 96.0)
    }

    fn rect_min(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 72),
            top: self.s(12),
            right: self.s(WIN_W - 44),
            bottom: self.s(36),
        }
    }

    fn rect_close(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 40),
            top: self.s(12),
            right: self.s(WIN_W - 12),
            bottom: self.s(36),
        }
    }

    fn rect_browse(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 96),
            top: self.s(118),
            right: self.s(WIN_W - 24),
            bottom: self.s(150),
        }
    }

    fn rect_check_start(&self) -> RECT {
        RECT {
            left: self.s(RAIL_W + 24),
            top: self.s(168),
            right: self.s(WIN_W - 24),
            bottom: self.s(198),
        }
    }

    fn rect_check_desktop(&self) -> RECT {
        RECT {
            left: self.s(RAIL_W + 24),
            top: self.s(202),
            right: self.s(WIN_W - 24),
            bottom: self.s(232),
        }
    }

    fn rect_check_launch(&self) -> RECT {
        RECT {
            left: self.s(RAIL_W + 24),
            top: self.s(236),
            right: self.s(WIN_W - 24),
            bottom: self.s(266),
        }
    }

    fn rect_primary(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 172),
            top: self.s(WIN_H - 58),
            right: self.s(WIN_W - 24),
            bottom: self.s(WIN_H - 22),
        }
    }

    fn rect_cancel(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 264),
            top: self.s(WIN_H - 58),
            right: self.s(WIN_W - 182),
            bottom: self.s(WIN_H - 22),
        }
    }

    fn hit_test(&self, x: i32, y: i32) -> Hit {
        let pt = POINT { x, y };
        unsafe {
            if PtInRect(&self.rect_close(), pt) != 0 {
                return Hit::CloseBtn;
            }
            if PtInRect(&self.rect_min(), pt) != 0 {
                return Hit::MinBtn;
            }
            if self.phase == Phase::Ready {
                if self.action != Action::Uninstall {
                    if PtInRect(&self.rect_browse(), pt) != 0 {
                        return Hit::Browse;
                    }
                    if PtInRect(&self.rect_check_start(), pt) != 0 {
                        return Hit::CheckStartMenu;
                    }
                    if PtInRect(&self.rect_check_desktop(), pt) != 0 {
                        return Hit::CheckDesktop;
                    }
                    if PtInRect(&self.rect_check_launch(), pt) != 0 {
                        return Hit::CheckLaunch;
                    }
                }
                if PtInRect(&self.rect_primary(), pt) != 0 {
                    return Hit::PrimaryBtn;
                }
                if PtInRect(&self.rect_cancel(), pt) != 0 {
                    return Hit::CancelBtn;
                }
            } else if self.phase == Phase::Done || self.phase == Phase::Failed {
                if PtInRect(&self.rect_primary(), pt) != 0 {
                    return Hit::PrimaryBtn;
                }
            }
            if x < self.s(RAIL_W) || y < self.s(76) {
                return Hit::TitleDrag;
            }
        }
        Hit::None
    }
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

const fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

unsafe fn gp_round_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
    unsafe {
        let mut path: *mut GpPath = std::ptr::null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let d = (r * 2.0).min(w).min(h);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        path
    }
}

unsafe fn gp_fill_round_rect(
    g: *mut GpGraphics,
    r: RECT,
    radius: f32,
    fill_argb: u32,
    border_argb: Option<u32>,
) {
    unsafe {
        let path = gp_round_path(
            r.left as f32,
            r.top as f32,
            (r.right - r.left) as f32,
            (r.bottom - r.top) as f32,
            radius,
        );
        let mut brush: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(fill_argb, &mut brush);
        GdipFillPath(g, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);

        if let Some(bc) = border_argb {
            let mut pen: *mut GpPen = std::ptr::null_mut();
            GdipCreatePen1(bc, 1.0, UnitPixel, &mut pen);
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }
}

unsafe fn gp_fill_round_gradient(
    g: *mut GpGraphics,
    r: RECT,
    radius: f32,
    c1: u32,
    c2: u32,
    border_argb: Option<u32>,
) {
    unsafe {
        let x = r.left as f32;
        let y = r.top as f32;
        let w = (r.right - r.left) as f32;
        let h = (r.bottom - r.top) as f32;
        let path = gp_round_path(x, y, w, h, radius);
        let p1 = PointF { X: x, Y: y };
        let p2 = PointF { X: x + w, Y: y + h };
        let mut brush: *mut GpLineGradient = std::ptr::null_mut();
        GdipCreateLineBrush(&p1, &p2, c1, c2, WrapModeTileFlipXY, &mut brush);
        GdipFillPath(g, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);

        if let Some(bc) = border_argb {
            let mut pen: *mut GpPen = std::ptr::null_mut();
            GdipCreatePen1(bc, 1.0, UnitPixel, &mut pen);
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }
}

unsafe fn make_gp_family(preferred: &str) -> *mut GpFontFamily {
    unsafe {
        let mut fam: *mut GpFontFamily = std::ptr::null_mut();
        let w = wide(preferred);
        if GdipCreateFontFamilyFromName(w.as_ptr(), std::ptr::null_mut(), &mut fam) == 0
            && !fam.is_null()
        {
            return fam;
        }
        let fallback = wide("Segoe UI");
        let _ = GdipCreateFontFamilyFromName(fallback.as_ptr(), std::ptr::null_mut(), &mut fam);
        fam
    }
}

unsafe fn make_gp_font(fam: *mut GpFontFamily, px: f32, style: i32) -> *mut GpFont {
    unsafe {
        let mut font: *mut GpFont = std::ptr::null_mut();
        GdipCreateFont(fam, px, style, UnitPixel, &mut font);
        font
    }
}

fn rgb_to_argb(c: u32) -> u32 {
    let r = c & 0xff;
    let g = (c >> 8) & 0xff;
    let b = (c >> 16) & 0xff;
    argb(255, r as u8, g as u8, b as u8)
}

unsafe fn draw_text_rect(
    g: *mut GpGraphics,
    text: &str,
    r: RECT,
    color: u32,
    font: *mut GpFont,
    flags: u32,
) {
    unsafe {
        let mut fmt: *mut GpStringFormat = std::ptr::null_mut();
        GdipStringFormatGetGenericTypographic(&mut fmt);
        let mut cloned: *mut GpStringFormat = std::ptr::null_mut();
        GdipCloneStringFormat(fmt, &mut cloned);

        let h_align = if (flags & DT_CENTER) != 0 {
            StringAlignmentCenter
        } else {
            StringAlignmentNear
        };
        let v_align = if (flags & DT_VCENTER) != 0 {
            StringAlignmentCenter
        } else {
            StringAlignmentNear
        };
        GdipSetStringFormatAlign(cloned, h_align);
        GdipSetStringFormatLineAlign(cloned, v_align);

        let mut fmt_flags: i32 = StringFormatFlagsNoClip;
        if (flags & DT_SINGLELINE) != 0 {
            fmt_flags |= StringFormatFlagsNoWrap;
        }
        GdipSetStringFormatFlags(cloned, fmt_flags);

        if (flags & DT_PATH_ELLIPSIS) != 0 {
            GdipSetStringFormatTrimming(cloned, StringTrimmingEllipsisPath);
        } else if (flags & DT_END_ELLIPSIS) != 0 {
            GdipSetStringFormatTrimming(cloned, StringTrimmingEllipsisCharacter);
        }

        let mut brush: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(rgb_to_argb(color), &mut brush);

        let layout = RectF {
            X: r.left as f32,
            Y: r.top as f32,
            Width: (r.right - r.left).max(1) as f32,
            Height: (r.bottom - r.top).max(1) as f32,
        };
        let w = wide(text);
        GdipDrawString(
            g,
            w.as_ptr(),
            (w.len() - 1) as i32,
            font,
            &layout,
            cloned,
            brush as *mut GpBrush,
        );

        GdipDeleteBrush(brush as *mut GpBrush);
        GdipDeleteStringFormat(cloned);
    }
}

unsafe fn draw_toggle(
    g: *mut GpGraphics,
    st: &UiState,
    r: RECT,
    checked: bool,
    label: &str,
    hovered: bool,
    font: *mut GpFont,
) {
    unsafe {
        if hovered {
            gp_fill_round_rect(g, r, st.sf(7.0), argb(255, 27, 27, 31), None);
        }

        let label_r = RECT {
            left: r.left + st.s(8),
            top: r.top,
            right: r.right - st.s(46),
            bottom: r.bottom,
        };
        draw_text_rect(
            g,
            label,
            label_r,
            if checked { rgb(244, 244, 245) } else { rgb(161, 161, 170) },
            font,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let tw = st.s(32);
        let th = st.s(18);
        let tx = r.right - tw - st.s(8);
        let ty = r.top + (r.bottom - r.top - th) / 2;
        let track = RECT {
            left: tx,
            top: ty,
            right: tx + tw,
            bottom: ty + th,
        };
        if checked {
            gp_fill_round_rect(g, track, st.sf(9.0), argb(255, 16, 185, 129), None);
        } else {
            gp_fill_round_rect(
                g,
                track,
                st.sf(9.0),
                argb(255, 36, 36, 42),
                Some(argb(255, 56, 56, 64)),
            );
        }

        let knob_sz = st.sf(12.0);
        let knob_x = if checked {
            track.right as f32 - knob_sz - st.sf(3.0)
        } else {
            track.left as f32 + st.sf(3.0)
        };
        let knob_y = track.top as f32 + st.sf(3.0);
        let mut knob_brush: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(
            if checked { argb(255, 250, 250, 250) } else { argb(255, 161, 161, 170) },
            &mut knob_brush,
        );
        GdipFillEllipse(g, knob_brush as *mut GpBrush, knob_x, knob_y, knob_sz, knob_sz);
        GdipDeleteBrush(knob_brush as *mut GpBrush);
    }
}

unsafe fn paint(st: &UiState) {
    unsafe {
        let hwnd = st.hwnd as HWND;
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;

        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem, bmp as _);

        let mut g: *mut GpGraphics = std::ptr::null_mut();
        GdipCreateFromHDC(mem, &mut g);
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);

        let rail_w = st.s(RAIL_W) as f32;

        // 1. Exact DinoDisk Graphite canvas (#141416)
        let mut bg: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(255, 20, 20, 22), &mut bg);
        GdipFillRectangle(g, bg as *mut GpBrush, 0.0, 0.0, w as f32, h as f32);
        GdipDeleteBrush(bg as *mut GpBrush);

        // 2. Left brand rail (#18181b) + crisp hairline divider (#26262a)
        let mut rail_bg: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(255, 24, 24, 27), &mut rail_bg);
        GdipFillRectangle(g, rail_bg as *mut GpBrush, 0.0, 0.0, rail_w, h as f32);
        GdipDeleteBrush(rail_bg as *mut GpBrush);

        let mut div_pen: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(argb(255, 38, 38, 42), 1.0, UnitPixel, &mut div_pen);
        GdipDrawLine(g, div_pen, rail_w, 0.0, rail_w, h as f32);
        GdipDeletePen(div_pen);

        // Subtle 2px emerald accent line at the very top of the left brand rail
        let p1 = PointF { X: 0.0, Y: 0.0 };
        let p2 = PointF { X: rail_w, Y: 0.0 };
        let mut accent_brush: *mut GpLineGradient = std::ptr::null_mut();
        GdipCreateLineBrush(
            &p1,
            &p2,
            argb(255, 16, 185, 129),
            argb(0, 16, 185, 129),
            WrapModeTileFlipXY,
            &mut accent_brush,
        );
        GdipFillRectangle(g, accent_brush as *mut GpBrush, 0.0, 0.0, rail_w, st.sf(2.0));
        GdipDeleteBrush(accent_brush as *mut GpBrush);

        // Crisp 1px Graphite outer window border (#2a2a2f)
        let mut outer_pen: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(argb(255, 42, 42, 47), 1.0, UnitPixel, &mut outer_pen);
        GdipDrawRectangle(g, outer_pen, 0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0);
        GdipDeletePen(outer_pen);

        let fam_display = make_gp_family("Segoe UI Variable Display");
        let fam_text = make_gp_family("Segoe UI Variable Text");
        let f_brand = make_gp_font(fam_display, st.sf(19.0), FontStyleBold);
        let f_title = make_gp_font(fam_display, st.sf(18.0), FontStyleBold);
        let f_sub = make_gp_font(fam_text, st.sf(12.5), FontStyleRegular);
        let f_label = make_gp_font(fam_text, st.sf(11.0), FontStyleRegular);
        let f_body = make_gp_font(fam_text, st.sf(13.0), FontStyleRegular);
        let f_btn = make_gp_font(fam_text, st.sf(13.0), FontStyleBold);
        let f_win = make_gp_font(fam_text, st.sf(15.0), FontStyleRegular);

        // ---- Left Brand Rail ----
        let icon_sz = st.s(54);
        let icon_x = (st.s(RAIL_W) - icon_sz) / 2;
        let icon_y = st.s(54);
        let hinst = GetModuleHandleW(std::ptr::null());
        let icon = LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, icon_sz, icon_sz, LR_DEFAULTCOLOR) as HICON;
        if !icon.is_null() {
            DrawIconEx(
                mem,
                icon_x,
                icon_y,
                icon,
                icon_sz,
                icon_sz,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
            DestroyIcon(icon);
        }

        draw_text_rect(
            g,
            APP_NAME,
            RECT {
                left: st.s(16),
                top: st.s(120),
                right: st.s(RAIL_W - 16),
                bottom: st.s(146),
            },
            rgb(244, 244, 245),
            f_brand,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // Graphite status-style version pill
        let ver_w = st.s(76);
        let ver_x = (st.s(RAIL_W) - ver_w) / 2;
        let ver_r = RECT {
            left: ver_x,
            top: st.s(154),
            right: ver_x + ver_w,
            bottom: st.s(176),
        };
        gp_fill_round_rect(
            g,
            ver_r,
            st.sf(11.0),
            argb(255, 20, 20, 22),
            Some(argb(255, 42, 42, 47)),
        );
        let mut dot_brush: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(255, 16, 185, 129), &mut dot_brush);
        GdipFillEllipse(
            g,
            dot_brush as *mut GpBrush,
            ver_r.left as f32 + st.sf(11.0),
            ver_r.top as f32 + st.sf(8.0),
            st.sf(6.0),
            st.sf(6.0),
        );
        GdipDeleteBrush(dot_brush as *mut GpBrush);
        draw_text_rect(
            g,
            &format!("v{APP_VERSION}"),
            RECT {
                left: ver_r.left + st.s(20),
                top: ver_r.top,
                right: ver_r.right - st.s(6),
                bottom: ver_r.bottom,
            },
            rgb(212, 212, 216),
            f_label,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        draw_text_rect(
            g,
            "Drive health, thermal\nmonitor & space analyzer",
            RECT {
                left: st.s(18),
                top: st.s(196),
                right: st.s(RAIL_W - 18),
                bottom: st.s(242),
            },
            rgb(132, 132, 144),
            f_sub,
            DT_CENTER | DT_WORDBREAK,
        );

        // Bottom rail metadata
        draw_text_rect(
            g,
            "Windows x64 · Native",
            RECT {
                left: st.s(16),
                top: st.s(WIN_H - 36),
                right: st.s(RAIL_W - 16),
                bottom: st.s(WIN_H - 18),
            },
            rgb(92, 92, 102),
            f_label,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // ---- Right Content Pane ----
        let pane_l = RAIL_W + 24;

        // Window controls
        let min_r = st.rect_min();
        if st.hover == Hit::MinBtn {
            gp_fill_round_rect(g, min_r, st.sf(6.0), argb(255, 38, 38, 43), None);
        }
        draw_text_rect(
            g,
            "—",
            min_r,
            rgb(161, 161, 170),
            f_sub,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let close_r = st.rect_close();
        if st.hover == Hit::CloseBtn {
            gp_fill_round_rect(g, close_r, st.sf(6.0), argb(255, 220, 38, 38), None);
        }
        draw_text_rect(
            g,
            "×",
            close_r,
            if st.hover == Hit::CloseBtn { rgb(255, 255, 255) } else { rgb(161, 161, 170) },
            f_win,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let heading = match st.phase {
            Phase::Ready => match st.action {
                Action::Install => "Install DinoDisk",
                Action::Update => "Update DinoDisk",
                Action::Repair => "Reinstall DinoDisk",
                Action::Uninstall => "Uninstall DinoDisk",
            },
            Phase::Working => {
                if st.action == Action::Uninstall {
                    "Removing DinoDisk…"
                } else {
                    "Installing DinoDisk…"
                }
            }
            Phase::Done => {
                if st.action == Action::Uninstall {
                    "DinoDisk Removed"
                } else {
                    "Ready to Launch"
                }
            }
            Phase::Failed => "Setup Failed",
        };
        draw_text_rect(
            g,
            heading,
            RECT {
                left: st.s(pane_l),
                top: st.s(30),
                right: st.s(WIN_W - 80),
                bottom: st.s(56),
            },
            if st.phase == Phase::Failed { rgb(248, 113, 113) } else { rgb(244, 244, 245) },
            f_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let sub = match st.phase {
            Phase::Ready => match st.action {
                Action::Update => format!(
                    "Upgrading from v{} in-place without losing settings",
                    st.existing_version.as_deref().unwrap_or("previous")
                ),
                Action::Repair => "Reinstall & verify DinoDisk files in-place".into(),
                Action::Uninstall => "Remove DinoDisk & shortcuts from this PC".into(),
                Action::Install => "Fast per-user install with bundled smartctl".into(),
            },
            Phase::Working | Phase::Done => st.status_text.clone(),
            Phase::Failed => "An error occurred during setup".into(),
        };
        draw_text_rect(
            g,
            &sub,
            RECT {
                left: st.s(pane_l),
                top: st.s(58),
                right: st.s(WIN_W - 24),
                bottom: st.s(78),
            },
            rgb(142, 142, 152),
            f_sub,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        match st.phase {
            Phase::Ready => {
                if st.action == Action::Uninstall {
                    let info_card = RECT {
                        left: st.s(pane_l),
                        top: st.s(102),
                        right: st.s(WIN_W - 24),
                        bottom: st.s(216),
                    };
                    gp_fill_round_rect(
                        g,
                        info_card,
                        st.sf(10.0),
                        argb(255, 28, 28, 31),
                        Some(argb(255, 43, 43, 48)),
                    );
                    draw_text_rect(
                        g,
                        "This will remove DinoDisk, bundled smartctl, and desktop/Start Menu shortcuts.",
                        RECT {
                            left: info_card.left + st.s(14),
                            top: info_card.top + st.s(14),
                            right: info_card.right - st.s(14),
                            bottom: info_card.top + st.s(64),
                        },
                        rgb(228, 228, 231),
                        f_body,
                        DT_LEFT | DT_WORDBREAK,
                    );
                    draw_text_rect(
                        g,
                        &format!("Location: {}", st.dir.display()),
                        RECT {
                            left: info_card.left + st.s(14),
                            top: info_card.top + st.s(74),
                            right: info_card.right - st.s(14),
                            bottom: info_card.bottom - st.s(12),
                        },
                        rgb(142, 142, 152),
                        f_sub,
                        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                } else {
                    draw_text_rect(
                        g,
                        "INSTALL LOCATION",
                        RECT {
                            left: st.s(pane_l),
                            top: st.s(98),
                            right: st.s(WIN_W - 24),
                            bottom: st.s(114),
                        },
                        rgb(132, 132, 144),
                        f_label,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );

                    let path_box = RECT {
                        left: st.s(pane_l),
                        top: st.s(118),
                        right: st.s(WIN_W - 104),
                        bottom: st.s(150),
                    };
                    gp_fill_round_rect(
                        g,
                        path_box,
                        st.sf(8.0),
                        argb(255, 16, 16, 18),
                        Some(argb(255, 43, 43, 48)),
                    );
                    draw_text_rect(
                        g,
                        &st.dir.to_string_lossy(),
                        RECT {
                            left: path_box.left + st.s(10),
                            top: path_box.top,
                            right: path_box.right - st.s(8),
                            bottom: path_box.bottom,
                        },
                        rgb(228, 228, 231),
                        f_sub,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS,
                    );

                    let browse_r = st.rect_browse();
                    let browse_fill = if st.hover == Hit::Browse {
                        argb(255, 42, 42, 48)
                    } else {
                        argb(255, 30, 30, 34)
                    };
                    gp_fill_round_rect(
                        g,
                        browse_r,
                        st.sf(8.0),
                        browse_fill,
                        Some(argb(255, 52, 52, 59)),
                    );
                    draw_text_rect(
                        g,
                        "Browse",
                        browse_r,
                        rgb(228, 228, 231),
                        f_sub,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );

                    draw_toggle(
                        g,
                        st,
                        st.rect_check_start(),
                        st.start_menu,
                        "Start Menu shortcut",
                        st.hover == Hit::CheckStartMenu,
                        f_body,
                    );
                    draw_toggle(
                        g,
                        st,
                        st.rect_check_desktop(),
                        st.desktop_shortcut,
                        "Desktop shortcut",
                        st.hover == Hit::CheckDesktop,
                        f_body,
                    );
                    draw_toggle(
                        g,
                        st,
                        st.rect_check_launch(),
                        st.launch_after,
                        "Launch DinoDisk after install",
                        st.hover == Hit::CheckLaunch,
                        f_body,
                    );
                }

                // Footer buttons
                let cancel_r = st.rect_cancel();
                let cancel_fill = if st.hover == Hit::CancelBtn {
                    argb(255, 36, 36, 41)
                } else {
                    argb(255, 26, 26, 30)
                };
                gp_fill_round_rect(
                    g,
                    cancel_r,
                    st.sf(8.0),
                    cancel_fill,
                    Some(argb(255, 46, 46, 52)),
                );
                draw_text_rect(
                    g,
                    "Cancel",
                    cancel_r,
                    rgb(212, 212, 216),
                    f_btn,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );

                let prim_r = st.rect_primary();
                let is_uninst = st.action == Action::Uninstall;
                if is_uninst {
                    let fill = if st.hover == Hit::PrimaryBtn {
                        argb(255, 239, 68, 68)
                    } else {
                        argb(255, 220, 38, 38)
                    };
                    gp_fill_round_rect(g, prim_r, st.sf(8.0), fill, None);
                    draw_text_rect(
                        g,
                        st.action.button_label(),
                        prim_r,
                        rgb(255, 255, 255),
                        f_btn,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                } else {
                    // Clean Graphite-matched high-contrast primary button (#f4f4f5 / #ffffff on hover)
                    let fill = if st.hover == Hit::PrimaryBtn {
                        argb(255, 255, 255, 255)
                    } else {
                        argb(255, 238, 238, 241)
                    };
                    gp_fill_round_rect(g, prim_r, st.sf(8.0), fill, None);
                    draw_text_rect(
                        g,
                        st.action.button_label(),
                        prim_r,
                        rgb(18, 18, 20),
                        f_btn,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }

            Phase::Working | Phase::Done | Phase::Failed => {
                let status_card = RECT {
                    left: st.s(pane_l),
                    top: st.s(106),
                    right: st.s(WIN_W - 24),
                    bottom: st.s(226),
                };
                gp_fill_round_rect(
                    g,
                    status_card,
                    st.sf(10.0),
                    argb(255, 26, 26, 30),
                    Some(argb(255, 42, 42, 48)),
                );

                let detail = if st.phase == Phase::Failed {
                    st.error_text.as_str()
                } else {
                    st.status_text.as_str()
                };
                draw_text_rect(
                    g,
                    detail,
                    RECT {
                        left: status_card.left + st.s(16),
                        top: status_card.top + st.s(18),
                        right: status_card.right - st.s(16),
                        bottom: status_card.top + st.s(64),
                    },
                    if st.phase == Phase::Failed { rgb(248, 113, 113) } else { rgb(228, 228, 231) },
                    f_body,
                    DT_LEFT | DT_WORDBREAK,
                );

                // Graphite progress track + emerald fill
                let track = RECT {
                    left: status_card.left + st.s(16),
                    top: status_card.top + st.s(82),
                    right: status_card.right - st.s(16),
                    bottom: status_card.top + st.s(92),
                };
                gp_fill_round_rect(
                    g,
                    track,
                    st.sf(5.0),
                    argb(255, 16, 16, 18),
                    Some(argb(255, 42, 42, 48)),
                );

                let fill_w =
                    ((track.right - track.left) as f32 * st.progress.clamp(0.0, 1.0)) as i32;
                if fill_w > st.s(6) {
                    let bar = RECT {
                        left: track.left,
                        top: track.top,
                        right: track.left + fill_w,
                        bottom: track.bottom,
                    };
                    if st.phase == Phase::Failed {
                        gp_fill_round_rect(g, bar, st.sf(5.0), argb(255, 239, 68, 68), None);
                    } else {
                        gp_fill_round_gradient(
                            g,
                            bar,
                            st.sf(5.0),
                            argb(255, 16, 185, 129),
                            argb(255, 52, 211, 153),
                            None,
                        );
                    }
                }

                if st.phase == Phase::Done || st.phase == Phase::Failed {
                    let prim_r = st.rect_primary();
                    let fill = if st.hover == Hit::PrimaryBtn {
                        argb(255, 255, 255, 255)
                    } else {
                        argb(255, 238, 238, 241)
                    };
                    gp_fill_round_rect(g, prim_r, st.sf(8.0), fill, None);
                    draw_text_rect(
                        g,
                        "Done",
                        prim_r,
                        rgb(18, 18, 20),
                        f_btn,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }
        }

        GdipDeleteFont(f_brand);
        GdipDeleteFont(f_title);
        GdipDeleteFont(f_sub);
        GdipDeleteFont(f_label);
        GdipDeleteFont(f_body);
        GdipDeleteFont(f_btn);
        GdipDeleteFont(f_win);
        GdipDeleteFontFamily(fam_display);
        GdipDeleteFontFamily(fam_text);
        GdipDeleteGraphics(g);

        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old_bmp);
        DeleteObject(bmp as _);
        DeleteDC(mem);
        EndPaint(hwnd, &ps);
    }
}

fn browse_folder(hwnd: HWND) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let title = wide("Choose DinoDisk installation folder");
        let mut bi: BROWSEINFOW = std::mem::zeroed();
        bi.hwndOwner = hwnd;
        bi.lpszTitle = title.as_ptr();
        bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let pidl = SHBrowseForFolderW(&mut bi);
        let result = if !pidl.is_null() {
            let mut buf = [0u16; 260];
            if SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0 {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let mut picked = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
                let is_dinodisk = picked
                    .file_name()
                    .map(|n| n.to_string_lossy().eq_ignore_ascii_case(APP_NAME))
                    .unwrap_or(false);
                if !is_dinodisk {
                    picked = picked.join(APP_NAME);
                }
                Some(picked)
            } else {
                None
            }
        } else {
            None
        };
        if !pidl.is_null() {
            CoTaskMemFree(pidl as _);
        }
        CoUninitialize();
        result
    }
}

fn start_worker(state_arc: Arc<Mutex<UiState>>) {
    let (hwnd, plan) = {
        let mut st = state_arc.lock().unwrap();
        st.phase = Phase::Working;
        st.progress = 0.08;
        st.status_text = "Starting…".into();
        let plan = InstallPlan {
            action: st.action,
            dir: st.dir.clone(),
            start_menu: st.start_menu,
            desktop_shortcut: st.desktop_shortcut,
            launch_after: st.launch_after,
        };
        (st.hwnd as usize, plan)
    };
    unsafe {
        InvalidateRect(hwnd as HWND, std::ptr::null(), 0);
    }

    std::thread::spawn(move || {
        let report = |msg: &str, pct: f32| {
            if let Ok(mut st) = state_arc.lock() {
                st.status_text = msg.to_string();
                st.progress = pct;
            }
            unsafe {
                PostMessageW(hwnd as HWND, WM_PROGRESS, 0, 0);
            }
        };

        let res = if plan.action == Action::Uninstall {
            run_uninstall(&plan.dir, report).map(|_| ())
        } else {
            run_install(&plan, report).map(|_| ())
        };

        if let Ok(mut st) = state_arc.lock() {
            match res {
                Ok(()) => {
                    st.phase = Phase::Done;
                    st.progress = 1.0;
                }
                Err(e) => {
                    st.phase = Phase::Failed;
                    st.error_text = e;
                }
            }
        }
        unsafe {
            PostMessageW(hwnd as HWND, WM_FINISHED, 0, 0);
        }
    });
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Arc<Mutex<UiState>>;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let state_arc = &*ptr;

        match msg {
            WM_PAINT => {
                if let Ok(st) = state_arc.lock() {
                    paint(&st);
                }
                0
            }
            WM_ERASEBKGND => 1,
            WM_MOUSEMOVE => {
                let x = (lp & 0xFFFF) as i16 as i32;
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                let changed = if let Ok(mut st) = state_arc.lock() {
                    let h = st.hit_test(x, y);
                    if h != st.hover {
                        st.hover = h;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if changed {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                0
            }
            WM_LBUTTONDOWN => {
                let x = (lp & 0xFFFF) as i16 as i32;
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                let hit = state_arc.lock().map(|st| st.hit_test(x, y)).unwrap_or(Hit::None);
                if hit == Hit::TitleDrag {
                    ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
                }
                0
            }
            WM_SETCURSOR => {
                let is_hand = state_arc
                    .lock()
                    .map(|st| !matches!(st.hover, Hit::None | Hit::TitleDrag))
                    .unwrap_or(false);
                if is_hand {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                    return 1;
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_LBUTTONUP => {
                let x = (lp & 0xFFFF) as i16 as i32;
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                let (hit, phase) = {
                    let st = state_arc.lock().unwrap();
                    (st.hit_test(x, y), st.phase)
                };
                match hit {
                    Hit::CloseBtn | Hit::CancelBtn => {
                        PostQuitMessage(0);
                    }
                    Hit::MinBtn => {
                        ShowWindow(hwnd, SW_MINIMIZE);
                    }
                    Hit::Browse => {
                        if let Some(picked) = browse_folder(hwnd) {
                            if let Ok(mut st) = state_arc.lock() {
                                st.dir = picked;
                            }
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                        }
                    }
                    Hit::CheckStartMenu => {
                        if let Ok(mut st) = state_arc.lock() {
                            st.start_menu = !st.start_menu;
                        }
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    Hit::CheckDesktop => {
                        if let Ok(mut st) = state_arc.lock() {
                            st.desktop_shortcut = !st.desktop_shortcut;
                        }
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    Hit::CheckLaunch => {
                        if let Ok(mut st) = state_arc.lock() {
                            st.launch_after = !st.launch_after;
                        }
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    Hit::PrimaryBtn => {
                        if phase == Phase::Ready {
                            start_worker(Arc::clone(state_arc));
                        } else if phase == Phase::Done || phase == Phase::Failed {
                            PostQuitMessage(0);
                        }
                    }
                    Hit::None | Hit::TitleDrag => {}
                }
                0
            }
            WM_PROGRESS | WM_FINISHED => {
                InvalidateRect(hwnd, std::ptr::null(), 0);
                0
            }
            WM_CLOSE | WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub fn run_gui(force_uninstall: bool, custom_dir: Option<PathBuf>) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mut gp_token: usize = 0;
        let gp_input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        GdiplusStartup(&mut gp_token, &gp_input, std::ptr::null_mut());

        let existing = detect_existing();
        let action = action_for(&existing, force_uninstall);
        let dir = custom_dir.unwrap_or_else(|| existing.dir.clone());

        let hinst = GetModuleHandleW(std::ptr::null());
        let class_name = wide("DinoDiskSetupBorderless");

        let icon = LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DROPSHADOW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: icon,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: icon,
        };
        RegisterClassExW(&wc);

        let title = wide(&format!("{APP_NAME} Setup v{APP_VERSION}"));
        let style = WS_POPUP | WS_VISIBLE | WS_MINIMIZEBOX;

        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIN_W,
            WIN_H,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );

        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let win_w = (WIN_W * dpi + 48) / 96;
        let win_h = (WIN_H * dpi + 48) / 96;
        let scr_w = GetSystemMetrics(SM_CXSCREEN);
        let scr_h = GetSystemMetrics(SM_CYSCREEN);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            (scr_w - win_w) / 2,
            (scr_h - win_h) / 2,
            win_w,
            win_h,
            SWP_NOZORDER,
        );

        // Native Windows 11 rounded corners on borderless window
        let corner_pref: u32 = DWMWCP_ROUND as u32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner_pref as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        let state = Arc::new(Mutex::new(UiState {
            hwnd: hwnd as isize,
            dpi,
            action,
            existing_version: existing.version,
            dir,
            start_menu: true,
            desktop_shortcut: false,
            launch_after: true,
            phase: Phase::Ready,
            progress: 0.0,
            status_text: String::new(),
            error_text: String::new(),
            hover: Hit::None,
        }));

        let boxed = Box::new(state);
        let raw_ptr = Box::into_raw(boxed);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = Box::from_raw(raw_ptr);
        GdiplusShutdown(gp_token);
    }
}
