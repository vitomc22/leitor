//! Plataforma Slint própria para Android: renderer *software* desenhando
//! direto no ANativeWindow (sem GL/Skia), entrada via android-activity.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use android_activity::input::{InputEvent, KeyAction, Keycode, MotionAction};
use android_activity::{AndroidApp, AndroidAppWaker, InputStatus, MainEvent, PollEvent};
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{LogicalPosition, PhysicalSize, PlatformError};

type Job = Box<dyn FnOnce() + Send>;

/// Eventos do sistema que o app trata além do Slint.
pub enum SysEvent {
    Back,
    Pause,
    Resume,
    Destroy,
}

pub struct AndroidPlatform {
    app: AndroidApp,
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
    jobs: Arc<Mutex<Vec<Job>>>,
    waker: AndroidAppWaker,
    quit: Arc<Mutex<bool>>,
    on_sys: RefCell<Option<Box<dyn Fn(SysEvent) -> bool>>>,
    /// Estatística de quadros (para o benchmark de fluidez).
    pub frame_stats: Rc<RefCell<FrameStats>>,
}

#[derive(Default, Clone)]
pub struct FrameStats {
    pub frames: u64,
    pub total_ms: f64,
    pub max_ms: f64,
    pub pixels: u64,
}

struct Proxy {
    jobs: Arc<Mutex<Vec<Job>>>,
    waker: AndroidAppWaker,
    quit: Arc<Mutex<bool>>,
}

impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        *self.quit.lock().unwrap() = true;
        self.waker.wake();
        Ok(())
    }
    fn invoke_from_event_loop(&self, event: Box<dyn FnOnce() + Send>) -> Result<(), slint::EventLoopError> {
        self.jobs.lock().unwrap().push(event);
        self.waker.wake();
        Ok(())
    }
}

impl AndroidPlatform {
    pub fn new(app: AndroidApp) -> Self {
        let waker = app.create_waker();
        AndroidPlatform {
            app,
            window: MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer),
            start: Instant::now(),
            jobs: Arc::new(Mutex::new(Vec::new())),
            waker,
            quit: Arc::new(Mutex::new(false)),
            on_sys: RefCell::new(None),
            frame_stats: Rc::new(RefCell::new(FrameStats::default())),
        }
    }

    pub fn set_sys_handler(&self, f: impl Fn(SysEvent) -> bool + 'static) {
        *self.on_sys.borrow_mut() = Some(Box::new(f));
    }
}

/// Plataforma compartilhada entre o `set_platform` e o app (handler de sistema).
pub struct Shared(pub Rc<AndroidPlatform>);

