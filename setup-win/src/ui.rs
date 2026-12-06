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

const WIN_W: i32 = 540;
const WIN_H: i32 = 410;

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
            left: self.s(WIN_W - 76),
            top: self.s(12),
            right: self.s(WIN_W - 46),
            bottom: self.s(38),
        }
    }

    fn rect_close(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 42),
            top: self.s(12),
            right: self.s(WIN_W - 12),
            bottom: self.s(38),
        }
    }

    fn rect_browse(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 120),
            top: self.s(164),
            right: self.s(WIN_W - 36),
            bottom: self.s(200),
        }
    }

    fn rect_check_start(&self) -> RECT {
        RECT {
            left: self.s(36),
            top: self.s(220),
            right: self.s(256),
            bottom: self.s(246),
        }
    }

    fn rect_check_desktop(&self) -> RECT {
        RECT {
            left: self.s(276),
            top: self.s(220),
            right: self.s(500),
            bottom: self.s(246),
        }
    }

    fn rect_check_launch(&self) -> RECT {
        RECT {
            left: self.s(36),
            top: self.s(254),
            right: self.s(310),
            bottom: self.s(280),
        }
    }

    fn rect_primary(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 200),
            top: self.s(WIN_H - 64),
            right: self.s(WIN_W - 28),
            bottom: self.s(WIN_H - 22),
        }
    }

    fn rect_cancel(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 302),
            top: self.s(WIN_H - 64),
            right: self.s(WIN_W - 212),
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
            if y < self.s(110) {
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

unsafe fn make_font(height: i32, weight: i32) -> HFONT {
    unsafe {
        let face = wide("Segoe UI");
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -height;
        lf.lfWeight = weight;
        lf.lfQuality = CLEARTYPE_QUALITY as u8;
        let len = face.len().min(lf.lfFaceName.len());
        lf.lfFaceName[..len].copy_from_slice(&face[..len]);
        CreateFontIndirectW(&lf)
    }
}

unsafe fn draw_text_rect(hdc: HDC, text: &str, r: RECT, color: u32, font: HFONT, flags: u32) {
    unsafe {
        let old_f = SelectObject(hdc, font as _);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        let mut w = wide(text);
        let mut rc = r;
        DrawTextW(hdc, w.as_mut_ptr(), (w.len() - 1) as i32, &mut rc, flags);
        SelectObject(hdc, old_f);
    }
}

unsafe fn draw_checkbox(
    g: *mut GpGraphics,
    hdc: HDC,
    st: &UiState,
    r: RECT,
    checked: bool,
    label: &str,
    hovered: bool,
    font: HFONT,
) {
    unsafe {
        let box_sz = st.s(18);
        let by = r.top + (r.bottom - r.top - box_sz) / 2;
        let box_r = RECT {
            left: r.left,
            top: by,
            right: r.left + box_sz,
            bottom: by + box_sz,
        };
        if checked {
            gp_fill_round_gradient(
                g,
                box_r,
                st.sf(5.0),
                argb(255, 52, 211, 153),
                argb(255, 16, 185, 129),
                None,
            );
            let mut pen: *mut GpPen = std::ptr::null_mut();
            GdipCreatePen1(argb(255, 7, 20, 15), st.sf(2.1), UnitPixel, &mut pen);
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawLine(
                g,
                pen,
                box_r.left as f32 + st.sf(4.5),
                box_r.top as f32 + st.sf(9.5),
                box_r.left as f32 + st.sf(7.8),
                box_r.top as f32 + st.sf(13.0),
            );
            GdipDrawLine(
                g,
                pen,
                box_r.left as f32 + st.sf(7.8),
                box_r.top as f32 + st.sf(13.0),
                box_r.left as f32 + st.sf(13.8),
                box_r.top as f32 + st.sf(5.5),
            );
            GdipDeletePen(pen);
        } else {
            let fill = if hovered {
                argb(255, 30, 42, 56)
            } else {
                argb(255, 17, 24, 34)
            };
            gp_fill_round_rect(g, box_r, st.sf(5.0), fill, Some(argb(255, 56, 72, 92)));
        }

        let label_r = RECT {
            left: box_r.right + st.s(10),
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        };
        draw_text_rect(
            hdc,
            label,
            label_r,
            rgb(226, 232, 240),
            font,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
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

        // 1. Deep obsidian-to-emerald-slate linear gradient backdrop
        let p1 = PointF { X: 0.0, Y: 0.0 };
        let p2 = PointF { X: w as f32, Y: h as f32 };
        let mut bg_brush: *mut GpLineGradient = std::ptr::null_mut();
        GdipCreateLineBrush(
            &p1,
            &p2,
            argb(255, 9, 13, 19),
            argb(255, 13, 24, 29),
            WrapModeTileFlipXY,
            &mut bg_brush,
        );
        GdipFillRectangle(g, bg_brush as *mut GpBrush, 0.0, 0.0, w as f32, h as f32);
        GdipDeleteBrush(bg_brush as *mut GpBrush);

        // Soft ambient emerald halo behind the header emblem
        let mut halo: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(22, 16, 185, 129), &mut halo);
        GdipFillEllipse(g, halo as *mut GpBrush, st.sf(-20.0), st.sf(-30.0), st.sf(240.0), st.sf(200.0));
        GdipDeleteBrush(halo as *mut GpBrush);

        // Subtle outer border
        let mut outer_pen: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(argb(40, 255, 255, 255), 1.0, UnitPixel, &mut outer_pen);
        GdipDrawRectangle(g, outer_pen, 0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0);
        GdipDeletePen(outer_pen);

        let f_title = make_font(st.s(22), FW_BOLD as i32);
        let f_sub = make_font(st.s(12), FW_NORMAL as i32);
        let f_label = make_font(st.s(11), FW_SEMIBOLD as i32);
        let f_body = make_font(st.s(13), FW_NORMAL as i32);
        let f_btn = make_font(st.s(13), FW_SEMIBOLD as i32);
        let f_win = make_font(st.s(14), FW_NORMAL as i32);

        // Custom window minimize & close buttons
        let min_r = st.rect_min();
        if st.hover == Hit::MinBtn {
            gp_fill_round_rect(g, min_r, st.sf(7.0), argb(255, 30, 41, 55), None);
        }
        draw_text_rect(mem, "—", min_r, rgb(148, 163, 184), f_sub, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        let close_r = st.rect_close();
        if st.hover == Hit::CloseBtn {
            gp_fill_round_rect(g, close_r, st.sf(7.0), argb(255, 185, 28, 28), None);
        }
        draw_text_rect(
            mem,
            "×",
            close_r,
            if st.hover == Hit::CloseBtn { rgb(255, 255, 255) } else { rgb(148, 163, 184) },
            f_win,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // Header emblem card + icon
        let badge_r = RECT {
            left: st.s(28),
            top: st.s(28),
            right: st.s(86),
            bottom: st.s(86),
        };
        gp_fill_round_rect(
            g,
            badge_r,
            st.sf(14.0),
            argb(255, 18, 26, 36),
            Some(argb(90, 52, 211, 153)),
        );

        let hinst = GetModuleHandleW(std::ptr::null());
        let icon = LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, st.s(38), st.s(38), LR_DEFAULTCOLOR) as HICON;
        if !icon.is_null() {
            DrawIconEx(
                mem,
                badge_r.left + st.s(10),
                badge_r.top + st.s(10),
                icon,
                st.s(38),
                st.s(38),
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
            DestroyIcon(icon);
        }

        // Title + version pill
        draw_text_rect(
            mem,
            APP_NAME,
            RECT {
                left: st.s(102),
                top: st.s(28),
                right: st.s(250),
                bottom: st.s(58),
            },
            rgb(248, 250, 252),
            f_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let ver_r = RECT {
            left: st.s(208),
            top: st.s(34),
            right: st.s(268),
            bottom: st.s(54),
        };
        gp_fill_round_rect(
            g,
            ver_r,
            st.sf(6.0),
            argb(40, 16, 185, 129),
            Some(argb(100, 52, 211, 153)),
        );
        draw_text_rect(
            mem,
            &format!("v{APP_VERSION}"),
            ver_r,
            rgb(110, 231, 183),
            f_label,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let sub = match st.action {
            Action::Update => format!(
                "Updating v{} in-place · Zero uninstall · Instant zstd swap",
                st.existing_version.as_deref().unwrap_or("previous")
            ),
            Action::Repair => "Reinstall & verify DinoDisk files in-place".into(),
            Action::Uninstall => "Remove DinoDisk & shortcuts from this PC".into(),
            Action::Install => "Drive Health, Thermal Monitoring & Space Analysis".into(),
        };
        draw_text_rect(
            mem,
            &sub,
            RECT {
                left: st.s(102),
                top: st.s(60),
                right: st.s(WIN_W - 28),
                bottom: st.s(82),
            },
            rgb(148, 163, 184),
            f_sub,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        // Main elevated surface card
        let card_r = RECT {
            left: st.s(24),
            top: st.s(108),
            right: st.s(WIN_W - 24),
            bottom: st.s(WIN_H - 82),
        };
        gp_fill_round_rect(
            g,
            card_r,
            st.sf(14.0),
            argb(230, 17, 24, 34),
            Some(argb(255, 34, 48, 64)),
        );

        match st.phase {
            Phase::Ready => {
                if st.action == Action::Uninstall {
                    draw_text_rect(
                        mem,
                        "This will remove DinoDisk, bundled smartctl, and desktop/Start Menu shortcuts.",
                        RECT {
                            left: st.s(40),
                            top: st.s(134),
                            right: st.s(WIN_W - 40),
                            bottom: st.s(182),
                        },
                        rgb(226, 232, 240),
                        f_body,
                        DT_LEFT | DT_WORDBREAK,
                    );
                    draw_text_rect(
                        mem,
                        &format!("Location: {}", st.dir.display()),
                        RECT {
                            left: st.s(40),
                            top: st.s(194),
                            right: st.s(WIN_W - 40),
                            bottom: st.s(222),
                        },
                        rgb(148, 163, 184),
                        f_sub,
                        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                } else {
                    draw_text_rect(
                        mem,
                        "INSTALL LOCATION",
                        RECT {
                            left: st.s(36),
                            top: st.s(138),
                            right: st.s(WIN_W - 36),
                            bottom: st.s(156),
                        },
                        rgb(148, 163, 184),
                        f_label,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );

                    let path_box = RECT {
                        left: st.s(36),
                        top: st.s(164),
                        right: st.s(WIN_W - 128),
                        bottom: st.s(200),
                    };
                    gp_fill_round_rect(
                        g,
                        path_box,
                        st.sf(8.0),
                        argb(255, 11, 16, 23),
                        Some(argb(255, 42, 56, 74)),
                    );
                    draw_text_rect(
                        mem,
                        &st.dir.to_string_lossy(),
                        RECT {
                            left: path_box.left + st.s(12),
                            top: path_box.top,
                            right: path_box.right - st.s(10),
                            bottom: path_box.bottom,
                        },
                        rgb(226, 232, 240),
                        f_body,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS,
                    );

                    let browse_r = st.rect_browse();
                    let browse_fill = if st.hover == Hit::Browse {
                        argb(255, 36, 48, 66)
                    } else {
                        argb(255, 24, 34, 48)
                    };
                    gp_fill_round_rect(
                        g,
                        browse_r,
                        st.sf(8.0),
                        browse_fill,
                        Some(argb(255, 56, 72, 92)),
                    );
                    draw_text_rect(
                        mem,
                        "Browse…",
                        browse_r,
                        rgb(226, 232, 240),
                        f_body,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );

                    draw_checkbox(
                        g,
                        mem,
                        st,
                        st.rect_check_start(),
                        st.start_menu,
                        "Start Menu shortcut",
                        st.hover == Hit::CheckStartMenu,
                        f_body,
                    );
                    draw_checkbox(
                        g,
                        mem,
                        st,
                        st.rect_check_desktop(),
                        st.desktop_shortcut,
                        "Desktop shortcut",
                        st.hover == Hit::CheckDesktop,
                        f_body,
                    );
                    draw_checkbox(
                        g,
                        mem,
                        st,
                        st.rect_check_launch(),
                        st.launch_after,
                        "Launch DinoDisk after install",
                        st.hover == Hit::CheckLaunch,
                        f_body,
                    );

                    draw_text_rect(
                        mem,
                        "Per-user install · Zero UAC · Native COM shortcuts · Bundled smartctl",
                        RECT {
                            left: st.s(36),
                            top: st.s(294),
                            right: st.s(WIN_W - 36),
                            bottom: st.s(316),
                        },
                        rgb(100, 116, 139),
                        f_sub,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                }

                // Footer buttons
                let cancel_r = st.rect_cancel();
                let cancel_fill = if st.hover == Hit::CancelBtn {
                    argb(255, 32, 43, 58)
                } else {
                    argb(255, 19, 26, 36)
                };
                gp_fill_round_rect(
                    g,
                    cancel_r,
                    st.sf(9.0),
                    cancel_fill,
                    Some(argb(255, 51, 65, 85)),
                );
                draw_text_rect(
                    mem,
                    "Cancel",
                    cancel_r,
                    rgb(203, 213, 225),
                    f_btn,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );

                let prim_r = st.rect_primary();
                let is_uninst = st.action == Action::Uninstall;
                if is_uninst {
                    let (c1, c2) = if st.hover == Hit::PrimaryBtn {
                        (argb(255, 239, 68, 68), argb(255, 185, 28, 28))
                    } else {
                        (argb(255, 220, 38, 38), argb(255, 153, 27, 27))
                    };
                    gp_fill_round_gradient(g, prim_r, st.sf(9.0), c1, c2, None);
                } else {
                    let (c1, c2) = if st.hover == Hit::PrimaryBtn {
                        (argb(255, 52, 211, 153), argb(255, 16, 185, 129))
                    } else {
                        (argb(255, 16, 185, 129), argb(255, 5, 150, 105))
                    };
                    gp_fill_round_gradient(g, prim_r, st.sf(9.0), c1, c2, None);
                }
                draw_text_rect(
                    mem,
                    st.action.button_label(),
                    prim_r,
                    if is_uninst { rgb(255, 255, 255) } else { rgb(5, 22, 16) },
                    f_btn,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }

            Phase::Working | Phase::Done | Phase::Failed => {
                let heading = match st.phase {
                    Phase::Working => {
                        if st.action == Action::Uninstall {
                            "Uninstalling DinoDisk…"
                        } else {
                            "Installing DinoDisk…"
                        }
                    }
                    Phase::Done => {
                        if st.action == Action::Uninstall {
                            "Uninstall Complete"
                        } else {
                            "All Set!"
                        }
                    }
                    Phase::Failed => "Setup Failed",
                    _ => "",
                };

                draw_text_rect(
                    mem,
                    heading,
                    RECT {
                        left: st.s(40),
                        top: st.s(146),
                        right: st.s(WIN_W - 40),
                        bottom: st.s(180),
                    },
                    if st.phase == Phase::Failed {
                        rgb(248, 113, 113)
                    } else {
                        rgb(248, 250, 252)
                    },
                    f_title,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );

                let detail = if st.phase == Phase::Failed {
                    st.error_text.as_str()
                } else {
                    st.status_text.as_str()
                };
                draw_text_rect(
                    mem,
                    detail,
                    RECT {
                        left: st.s(40),
                        top: st.s(186),
                        right: st.s(WIN_W - 40),
                        bottom: st.s(232),
                    },
                    rgb(148, 163, 184),
                    f_body,
                    DT_LEFT | DT_WORDBREAK,
                );

                // Anti-aliased gradient progress bar
                let track = RECT {
                    left: st.s(40),
                    top: st.s(252),
                    right: st.s(WIN_W - 40),
                    bottom: st.s(264),
                };
                gp_fill_round_rect(
                    g,
                    track,
                    st.sf(6.0),
                    argb(255, 11, 16, 23),
                    Some(argb(255, 42, 56, 74)),
                );

                let fill_w =
                    ((track.right - track.left) as f32 * st.progress.clamp(0.0, 1.0)) as i32;
                if fill_w > st.s(8) {
                    let bar = RECT {
                        left: track.left,
                        top: track.top,
                        right: track.left + fill_w,
                        bottom: track.bottom,
                    };
                    if st.phase == Phase::Failed {
                        gp_fill_round_rect(g, bar, st.sf(6.0), argb(255, 239, 68, 68), None);
                    } else {
                        gp_fill_round_gradient(
                            g,
                            bar,
                            st.sf(6.0),
                            argb(255, 52, 211, 153),
                            argb(255, 6, 182, 212),
                            None,
                        );
                    }
                }

                if st.phase == Phase::Done || st.phase == Phase::Failed {
                    let prim_r = st.rect_primary();
                    let (c1, c2) = if st.hover == Hit::PrimaryBtn {
                        (argb(255, 52, 211, 153), argb(255, 16, 185, 129))
                    } else {
                        (argb(255, 16, 185, 129), argb(255, 5, 150, 105))
                    };
                    gp_fill_round_gradient(g, prim_r, st.sf(9.0), c1, c2, None);
                    draw_text_rect(
                        mem,
                        "Done",
                        prim_r,
                        rgb(5, 22, 16),
                        f_btn,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }
        }

        GdipDeleteGraphics(g);
        DeleteObject(f_title as _);
        DeleteObject(f_sub as _);
        DeleteObject(f_label as _);
        DeleteObject(f_body as _);
        DeleteObject(f_btn as _);
        DeleteObject(f_win as _);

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
