use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Shell::{SHBrowseForFolderW, SHGetPathFromIDListW, BROWSEINFOW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::engine::{
    action_for, detect_existing, run_install, run_uninstall, Action, InstallPlan, APP_NAME,
    APP_VERSION,
};

const WM_PROGRESS: u32 = WM_APP + 1;
const WM_FINISHED: u32 = WM_APP + 2;

const WIN_W: i32 = 520;
const WIN_H: i32 = 384;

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

    fn rect_browse(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 112),
            top: self.s(140),
            right: self.s(WIN_W - 28),
            bottom: self.s(176),
        }
    }

    fn rect_check_start(&self) -> RECT {
        RECT {
            left: self.s(28),
            top: self.s(196),
            right: self.s(250),
            bottom: self.s(222),
        }
    }

    fn rect_check_desktop(&self) -> RECT {
        RECT {
            left: self.s(266),
            top: self.s(196),
            right: self.s(492),
            bottom: self.s(222),
        }
    }

    fn rect_check_launch(&self) -> RECT {
        RECT {
            left: self.s(28),
            top: self.s(232),
            right: self.s(300),
            bottom: self.s(258),
        }
    }

    fn rect_primary(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 196),
            top: self.s(WIN_H - 64),
            right: self.s(WIN_W - 28),
            bottom: self.s(WIN_H - 24),
        }
    }

    fn rect_cancel(&self) -> RECT {
        RECT {
            left: self.s(WIN_W - 296),
            top: self.s(WIN_H - 64),
            right: self.s(WIN_W - 208),
            bottom: self.s(WIN_H - 24),
        }
    }

    fn hit_test(&self, x: i32, y: i32) -> Hit {
        let pt = POINT { x, y };
        unsafe {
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

unsafe fn fill_round_rect(hdc: HDC, r: RECT, radius: i32, fill: u32, border: Option<u32>) {
    unsafe {
        let brush = CreateSolidBrush(fill);
        let pen = match border {
            Some(c) => CreatePen(PS_SOLID, 1, c),
            None => CreatePen(PS_NULL, 0, 0),
        };
        let old_b = SelectObject(hdc, brush as _);
        let old_p = SelectObject(hdc, pen as _);
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(brush as _);
        DeleteObject(pen as _);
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

unsafe fn draw_checkbox(hdc: HDC, st: &UiState, r: RECT, checked: bool, label: &str, hovered: bool, font: HFONT) {
    unsafe {
        let box_sz = st.s(18);
        let by = r.top + (r.bottom - r.top - box_sz) / 2;
        let box_r = RECT {
            left: r.left,
            top: by,
            right: r.left + box_sz,
            bottom: by + box_sz,
        };
        let fill = if checked {
            rgb(16, 185, 129)
        } else if hovered {
            rgb(30, 41, 59)
        } else {
            rgb(19, 25, 34)
        };
        let border = if checked {
            rgb(52, 211, 153)
        } else {
            rgb(51, 65, 85)
        };
        fill_round_rect(hdc, box_r, st.s(6), fill, Some(border));

        if checked {
            let pen = CreatePen(PS_SOLID, st.s(2).max(2), rgb(11, 15, 20));
            let old = SelectObject(hdc, pen as _);
            MoveToEx(hdc, box_r.left + st.s(4), box_r.top + st.s(9), std::ptr::null_mut());
            LineTo(hdc, box_r.left + st.s(8), box_r.top + st.s(13));
            LineTo(hdc, box_r.left + st.s(14), box_r.top + st.s(5));
            SelectObject(hdc, old);
            DeleteObject(pen as _);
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

        // Double-buffered painting for flicker-free progress animation
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem, bmp as _);

        // Background (#0b0f14)
        let bg = CreateSolidBrush(rgb(11, 15, 20));
        FillRect(mem, &rc, bg);
        DeleteObject(bg as _);

        let f_title = make_font(st.s(24), FW_BOLD as i32);
        let f_sub = make_font(st.s(13), FW_NORMAL as i32);
        let f_label = make_font(st.s(12), FW_SEMIBOLD as i32);
        let f_body = make_font(st.s(13), FW_NORMAL as i32);
        let f_btn = make_font(st.s(14), FW_SEMIBOLD as i32);

        // Header emblem card + icon
        let badge_r = RECT {
            left: st.s(28),
            top: st.s(24),
            right: st.s(84),
            bottom: st.s(80),
        };
        fill_round_rect(mem, badge_r, st.s(16), rgb(19, 25, 34), Some(rgb(36, 52, 66)));

        let hinst = GetModuleHandleW(std::ptr::null());
        let icon = LoadImageW(
            hinst,
            1 as *const u16,
            IMAGE_ICON,
            st.s(36),
            st.s(36),
            LR_DEFAULTCOLOR,
        ) as HICON;
        if !icon.is_null() {
            DrawIconEx(
                mem,
                badge_r.left + st.s(10),
                badge_r.top + st.s(10),
                icon,
                st.s(36),
                st.s(36),
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
            DestroyIcon(icon);
        }

        // Title & version subtitle
        draw_text_rect(
            mem,
            &format!("{APP_NAME} Setup"),
            RECT {
                left: st.s(100),
                top: st.s(26),
                right: st.s(WIN_W - 28),
                bottom: st.s(56),
            },
            rgb(248, 250, 252),
            f_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let sub = match st.action {
            Action::Update => format!(
                "v{APP_VERSION} · Updating existing installation ({}) in-place",
                st.existing_version.as_deref().unwrap_or("previous")
            ),
            Action::Repair => format!("v{APP_VERSION} · Reinstall / repair existing installation"),
            Action::Uninstall => format!("v{APP_VERSION} · Remove DinoDisk from this PC"),
            Action::Install => format!("v{APP_VERSION} · Drive Health, Thermal Monitor & Space Analyzer"),
        };
        draw_text_rect(
            mem,
            &sub,
            RECT {
                left: st.s(100),
                top: st.s(58),
                right: st.s(WIN_W - 28),
                bottom: st.s(80),
            },
            rgb(148, 163, 184),
            f_sub,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        // Divider line
        let div_brush = CreateSolidBrush(rgb(30, 41, 59));
        FillRect(
            mem,
            &RECT {
                left: st.s(28),
                top: st.s(98),
                right: st.s(WIN_W - 28),
                bottom: st.s(99),
            },
            div_brush,
        );
        DeleteObject(div_brush as _);

        match st.phase {
            Phase::Ready => {
                if st.action == Action::Uninstall {
                    draw_text_rect(
                        mem,
                        "This will remove DinoDisk, bundled smartctl, and desktop/Start Menu shortcuts.",
                        RECT {
                            left: st.s(28),
                            top: st.s(124),
                            right: st.s(WIN_W - 28),
                            bottom: st.s(170),
                        },
                        rgb(226, 232, 240),
                        f_body,
                        DT_LEFT | DT_WORDBREAK,
                    );
                    draw_text_rect(
                        mem,
                        &format!("Location: {}", st.dir.display()),
                        RECT {
                            left: st.s(28),
                            top: st.s(180),
                            right: st.s(WIN_W - 28),
                            bottom: st.s(210),
                        },
                        rgb(148, 163, 184),
                        f_sub,
                        DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                } else {
                    // Install directory label + box + Browse
                    draw_text_rect(
                        mem,
                        "INSTALL LOCATION",
                        RECT {
                            left: st.s(28),
                            top: st.s(116),
                            right: st.s(WIN_W - 28),
                            bottom: st.s(134),
                        },
                        rgb(148, 163, 184),
                        f_label,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );

                    let path_box = RECT {
                        left: st.s(28),
                        top: st.s(140),
                        right: st.s(WIN_W - 122),
                        bottom: st.s(176),
                    };
                    fill_round_rect(mem, path_box, st.s(10), rgb(19, 25, 34), Some(rgb(42, 54, 70)));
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
                        rgb(38, 49, 66)
                    } else {
                        rgb(24, 32, 44)
                    };
                    fill_round_rect(mem, browse_r, st.s(10), browse_fill, Some(rgb(51, 65, 85)));
                    draw_text_rect(
                        mem,
                        "Browse…",
                        browse_r,
                        rgb(226, 232, 240),
                        f_body,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );

                    draw_checkbox(
                        mem,
                        st,
                        st.rect_check_start(),
                        st.start_menu,
                        "Start Menu shortcut",
                        st.hover == Hit::CheckStartMenu,
                        f_body,
                    );
                    draw_checkbox(
                        mem,
                        st,
                        st.rect_check_desktop(),
                        st.desktop_shortcut,
                        "Desktop shortcut",
                        st.hover == Hit::CheckDesktop,
                        f_body,
                    );
                    draw_checkbox(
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
                        "Per-user install · No admin UAC required · Bundled smartctl included",
                        RECT {
                            left: st.s(28),
                            top: st.s(276),
                            right: st.s(WIN_W - 28),
                            bottom: st.s(298),
                        },
                        rgb(100, 116, 139),
                        f_sub,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                }

                // Cancel button
                let cancel_r = st.rect_cancel();
                let cancel_fill = if st.hover == Hit::CancelBtn {
                    rgb(30, 41, 59)
                } else {
                    rgb(19, 25, 34)
                };
                fill_round_rect(mem, cancel_r, st.s(10), cancel_fill, Some(rgb(51, 65, 85)));
                draw_text_rect(
                    mem,
                    "Cancel",
                    cancel_r,
                    rgb(203, 213, 225),
                    f_btn,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );

                // Primary Install / Update / Uninstall button
                let prim_r = st.rect_primary();
                let is_uninst = st.action == Action::Uninstall;
                let prim_fill = if is_uninst {
                    if st.hover == Hit::PrimaryBtn {
                        rgb(220, 38, 38)
                    } else {
                        rgb(185, 28, 28)
                    }
                } else if st.hover == Hit::PrimaryBtn {
                    rgb(52, 211, 153)
                } else {
                    rgb(16, 185, 129)
                };
                fill_round_rect(mem, prim_r, st.s(10), prim_fill, None);
                draw_text_rect(
                    mem,
                    st.action.button_label(),
                    prim_r,
                    if is_uninst { rgb(255, 255, 255) } else { rgb(6, 20, 16) },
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
                            "DinoDisk Uninstalled"
                        } else {
                            "Ready to Go!"
                        }
                    }
                    Phase::Failed => "Setup Failed",
                    _ => "",
                };

                draw_text_rect(
                    mem,
                    heading,
                    RECT {
                        left: st.s(28),
                        top: st.s(130),
                        right: st.s(WIN_W - 28),
                        bottom: st.s(164),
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
                        left: st.s(28),
                        top: st.s(170),
                        right: st.s(WIN_W - 28),
                        bottom: st.s(216),
                    },
                    rgb(148, 163, 184),
                    f_body,
                    DT_LEFT | DT_WORDBREAK,
                );

                // Sleek rounded progress bar
                let track = RECT {
                    left: st.s(28),
                    top: st.s(232),
                    right: st.s(WIN_W - 28),
                    bottom: st.s(246),
                };
                fill_round_rect(mem, track, st.s(12), rgb(24, 32, 44), Some(rgb(42, 54, 70)));

                let fill_w = ((track.right - track.left) as f32 * st.progress.clamp(0.0, 1.0)) as i32;
                if fill_w > st.s(6) {
                    let bar = RECT {
                        left: track.left,
                        top: track.top,
                        right: track.left + fill_w,
                        bottom: track.bottom,
                    };
                    let bar_col = if st.phase == Phase::Failed {
                        rgb(239, 68, 68)
                    } else {
                        rgb(16, 185, 129)
                    };
                    fill_round_rect(mem, bar, st.s(12), bar_col, None);
                }

                if st.phase == Phase::Done || st.phase == Phase::Failed {
                    let prim_r = st.rect_primary();
                    let prim_fill = if st.hover == Hit::PrimaryBtn {
                        rgb(52, 211, 153)
                    } else {
                        rgb(16, 185, 129)
                    };
                    fill_round_rect(mem, prim_r, st.s(10), prim_fill, None);
                    draw_text_rect(
                        mem,
                        "Close",
                        prim_r,
                        rgb(6, 20, 16),
                        f_btn,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }
        }

        DeleteObject(f_title as _);
        DeleteObject(f_sub as _);
        DeleteObject(f_label as _);
        DeleteObject(f_body as _);
        DeleteObject(f_btn as _);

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
        st.progress = 0.05;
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
            WM_SETCURSOR => {
                let is_hand = state_arc
                    .lock()
                    .map(|st| st.hover != Hit::None)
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
                    Hit::CancelBtn => {
                        PostQuitMessage(0);
                    }
                    Hit::PrimaryBtn => {
                        if phase == Phase::Ready {
                            start_worker(Arc::clone(state_arc));
                        } else if phase == Phase::Done || phase == Phase::Failed {
                            PostQuitMessage(0);
                        }
                    }
                    Hit::None => {}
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

        let existing = detect_existing();
        let action = action_for(&existing, force_uninstall);
        let dir = custom_dir.unwrap_or_else(|| existing.dir.clone());

        let hinst = GetModuleHandleW(std::ptr::null());
        let class_name = wide("DinoDiskSetupWindow");

        let icon = LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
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
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

        let hwnd = CreateWindowExW(
            0,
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
        let scaled_w = (WIN_W * dpi + 48) / 96;
        let scaled_h = (WIN_H * dpi + 48) / 96;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: scaled_w,
            bottom: scaled_h,
        };
        AdjustWindowRectEx(&mut wr, style, 0, 0);
        let win_w = wr.right - wr.left;
        let win_h = wr.bottom - wr.top;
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

        // Native Windows 11 dark titlebar & rounded corners
        let dark: BOOL = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const _ as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
        let caption_color: u32 = rgb(11, 15, 20);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            &caption_color as *const _ as *const _,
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
    }
}
