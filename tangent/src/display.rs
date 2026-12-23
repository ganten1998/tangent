//! **What the OS keeps of the screen, and therefore what is left for a window.**
//!
//! Every band's height in this app is a fixed fraction of the window's WIDTH,
//! so the layout is a one-parameter family: choose a width and the height is
//! decided for you. Nothing checked that decided height against the display
//! until a tester opened Tangent on a laptop and found the bottom of the
//! window under the taskbar, with no drag that could bring it back — the
//! window was exactly as tall as the layout said it must be.
//!
//! Fixing that needs one number the window system does not hand out: how much
//! of the screen's height a window may actually occupy once the OS has taken
//! its taskbar, its Dock and its menu bar. `egui`'s `monitor_size` is the RAW
//! display, taskbar included.
//!
//! **A fraction rather than a height, which is what makes it DPI-proof.** The
//! OS answers these questions in physical pixels; egui lays out in logical
//! points; the ratio between them is a scale factor this module would
//! otherwise have to ask for and get right. A ratio of two physical numbers
//! has the scale factor top and bottom, so it cancels — and the caller
//! multiplies it by the logical height egui already knows. There is no scale
//! factor anywhere in this file, deliberately.
//!
//! Unknown is `None`, never a guess: the caller leaves the window alone rather
//! than resizing it by a number nobody measured.

/// The share of the primary display's height a window may occupy, 0..=1.
///
/// `None` on any platform or in any situation where the honest answer is not
/// available — the caller must treat that as "do not touch the size".
#[cfg(windows)]
pub fn usable_height_fraction() -> Option<f32> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SystemParametersInfoW, SM_CYSCREEN, SPI_GETWORKAREA,
    };
    // SAFETY: `SystemParametersInfoW` with `SPI_GETWORKAREA` writes one `RECT`
    // through the pointer it is given and reads nothing else; the RECT is
    // fully initialised by the call and only read when it reports success.
    unsafe {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            std::ptr::addr_of_mut!(rect).cast(),
            0,
        );
        if ok == 0 {
            return None;
        }
        let work = (rect.bottom - rect.top) as f32;
        let screen = GetSystemMetrics(SM_CYSCREEN) as f32;
        fraction(work, screen)
    }
}

/// macOS keeps the menu bar always and the Dock unless it is hidden;
/// `visibleFrame` is AppKit's own answer to the same question.
#[cfg(target_os = "macos")]
pub fn usable_height_fraction() -> Option<f32> {
    let mtm = objc2_foundation::MainThreadMarker::new()?;
    let screen = objc2_app_kit::NSScreen::mainScreen(mtm)?;
    let full = screen.frame().size.height as f32;
    let visible = screen.visibleFrame().size.height as f32;
    fraction(visible, full)
}

/// **X11 and Wayland: unknown, on purpose.**
///
/// There is a `_NET_WORKAREA` property, and it is a property of the ROOT
/// window of one X11 screen — meaningless under Wayland, wrong under most
/// multi-head setups, and absent under a tiling manager that reserves nothing.
/// A tiler also places windows itself, so a size chosen here is overruled a
/// frame later; that fight is one this app has already had once (see
/// `wm_overrode_size`). Returning `None` leaves the size alone, which is the
/// behaviour a tiling user wants anyway.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn usable_height_fraction() -> Option<f32> {
    None
}

/// **Whether a panel may stand in an ordinary window beside the main one**
/// (`tangent_ui::host::Caps::panel_windows`): everywhere but on Wayland.
///
/// eframe paints and shows every window on the one interface thread, with the
/// display's vsync, and it paints a child window on every pass of the main one
/// whether or not anybody can see it. On Wayland showing a frame waits until
/// the compositor has asked for the next one, and a compositor need not ask
/// for a window that is covered (glutin says so at `SwapInterval`; Mesa's
/// `dri2_wl_swap_buffers` waits with no limit). So one press on the main
/// window that brings it over a panel's window can stop the whole interface
/// until that window is seen again.
///
/// **Asked by `main` before the event loop is made, and once**: connecting to
/// the compositor takes `WAYLAND_SOCKET` out of the environment
/// (`wayland-client`, `Connection::connect_to_env`), so the same question
/// asked later can have another answer.
pub fn panel_windows() -> bool {
    let var = |name| std::env::var(name).ok();
    panel_windows_with(
        cfg!(any(target_os = "linux", target_os = "freebsd")),
        var("WAYLAND_DISPLAY").as_deref(),
        var("WAYLAND_SOCKET").as_deref(),
    )
}

/// [`panel_windows`] with every fact handed in.
///
/// The two names and the reading of them are winit's own, which takes Wayland
/// where either is set and not empty, before it looks for X11 at all
/// (`vendor/winit/src/platform_impl/linux/mod.rs`, `EventLoop::new`). They say
/// nothing on a system where winit has no Wayland to choose.
fn panel_windows_with(may_be_wayland: bool, display: Option<&str>, socket: Option<&str>) -> bool {
    let wayland = [display, socket].into_iter().flatten().any(|v| !v.is_empty());
    !(may_be_wayland && wayland)
}

