use android_activity::input::{InputEvent, MotionAction};
use android_activity::{AndroidApp, AndroidAppWaker, MainEvent, PollEvent};
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType, Rgb565Pixel,
};
use slint::platform::{EventLoopProxy, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{EventLoopError, LogicalPosition, PhysicalSize, PlatformError};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WINDOW_FORMAT_RGBA_8888: i32 = 1;
const WINDOW_FORMAT_RGBX_8888: i32 = 2;
const WINDOW_FORMAT_RGB_565: i32 = 4;

/// Tracks whether the Android activity is currently paused/backgrounded.
pub static APP_IN_BACKGROUND: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct ANativeWindowBuffer {
    width: i32,
    height: i32,
    stride: i32,
    format: i32,
    bits: *mut c_void,
    reserved: [u32; 6],
}

extern "C" {
    fn ANativeWindow_setBuffersGeometry(
        window: *mut c_void,
        width: i32,
        height: i32,
        format: i32,
    ) -> i32;
    fn ANativeWindow_lock(
        window: *mut c_void,
        out_buffer: *mut ANativeWindowBuffer,
        in_out_dirty_bounds: *mut c_void,
    ) -> i32;
    fn ANativeWindow_unlockAndPost(window: *mut c_void) -> i32;
}

struct SharedQueue {
    events: Mutex<VecDeque<Box<dyn FnOnce() + Send>>>,
    quit: AtomicBool,
    waker: AndroidAppWaker,
}

struct AndroidEventLoopProxy {
    shared: Arc<SharedQueue>,
}

impl EventLoopProxy for AndroidEventLoopProxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        self.shared.quit.store(true, Ordering::SeqCst);
        self.shared.waker.wake();
        Ok(())
    }

    fn invoke_from_event_loop(
        &self,
        event: Box<dyn FnOnce() + Send>,
    ) -> Result<(), EventLoopError> {
        self.shared.events.lock().unwrap().push_back(event);
        self.shared.waker.wake();
        Ok(())
    }
}

pub struct AndroidSoftwarePlatform {
    app: AndroidApp,
    start_time: Instant,
    window: RefCell<Option<Rc<MinimalSoftwareWindow>>>,
    scale_factor: Cell<f32>,
    shared: Arc<SharedQueue>,
}

impl AndroidSoftwarePlatform {
    pub fn new(app: AndroidApp) -> Self {
        let waker = app.create_waker();
        let density = app.config().density().unwrap_or(420) as f32;
        let scale = (density / 160.0).clamp(1.0, 4.5);
        Self {
            app,
            start_time: Instant::now(),
            window: RefCell::new(None),
            scale_factor: Cell::new(scale),
            shared: Arc::new(SharedQueue {
                events: Mutex::new(VecDeque::new()),
                quit: AtomicBool::new(false),
                waker,
            }),
        }
    }

    fn sync_window_geometry(&self, win: &MinimalSoftwareWindow) {
        if let Some(nw) = self.app.native_window() {
            let w = nw.width().max(1);
            let h = nw.height().max(1);
            let density = self.app.config().density().unwrap_or(420) as f32;
            let scale = (density / 160.0).clamp(1.0, 4.5);
            self.scale_factor.set(scale);
            unsafe {
                ANativeWindow_setBuffersGeometry(nw.ptr().as_ptr().cast(), w, h, WINDOW_FORMAT_RGB_565);
            }
            win.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
            win.set_size(PhysicalSize::new(w as u32, h as u32));
            win.request_redraw();
        }
    }

    fn render_frame(&self, win: &MinimalSoftwareWindow) {
        let Some(nw) = self.app.native_window() else {
            return;
        };
        win.draw_if_needed(|renderer| {
            let mut buf = ANativeWindowBuffer {
                width: 0,
                height: 0,
                stride: 0,
                format: 0,
                bits: std::ptr::null_mut(),
                reserved: [0; 6],
            };
            let nw_ptr = nw.ptr().as_ptr().cast();
            // Zero-copy direct render into SurfaceFlinger's ANativeWindow buffer:
            // eliminates the 5.2 MB duplicate CPU backbuffer and avoids all memcpy overhead.
            let lock_res = unsafe { ANativeWindow_lock(nw_ptr, &mut buf, std::ptr::null_mut()) };
            if lock_res == 0 && !buf.bits.is_null() && buf.stride > 0 && buf.height > 0 {
                let stride = buf.stride as usize;
                let total_pixels = stride.saturating_mul(buf.height as usize);
                if buf.format == WINDOW_FORMAT_RGB_565 {
                    let dst = unsafe {
                        std::slice::from_raw_parts_mut(buf.bits as *mut Rgb565Pixel, total_pixels)
                    };
                    renderer.render(dst, stride);
                } else if buf.format == WINDOW_FORMAT_RGBA_8888
                    || buf.format == WINDOW_FORMAT_RGBX_8888
                {
                    let slice = unsafe {
                        std::slice::from_raw_parts_mut(
                            buf.bits as *mut PremultipliedRgbaColor,
                            total_pixels,
                        )
                    };
                    renderer.render(slice, stride);
                }
                unsafe {
                    ANativeWindow_unlockAndPost(nw_ptr);
                }
            }
        });
    }