impl Platform for Shared {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.0.start.elapsed()
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy {
            jobs: self.0.jobs.clone(),
            waker: self.0.waker.clone(),
            quit: self.0.quit.clone(),
        }))
    }

    fn run_event_loop(&self) -> Result<(), PlatformError> {
        let p = &self.0;
        let mut buffer: Vec<PremultipliedRgbaColor> = Vec::new();
        let mut size = (0usize, 0usize);
        let mut has_window = false;
        let mut force_full = true;
        let scale = p.app.config().density().map(|d| d as f32 / 160.0).unwrap_or(1.0);
        p.window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
        let mut down = false;
        loop {
            if *p.quit.lock().unwrap() {
                return Ok(());
            }
            slint::platform::update_timers_and_animations();
            let timeout = if p.window.has_active_animations() {
                Some(Duration::from_millis(16))
            } else {
                slint::platform::duration_until_next_timer_update().or(Some(Duration::from_millis(500)))
            };
            let mut destroy = false;
            let mut resized = false;
            p.app.poll_events(timeout, |ev| match ev {
                PollEvent::Main(MainEvent::InitWindow { .. }) => {
                    has_window = true;
                    resized = true;
                }
                PollEvent::Main(MainEvent::TerminateWindow { .. }) => has_window = false,
                PollEvent::Main(MainEvent::WindowResized { .. })
                | PollEvent::Main(MainEvent::ContentRectChanged { .. })
                | PollEvent::Main(MainEvent::ConfigChanged { .. }) => resized = true,
                PollEvent::Main(MainEvent::RedrawNeeded { .. }) => force_full = true,
                PollEvent::Main(MainEvent::Pause) => {
                    if let Some(f) = p.on_sys.borrow().as_ref() {
                        f(SysEvent::Pause);
                    }
                }
                PollEvent::Main(MainEvent::Resume { .. }) => {
                    force_full = true;
                    if let Some(f) = p.on_sys.borrow().as_ref() {
                        f(SysEvent::Resume);
                    }
                }
                PollEvent::Main(MainEvent::Destroy) => destroy = true,
                _ => {}
            });
            if destroy {
                if let Some(f) = p.on_sys.borrow().as_ref() {
                    f(SysEvent::Destroy);
                }
                return Ok(());
            }
            // Entrada.
            if let Ok(mut it) = p.app.input_events_iter() {
                loop {
                    let more = it.next(|ev| match ev {
                        InputEvent::MotionEvent(m) => {
                            let idx = m.pointer_index();
                            let ptr = m.pointer_at_index(idx);
                            let pos = LogicalPosition::new(ptr.x() / scale, ptr.y() / scale);
                            // Só o primeiro dedo interage; os demais são ignorados.
                            match m.action() {
                                MotionAction::Down => {
                                    down = true;
                                    p.window.dispatch_event(WindowEvent::PointerMoved { position: pos });
                                    p.window.dispatch_event(WindowEvent::PointerPressed {
                                        position: pos,
                                        button: PointerEventButton::Left,
                                    });
                                }
                                MotionAction::Move if down => {
                                    let ptr = m.pointer_at_index(0);
                                    let pos = LogicalPosition::new(ptr.x() / scale, ptr.y() / scale);
                                    p.window.dispatch_event(WindowEvent::PointerMoved { position: pos });
                                }
                                MotionAction::Up => {
                                    down = false;
                                    p.window.dispatch_event(WindowEvent::PointerReleased {
                                        position: pos,
                                        button: PointerEventButton::Left,
                                    });
                                    p.window.dispatch_event(WindowEvent::PointerExited);
                                }
                                MotionAction::Cancel => {
                                    down = false;
                                    p.window.dispatch_event(WindowEvent::PointerExited);
                                }
                                _ => {}
                            }
                            InputStatus::Handled
                        }
                        InputEvent::KeyEvent(k) => {
                            if k.key_code() == Keycode::Back {
                                if k.action() == KeyAction::Up {
                                    let handled = p.on_sys.borrow().as_ref().map(|f| f(SysEvent::Back)).unwrap_or(false);
                                    if !handled {
                                        crate::android::jni::move_task_to_back();
                                    }
                                }
                                InputStatus::Handled
                            } else {
                                InputStatus::Unhandled
                            }
                        }
                        _ => InputStatus::Unhandled,
                    });
                    if !more {
                        break;
                    }
                }
            }
            // Tarefas de outras threads.
            let jobs: Vec<Job> = std::mem::take(&mut *p.jobs.lock().unwrap());
            for j in jobs {
                j();
            }
            if !has_window {
                continue;
            }
            let Some(nw) = p.app.native_window() else { continue };
            let (w, h) = (nw.width() as usize, nw.height() as usize);
            if resized || (w, h) != size {
                size = (w, h);
                let _ = nw.set_buffers_geometry(
                    w as i32,
                    h as i32,
                    Some(ndk::hardware_buffer_format::HardwareBufferFormat::R8G8B8A8_UNORM),
                );
                buffer = vec![PremultipliedRgbaColor::default(); w * h];
                p.window.set_size(PhysicalSize::new(w as u32, h as u32));
                p.window.dispatch_event(WindowEvent::Resized {
                    size: PhysicalSize::new(w as u32, h as u32).to_logical(scale),
                });
                force_full = true;
            }
            if force_full {
                p.window.request_redraw();
            }
            let t0 = Instant::now();
            let mut dirty = None;
            p.window.draw_if_needed(|r| {
                if force_full {
                    // Buffer reaproveitado: força repintura completa.
                    r.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
                }
                let region = r.render(&mut buffer, w);
                if force_full {
                    r.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
                }
                let o = region.bounding_box_origin();
                let s = region.bounding_box_size();
                dirty = Some((o.x.max(0) as usize, o.y.max(0) as usize, s.width as usize, s.height as usize));
            });
            let Some((dx, dy, dw, dh)) = dirty else { continue };
            let (dx, dy, dw, dh) = if force_full { (0, 0, w, h) } else { (dx, dy, dw, dh) };
            force_full = false;
            if dw == 0 || dh == 0 {
                continue;
            }
            let mut rect = ndk::native_window::Rect {
                left: dx as i32,
                top: dy as i32,
                right: (dx + dw) as i32,
                bottom: (dy + dh) as i32,
            };
            if let Ok(mut guard) = nw.lock(Some(&mut rect)) {
                // O sistema pode ampliar a área suja; copiamos a área devolvida.
                let stride = guard.stride();
                let (gw, gh) = (guard.width().min(w), guard.height().min(h));
                let (x0, y0) = (rect.left.max(0) as usize, rect.top.max(0) as usize);
                let (x1, y1) = ((rect.right.max(0) as usize).min(gw), (rect.bottom.max(0) as usize).min(gh));
                let bits = guard.bits() as *mut u8;
                for y in y0..y1 {
                    let src = &buffer[y * w + x0..y * w + x1];
                    unsafe {
                        let dst = bits.add((y * stride + x0) * 4);
                        std::ptr::copy_nonoverlapping(src.as_ptr() as *const u8, dst, (x1 - x0) * 4);
                    }
                }
                let mut st = p.frame_stats.borrow_mut();
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                st.frames += 1;
                st.total_ms += ms;
                st.max_ms = st.max_ms.max(ms);
                st.pixels += ((x1 - x0) * (y1 - y0)) as u64;
            };
        }
    }
}