/// The shared sanity check: a share of the screen, or nothing.
///
/// Clamped at both ends. A fraction over 1 means the work area is somehow
/// taller than the screen it is on and the numbers are not to be trusted; a
/// tiny one would shrink the window to a slot, and no real desktop reserves
/// more than about a third of its height.
#[cfg(any(windows, target_os = "macos"))]
fn fraction(usable: f32, whole: f32) -> Option<f32> {
    if !usable.is_finite() || !whole.is_finite() || usable <= 0.0 || whole <= 0.0 {
        return None;
    }
    let f = usable / whole;
    if !(0.5..=1.0).contains(&f) {
        return None;
    }
    Some(f)
}

#[cfg(test)]
mod tests {
    /// The guard is the point of the function, so it is what is tested: the
    /// platform call itself cannot be faked and is checked by running the app.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_fraction_is_a_share_of_a_screen_or_it_is_nothing() {
        use super::fraction;
        // A taskbar's worth.
        assert_eq!(fraction(1040.0, 1080.0), Some(1040.0 / 1080.0));
        // No reservation at all is a legitimate answer.
        assert_eq!(fraction(1080.0, 1080.0), Some(1.0));
        // Nonsense in every direction is None, never a number.
        assert_eq!(fraction(1200.0, 1080.0), None, "taller than the screen");
        assert_eq!(fraction(200.0, 1080.0), None, "most of the screen gone");
        assert_eq!(fraction(0.0, 1080.0), None);
        assert_eq!(fraction(1040.0, 0.0), None);
        assert_eq!(fraction(f32::NAN, 1080.0), None);
        assert_eq!(fraction(1040.0, f32::INFINITY), None);
    }

    /// **No panel windows where winit will choose Wayland, and only there.**
    /// An empty variable is one that is not set, as winit reads it, and the
    /// socket counts with no display beside it. Off Linux and FreeBSD the
    /// variables mean nothing.
    ///
    /// And winit still chooses by these two: its own lines are read, so one
    /// that asks something else fails here and not on somebody's desktop.
    ///
    /// Revert check, performed: with the answer always yes the first row of
    /// Wayland failed; with an empty variable taken for a set one, the empty
    /// rows did.
    #[test]
    fn a_panel_has_no_window_where_winit_chooses_wayland() {
        use super::panel_windows_with as may;
        for (display, socket, wayland) in [
            (None, None, false),
            (Some(""), None, false),
            (None, Some(""), false),
            (Some(""), Some(""), false),
            (Some("wayland-0"), None, true),
            (None, Some("7"), true),
            (Some(""), Some("7"), true),
            (Some("wayland-0"), Some(""), true),
            (Some("wayland-0"), Some("7"), true),
        ] {
            assert_eq!(may(true, display, socket), !wayland, "display {display:?}, socket {socket:?}");
            assert!(may(false, display, socket), "a system with no Wayland: display {display:?}, socket {socket:?}");
        }
        let winit = include_str!("../vendor/winit/src/platform_impl/linux/mod.rs");
        let from = winit.find("let backend = match (").expect("winit chooses its backend somewhere else");
        let to = from + winit[from..].find("env::var(\"DISPLAY\")").expect("winit no longer looks for X11 after Wayland");
        let asked: String = winit[from..to].split_whitespace().collect();
        assert!(
            asked.contains(
                "env::var(\"WAYLAND_DISPLAY\").ok().filter(|var|!var.is_empty())\
                 .or_else(||env::var(\"WAYLAND_SOCKET\").ok()).filter(|var|!var.is_empty()).is_some()"
            ),
            "winit asks something else now: {asked}"
        );
    }

    /// **Asked before the event loop is made**, while `WAYLAND_SOCKET` is
    /// still there to be read, and handed to the app as what the host permits.
    ///
    /// Revert check, performed: with the call moved into the closure that
    /// makes the app, which runs after the connection, this failed.
    #[test]
    fn the_question_is_asked_before_the_connection_takes_the_answer_away() {
        let main = include_str!("main.rs");
        let asked = main.find("let panel_windows = display::panel_windows();").expect("main does not ask");
        let run = main.find("eframe::run_native(").expect("main runs the app");
        assert!(asked < run, "asked after the connection is made");
        assert!(main[run..].contains("DesktopApp::new(cc, settings, port, panel_windows)"), "the app is not told");
        let app = include_str!("desktop.rs");
        assert!(app.contains("let caps = Caps { panel_windows, ..Caps::DESKTOP };"), "the app does not pass it on");
    }

    /// Every platform answers the question without panicking, whatever it
    /// answers. Cheap, and it is the only thing a test can assert about a
    /// call into the window server.
    #[test]
    fn asking_is_always_safe() {
        if let Some(f) = super::usable_height_fraction() {
            assert!((0.5..=1.0).contains(&f), "fraction out of band: {f}");
        }
    }
}