    fn drain_input(&self, win: &MinimalSoftwareWindow) {
        let scale = self.scale_factor.get().max(1.0);
        let Ok(mut iter) = self.app.input_events_iter() else {
            return;
        };
        while iter.next(|event| {
            if let InputEvent::MotionEvent(me) = event {
                let action = me.action();
                if let Some(pointer) = me.pointers().next() {
                    let pos = LogicalPosition::new(pointer.x() / scale, pointer.y() / scale);
                    match action {
                        MotionAction::Down => {
                            win.dispatch_event(WindowEvent::PointerPressed {
                                position: pos,
                                button: PointerEventButton::Left,
                            });
                        }
                        MotionAction::Move => {
                            win.dispatch_event(WindowEvent::PointerMoved { position: pos });
                        }
                        MotionAction::Up => {
                            win.dispatch_event(WindowEvent::PointerReleased {
                                position: pos,
                                button: PointerEventButton::Left,
                            });
                        }
                        MotionAction::Cancel => {
                            win.dispatch_event(WindowEvent::PointerExited);
                        }
                        _ => {}
                    }
                    return android_activity::InputStatus::Handled;
                }
            }
            android_activity::InputStatus::Unhandled
        }) {}
    }
}

impl Platform for AndroidSoftwarePlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let win = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        self.sync_window_geometry(&win);
        *self.window.borrow_mut() = Some(win.clone());
        Ok(win)
    }

    fn duration_since_start(&self) -> Duration {
        self.start_time.elapsed()
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(AndroidEventLoopProxy {
            shared: Arc::clone(&self.shared),
        }))
    }

    fn run_event_loop(&self) -> Result<(), PlatformError> {
        let mut destroyed = false;
        let mut has_window = self.app.native_window().is_some();

        while !destroyed && !self.shared.quit.load(Ordering::SeqCst) {
            // Drain queued invoke_from_event_loop callbacks
            loop {
                let next = self.shared.events.lock().unwrap().pop_front();
                match next {
                    Some(cb) => cb(),
                    None => break,
                }
            }

            slint::platform::update_timers_and_animations();

            if has_window {
                if let Some(win) = self.window.borrow().as_ref() {
                    self.render_frame(win);
                }
            }

            let animating = self
                .window
                .borrow()
                .as_ref()
                .map(|w| w.has_active_animations())
                .unwrap_or(false);

            // ANativeWindow_unlockAndPost already paces to display VSync (60/120 Hz);
            // avoid sleeping 16ms on top of VSync during animations/flick scrolling.
            let timeout = if has_window && animating {
                Some(Duration::from_millis(1))
            } else if has_window {
                slint::platform::duration_until_next_timer_update()
            } else {
                Some(Duration::from_millis(250))
            };

            self.app.poll_events(timeout, |event| match event {
                PollEvent::Main(main_ev) => match main_ev {
                    MainEvent::InitWindow { .. }
                    | MainEvent::WindowResized { .. }
                    | MainEvent::ConfigChanged { .. } => {
                        has_window = self.app.native_window().is_some();
                        if let Some(win) = self.window.borrow().as_ref() {
                            self.sync_window_geometry(win);
                        }
                    }
                    MainEvent::Resume { .. } | MainEvent::GainedFocus => {
                        APP_IN_BACKGROUND.store(false, Ordering::Relaxed);
                        if let Some(win) = self.window.borrow().as_ref() {
                            win.request_redraw();
                        }
                    }
                    MainEvent::Pause => {
                        APP_IN_BACKGROUND.store(true, Ordering::Relaxed);
                        crate::purge_android_heap();
                    }
                    MainEvent::TerminateWindow { .. } => {
                        APP_IN_BACKGROUND.store(true, Ordering::Relaxed);
                        has_window = false;
                        crate::purge_android_heap();
                    }
                    MainEvent::InputAvailable => {
                        if let Some(win) = self.window.borrow().as_ref() {
                            self.drain_input(win);
                        }
                    }
                    MainEvent::LowMemory => {
                        crate::purge_android_heap();
                    }
                    MainEvent::Destroy => {
                        destroyed = true;
                    }
                    _ => {}
                },
                PollEvent::Wake => {}
                _ => {}
            });
        }
        Ok(())
    }
}
