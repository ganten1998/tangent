//! **A native panel opened from inside a frame must not take the app down.**
//!
//! A click that lands while a frame is being drawn is queued by winit as a
//! block on the main run loop. A native panel opened by that same frame turns
//! the run loop itself, in the default mode, before the frame has returned:
//! the block runs with the event handler still on the stack, and upstream
//! winit 0.30.13 panics ("tried to handle event while another event is
//! currently being handled"). Tangent died of it twice, the second time
//! seconds after Insert Media, with whatever was unsaved.
//!
//! This stands in the panel's place: from inside a handler it sends the app a
//! click and turns the default mode of the run loop. The click has to arrive
//! after the handler returns, once, and in order. `tangent/vendor/README.md`
//! has the change that makes it so.
//!
//! No window, no Dock icon and no activation: the app is `Prohibited`, so
//! nothing appears on the screen of whoever runs the suite.

#[cfg(target_os = "macos")]
fn main() {
    macos::a_click_during_a_nested_run_loop_waits_for_the_handler();
    println!("test a_click_during_a_nested_run_loop_waits_for_the_handler ... ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::NSPoint;
    use winit::application::ApplicationHandler;
    use winit::event::{DeviceEvent, DeviceId, ElementState, StartCause, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
    use winit::window::WindowId;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_one: u8) -> i32;
    }

    #[derive(Default)]
    struct App {
        /// What arrived, in order: `true` for a press, `false` for a release.
        clicks: Vec<bool>,
        /// Set while the stand-in for the panel is on the stack.
        inside: bool,
        sent: bool,
        deadline: Option<Instant>,
    }

    /// One mouse button event through `-[NSApplication sendEvent:]`, the door
    /// a real one comes through.
    fn click(kind: NSEventType) {
        let mtm = MainThreadMarker::new().expect("the main thread");
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags::empty(),
            0.0,
            0,
            None,
            0,
            1,
            1.0,
        )
        .expect("a mouse event");
        NSApplication::sharedApplication(mtm).sendEvent(&event);
    }

    fn turn_the_run_loop(seconds: f64) {
        // SAFETY: called on the main thread, with the constant the framework
        // exports as the mode.
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, seconds, 0) };
    }

    impl ApplicationHandler for App {
        fn new_events(&mut self, event_loop: &ActiveEventLoop, _: StartCause) {
            // A failure has to end the test, not hang the suite.
            if self.deadline.is_some_and(|at| Instant::now() > at) {
                event_loop.exit();
            }
        }

        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.deadline = Some(Instant::now() + Duration::from_secs(5));
            event_loop.set_control_flow(ControlFlow::wait_duration(Duration::from_millis(20)));
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

        fn device_event(&mut self, event_loop: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
            let DeviceEvent::Button { state, .. } = event else { return };
            assert!(!self.inside, "an event was handed over while another was being handled");
            self.clicks.push(state == ElementState::Pressed);
            if self.clicks.len() == 4 {
                event_loop.exit();
            }
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            if !self.sent {
                self.sent = true;
                self.inside = true;
                // Twice round, so an event held by the first turn is not let
                // past by one that arrives in the second.
                for _ in 0..2 {
                    click(NSEventType::LeftMouseDown);
                    turn_the_run_loop(0.02);
                    click(NSEventType::LeftMouseUp);
                    turn_the_run_loop(0.02);
                }
                self.inside = false;
            }
            event_loop.set_control_flow(ControlFlow::wait_duration(Duration::from_millis(20)));
        }
    }

    pub fn a_click_during_a_nested_run_loop_waits_for_the_handler() {
        let event_loop = EventLoop::builder()
            .with_activation_policy(ActivationPolicy::Prohibited)
            .with_activate_ignoring_other_apps(false)
            .with_default_menu(false)
            .build()
            .expect("an event loop on the main thread");
        let mut app = App::default();
        event_loop.run_app(&mut app).expect("the loop ended by itself");
        assert!(app.sent, "the handler never ran");
        assert_eq!(app.clicks, [true, false, true, false], "the held clicks, once each and in order");
    }
}
