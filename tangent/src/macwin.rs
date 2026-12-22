//! **Three AppKit facts winit does not surface, and two hooks it does not
//! install.**
//!
//! The app's layout is aspect-locked by construction: every band's height is a
//! fixed fraction of the window's width, so there is exactly one height per
//! width and every other height is empty ground. Keeping a window on that
//! curve has, until now, meant watching the size until it stopped moving and
//! then teleporting the window onto the curve — which cannot track a hand by
//! construction, and which fights a tiling window manager forever because the
//! tiler re-tiles and the correction fires again.
//!
//! Two things fix that, and neither is reachable from `tangent-ui`:
//!
//! 1. **`-[NSWindow inLiveResize]`** answers "is a hand on our edge right
//!    now", which is the difference between a user dragging and a window
//!    manager placing us. `egui::ViewportInfo` has no such field and winit
//!    0.30 emits no event for `windowWillStartLiveResize:`.
//! 2. **`windowWillResize:toSize:`** is asked by AppKit for every intermediate
//!    size during a live resize, and whatever it returns is what the window
//!    becomes. Answering it puts the OS itself on the aspect curve, so there
//!    is no wrong size to correct and no correction to see.
//!
//! `NSWindow.contentAspectRatio` would be the obvious API and is dead here:
//! winit's own `windowWillStartLiveResize:` calls `setContentResizeIncrements`,
//! which zeroes the aspect at the instant a drag begins.
//!
//! **Why a class patch rather than our own delegate.** The window's delegate
//! belongs to winit and drives its whole event loop; replacing it breaks the
//! app. winit's `WinitWindowDelegate` does not implement
//! `windowWillResize:toSize:` at all, so the method can simply be ADDED to the
//! class — no swizzling, nothing displaced. If a future winit implements it,
//! `class_addMethod` returns false, the hook is reported as unavailable, and
//! the app's own correction stays armed.
//!
//! # The third fact: "above the main window" and "above every other program
//! on the machine" are one request to winit and two to AppKit
//!
//! 3. **`-[NSWindow addChildWindow:ordered:]`** is what AppKit has for "keep
//!    this window above THAT one". winit has no word for it.
//!
//! A face — a plugin's editor, the IR wizard, a notice — has to stay in front
//! of the window it belongs to, so `shell.rs` asks for
//! `egui::WindowLevel::AlwaysOnTop` for every surface with `on_top`. winit
//! answers that with `kCGFloatingWindowLevel`, and a window LEVEL is a fact
//! about the whole machine, not about this app: level 3 sits above every
//! level-0 window in every process. So the face stayed in front of the
//! owner's terminal as well — and the main window, still at level 0, did not.
//! The report, verbatim: "a the window pushes the MAIN window behind you
//! while IT stays in front of you (you as in the one in the terminal
//! window)". The requirement was only ever "in front of the MAIN window,
//! without taking exclusivity over input"; outranking every other program was
//! never asked for and is what a level buys.
//!
//! A CHILD window is the request that was actually meant. Ordered
//! `NSWindowAbove`, AppKit keeps it above its parent, moves it with the
//! parent, orders it out when the parent is hidden or minimised and brings it
//! back with it — and none of that is a level, so the pair outranks nothing
//! outside this process. Switch to the terminal and both Tangent windows go
//! behind it together; switch back and both return together. Key status is
//! untouched, so the "no exclusivity over input" half still holds: a single
//! click into the main window still moves the dial under the cursor, and the
//! face stays drawn on top, un-clicked.
//!
//! **Why the adoption happens HERE, from an enumeration, and not at a call
//! site.** There is no call site to put it at. The faces are `egui` child
//! viewports, made by winit inside `eframe`, and `tangent-ui` has nothing but
//! `WindowLevel` to say. The VST3 editor windows are made by
//! `tangent_host::editor` with AppKit directly, and that module's own docs
//! record why it could not do this itself: "nothing hands this code the main
//! window to be a child *of*". This module is handed the main window every
//! frame, so it reaches both from the other side — `NSApp.windows` is the one
//! list that has all of them on it.
//!
//! # The second hook: Cmd+Q does not come through the window at all
//!
//! **`applicationShouldTerminate:`** is the only place this process can be
//! standing when macOS decides to end it.
//!
//! The app hardens its exit: the last statement of `main` is `libc::_exit(0)`,
//! because a normal `exit()` runs every loaded VST3's static destructors and
//! Kontakt 8's Qt teardown segfaults in `~QApplication` -> `qAccessibleCleanup`
//! — a crash coreaudiod cannot tell from a force-kill, which wedges audio on
//! the whole machine. That hardening is only reachable when `run_native`
//! RETURNS, and Cmd+Q never lets it: winit's default menu gives the Quit item
//! the `terminate:` action, `-[NSApplication terminate:]` calls `exit()`
//! itself, and the run loop is torn down from underneath `main` rather than
//! handed back to it.
//!
//! winit's `WinitApplicationDelegate` implements `applicationDidFinishLaunching:`
//! and `applicationWillTerminate:` and does not implement
//! `applicationShouldTerminate:` — so, exactly as with the resize hook above,
//! the selector can be ADDED to its class rather than swizzled onto anything.
//! It answers `NSTerminateCancel` unconditionally and asks the app for a
//! frame, and that frame sends the same `ViewportCommand::Close` the red
//! button sends. Every road out of the app is then one road: the prompt about
//! unsaved work, `on_exit`, `run_native` returning, `_exit(0)`.
//!
//! # Safety
//!
//! The callback runs inside AppKit's nested event-tracking run loop, on the
//! main thread, while the user's mouse button is down. A Rust panic unwinding
//! across the Objective-C boundary is undefined behaviour, and a crash there
//! is a crash mid-drag. So the callback allocates nothing, locks nothing,
//! logs nothing, and calls no fallible API without a total fallback: every
//! path that cannot answer returns the size AppKit proposed, unchanged.

#![cfg(target_os = "macos")]

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventMask, NSFloatingWindowLevel, NSModalResponse, NSModalResponseOK,
    NSNormalWindowLevel, NSOpenPanel, NSOpenSavePanelDelegate, NSTextField, NSView, NSWindow,
    NSWindowLevel, NSWindowOcclusionState, NSWindowOrderingMode,
};
use objc2_foundation::{
    MainThreadMarker, NSDictionary, NSError, NSLocalizedDescriptionKey, NSPoint, NSRect, NSSize,
    NSString, NSURL,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// What the host can see, for [`tangent_ui::host::Gesture`] and the aspect lock.
#[derive(Debug, Default, Clone, Copy)]
pub struct Facts {
    pub gesture: tangent_ui::host::Gesture,
    pub os_aspect_lock: bool,
    /// Whether the main window can be seen, and if not whether a stream
    /// could still film it, and whether the app is the active one: what the
    /// meters' pace follows. See [`visibility`].
    pub visibility: tangent_ui::host::Visibility,
}

/// The window the hook is allowed to touch.
///
/// Every winit window in the process shares the delegate CLASS, so the patch
/// reaches the Welcome card and every dialog that opens in a window of its
/// own too. This pointer is the only thing that keeps their resizes
/// untouched, so it is compared before anything else happens.
static TARGET: AtomicPtr<NSWindow> = AtomicPtr::new(std::ptr::null_mut());

/// The height curve, as a table the callback can read without allocating.
static CURVE: AtomicPtr<Curve> = AtomicPtr::new(std::ptr::null_mut());

/// The table the CURVE pointer held one generation ago.
///
/// **This is what stops the rebuild being a leak.** The callback may be
/// holding the pointer it read a moment ago, so a table cannot be freed the
/// instant it is replaced — but keeping every one of them forever is a leak
/// of thirty kilobytes per rebuild, and `refresh_curve` runs every frame. One
/// generation of delay is enough: by the time a table reaches here and is
/// displaced again, two whole swaps have happened on this thread and nothing
/// can still be reading it.
static RETIRED: AtomicPtr<Curve> = AtomicPtr::new(std::ptr::null_mut());

/// How many times the table has been rebuilt. Read by `TANGENT_PACE_PROBE`.
///
/// A number rather than a belief: the comment that used to sit on the leak
/// asserted "a handful of times in a session", and nothing measured it.
pub static REBUILDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    /// **A strong reference, so `TARGET` can never dangle.**
    ///
    /// The obvious mistake here is to store the raw pointer alone; then the
    /// window can be released and the callback compares against freed memory.
    static WINDOW: std::cell::RefCell<Option<objc2::rc::Retained<NSWindow>>> =
        const { std::cell::RefCell::new(None) };
    /// Whether the class patch has been attempted, and what it answered.
    static HOOKED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Content height at content width `w_min + i`, in whole points.
///
/// A table rather than a call, because the callback cannot reach back into the
/// GUI crate: it runs while AppKit owns the thread, and `TangentApp` is behind a
/// `&mut self` the caller is already holding.
struct Curve {
    w_min: u32,
    h: Box<[f32]>,
}

/// The widest window this table covers. Beyond it the callback declines.
const W_MAX: u32 = 8192;

impl Curve {
    fn clamp_w(&self, w: f32) -> f32 {
        let hi = self.w_min + self.h.len().saturating_sub(1) as u32;
        (w.round().max(self.w_min as f32)).min(hi as f32)
    }

    fn height_at(&self, w: f32) -> f32 {
        let i = (self.clamp_w(w) as u32).saturating_sub(self.w_min) as usize;
        self.h.get(i).copied().unwrap_or(0.0)
    }

    /// **The point on the curve nearest the rectangle being asked for.**
    ///
    /// For a corner drag both dimensions move at once, so there is no single
    /// input to follow — and following just one of them is what made corners
    /// feel awful: drag a corner downward, the width barely moves, the window
    /// barely resizes, the cursor runs away, and then a stray pixel sideways
    /// snaps the height a long way.
    ///
    /// Minimising the distance to the proposed rectangle instead moves the
    /// answer smoothly as the cursor moves, in any direction, and reduces to
    /// "follow that edge" when only one dimension has changed. Scanned rather
    /// than solved because the curve is a truncation staircase, seeded from
    /// both single-dimension answers so the scan starts near the minimum.
    fn nearest(&self, want_w: f32, want_h: f32) -> f32 {
        if self.h.is_empty() {
            return self.w_min as f32;
        }
        let cost = |i: usize| {
            let w = (self.w_min + i as u32) as f32;
            let dw = w - want_w;
            let dh = self.h[i] - want_h;
            dw * dw + dh * dh
        };
        let seeds = [
            (self.clamp_w(want_w) as u32).saturating_sub(self.w_min) as usize,
            (self.width_for_height(want_h) as u32).saturating_sub(self.w_min) as usize,
        ];
        let last = self.h.len() - 1;
        let mut best = seeds[0].min(last);
        let mut best_c = cost(best);
        for seed in seeds {
            let seed = seed.min(last);
            let lo = seed.saturating_sub(64);
            let hi = (seed + 64).min(last);
            for i in lo..=hi {
                let c = cost(i);
                if c < best_c {
                    best_c = c;
                    best = i;
                }
            }
        }
        (self.w_min + best as u32) as f32
    }

    /// The width whose height is closest to `target`.
    ///
    /// A seeded scan rather than a binary search: the height curve truncates
    /// per band and clamps the theory term, so it is not something to assume
    /// monotone. The seed gets within a point or two and the scan settles it
    /// exactly, which is better than the ratio-solve-then-remeasure the app's
    /// own arithmetic uses — that only approximates the truncation staircase.
    fn width_for_height(&self, target: f32) -> f32 {
        if self.h.is_empty() {
            return self.w_min as f32;
        }
        let seed = match self.h.partition_point(|&h| h < target) {
            i if i >= self.h.len() => self.h.len() - 1,
            i => i,
        };
        let lo = seed.saturating_sub(16);
        let hi = (seed + 16).min(self.h.len() - 1);
        let mut best = seed;
        let mut best_d = f32::INFINITY;
        for i in lo..=hi {
            let d = (self.h[i] - target).abs();
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        (self.w_min + best as u32) as f32
    }
}

/// **Called once a frame from the desktop app.**
///
/// Resolves the window, installs the hook on first success, refreshes the
/// curve when the layout's answer has moved, and reports what the OS can see.
/// `question` is `TangentApp::question_up`: see [`take_in_hand`].
pub fn publish(
    frame: &eframe::Frame,
    height_at: &dyn Fn(f32) -> f32,
    w_floor: f32,
    question: bool,
) -> Facts {
    let Some(window) = resolve(frame) else {
        return Facts::default();
    };
    QUESTION.with(|q| q.set(question));
    refresh_curve(height_at, w_floor);
    let hooked = install(&window);
    install_move_hook();
    adopt_floating(&window);
    guard_child_frames(&window);
    owe_a_look();
    Facts {
        gesture: tangent_ui::host::Gesture {
            live_resize: window.inLiveResize(),
            // A global check, not an egui one: during a native window drag
            // AppKit does not deliver mouse events to the content view at all,
            // so egui believes nothing is pressed.
            mouse_down: NSEvent::pressedMouseButtons() != 0,
            // The whole point of this module: `live_resize` is a real answer
            // here, so "a size nobody asked for" may be read as a window
            // manager. Everywhere else that inference is unsafe.
            resize_known: true,
            // And so is `mouse_down` above: `NSEvent::pressedMouseButtons`
            // is a global read that AppKit keeps answering through a native
            // window drag, which is the one gesture egui cannot see the end
            // of. See `host::Gesture::mouse_known`.
            mouse_known: true,
            carried: MOVING.with(std::cell::Cell::get) || CARRIED.with(|c| next_look(&c.borrow()).is_some()),
        },
        os_aspect_lock: hooked,
        visibility: visibility(&window),
    }
}

/// **Whether anybody can see the main window, as AppKit knows it**, which
/// egui-winit does not pass on: on macOS it reads `minimized` only when the
/// window is created, and winit's `Occluded` event only asks for a repaint.
///
/// **Two answers, because a stream can film one of them** (see
/// [`unseen`]): `gone` is the window in the Dock (`isMiniaturized`) or the
/// app hidden with Cmd+H (`NSApp.isHidden`), which nothing can capture;
/// `covered` is a window still on the screen's terms that nobody here can
/// see: `occlusionState` without `Visible` (other windows over every pixel
/// of it, or on another Space), no screen at all, or [`parked`] with no more
/// than a sliver on its screen, which is how AeroSpace hides a workspace.
/// `occlusionState` drops `Visible` for the gone window too, so gone is
/// asked first and covered only of a window that is not.
///
/// **Not asked of the key window.** egui reports it focused, and
/// `host::Sight::of` takes egui's focus over everything here, so the reads
/// would be thrown away; and it means no answer from this function can ever
/// slow the window somebody is typing into. Property reads on the main
/// thread, once a frame: no allocation but the screen's retain.
fn visibility(window: &NSWindow) -> tangent_ui::host::Visibility {
    let Some(mtm) = MainThreadMarker::new() else {
        return tangent_ui::host::Visibility::default();
    };
    let app = NSApplication::sharedApplication(mtm);
    let how = if window.isKeyWindow() {
        Unseen::Seen
    } else {
        unseen(window.isMiniaturized(), app.isHidden(), || {
            !window.occlusionState().contains(NSWindowOcclusionState::Visible)
                || window.screen().is_none_or(|s| parked(window.frame(), s.frame()))
        })
    };
    tangent_ui::host::Visibility {
        app_active: app.isActive(),
        covered: how == Unseen::Covered,
        gone: how == Unseen::Gone,
        known: true,
    }
}

/// How the main window is out of sight, if it is: see [`visibility`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unseen {
    /// Somebody may be looking at it.
    Seen,
    /// Nobody here can see it, and its picture is still there for a stream
    /// to capture: covered, on another Space, off every screen or parked.
    Covered,
    /// In the Dock or the app hidden: nothing draws it at all.
    Gone,
}

/// **Gone before covered**, from AppKit's answers: miniaturised or the app
/// hidden is `Gone`, whatever else is true (AppKit reports those as
/// occluded too); otherwise `off_view` (not `Visible` to `occlusionState`,
/// no screen, or parked) is `Covered`, and asked only then, so a window in
/// the Dock pays for no occlusion read. A pure function so the split can be
/// tested without a window.
fn unseen(miniaturized: bool, app_hidden: bool, off_view: impl FnOnce() -> bool) -> Unseen {
    if miniaturized || app_hidden {
        Unseen::Gone
    } else if off_view() {
        Unseen::Covered
    } else {
        Unseen::Seen
    }
}

/// Less than this many points of a window on its screen, across or down, is
/// a window nobody can read a meter in.
const PARKED_PT: f64 = 8.0;

/// **A window parked off the screen with a sliver showing.** AeroSpace has
/// no native Space to put a workspace on, so it hides a workspace's windows
/// by moving them into a corner of the screen with a sliver left on it, and
/// a sliver nothing covers is `Visible` to `occlusionState`. Both rectangles
/// are in the same global coordinates (`NSWindow.frame`, `NSScreen.frame`).
fn parked(window: NSRect, screen: NSRect) -> bool {
    let across = (window.origin.x + window.size.width).min(screen.origin.x + screen.size.width)
        - window.origin.x.max(screen.origin.x);
    let down = (window.origin.y + window.size.height).min(screen.origin.y + screen.size.height)
        - window.origin.y.max(screen.origin.y);
    across < PARKED_PT || down < PARKED_PT
}

#[cfg(test)]
mod parked_tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
    }

    /// A window on its screen is not parked, nor one half off it; a corner
    /// pixel or an edge strip is, and so is one wholly off it. **And a
    /// parked window is COVERED, not gone**: AeroSpace parks the windows of
    /// another workspace, and a stream of Tangent's window keeps filming it
    /// there, so its meters keep a stream's pace while the switch is on.
    #[test]
    fn a_sliver_on_the_screen_is_a_parked_window() {
        let screen = rect(0.0, 0.0, 2560.0, 1440.0);
        assert!(!parked(rect(100.0, 100.0, 1600.0, 900.0), screen));
        assert!(!parked(rect(1800.0, -400.0, 1600.0, 900.0), screen), "half off is still a window");
        assert!(parked(rect(2559.0, -899.0, 1600.0, 900.0), screen), "a corner pixel");
        assert!(parked(rect(2556.0, 100.0, 1600.0, 900.0), screen), "a strip down the right edge");
        assert!(parked(rect(3000.0, 100.0, 1600.0, 900.0), screen), "wholly off");
        let sliver = rect(2559.0, -899.0, 1600.0, 900.0);
        assert_eq!(unseen(false, false, || parked(sliver, screen)), Unseen::Covered, "a parked window is covered");
        let shown = rect(100.0, 100.0, 1600.0, 900.0);
        assert_eq!(unseen(false, false, || parked(shown, screen)), Unseen::Seen);
    }

    /// **Gone and covered are told apart, gone first.** The Dock and Cmd+H
    /// are gone whatever the occlusion says (AppKit drops `Visible` for
    /// them as well), and the occlusion is not even read then; a window
    /// that is only off view (covered, another Space, no screen, parked)
    /// is covered; anything else is seen.
    #[test]
    fn the_dock_and_cmd_h_are_gone_and_the_rest_is_covered() {
        let never = || -> bool { panic!("the occlusion was read for a window that is already gone") };
        assert_eq!(unseen(true, false, never), Unseen::Gone, "in the Dock");
        assert_eq!(unseen(false, true, never), Unseen::Gone, "the app hidden");
        assert_eq!(unseen(true, true, never), Unseen::Gone);
        assert_eq!(unseen(false, false, || true), Unseen::Covered, "covered, another Space or parked");
        assert_eq!(unseen(false, false, || false), Unseen::Seen);
    }
}

/// The `NSWindow` behind eframe's frame, cached and kept alive.
fn resolve(frame: &eframe::Frame) -> Option<objc2::rc::Retained<NSWindow>> {
    if let Some(w) = WINDOW.with(|w| w.borrow().clone()) {
        return Some(w);
    }
    let handle = frame.window_handle().ok()?;
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return None;
    };
    // SAFETY: eframe hands us a live `NSView` pointer for the window it is
    // drawing, valid for as long as that window exists.
    let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    let window = view.window()?;
    TARGET.store(
        objc2::rc::Retained::as_ptr(&window).cast_mut(),
        Ordering::Release,
    );
    WINDOW.with(|w| *w.borrow_mut() = Some(window.clone()));
    Some(window)
}

/// Rebuild the table when the layout's answer has moved.
///
/// Probes the live function at four widths and compares against the table's
/// own entries, so a band added later cannot be forgotten — unlike a
/// hand-written fingerprint of whichever settings fields are believed to
/// matter today.
fn refresh_curve(height_at: &dyn Fn(f32) -> f32, w_floor: f32) {
    let w_min = (w_floor.max(1.0) as u32).min(W_MAX - 1);
    let cur = CURVE.load(Ordering::Acquire);
    let stale = if cur.is_null() {
        true
    } else {
        // SAFETY: `CURVE` only ever holds a leaked `Box<Curve>`, never freed.
        let c = unsafe { &*cur };
        c.w_min != w_min
            || [w_min, w_min + 200, 1300, 2560].iter().any(|&w| {
                let w = w.clamp(c.w_min, c.w_min + c.h.len().saturating_sub(1) as u32);
                (c.height_at(w as f32) - height_at(w as f32)).abs() > 0.5
            })
    };
    if !stale {
        return;
    }
    let h: Box<[f32]> = (w_min..=W_MAX).map(|w| height_at(w as f32)).collect();
    let next = Box::into_raw(Box::new(Curve { w_min, h }));
    REBUILDS.fetch_add(1, Ordering::Relaxed);
    // **Swap, retire, and free the one before that.**
    //
    // The callback may still hold the pointer it read a moment ago, so the
    // displaced table cannot be freed here — but it must be freed eventually,
    // because this function runs every frame and thirty kilobytes a frame is
    // four megabytes a second at the rate this window now draws. One
    // generation of delay costs one spare table and bounds the whole thing.
    let prev = CURVE.swap(next, Ordering::Release);
    let older = RETIRED.swap(prev, Ordering::Release);
    if !older.is_null() {
        // SAFETY: `older` was displaced from CURVE a full generation ago, on
        // this same thread, so no reader can still be holding it.
        drop(unsafe { Box::from_raw(older) });
    }
}

/// Add `windowWillResize:toSize:` to winit's delegate class, once.
///
/// Answers whether the hook is live — which is what the app uses to decide
/// whether to keep its own correction armed.
fn install(window: &NSWindow) -> bool {
    if let Some(done) = HOOKED.with(std::cell::Cell::get) {
        return done;
    }
    // **The OS-side lock follows the app's own switch.** With
    // `ASPECT_SNAP` off the app makes no correction, and leaving AppKit
    // answering `windowWillResize:` would keep the window on the aspect
    // anyway — a free aspect that is not free, and impossible to explain.
    if !tangent_ui::settings::ASPECT_SNAP {
        HOOKED.with(|h| h.set(Some(false)));
        return false;
    }
    if std::env::var("TANGENT_ASPECT_HOOK").as_deref() == Ok("0") {
        HOOKED.with(|h| h.set(Some(false)));
        return false;
    }
    let ok = (|| {
        let delegate = window.delegate()?;
        let raw: *const AnyObject = objc2::rc::Retained::as_ptr(&delegate).cast();
        // SAFETY: a live delegate object; `class` reads its isa pointer.
        let cls: &AnyClass = unsafe { (*raw).class() };
        // **Refuse anything that is not the class we studied.** A future winit
        // that renames its delegate, or implements this selector itself, must
        // not be patched blind.
        if cls.name().to_str().ok()? != "WinitWindowDelegate" {
            return None;
        }
        // SAFETY: `will_resize` has exactly the signature the encoding
        // describes, and `Imp` is `extern "C-unwind"` — declaring the callback
        // `extern "C"` would compile and then be wrong at the ABI boundary.
        let added = unsafe {
            objc2::ffi::class_addMethod(
                (cls as *const AnyClass).cast_mut().cast(),
                sel!(windowWillResize:toSize:),
                std::mem::transmute::<
                    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut NSWindow, NSSize) -> NSSize,
                    unsafe extern "C-unwind" fn(),
                >(will_resize),
                c"{CGSize=dd}@:@{CGSize=dd}".as_ptr(),
            )
        };
        if !added.as_bool() {
            return None;
        }
        // AppKit caches which selectors a delegate responds to when the
        // delegate is set, and winit set this one long before we patched its
        // class. Re-setting the same object forces that cache to be rebuilt.
        // Harmless: winit holds the strong reference, the property is weak.
        window.setDelegate(Some(&delegate));
        Some(())
    })()
    .is_some();
    HOOKED.with(|h| h.set(Some(ok)));
    ok
}

/// How long a window has to stand still, in seconds, before its move is told.
const MOVE_SETTLES: f64 = 0.1;

/// winit's own `windowDidMove:`, which [`did_move`] stands in front of.
static WINIT_DID_MOVE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

type DidMove = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

/// **A window under the hand costs no repaint.** Once per process, for every
/// window winit makes: the main window, a plugin's face, Melody's window.
///
/// The window server carries a dragged window by itself. winit reports each
/// step as `Moved`, and eframe answers each with a full pass of the main window
/// and of every window it has open, one present each, though nothing in any of
/// them has changed: a pass reads a window's place from the window itself. A
/// heavy face made every step of its own drag that much dearer, and the drag
/// of any window beside it. So `Moved` is told once, when the window has stood
/// still for [`MOVE_SETTLES`]: the one pass the desk needs to write down where
/// its windows are. What moves on its own, a meter or the playhead, goes on
/// asking for its frames as before.
///
/// **Only while a button is down.** A window manager moves windows too, one
/// after another when a workspace is left or come back to, and
/// [`guard_child_frames`] tells the main window's move from a child's by
/// looking between the two. Those are told at once, as winit does it.
///
/// `TANGENT_MOVE_HOOK=0` leaves winit as it was, for a comparison by hand.
fn install_move_hook() {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if DONE.with(|d| d.replace(true)) || std::env::var("TANGENT_MOVE_HOOK").as_deref() == Ok("0") {
        return;
    }
    if let Some(cls) = AnyClass::get(c"WinitWindowDelegate") {
        tell_moves_at_rest(cls);
    }
}

/// Puts [`did_move`] in front of a class's `windowDidMove:`. Answers whether
/// it did; a class with no such method is left as it is.
fn tell_moves_at_rest(cls: &AnyClass) -> bool {
    let raw = std::ptr::from_ref(cls).cast_mut();
    // SAFETY: both functions have the signature the encoding describes, an
    // object and nothing back, and `Imp` is `extern "C-unwind"`. The original
    // is stored before anything can call for it: this is the main thread, and
    // AppKit sends these there.
    unsafe {
        let imp = |f: DidMove| std::mem::transmute::<DidMove, unsafe extern "C-unwind" fn()>(f);
        let Some(method) = cls.instance_method(sel!(windowDidMove:)) else {
            return false;
        };
        WINIT_DID_MOVE.store(method.implementation() as *mut c_void, Ordering::Release);
        if !objc2::ffi::class_addMethod(raw, sel!(tangentWindowCameToRest:), imp(came_to_rest), c"v@:@".as_ptr()).as_bool() {
            return false;
        }
        objc2::ffi::class_replaceMethod(raw, sel!(windowDidMove:), imp(did_move), c"v@:@".as_ptr());
    }
    true
}

/// Whether a hand is on the mouse, asked of the whole machine: winit hears
/// nothing of the button during a drag the window server is carrying.
fn button_down() -> bool {
    #[cfg(test)]
    if let Some(pretend) = move_hook_tests::BUTTON.with(std::cell::Cell::get) {
        return pretend;
    }
    NSEvent::pressedMouseButtons() != 0
}

/// [`MOVE_SETTLES`], or what a test puts in its place: a test's own thread can
/// be kept off the processor for longer than any rest is.
fn move_settles() -> f64 {
    #[cfg(test)]
    if let Some(pretend) = move_hook_tests::SETTLES.with(std::cell::Cell::get) {
        return pretend;
    }
    MOVE_SETTLES
}

thread_local! {
    /// A window of ours is moving under a hand, and winit has not been told
    /// yet: from [`did_move`] to [`came_to_rest`], which brings the pass that
    /// reads it as over.
    static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts the wait again: a window still moving under a hand is not told of.
///
/// # Safety
///
/// Called by AppKit on the main thread, on a live delegate. The run loop holds
/// the delegate until the wait is over, so a window closed in the meantime is
/// at worst one late event for a window eframe no longer knows, which it
/// ignores.
unsafe extern "C-unwind" fn did_move(this: *mut AnyObject, _cmd: Sel, _note: *mut AnyObject) {
    let rest = sel!(tangentWindowCameToRest:);
    let none = std::ptr::null_mut::<AnyObject>();
    // SAFETY: see above; both are `NSObject`'s own.
    unsafe {
        let () = msg_send![objc2::class!(NSObject), cancelPreviousPerformRequestsWithTarget: this, selector: rest, object: none];
        if !button_down() {
            return came_to_rest(this, rest, none);
        }
        MOVING.with(|m| m.set(true));
        let () = msg_send![this, performSelector: rest, withObject: none, afterDelay: move_settles()];
    }
}

/// The wait is over: winit is told, by its own method.
///
/// # Safety
///
/// As [`did_move`]. winit's method does not read the notification.
unsafe extern "C-unwind" fn came_to_rest(this: *mut AnyObject, _cmd: Sel, _none: *mut AnyObject) {
    MOVING.with(|m| m.set(false));
    let original = WINIT_DID_MOVE.load(Ordering::Acquire);
    if !original.is_null() {
        // SAFETY: the implementation read off this class for this selector.
        unsafe { std::mem::transmute::<*mut c_void, DidMove>(original)(this, sel!(windowDidMove:), std::ptr::null_mut()) }
    }
}

/// Puts [`drag_window`] on the class of a window that has just been adopted.
/// `class_addMethod` refuses where the class has the method already, so asking
/// for every window is asking once a class.
fn hook_drags(window: &NSWindow) {
    let Some(cls) = own_class(window) else {
        return;
    };
    // SAFETY: `drag_window` has the signature the encoding describes, and
    // `Imp` is `extern "C-unwind"`.
    unsafe {
        objc2::ffi::class_addMethod(
            std::ptr::from_ref(cls).cast_mut(),
            sel!(performWindowDragWithEvent:),
            std::mem::transmute::<DragWindow, unsafe extern "C-unwind" fn()>(drag_window),
            c"v@:@".as_ptr(),
        );
    }
}

/// The window's class, if it is one of the two that are this program's:
/// winit's, and the one `tangent_host::editor` puts a third-party plugin's
/// editor in. A native panel, or a window a plugin made itself, is neither.
/// Asked by kind and not by name: AppKit slips a class of its own under a
/// window it observes.
fn own_class(window: &NSWindow) -> Option<&'static AnyClass> {
    [c"WinitWindow", c"TangentEditorWindow"].into_iter().filter_map(AnyClass::get).find(|cls| window.isKindOfClass(cls))
}

/// **The hook. A table lookup and nothing else.**
///
/// # Safety
///
/// Runs on the main thread inside AppKit's nested event-tracking loop with the
/// mouse button down. Nothing here allocates, locks, logs, panics, or calls
/// back into the app; every path that cannot answer returns `proposed`.
unsafe extern "C-unwind" fn will_resize(
    _this: *mut AnyObject,
    _cmd: Sel,
    sender: *mut NSWindow,
    proposed: NSSize,
) -> NSSize {
    // Not our window. Every other winit window shares this delegate class, so
    // this is what keeps the Welcome card and the dialog windows free.
    if sender.is_null() || !std::ptr::eq(sender, TARGET.load(Ordering::Acquire)) {
        return proposed;
    }
    let curve = CURVE.load(Ordering::Acquire);
    if curve.is_null() {
        return proposed;
    }
    // SAFETY: `CURVE` holds a leaked `Box<Curve>`; `sender` is a live window.
    let (curve, win) = unsafe { (&*curve, &*sender) };

    // **Only ever constrain a HAND on the edge.**
    //
    // AppKit asks this delegate for programmatic frame changes as well as for
    // live resizes — which means every placement a tiling window manager
    // makes comes through here too. Answering those put the window back on
    // our aspect, the tiler re-placed it, and the two fought: exactly the
    // wild jumping this hook was meant to end, moved from the app into the
    // callback. A window manager's geometry is not ours to argue with; the
    // app's own `main_wm_managed` latch says the same thing one level up.
    if !win.inLiveResize() {
        return proposed;
    }

    // **Chrome measured, never assumed.** It is about 32 points with
    // decorations and exactly 0 in borderless mode, which is toggleable at
    // runtime — so a hardcoded number drifts by a title bar per drag.
    let frame = win.frame();
    let content = win.contentRectForFrameRect(frame);
    let chrome_w = frame.size.width - content.size.width;
    let chrome_h = frame.size.height - content.size.height;
    if !chrome_w.is_finite() || !chrome_h.is_finite() {
        return proposed;
    }
    let want_w = proposed.width - chrome_w;
    let want_h = proposed.height - chrome_h;

    // Whichever edge moved leads, measured against the window's CURRENT
    // content rect — AppKit gives us both, so unlike the app's own arithmetic
    // there is nothing to remember and nothing to get out of step.
    // **Which edge leads — and a corner is not a close call between two.**
    //
    // This asked "did the height change more than the width", which is right
    // for a single edge and wrong for a CORNER: dragging one moves both, so
    // the answer flipped between width-led and height-led from frame to
    // frame and the window oscillated instead of tracking. Hence the corner
    // drag being horrific while the edges were fine.
    //
    // So the height leads only when the width did not move at all — a pure
    // top or bottom edge. Everything else, corners included, follows the
    // width, which is the dimension this layout is actually a function of.
    let dw = (want_w - content.size.width).abs();
    let dh = (want_h - content.size.height).abs();
    let w = if dw >= 0.5 && dh >= 0.5 {
        // A CORNER: both edges moved, so there is nothing to "follow".
        curve.nearest(want_w as f32, want_h as f32)
    } else if dw < 0.5 && dh >= 0.5 {
        // A pure top or bottom edge: the height leads and the width follows.
        curve.width_for_height(want_h as f32)
    } else {
        // A pure side, and the do-nothing case: the width leads.
        curve.clamp_w(want_w as f32)
    };
    let h = curve.height_at(w);
    if !w.is_finite() || !h.is_finite() || h <= 0.0 {
        return proposed;
    }
    NSSize::new(f64::from(w) + chrome_w, f64::from(h) + chrome_h)
}

// ───────────────────────────────────────────────────────────────────────────
// Above the main window, and no higher
// ───────────────────────────────────────────────────────────────────────────

/// Where a window sits in this app's own hierarchy, as [`adopt_floating`]
/// finds it. Three states and not a `bool`, because "somebody else's child"
/// and "nobody's child" are opposite answers: one is hands-off, the other is
/// the whole job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parentage {
    /// `-[NSWindow parentWindow]` is nil.
    Orphan,
    /// The main window is its parent, so we adopted it on an earlier frame.
    Ours,
    /// Somebody else's child — a sheet's owner, a plugin's own panel.
    Theirs,
}

/// What one window looks like to [`adopt_floating`], and everything the
/// decision is allowed to depend on.
///
/// Split out from AppKit on purpose: the decision is the part that can be
/// wrong in a way nobody notices, and it is the only part a test can reach
/// without a window server. See [`verdict`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowFacts {
    /// `-[NSWindow level]`.
    level: NSWindowLevel,
    /// `-[NSWindow parentWindow]`, read against the main window.
    parent: Parentage,
    /// `-[NSWindow isSheet]` or a non-nil `sheetParent`.
    sheet: bool,
    /// This IS the main window.
    is_main: bool,
    /// `-[NSWindow isVisible]`.
    visible: bool,
    /// This window has just BECOME `-[NSApplication keyWindow]`.
    ///
    /// **The arrival and not the state, which is the whole difference.** A
    /// click is an event; "is key" is a condition that then holds for
    /// minutes. Acting on the condition would mean re-seating the focused
    /// face to the front on every frame after it, which would quietly undo
    /// every promotion the app made in the meantime — the export window
    /// coming back up a rung under a closing dialog, most of all. Acting on
    /// the arrival puts a clicked window in front once and then leaves the
    /// ordering to whoever asks for it next.
    key_arrived: bool,
    /// It is already the frontmost of the main window's children, so there is
    /// nothing to bring forward. `childWindows` is back-to-front, so this is
    /// its `lastObject`.
    topmost_child: bool,
    /// Whether [`take_in_hand`] has it out of the main window's hold.
    carried: Carried,
}

/// Where a child window stands between its place under the main window and the
/// hand that is dragging it. See [`take_in_hand`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Carried {
    No,
    InHand,
    /// The hand has let go and the main window is owed its child back.
    LetGo,
}

/// What to do with one window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Not ours to touch.
    Leave,
    /// Floating and unclaimed: adopt it, then put it down.
    Adopt,
    /// Ours already, and either floating AGAIN — `shell.rs` promoting it a
    /// rung — or key while something else is in front of it, which is a click
    /// AppKit did not act on. Either way: pull it out of the child list and
    /// put it back at the top, which is the only thing that moves a child.
    Reseat,
}

/// **Which windows this app is allowed to adopt, as a pure function.**
///
/// Everything here is an exclusion but the last line, and each exclusion is a
/// way of getting it wrong that would not look like a bug in a screenshot.
///
/// **The native file panels are excluded by the LEVEL test, and the reason is
/// not the one it is natural to assume.** `NSOpenPanel` and `NSSavePanel`
/// look like they ought to run at `NSModalPanelWindowLevel` — they are
/// `NSPanel`s and they are modal — and they do not. Measured on this machine
/// with a twenty-line AppKit program that opens both and prints
/// `-[NSWindow level]`: a fresh panel, a panel shown modeless (which is the
/// path `rfd` takes, having no parent window to attach to) and a panel shown
/// as a sheet are all at `NSNormalWindowLevel`, level 0. So they are below
/// the floating level, not above it, and "exactly floating" passes over them
/// either way — but the margin is one rung down rather than five up, which is
/// worth knowing before somebody widens this to `> NSNormalWindowLevel` and
/// silently adopts the owner's Open dialog into the main window.
///
/// **`Ours` and not floating is `Leave`, and that is the tier ladder.**
/// `shell.rs` ranks its surfaces by putting the LOWER one DOWN to `Normal`
/// and leaving the higher one floating — there being no fourth window level
/// to promote into. So the top rung is the only rung that is ever floating,
/// the only rung that is ever adopted, and a surface that has been stood down
/// under a modal question is passed over here exactly as it was before any of
/// this existed. When the question closes and the render is promoted back,
/// that promotion is a level change this function CAN see, which is what
/// [`Verdict::Reseat`] is for: the level command used to do the reordering by
/// itself, and once the level is being taken away again it has to be done by
/// hand.
///
/// **And the same for a click, because AppKit does not do it.** Measured:
/// once two windows are children of one parent, their order relative to each
/// other is frozen at the order they were adopted in. A click on the back one
/// makes it the key window and leaves it exactly where it was;
/// `makeKeyAndOrderFront:`, `orderFront:` and `orderWindow:relativeTo:` all
/// return without moving it. That is a real behaviour lost to the child
/// relationship — two floating siblings used to reorder on a click like any
/// other pair of windows — so it is put back here: a child that is KEY and is
/// not the frontmost child is a click AppKit declined to act on, and it gets
/// re-seated.
///
/// The cost of that, stated plainly: a demoted surface can now be clicked
/// back in front of the one that outranks it, which a window level would not
/// have allowed. It takes a deliberate click ON the lower surface to do it,
/// the higher one is one click from returning, and the app's own `raise`
/// still comes through as a level change and re-seats. Weighed against a face
/// that will not come forward when it is clicked, which happens every time
/// two of them overlap, this is the better failure.
fn verdict(w: WindowFacts) -> Verdict {
    // The parent cannot be its own child. There is no other thing this could
    // mean and AppKit is not the place to find out what it does with it.
    if w.is_main {
        return Verdict::Leave;
    }
    // A sheet is already bound to a window by a stronger relationship than
    // this one, and AppKit positions and orders it itself.
    if w.sheet {
        return Verdict::Leave;
    }
    // Somebody else's child is somebody else's arrangement; re-parenting it
    // would silently break whatever that arrangement was for.
    if w.parent == Parentage::Theirs {
        return Verdict::Leave;
    }
    // **Born hidden stays hidden.** `shell.rs` creates every surface
    // invisible and reveals it a pass later, on purpose — a window that
    // exists before anything has been drawn into it shows one frame of
    // undefined back buffer. `addChildWindow:` orders the child IN, measured:
    // a window that answered `isVisible` NO before the call answers YES
    // after. So adopting one early would put that undrawn frame on the screen
    // and undo the whole reason for the delay. It is visible next pass and
    // adopted then.
    if !w.visible {
        return Verdict::Leave;
    }
    match w.carried {
        Carried::No => {}
        // Ours, and out of the main window's hold on purpose.
        Carried::InHand => return Verdict::Leave,
        // Whatever its level by now: a question asked during the drag puts a
        // face down a rung, and an orphan at the normal level is one the main
        // window can cover for good.
        Carried::LetGo => return Verdict::Adopt,
    }
    if w.level == NSFloatingWindowLevel {
        return if w.parent == Parentage::Ours {
            Verdict::Reseat
        } else {
            Verdict::Adopt
        };
    }
    // Ours, just clicked, and still behind something: the click case above.
    if w.parent == Parentage::Ours && w.key_arrived && !w.topmost_child {
        return Verdict::Reseat;
    }
    // Not floating and not clicked: a window that never asked to be in front,
    // one of ours that has been put down under a higher tier, or one of ours
    // already sitting where it belongs. None of the three wants anything.
    Verdict::Leave
}

/// Whether the adoption is armed. `TANGENT_CHILD_WINDOWS=0` disarms it.
///
/// The same escape hatch `TANGENT_ASPECT_HOOK` is: this is AppKit behaviour on
/// one person's machine and the honest position is that a rebuild should not
/// be the only way to back it out. Cached rather than read per frame, because
/// `std::env::var` allocates and this runs in the draw loop.
fn adoption_armed() -> bool {
    thread_local! {
        static ARMED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }
    ARMED.with(|a| {
        if let Some(known) = a.get() {
            return known;
        }
        let armed = std::env::var("TANGENT_CHILD_WINDOWS").as_deref() != Ok("0");
        a.set(Some(armed));
        armed
    })
}

/// **Make this app's floating windows children of the main window instead.**
///
/// Called once a frame from [`publish`], because the level is not something
/// that is set once: `shell.rs` sends it again on every reveal, on every
/// raise and on every change of rung, and each of those has to be caught and
/// converted. Enumerating `NSApp.windows` is a handful of pointer reads on a
/// list that is four or five long, which is why it can afford to be a sweep
/// rather than a notification.
///
/// # The order of operations is the safety property
///
/// The risk in this whole change is a window that gets its level taken away
/// and does NOT get the child relationship in exchange: that window falls
/// behind the main window and cannot be got back, which is the exact bug the
/// floating level was introduced to fix and is worse than the one being fixed
/// here. So the adoption happens FIRST, its result is read back from AppKit
/// rather than assumed, and the level is only lowered once `parentWindow` has
/// actually come back as the main window. A failed adoption therefore leaves
/// the window floating — today's behaviour, unchanged, in front of the
/// terminal and all — rather than sinking it. The failure is impossible to
/// make worse rather than merely unlikely, which is the property worth having
/// because nobody is watching for it.
///
/// # Re-seating is remove-then-re-add, and nothing else works
///
/// Measured, because it is not what the API suggests. With two windows
/// adopted into one parent, `orderFront:`, `makeKeyAndOrderFront:` and
/// `orderWindow:NSWindowAbove relativeTo:0` all leave their order exactly as
/// it was — a child's z-order relative to its siblings is fixed at the moment
/// it is adopted. Re-adding it without removing it first does nothing either;
/// AppKit sees a child it already has. `removeChildWindow:` followed by
/// `addChildWindow:ordered:NSWindowAbove` is the one sequence that moves it,
/// and it does not disturb key status.
///
/// The window is parentless for the width of those two calls, and the two
/// re-seats are in different states while it is. A window re-seated because
/// it floated AGAIN is still at the floating level in the gap, so that gap is
/// the pre-fix state and not a sunken window. A window re-seated because it
/// was CLICKED was put down to `NSNormalWindowLevel` when it was adopted, so
/// for those two calls it is an ordinary orphan that the main window could
/// cover — an earlier draft of this paragraph claimed the floating level for
/// both cases, and it was only ever true of one. What makes the second safe
/// is not the level but the gap: both calls happen inside one turn of the
/// main thread with no run-loop iteration between them, so there is no moment
/// at which anything can be ordered into it.
///
/// # What this changes that was not asked for
///
/// A surface that has been adopted and is LATER put down a rung by
/// `shell.rs` stays a child, so it stays above the main window instead of
/// being coverable by it. `shell.rs` records that coverability as a cost of
/// the ladder ("a press on the main window can put it behind"), not as a
/// goal, and the ladder's actual intent — the render never covers a question,
/// an announcement never covers the render — is preserved by `Reseat` pulling
/// each newly promoted surface back to the front of the sibling group.
fn adopt_floating(main: &NSWindow) {
    if !adoption_armed() {
        return;
    }
    // SAFETY-adjacent: `MainThreadMarker::new` is the check, not an
    // assertion. `publish` is only ever called from eframe's draw, which is
    // the main thread, and if that ever stops being true this returns rather
    // than touching AppKit from the wrong one.
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let main_ptr: *const NSWindow = main;
    let is_main = |w: &NSWindow| std::ptr::eq(std::ptr::from_ref(w), main_ptr);
    // **The key window as an EDGE.** Held as a bare address that is compared
    // and never dereferenced, so a window released since the last frame is
    // harmless: the worst an address reused by a different window can do is
    // spend or skip one re-seat.
    thread_local! {
        static LAST_KEY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    let key = app.keyWindow();
    let key_addr = key
        .as_ref()
        .map_or(0, |k| objc2::rc::Retained::as_ptr(k) as usize);
    let key_is_new = key_addr != 0 && key_addr != LAST_KEY.with(std::cell::Cell::get);
    LAST_KEY.with(|k| k.set(key_addr));
    let windows = app.windows();
    look_at_carried(&windows);
    let address = |w: &objc2::rc::Retained<NSWindow>| objc2::rc::Retained::as_ptr(w) as usize;
    // `childWindows` is back-to-front, so the LAST one is the frontmost.
    let children: Vec<usize> =
        main.childWindows().map_or_else(Vec::new, |c| (0..c.count()).map(|i| address(&c.objectAtIndex(i))).collect());
    let facts: Vec<(usize, WindowFacts)> = (0..windows.count())
        .map(|i| {
            let window = windows.objectAtIndex(i);
            let addr = address(&window);
            let parent = match window.parentWindow() {
                None => Parentage::Orphan,
                Some(p) if is_main(&p) => Parentage::Ours,
                Some(_) => Parentage::Theirs,
            };
            let facts = WindowFacts {
                level: window.level(),
                parent,
                // Both, because they answer at different moments: `isSheet` is
                // the style, `sheetParent` the live attachment.
                sheet: window.isSheet() || window.sheetParent().is_some(),
                is_main: is_main(&window),
                visible: window.isVisible(),
                key_arrived: key_is_new && key_addr == addr,
                topmost_child: children.last() == Some(&addr),
                carried: CARRIED.with(|c| c.borrow().iter().find(|c| c.addr == addr).map_or(Carried::No, Carry::stands)),
            };
            (addr, facts)
        })
        .collect();
    let to_front = CARRIED.with(|c| sweep(&facts, &children, &mut c.borrow_mut()));
    for addr in to_front {
        let Some(window) = (0..windows.count()).map(|i| windows.objectAtIndex(i)).find(|w| address(w) == addr) else {
            continue;
        };
        // The only thing that moves a child among its siblings is taking it
        // out and putting it back. See the section above: every gentler
        // ordering call was measured doing nothing at all.
        if window.parentWindow().is_some_and(|p| is_main(&p)) {
            main.removeChildWindow(&window);
        }
        // SAFETY: two live `NSWindow`s on the main thread, neither of which
        // is the other and neither of which is currently parented. objc2
        // marks this unsafe for the cycle a window adopted into itself would
        // make; `verdict` and the `removeChildWindow` above are what rule
        // that out.
        unsafe { main.addChildWindow_ordered(&window, NSWindowOrderingMode::Above) };
        // **Read the answer back before spending the level on it.** This one
        // line is the difference between a failed adoption leaving the window
        // where it already was and a failed adoption sinking it behind the
        // main window with no way back.
        if window.parentWindow().is_some_and(|p| is_main(&p)) {
            window.setLevel(NSNormalWindowLevel);
            hook_drags(&window);
            CARRIED.with(|c| c.borrow_mut().retain(|c| c.addr != addr));
        }
    }
}

/// **One sweep's work: which windows go to the front of the main window's
/// children, one after another.** A pure function of what the windows look
/// like and of `children`, back to front, because the order is the part that
/// can be wrong with nothing on screen to say so.
///
/// A window that comes back from the hand goes on top, where the hand had it,
/// and then everything that came forward while it was out goes over it again,
/// in the order it stood in: a question asked again when the face under it was
/// pressed, one that arrived in the middle of the drag, a face clicked before
/// the dragged one was adopted. A press on the carried window itself is the
/// newer word and clears that list.
fn sweep(windows: &[(usize, WindowFacts)], children: &[usize], carried: &mut [Carry]) -> Vec<usize> {
    let forward: Vec<usize> = windows
        .iter()
        .filter(|(_, f)| f.carried == Carried::No && (f.key_arrived || verdict(*f) != Verdict::Leave))
        .map(|&(addr, _)| addr)
        .collect();
    let mut order = children.to_vec();
    let mut to_front: Vec<usize> = Vec::new();
    let mut raise = |addr: usize, order: &mut Vec<usize>| {
        for list in [order, &mut to_front] {
            list.retain(|a| *a != addr);
            list.push(addr);
        }
    };
    for (addr, f) in windows {
        if f.carried == Carried::No && verdict(*f) != Verdict::Leave {
            raise(*addr, &mut order);
        }
    }
    for c in carried {
        let Some((_, f)) = windows.iter().find(|(addr, _)| *addr == c.addr) else {
            continue;
        };
        if f.key_arrived {
            c.over.clear();
        }
        c.over.extend(&forward);
        if verdict(*f) != Verdict::Leave {
            raise(c.addr, &mut order);
            // Never one that is off the screen: adopting orders it in.
            let shown = |a: &usize| windows.iter().any(|(addr, f)| addr == a && f.visible);
            for addr in order.clone().into_iter().filter(|a| c.over.contains(a) && shown(a)) {
                raise(addr, &mut order);
            }
        }
    }
    to_front
}

/// A child window that is out of the main window's hold for a drag.
struct Carry {
    addr: usize,
    /// What came forward while it was out, by address: see [`sweep`].
    over: Vec<usize>,
    frame: NSRect,
    hand: Hand,
    held: bool,
}

impl Carry {
    fn new(addr: usize, frame: NSRect) -> Self {
        Self { addr, over: Vec::new(), frame, hand: Hand::default(), held: true }
    }

    fn stands(&self) -> Carried {
        if self.held {
            Carried::InHand
        } else {
            Carried::LetGo
        }
    }
}

thread_local! {
    static CARRIED: std::cell::RefCell<Vec<Carry>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Whether a question is up, as [`publish`] was last told.
    static QUESTION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// **A face in the hand is a window like Melody's.**
///
/// Melody's window and a plugin's face go through one shell and are sent the
/// same commands in a drag. The owner's hand said one drags perfectly and most
/// of the others lag, and one thing between them is that a face is a CHILD of
/// the main window: AppKit keeps it in the parent's ordering and movement
/// groups in the window server, and places it relative to the parent. A window
/// under a hand needs neither. So a face is let go of by the main window for as
/// long as the hand has it, floating, so that it stays in front, and is adopted
/// again by the ordinary sweep once it has come to rest. The owner tried the
/// build before this with `TANGENT_CHILD_WINDOWS=0`, which leaves out the
/// adoption and [`guard_child_frames`] with it, and the faces dragged like
/// Melody's window. The guard looks at children only, so a window that is let
/// go of is free of both. What else differed is in
/// docs/design/detached-windows.md.
///
/// Not while a question is up: see [`free_to_go`].
fn take_in_hand(window: &NSWindow) {
    if !free_to_go() {
        return;
    }
    let Some(main) = window.parentWindow() else {
        return;
    };
    if !std::ptr::eq(objc2::rc::Retained::as_ptr(&main), TARGET.load(Ordering::Acquire)) {
        return;
    }
    // Up before out, so that there is no moment at which the main window
    // could cover it.
    window.setLevel(NSFloatingWindowLevel);
    main.removeChildWindow(window);
    CARRIED.with(|c| c.borrow_mut().push(Carry::new(std::ptr::from_ref(window) as usize, window.frame())));
    owe_a_look();
}

/// Whether the main window may let a child go at all. Not while a question is
/// up: a floating face would stand in front of the question that holds it, so
/// it is carried under it as a child.
fn free_to_go() -> bool {
    adoption_armed() && !QUESTION.with(std::cell::Cell::get)
}

/// When the windows in the hand want looking at again. `None` when none is:
/// one that has been let go of is adopted by the look that finds it so, and
/// one that is off the screen waits for the pass that brings it back.
fn next_look(carried: &[Carry]) -> Option<std::time::Duration> {
    carried.iter().any(|c| c.held).then_some(LOOK_AGAIN)
}

/// Asks for the pass that makes the next look, if one is owed. Nothing else
/// has to be asking for frames when a drag ends: a picker's window has nothing
/// that moves, and a drag of a third-party window is no event of ours. Without
/// this such a window could stay floating, above every other program, until
/// something else painted.
fn owe_a_look() {
    let owed = CARRIED.with(|c| next_look(&c.borrow()));
    if let (Some(after), Some(ctx)) = (owed, WAKE.get()) {
        ctx.request_repaint_after_for(after, egui::ViewportId::ROOT);
    }
}

/// One look at every window that is being carried. One that has closed is
/// forgotten.
fn look_at_carried(windows: &objc2_foundation::NSArray<NSWindow>) {
    if CARRIED.with(|c| c.borrow().is_empty()) {
        return;
    }
    let button = button_down();
    let at = std::time::Instant::now();
    CARRIED.with(|c| {
        c.borrow_mut().retain_mut(|c| {
            let window = (0..windows.count())
                .map(|i| windows.objectAtIndex(i))
                .find(|w| objc2::rc::Retained::as_ptr(w) as usize == c.addr);
            let Some(window) = window else {
                return false;
            };
            let now = window.frame();
            c.held = c.hand.holds(button, !same_rect(c.frame, now), at);
            c.frame = now;
            true
        });
    });
}

/// `-[NSWindow performWindowDragWithEvent:]` as AppKit has it.
type DragWindow = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

/// A drag a program asks for starts here, before the window server has the
/// window: `StartDrag` from the in-house bar ends in this one call, and so does
/// a drag that a plugin starts from its own picture. **A title bar's does not**:
/// AppKit tells the window server where the bar is and the server starts the
/// drag itself, so [`watch_presses`] takes that one from the press.
///
/// # Safety
///
/// Called by winit or AppKit on the main thread, on a live window of a class
/// from [`own_class`].
unsafe extern "C-unwind" fn drag_window(this: *mut AnyObject, cmd: Sel, event: *mut AnyObject) {
    // SAFETY: the method is added to a subclass of `NSWindow` and no other.
    take_in_hand(unsafe { &*this.cast::<NSWindow>() });
    if let Some(method) = <NSWindow as objc2::ClassType>::class().instance_method(cmd) {
        // SAFETY: AppKit's own implementation of this selector, which neither
        // class overrides.
        unsafe { std::mem::transmute::<unsafe extern "C-unwind" fn(), DragWindow>(method.implementation())(this, cmd, event) }
    }
}

/// How many times a child window was put back where it was. Diagnostics,
/// like `REBUILDS`: a number that climbs on somebody's machine says the
/// window manager is fighting, which is the thing to know before anything is
/// changed.
pub static REPAIRS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// After this many consecutive repairs the new frame is accepted. A window
/// AppKit insists on moving — one it deems off-screen, say — would otherwise
/// be moved twice a frame for ever; three is enough to undo a jump and not
/// enough to be a fight.
const MAX_REPAIRS: u8 = 3;

/// **A plugin's window moves only under a hand or with its parent.**
///
/// The owner: "if I open a plugin window and tab to another workspace/out,
/// the plugin window should NOT spawn back at the bottom right of my
/// screen. It currently moves there." The editors are adopted as children of
/// the main window (`adopt_floating`), and somewhere between a Space switch
/// and the return AppKit puts a child down somewhere nobody put it. Which
/// call does it could not be watched from here, and a rule that names the
/// call would be wrong on the next macOS anyway. So the rule is about the
/// window instead: a child's frame is remembered, and a frame that changes
/// while no mouse button is down, the parent has not moved and the window is
/// not in a live resize is a move nobody asked for — and it is put back.
/// The window's own resize is not a move: only the origin is guarded, and
/// only while the size stands.
///
/// **A hand is known by its press, not by the button at the moment of the
/// look.** A look comes when something is painted: up to a quarter of a second
/// apart at rest. The button is up again at the first look after a drag, so
/// asking only "is it down now" took the last stretch of every drag for a move
/// nobody asked for and pulled the window back over it: a frame's worth on a
/// face that was painting, the whole drag on a quick one, and always on a
/// plugin that draws itself, whose moves paint nothing here. [`Watched`] keeps
/// the press instead, until the window has had time to come to rest.
///
/// Bounded by [`MAX_REPAIRS`], read back through [`REPAIRS`], and keyed by
/// bare address the way `adopt_floating` keys its edge — an address reused
/// by a new window is one wrong anchor for one frame.
fn guard_child_frames(main: &NSWindow) {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    if !adoption_armed() {
        return;
    }
    thread_local! {
        static LAST_MAIN: Cell<Option<NSRect>> = const { Cell::new(None) };
        static WATCHED: RefCell<HashMap<usize, Watched>> = RefCell::new(HashMap::new());
    }
    watch_presses();
    let pressed = PRESSED.with(RefCell::take);
    let main_now = main.frame();
    let main_moved = LAST_MAIN.with(|m| {
        let moved = m.get().is_some_and(|prev| !same_rect(prev, main_now));
        m.set(Some(main_now));
        moved
    });
    let button = button_down();
    let Some(children) = main.childWindows() else {
        WATCHED.with(|w| w.borrow_mut().clear());
        return;
    };
    let mut seen: Vec<usize> = Vec::new();
    for i in 0..children.count() {
        let window = children.objectAtIndex(i);
        let addr = objc2::rc::Retained::as_ptr(&window) as usize;
        seen.push(addr);
        let look = Look {
            now: window.frame(),
            excused: main_moved || window.inLiveResize(),
            button,
            pressed: pressed.contains(&addr),
            at: std::time::Instant::now(),
        };
        // The corner grip sizes a window from here, a step of the hand at a
        // time, and AppKit places a child relative to its parent at each one.
        // Its first step takes it in hand as a drag does.
        let sized = WATCHED.with(|w| w.borrow().get(&addr).is_some_and(|w| resized(w.anchor, look.now)));
        if sized && button && !look.excused && own_class(&window).is_some() {
            take_in_hand(&window);
        }
        // Decided first and moved after: `setFrameOrigin` calls out to the
        // window's delegate, and no borrow may be held across that.
        let put_back = WATCHED.with(|w| w.borrow_mut().entry(addr).or_insert_with(|| Watched::new(look.now)).look(look));
        if let Some(anchor) = put_back {
            window.setFrameOrigin(anchor.origin);
            REPAIRS.fetch_add(1, Ordering::Relaxed);
        }
    }
    WATCHED.with(|w| w.borrow_mut().retain(|k, _| seen.contains(k)));
}

/// How long a window has to stand still with the button up before the hand has
/// let go of it. The window server carries it, and its last word can arrive
/// after the release.
const HAND_SETTLES: std::time::Duration = std::time::Duration::from_millis(200);

/// How soon a window in the hand is looked at again. A little over
/// [`HAND_SETTLES`]: egui takes a frame of 1/60 s off every wait, and a look
/// that came just short of it would find the window still held and wait the
/// whole time over again, floating all the while.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(220);

/// A hand that has taken a window.
#[derive(Clone, Copy, Default)]
struct Hand {
    /// The first look since that found the button up and the window still.
    still: Option<std::time::Instant>,
}

impl Hand {
    /// Whether the window is still the hand's. Movement alone keeps it so: the
    /// button is a second witness, not the only one.
    fn holds(&mut self, button: bool, moved: bool, at: std::time::Instant) -> bool {
        if button || moved {
            self.still = None;
            return true;
        }
        at.duration_since(*self.still.get_or_insert(at)) < HAND_SETTLES
    }
}

/// One child window at one look.
#[derive(Clone, Copy)]
struct Look {
    now: NSRect,
    /// The parent moved since the last look, or AppKit is resizing this window.
    excused: bool,
    /// A mouse button is down at this moment.
    button: bool,
    /// The mouse was pressed in this window since the last look.
    pressed: bool,
    at: std::time::Instant,
}

/// What is remembered of a child window from one look to the next.
struct Watched {
    anchor: NSRect,
    repairs: u8,
    hand: Option<Hand>,
}

impl Watched {
    fn new(anchor: NSRect) -> Self {
        Self { anchor, repairs: 0, hand: None }
    }

    /// Takes one look. `Some` is where the window has to be put back to.
    fn look(&mut self, l: Look) -> Option<NSRect> {
        let moved = unrequested_move(self.anchor, l.now);
        // The second half needs no word from `watch_presses`: a window that
        // moves while a button is down is in a hand.
        if l.pressed || (l.button && moved) {
            self.hand = Some(Hand::default());
        }
        let held = self.hand.as_mut().is_some_and(|h| h.holds(l.button, moved, l.at));
        if !held {
            self.hand = None;
        }
        if held || l.button || l.excused {
            self.repairs = 0;
        } else if moved {
            if self.repairs < MAX_REPAIRS {
                self.repairs += 1;
                return Some(self.anchor);
            }
            self.repairs = 0;
        }
        self.anchor = l.now;
        None
    }
}

thread_local! {
    /// The windows the left button went down in since the last look, by
    /// address. Compared and never dereferenced.
    static PRESSED: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether a press at `at` is on a title bar: over what the window lays out,
/// and on none of `buttons`. All in the window's own coordinates, which start
/// at the bottom left. A window with no title bar is all layout.
fn on_title_bar(at: NSPoint, layout: NSRect, buttons: &[NSRect]) -> bool {
    let within = |r: &NSRect| {
        (r.origin.x..r.origin.x + r.size.width).contains(&at.x) && (r.origin.y..r.origin.y + r.size.height).contains(&at.y)
    };
    at.y >= layout.origin.y + layout.size.height && !buttons.iter().any(within)
}

/// The press that is about to become a title bar's drag, if this is one.
fn title_bar_press(event: &NSEvent, window: &NSWindow) -> bool {
    // Close, minimise and zoom, by AppKit's own numbers for them.
    let buttons: Vec<NSRect> = (0..3usize)
        .filter_map(|kind| {
            // SAFETY: the method takes an `NSUInteger` and answers a view of
            // this window or nil.
            let button: Option<objc2::rc::Retained<NSView>> = unsafe { msg_send![window, standardWindowButton: kind] };
            button.map(|b| b.convertRect_toView(b.bounds(), None))
        })
        .collect();
    own_class(window).is_some() && on_title_bar(event.locationInWindow(), window.contentLayoutRect(), &buttons)
}

/// Notes which window of this program a press lands in, for
/// [`guard_child_frames`], and takes a window pressed by its title bar in hand
/// before the window server moves it. A local monitor and not the frame loop,
/// because a third-party editor's window is AppKit's own: a drag of it is no
/// event of ours and paints nothing. The event is handed on untouched.
fn watch_presses() {
    thread_local! {
        static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if WATCHING.with(|w| w.replace(true)) {
        return;
    }
    let note = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands the block a live event for the length of the call.
        let press = unsafe { event.as_ref() };
        if let Some(window) = press.window(mtm) {
            if title_bar_press(press, &window) {
                take_in_hand(&window);
            }
            let addr = objc2::rc::Retained::as_ptr(&window) as usize;
            PRESSED.with(|p| {
                let mut p = p.borrow_mut();
                if !p.contains(&addr) {
                    p.push(addr);
                }
            });
        }
        event.as_ptr()
    });
    // SAFETY: the block returns the event it was given, which is what "let it
    // through" is. The monitor is never removed: it lives as long as the app.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown, &note) };
    std::mem::forget(monitor);
}

fn same_rect(a: NSRect, b: NSRect) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() < 0.5;
    close(a.origin.x, b.origin.x)
        && close(a.origin.y, b.origin.y)
        && close(a.size.width, b.size.width)
        && close(a.size.height, b.size.height)
}

fn resized(a: NSRect, b: NSRect) -> bool {
    (a.size.width - b.size.width).abs() >= 0.5 || (a.size.height - b.size.height).abs() >= 0.5
}

/// A frame that moved without resizing: the one shape a Space switch
/// leaves and a hand does not, since a hand is a pressed button and a resize
/// changes the size.
fn unrequested_move(anchor: NSRect, now: NSRect) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() < 0.5;
    close(anchor.size.width, now.size.width)
        && close(anchor.size.height, now.size.height)
        && !(close(anchor.origin.x, now.origin.x) && close(anchor.origin.y, now.origin.y))
}

#[cfg(test)]
mod frame_guard_tests {
    use super::*;
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use std::time::{Duration, Instant};

    fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
    }

    /// The rule as a table: a jump is a move nobody asked for, a resize is
    /// not, a sub-pixel wobble is not, and the same frame is not.
    #[test]
    fn a_jump_without_a_resize_is_a_move_nobody_asked_for() {
        let home = rect(100.0, 200.0, 640.0, 480.0);
        assert!(unrequested_move(home, rect(1800.0, 0.0, 640.0, 480.0)));
        assert!(!unrequested_move(home, rect(100.0, 200.0, 800.0, 480.0)), "a resize is not a move");
        assert!(!unrequested_move(home, rect(90.0, 200.0, 800.0, 600.0)), "a resize from the top-left is not a move");
        assert!(!unrequested_move(home, rect(100.3, 199.8, 640.0, 480.0)), "a wobble under a pixel is not a move");
        assert!(!unrequested_move(home, home));
        assert!(same_rect(home, rect(100.2, 200.0, 640.1, 480.0)));
    }

    /// A row of looks at one window: `(ms, x, button, pressed)`. Returns where
    /// the window is told to go back to at each one.
    fn looks(row: &[(u64, f64, bool, bool)]) -> Vec<Option<f64>> {
        let start = Instant::now();
        let mut w = Watched::new(rect(100.0, 200.0, 640.0, 480.0));
        row.iter()
            .map(|&(ms, x, button, pressed)| {
                w.look(Look {
                    now: rect(x, 200.0, 640.0, 480.0),
                    excused: false,
                    button,
                    pressed,
                    at: start + Duration::from_millis(ms),
                })
                .map(|r| r.origin.x)
            })
            .collect()
    }

    /// **Where the hand lets go is where the window stays**, however little of
    /// the drag was looked at. Revert check, performed: with the hand
    /// forgotten at the release, the first of these was put back to 160.
    #[test]
    fn a_window_let_go_of_stays_where_it_was_let_go() {
        // A face that paints through the drag: the last stretch falls between
        // the last look with the button down and the first without.
        let painted = [(0, 100.0, true, true), (33, 160.0, true, false), (66, 240.0, false, false), (99, 252.0, false, false)];
        assert_eq!(looks(&painted), [None; 4]);
        // A quick drag of a window that paints nothing here: taken, carried
        // and let go between two looks.
        assert_eq!(looks(&[(0, 100.0, false, false), (250, 900.0, false, true), (500, 900.0, false, false)]), [None; 3]);
        // The press was never told of, and one look saw the button down.
        assert_eq!(looks(&[(0, 130.0, true, false), (250, 700.0, false, false), (500, 700.0, false, false)]), [None; 3]);
    }

    /// A long drag with rests in it, and a read of the button that is wrong
    /// all through it: movement alone keeps the hand. Revert check,
    /// performed: with the button as the only witness it fails at "moving".
    #[test]
    fn a_hand_is_not_lost_in_the_middle_of_a_drag() {
        let start = Instant::now();
        let mut hand = Hand::default();
        let ms = |ms| start + Duration::from_millis(ms);
        assert!(hand.holds(true, false, ms(0)));
        assert!(hand.holds(true, false, ms(5000)), "held still with the button down");
        assert!((0..200).all(|i| hand.holds(false, true, ms(5000 + i * 16))), "moving");
        assert!(hand.holds(false, false, ms(9000)), "the first still look only starts the wait");
        assert!(hand.holds(false, false, ms(9100)));
        assert!(!hand.holds(false, false, ms(9200)), "let go");
    }

    /// **A drag ends with nothing else painting.** The only looks here are the
    /// ones [`next_look`] asks for: after the button is up the window is let
    /// go of, and then nothing is asked for any more. Revert check, performed:
    /// with no look asked for, the window was still in the hand, floating
    /// above every other program.
    #[test]
    fn a_drag_ends_without_anybody_else_asking_for_a_frame() {
        let start = Instant::now();
        let mut carried = [Carry::new(1, rect(100.0, 200.0, 640.0, 480.0))];
        let (mut ms, mut looks) = (0, 0);
        while let Some(after) = next_look(&carried) {
            // Less the frame that egui takes off.
            ms += after.as_millis() as u64 - 17;
            looks += 1;
            assert!(ms < 3000, "never let go");
            // The button is down for one second, and the window is still.
            let c = &mut carried[0];
            c.held = c.hand.holds(ms < 1000, false, start + Duration::from_millis(ms));
        }
        assert_eq!(carried[0].stands(), Carried::LetGo, "nothing looked");
        assert!((1200..=1410).contains(&ms) && looks <= 7, "{looks} looks in {ms} ms");
        assert_eq!(next_look(&[]), None, "a desk with nothing in the hand asks for nothing");
    }

    /// **A title bar's drag is known by its press**, because the window server
    /// starts it and `performWindowDragWithEvent:` is not called. On the bar
    /// and off its three buttons; and a window with no bar has none to
    /// press. The last lines read the source: a real press needs a real window.
    /// Revert check, performed: without the call in `watch_presses` they
    /// failed.
    #[test]
    fn a_title_bar_is_taken_by_its_press() {
        let layout = rect(0.0, 0.0, 600.0, 400.0);
        let buttons = [rect(9.0, 409.0, 14.0, 14.0), rect(32.0, 409.0, 14.0, 14.0), rect(55.0, 409.0, 14.0, 14.0)];
        let on = |x, y| on_title_bar(NSPoint::new(x, y), layout, &buttons);
        assert!(on(300.0, 416.0), "the middle of the bar");
        assert!(on(28.0, 416.0), "between two buttons");
        assert!(!on(16.0, 416.0) && !on(62.0, 416.0), "the close and the zoom button");
        assert!(!on(300.0, 399.0), "the plugin's own picture");
        let bare = rect(0.0, 0.0, 600.0, 428.0);
        assert!(!on_title_bar(NSPoint::new(300.0, 427.0), bare, &[]), "a window with a bar of ours");
        let source = include_str!("macwin.rs");
        let watch = source.split("fn watch_presses() {").nth(1).and_then(|s| s.split("\n}\n").next()).unwrap_or_default();
        assert!(watch.contains("if title_bar_press(press, &window) {\n                take_in_hand(&window);"));
    }

    /// What the guard is for still holds: a jump with no hand near the window
    /// is undone, also once an old press has been forgotten, and three times
    /// is enough.
    #[test]
    fn a_jump_no_hand_made_is_still_put_back() {
        assert_eq!(looks(&[(0, 100.0, false, false), (250, 1800.0, false, false)]), [None, Some(100.0)]);
        let after_a_drag = [
            (0, 100.0, false, true),
            (100, 300.0, false, false),
            (350, 300.0, false, false),
            (600, 300.0, false, false),
            (850, 1800.0, false, false),
            (1100, 300.0, false, false),
        ];
        assert_eq!(looks(&after_a_drag), [None, None, None, None, Some(300.0), None]);
        let insisting: Vec<_> = (0..5).map(|i| (i * 250, 1800.0, false, false)).collect();
        assert_eq!(looks(&insisting), [Some(100.0), Some(100.0), Some(100.0), None, None]);
    }
}

#[cfg(test)]
mod move_hook_tests {
    use super::*;
    use objc2::ClassType;
    use std::sync::atomic::AtomicUsize;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_one: u8) -> i32;
    }

    static TOLD: AtomicUsize = AtomicUsize::new(0);

    thread_local! {
        /// The button as the test says it is; the real one is somebody's.
        pub(super) static BUTTON: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
        /// How long a rest is, where the test says so.
        pub(super) static SETTLES: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
    }

    /// winit's `windowDidMove:`, as far as this goes: one `Moved` a call.
    unsafe extern "C-unwind" fn tell(_this: *mut AnyObject, _cmd: Sel, _note: *mut AnyObject) {
        TOLD.fetch_add(1, Ordering::Relaxed);
    }

    /// **The classes the hooks are put on are the ones they were written for.**
    /// winit's names and selectors, read off the vendored source, and AppKit's
    /// method as this machine has it: an object in and nothing back. A winit
    /// that renames either class, or takes the drag into a method of its own,
    /// would leave the hooks silently dead.
    #[test]
    fn the_drag_hooks_have_something_to_stand_on() {
        let class = include_str!("../vendor/winit/src/platform_impl/macos/window.rs");
        assert!(class.contains("const NAME: &'static str = \"WinitWindow\";"));
        assert!(!class.contains("performWindowDragWithEvent"), "winit answers the drag itself now");
        let delegate = include_str!("../vendor/winit/src/platform_impl/macos/window_delegate.rs");
        assert!(delegate.contains("const NAME: &'static str = \"WinitWindowDelegate\";"));
        assert!(delegate.contains("#[method(windowDidMove:)]"));
        assert!(delegate.contains("self.window().performWindowDragWithEvent(&event);"), "a drag starts somewhere else now");
        let editor = include_str!("../../tangent-host/src/editor.rs");
        assert!(editor.contains("#[name = \"TangentEditorWindow\"]"));
        let method = NSWindow::class().instance_method(sel!(performWindowDragWithEvent:)).expect("AppKit has it");
        assert_eq!((method.arguments_count(), method.return_type().to_str()), (3, Ok("v")));
    }

    /// **Sixty steps of a drag are one word to the app, said at the end.**
    ///
    /// Each word is a full pass of every window there is. No window here: a
    /// throwaway class with the one method takes the place of winit's delegate
    /// and is patched by the same function, and the run loop is turned by hand.
    /// Revert check, performed: with `did_move` telling winit at once, it was
    /// told sixty times; with `MOVING` never set it failed at that line; with
    /// the wait of the step before left to run, it was told sixty times at rest.
    #[test]
    fn a_drag_is_told_once_when_the_window_stands_still() {
        let name = std::ffi::CString::new(format!("TangentMoveProbe{}", std::process::id())).expect("a class name");
        // SAFETY: a fresh name under NSObject, given its method and registered
        // before any use, and never disposed.
        let cls: &AnyClass = unsafe {
            let cls = objc2::ffi::objc_allocateClassPair(NSObject::class(), name.as_ptr(), 0);
            assert!(!cls.is_null(), "could not allocate the probe class");
            let imp = std::mem::transmute::<DidMove, unsafe extern "C-unwind" fn()>(tell);
            assert!(objc2::ffi::class_addMethod(cls, sel!(windowDidMove:), imp, c"v@:@".as_ptr()).as_bool());
            objc2::ffi::objc_registerClassPair(cls);
            &*cls
        };
        assert!(tell_moves_at_rest(cls));
        assert!(!tell_moves_at_rest(NSObject::class()), "a class that hears no moves is left alone");
        // SAFETY: `new` on an NSObject subclass with no ivars.
        let window: *mut AnyObject = unsafe { msg_send![cls, new] };
        let step = || unsafe {
            let () = msg_send![&*window, windowDidMove: std::ptr::null_mut::<AnyObject>()];
        };
        let turn = |seconds: f64| unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, seconds, 0) };
        let button = |down| BUTTON.with(|b| b.set(Some(down)));
        let settles = |s: Option<f64>| SETTLES.with(|c| c.set(s));
        let told = || TOLD.load(Ordering::Relaxed);
        // Until the word is there, however busy the machine is, and then as
        // long again as another one would have taken.
        let rest = |want: usize| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while told() < want && std::time::Instant::now() < until {
                turn(MOVE_SETTLES);
            }
            turn(MOVE_SETTLES * 3.0);
        };
        button(true);
        // A rest nobody can reach by being held up between two steps.
        settles(Some(3_600.0));
        for _ in 0..60 {
            step();
            turn(0.001);
        }
        assert_eq!(told(), 0, "told while the window was still moving");
        // And a pass made for another reason knows it is under a drag, so that
        // a plugin's window asks for no frames of its own.
        assert!(MOVING.with(std::cell::Cell::get), "a drag nobody was told of");
        // Every step does away with the wait of the one before it: sixty with
        // the run loop not turned in between, so that none can run out early.
        settles(None);
        for _ in 0..60 {
            step();
        }
        rest(1);
        assert_eq!(told(), 1, "the desk has to hear once where the window came to rest");
        assert!(!MOVING.with(std::cell::Cell::get), "at rest, and the meters breathe again");
        step();
        rest(2);
        assert_eq!(told(), 2, "and again after the next drag");
        // The last step can come after the release, and says it at once; the
        // wait the drag had started says nothing more.
        step();
        button(false);
        step();
        assert_eq!(told(), 3, "let go");
        // A window manager's moves, one after another with no hand on anything.
        step();
        step();
        assert_eq!(told(), 5, "each of a window manager's moves is told, as before");
        turn(MOVE_SETTLES * 3.0);
        assert_eq!(told(), 5, "and nothing is told twice");
        // SAFETY: made above, and nothing waits on it any more.
        unsafe {
            let () = msg_send![&*window, release];
        }
    }
}

#[cfg(test)]
mod adopt_tests {
    use super::{free_to_go, sweep, verdict, Carried, Carry, NSRect, Parentage, Verdict, WindowFacts, QUESTION};
    use objc2_app_kit::{
        NSFloatingWindowLevel, NSModalPanelWindowLevel, NSNormalWindowLevel, NSWindowLevel,
    };

    /// An ordinary visible window of this app at `level`, owned by nobody
    /// and not holding the keyboard.
    fn at(level: NSWindowLevel) -> WindowFacts {
        WindowFacts {
            level,
            parent: Parentage::Orphan,
            sheet: false,
            is_main: false,
            visible: true,
            key_arrived: false,
            topmost_child: false,
            carried: Carried::No,
        }
    }

    /// **A face in the hand is left out of the main window's hold, and always
    /// gets it back.** Without the `InHand` arm the next pass would adopt it
    /// in the middle of its drag, and without `LetGo` a face put down a rung
    /// during the drag would stay an orphan the main window can cover. Revert
    /// check, performed: with both arms empty the first answer was `Adopt`.
    #[test]
    fn a_face_in_the_hand_is_adopted_once_it_is_let_go() {
        for level in [NSFloatingWindowLevel, NSNormalWindowLevel] {
            let held = WindowFacts { carried: Carried::InHand, key_arrived: true, ..at(level) };
            assert_eq!(verdict(held), Verdict::Leave, "level {level}, in the hand");
            let free = WindowFacts { carried: Carried::LetGo, ..at(level) };
            assert_eq!(verdict(free), Verdict::Adopt, "level {level}, let go");
            // Off the screen with the app hidden: it waits, and stays owed.
            assert_eq!(verdict(WindowFacts { visible: false, ..free }), Verdict::Leave);
        }
    }

    /// The main window's children as AppKit keeps them: the order moves only
    /// when a child is taken out and put back, which is what a pass does here
    /// with the answer of the real [`sweep`].
    struct Desk {
        levels: Vec<NSWindowLevel>,
        /// Back to front.
        children: Vec<usize>,
        key: usize,
        key_was: usize,
        carried: Vec<Carry>,
    }

    impl Desk {
        /// Windows 1, 2 and so on, adopted in that order, the last one key.
        fn of(windows: usize) -> Self {
            QUESTION.with(|q| q.set(false));
            let mut desk = Self {
                levels: vec![NSNormalWindowLevel],
                children: Vec::new(),
                key: 0,
                key_was: 0,
                carried: Vec::new(),
            };
            (0..windows).for_each(|_| desk.open());
            desk
        }

        /// A new window, floating as `shell.rs` makes them, with the keyboard.
        fn open(&mut self) {
            self.levels.push(NSFloatingWindowLevel);
            self.key = self.levels.len() - 1;
            self.pass();
        }

        fn pass(&mut self) -> Vec<usize> {
            let facts: Vec<_> = (1..self.levels.len())
                .map(|w| {
                    let facts = WindowFacts {
                        parent: if self.children.contains(&w) { Parentage::Ours } else { Parentage::Orphan },
                        key_arrived: self.key == w && self.key_was != w,
                        topmost_child: self.children.last() == Some(&w),
                        carried: self.carried.iter().find(|c| c.addr == w).map_or(Carried::No, Carry::stands),
                        ..at(self.levels[w])
                    };
                    (w, facts)
                })
                .collect();
            self.key_was = self.key;
            let up = sweep(&facts, &self.children, &mut self.carried);
            for w in &up {
                self.children.retain(|c| c != w);
                self.children.push(*w);
                self.levels[*w] = NSNormalWindowLevel;
                self.carried.retain(|c| c.addr != *w);
            }
            up
        }

        /// A press on a window's bar, and the drag it starts.
        fn grab(&mut self, w: usize) {
            self.key = w;
            self.pass();
            if free_to_go() {
                self.levels[w] = NSFloatingWindowLevel;
                self.children.retain(|c| *c != w);
                self.carried.push(Carry::new(w, NSRect::ZERO));
            }
            self.pass();
        }

        /// What the app does when a held window is pressed: the question is
        /// floated again and given the keyboard.
        fn raise(&mut self, w: usize) {
            self.levels[w] = NSFloatingWindowLevel;
            self.key = w;
            self.pass();
        }

        /// The hand has let go and the window has come to rest.
        fn drop(&mut self) -> Vec<usize> {
            self.carried.iter_mut().for_each(|c| c.held = false);
            self.pass()
        }
    }

    /// **The dragged window comes back in front of what it was in front of,
    /// and behind what came forward since.** Each case is one order, back to
    /// front. Revert check, performed: with `over` left empty, the question
    /// ended behind the face.
    #[test]
    fn a_window_comes_back_from_the_hand_to_its_place_in_the_order() {
        // The plain drag: the back face, by its bar. One window is moved, and
        // a desk at rest is not touched.
        let mut desk = Desk::of(2);
        desk.grab(1);
        assert_eq!(desk.children, [2], "out of the main window's hold");
        assert_eq!(desk.drop(), [1]);
        assert_eq!((desk.children.clone(), desk.pass()), (vec![2, 1], vec![]), "a plain drag");

        // A question over the face, and a press on the face's bar that the
        // host had not been told to refuse yet.
        let mut desk = Desk::of(2);
        desk.grab(1);
        desk.raise(2);
        desk.drop();
        assert_eq!(desk.children, [1, 2], "the question asked again is in front");

        // A question that arrives in the middle of the drag, with one face
        // and with two.
        for others in [1, 2] {
            let mut desk = Desk::of(others);
            desk.grab(1);
            desk.open();
            desk.drop();
            assert_eq!(desk.children.last(), Some(&(others + 1)), "a question in the middle of a drag");
        }

        // Another face pressed after the drop and before the adoption. It is
        // the front child already, so no re-seat says it came forward.
        let mut desk = Desk::of(2);
        desk.grab(1);
        desk.key = 2;
        desk.pass();
        desk.drop();
        assert_eq!(desk.children, [1, 2], "the face pressed last is in front");

        // Two came forward, and keep their own order.
        let mut desk = Desk::of(3);
        desk.grab(1);
        desk.raise(2);
        desk.raise(3);
        desk.raise(2);
        desk.drop();
        assert_eq!(desk.children, [1, 3, 2]);

        // The hand takes the window again before it is adopted: the newest
        // press is the one in front.
        desk.grab(1);
        desk.key = 2;
        desk.pass();
        desk.key = 1;
        desk.pass();
        desk.drop();
        assert_eq!(desk.children, [3, 2, 1], "pressed again");
    }

    /// **A question keeps what it holds under it through a drag as well**: the
    /// face is not let go of, so it never floats over it. Revert check,
    /// performed: with `free_to_go` blind to the question, the face was out
    /// and floating.
    #[test]
    fn a_face_under_a_question_is_carried_as_a_child() {
        let mut desk = Desk::of(2);
        QUESTION.with(|q| q.set(true));
        desk.grab(1);
        assert_eq!((desk.children.clone(), desk.carried.len()), (vec![2, 1], 0), "still a child");
        desk.raise(2);
        assert_eq!(desk.children, [1, 2]);
        desk.drop();
        assert_eq!(desk.children, [1, 2]);
        QUESTION.with(|q| q.set(false));
    }

    /// The case the whole filter exists for: a face that asked for
    /// `AlwaysOnTop`, which winit spelt as the floating level.
    #[test]
    fn a_floating_face_is_adopted() {
        assert_eq!(verdict(at(NSFloatingWindowLevel)), Verdict::Adopt);
    }

    /// **The file panel, which the owner explicitly keeps.** `rfd` shows it
    /// with no parent to attach to, so it is a plain modeless window and the
    /// LEVEL is the only thing that excludes it — measured at
    /// `NSNormalWindowLevel`, not the modal panel level it looks like it
    /// should be at. Widen the level test and this is what breaks.
    #[test]
    fn the_native_file_panel_is_left_alone() {
        assert_eq!(verdict(at(NSNormalWindowLevel)), Verdict::Leave);
        assert_eq!(verdict(at(NSModalPanelWindowLevel)), Verdict::Leave);
    }

    /// A window cannot be its own child, and the main window is the parent.
    #[test]
    fn the_main_window_is_never_adopted_into_itself() {
        for level in [NSNormalWindowLevel, NSFloatingWindowLevel] {
            let main = WindowFacts { is_main: true, ..at(level) };
            assert_eq!(verdict(main), Verdict::Leave, "level {level}");
        }
    }

    /// A sheet is bound to its window by a stronger relationship than this
    /// one and AppKit orders it itself.
    #[test]
    fn a_sheet_keeps_its_own_owner() {
        let sheet = WindowFacts { sheet: true, ..at(NSFloatingWindowLevel) };
        assert_eq!(verdict(sheet), Verdict::Leave);
    }

    /// Somebody else's arrangement stays somebody else's.
    #[test]
    fn another_windows_child_is_not_re_parented() {
        let theirs = WindowFacts { parent: Parentage::Theirs, ..at(NSFloatingWindowLevel) };
        assert_eq!(verdict(theirs), Verdict::Leave);
    }

    /// The idempotence that lets this run every frame: once a window is ours
    /// and down at the normal level there is nothing left to do to it.
    #[test]
    fn an_adopted_window_already_put_down_is_left_alone() {
        let settled = WindowFacts { parent: Parentage::Ours, ..at(NSNormalWindowLevel) };
        assert_eq!(verdict(settled), Verdict::Leave);
    }

    /// A surface `shell.rs` has promoted back up a rung — the export window
    /// when the modal question above it closes, or any surface the app has
    /// asked to `raise`. The level command is the only signal that it
    /// happened, and it has to become a re-seat.
    #[test]
    fn an_adopted_window_floated_again_is_reseated() {
        let promoted = WindowFacts { parent: Parentage::Ours, ..at(NSFloatingWindowLevel) };
        assert_eq!(verdict(promoted), Verdict::Reseat);
    }

    /// **A click that AppKit will not act on.** Once two windows are children
    /// of one parent their order is frozen at the order they were adopted in,
    /// so clicking the back one makes it key and leaves it behind. Putting it
    /// back is the only reason this predicate looks at key status at all.
    #[test]
    fn a_clicked_child_that_is_still_behind_is_reseated() {
        let clicked = WindowFacts {
            parent: Parentage::Ours,
            key_arrived: true,
            topmost_child: false,
            ..at(NSNormalWindowLevel)
        };
        assert_eq!(verdict(clicked), Verdict::Reseat);
    }

    /// And the same child once it is where it belongs — otherwise this would
    /// tear the child list apart and rebuild it on every single frame the
    /// user had a face focused.
    #[test]
    fn a_clicked_child_already_in_front_is_left_alone() {
        let settled = WindowFacts {
            parent: Parentage::Ours,
            key_arrived: true,
            topmost_child: true,
            ..at(NSNormalWindowLevel)
        };
        assert_eq!(verdict(settled), Verdict::Leave);
    }

    /// The key window that is NOT one of ours — the file panel, most of all.
    /// Key status alone must never be enough to touch a window.
    #[test]
    fn a_key_window_we_do_not_own_is_left_alone() {
        let panel = WindowFacts { key_arrived: true, ..at(NSNormalWindowLevel) };
        assert_eq!(verdict(panel), Verdict::Leave);
        let main = WindowFacts { key_arrived: true, is_main: true, ..at(NSNormalWindowLevel) };
        assert_eq!(verdict(main), Verdict::Leave);
    }

    /// Born hidden, revealed a pass later. Adopting early would order it in
    /// and put the undrawn frame on the screen.
    #[test]
    fn a_window_that_has_not_been_revealed_yet_waits() {
        let unborn = WindowFacts { visible: false, ..at(NSFloatingWindowLevel) };
        assert_eq!(verdict(unborn), Verdict::Leave);
    }

    /// winit puts a window at `CGShieldingWindowLevel() + 1` for exclusive
    /// fullscreen. Far above floating, and not ours to argue with.
    #[test]
    fn a_fullscreen_shielding_level_is_not_floating() {
        assert_eq!(verdict(at(NSWindowLevel::MAX)), Verdict::Leave);
    }

    /// **A child AppKit has ordered out is left where AppKit put it.**
    ///
    /// This is the `visible` test doing a second job, and it is worth a name
    /// of its own because the case is not the one the test above covers. That
    /// one is a window not yet born; this one is a face that has been open for
    /// half an hour and has gone off screen WITH its parent — the app hidden,
    /// or the user away on another Space. `addChildWindow:` orders a hidden
    /// child in, measured, so a sweep that touched one now would drag it back
    /// onto a screen its parent is not on.
    ///
    /// It matters more than it did, because AppKit is now the ONLY thing
    /// positioning these windows: `dialogs::held_geometry` stopped the app
    /// re-asserting an absolute position on every frame, and a face's place
    /// is whatever the parent-relative arrangement says it is. Two things
    /// moving one window was the whole disease.
    #[test]
    fn a_child_ordered_out_with_its_parent_is_left_alone() {
        for level in [NSNormalWindowLevel, NSFloatingWindowLevel] {
            let away = WindowFacts {
                parent: Parentage::Ours,
                visible: false,
                ..at(level)
            };
            assert_eq!(verdict(away), Verdict::Leave, "level {level}");
            // And the same window on the frame the app comes back, before
            // AppKit has finished ordering things in: a key arrival is not a
            // reason to touch a window that is not on the screen yet.
            let arriving = WindowFacts { key_arrived: true, ..away };
            assert_eq!(verdict(arriving), Verdict::Leave, "level {level}, arriving");
        }
    }

    /// **The tab-away-and-back sequence, as the predicate sees it.**
    ///
    /// The owner's report was a face that walked to the bottom-right corner
    /// on exactly this sequence. The corner was the app's own doing and is
    /// fixed in `dialogs.rs`; what this pins is the other half of the story —
    /// that the sweep does NOTHING across the whole sequence, so a face's
    /// position is AppKit's parent-relative arrangement from the moment it is
    /// adopted until it closes.
    ///
    /// A frame in the middle of this that came back `Adopt` or `Reseat` would
    /// be `removeChildWindow:` and `addChildWindow:` on a settled window, and
    /// re-adoption is the one operation in this module that can reorder a
    /// window a user has arranged. This is the numbered by-hand checklist
    /// written down as facts.
    #[test]
    fn a_face_is_not_touched_across_a_tab_away_and_back() {
        // Adopted and put down, sitting in front of the desk as the only
        // child, holding the keyboard.
        let settled = WindowFacts {
            parent: Parentage::Ours,
            topmost_child: true,
            ..at(NSNormalWindowLevel)
        };
        let sequence = [
            ("open and settled", settled),
            // Tab away: the app resigns active and `keyWindow` goes nil, so
            // nothing arrives. The window is still on screen behind the
            // other program.
            ("tabbed away", settled),
            // A Space change or Cmd-H orders parent and child out together.
            ("ordered out with the parent", WindowFacts { visible: false, ..settled }),
            // Back: AppKit orders them in and hands the keyboard to whichever
            // window had it, which is this one — and it is already the front
            // child, so there is nothing to bring forward.
            ("back, and key again", WindowFacts { key_arrived: true, ..settled }),
            ("settled again", settled),
        ];
        for (when, facts) in sequence {
            assert_eq!(verdict(facts), Verdict::Leave, "{when}");
        }
    }
}

// ───────────────────────────────────────────────────────────────────────────
// Borderless + maximised
// ───────────────────────────────────────────────────────────────────────────

/// **Maximised, borderless, and covering the whole screen.**
///
/// "Maximised" on every platform means *the work area* — the screen minus
/// whatever the shell reserves: the taskbar on Windows, the panel on Linux,
/// the menu bar and the Dock here. That is right for a window with a title
/// bar to grab, and it is wrong for a borderless one: taking the frame off
/// was the request to use the whole display, and the app kept a strip of
/// empty desktop along two edges that nothing could be dragged into.
///
/// The owner: "when window state is maximized ... and borderless is turned
/// on, the window scales up to cover the empty space created by the taskbar,
/// and that nothing is cutoff anywhere."
///
/// **Two things, and both are needed.** Setting the frame to the screen's
/// full rectangle is not enough on macOS — the menu bar is drawn ABOVE every
/// ordinary window, so the top of the layout would be behind it: covered, not
/// cut off, but indistinguishable to the eye and worse than not growing at
/// all. So the presentation options auto-hide the menu bar and the Dock for
/// as long as the window is in this state, which is what a borderless
/// full-screen game does and what makes the frame honest.
///
/// Reversed by [`uncover_screen`] the moment either condition stops holding.
/// Both are idempotent and both are driven by a flag on the caller, so
/// neither runs per frame: `setFrame` during AppKit's own zoom animation
/// fights it.
///
/// Returns whether the window was found and moved.
pub fn cover_screen(frame: &eframe::Frame) -> bool {
    let Some(window) = resolve(frame) else {
        return false;
    };
    let Some(screen) = window.screen() else {
        return false;
    };
    // The FULL frame, not `visibleFrame`: the latter is the work area, which
    // is exactly the rectangle being escaped.
    let full = screen.frame();
    // `MainThreadMarker::new()` is the main-thread proof; it answers `None`
    // anywhere else and the presentation options are simply not touched.
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        app.setPresentationOptions(
            objc2_app_kit::NSApplicationPresentationOptions::AutoHideDock
                | objc2_app_kit::NSApplicationPresentationOptions::AutoHideMenuBar,
        );
    }
    window.setFrame_display(full, true);
    true
}

/// Give the menu bar and the Dock back, and let the window be an ordinary
/// maximised one again.
///
/// The frame is NOT put back here on purpose: leaving the state means either
/// the window is no longer maximised — in which case AppKit has already
/// restored the size it remembers — or borderless has just been switched
/// off, and the size correction that follows a decoration change is already
/// on its way from the app's own resize pass. Two things moving one window
/// is how a window ends up flickering between two sizes.
pub fn uncover_screen() {
    // As `cover_screen`: the marker is the main-thread proof.
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        app.setPresentationOptions(objc2_app_kit::NSApplicationPresentationOptions::Default);
    }
}

/// **Keep the content the size it was, across a decoration change.**
///
/// Adding or removing a title bar changes what a window CONTAINS without
/// changing what it occupies: AppKit keeps the frame and moves the boundary,
/// so the drawable area grows or shrinks by about 28 points. On a window the
/// app is free to resize that is invisible, because the aspect snap puts it
/// straight back. Under a tiling manager — AeroSpace here — the app is not
/// free to resize anything, the snap is latched off on purpose, and the
/// mismatch simply stays: a strip of window the layout does not cover on the
/// way out of borderless, and a title bar sitting over the top of the picture
/// on the way back in. The owner: "toggling on and off borderless adds black
/// strip and when border is readded, it's drawn over."
///
/// Setting the FRAME from the content rectangle is the fix, and it is the
/// opposite of what the app was doing: it asks for the frame that gives back
/// the content size that was already there, so the drawable area is invariant
/// and only the window's outside edge moves. A tiling manager may then re-tile
/// it, which is its right and its business — the app is no longer arguing
/// about the size, only about how much of it is drawable.
pub fn keep_content_size(frame: &eframe::Frame, w: f64, h: f64) -> bool {
    let Some(window) = resolve(frame) else {
        return false;
    };
    if !(w.is_finite() && h.is_finite() && w > 1.0 && h > 1.0) {
        return false;
    }
    let now = window.frame();
    let content = window.contentRectForFrameRect(now);
    // Already right — do not touch it. A `setFrame` during a tiler's own
    // placement is the fight this whole module exists to avoid.
    if (content.size.width - w).abs() < 0.5 && (content.size.height - h).abs() < 0.5 {
        return false;
    }
    // The window's TOP edge stays put, which is what a title bar appearing or
    // disappearing looks like to a person: the picture does not jump.
    let top = now.origin.y + now.size.height;
    let wanted_content = NSRect::new(
        NSPoint::new(content.origin.x, content.origin.y),
        NSSize::new(w, h),
    );
    let mut want = window.frameRectForContentRect(wanted_content);
    want.origin.y = top - want.size.height;
    // `want` is a finite rect derived from the window's own geometry.
    window.setFrame_display(want, true);
    true
}

// ───────────────────────────────────────────────────────────────────────────
// The save panel
// ───────────────────────────────────────────────────────────────────────────

/// **What is about to be written under the typed name**, so the panel can
/// refuse a name that is already taken. The standard save panel's "Replace?"
/// was this question; the answer here is never yes, because nothing this
/// app saves through a panel is something it should write over blind — a
/// project folder holds takes, a kit holds samples.
#[derive(Debug, Clone, Copy)]
pub enum Taken {
    /// A FOLDER named for the typed name — a project. `strip` is the list
    /// of extensions a hand may have typed out of habit and the caller will
    /// remove (`.tangent`), so `Bossa.tangent` and `Bossa` collide alike.
    Folder {
        noun: &'static str,
        strip: &'static [&'static str],
    },
    /// A file `<name>.<ext>`, the extension appended by the caller when the
    /// hand did not type it.
    File { ext: &'static str, noun: &'static str },
    /// Nothing to refuse: the caller honours the name alone and overwrites
    /// on purpose (a template).
    Never,
}

impl Taken {
    /// Why `dir/<name>` cannot be written, said to the user; `None` when it
    /// can. `name` is already [`clean`].
    fn problem(self, dir: &std::path::Path, name: &str) -> Option<String> {
        match self {
            Taken::Never => None,
            Taken::Folder { noun, strip } => {
                let stem = strip
                    .iter()
                    .find_map(|ext| {
                        name.strip_suffix(&format!(".{ext}")).filter(|s| !s.is_empty())
                    })
                    .unwrap_or(name);
                dir.join(stem).exists().then(|| {
                    format!(
                        "A {noun} called \u{201c}{stem}\u{201d} is already here. \
                         Choose another name, or another folder."
                    )
                })
            }
            Taken::File { ext, noun } => {
                let file = if std::path::Path::new(name)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
                {
                    name.to_owned()
                } else {
                    format!("{name}.{ext}")
                };
                dir.join(&file).exists().then(|| {
                    format!(
                        "A {noun} called \u{201c}{file}\u{201d} is already here. \
                         Choose another name, or another folder."
                    )
                })
            }
        }
    }
}

/// A typed name as a file name: no control characters, no path separators,
/// no leading or trailing space — the same cleaning `rename_project` gives
/// the Project window's field, so a name is one thing everywhere.
fn clean(typed: &str) -> String {
    typed
        .chars()
        .filter(|c| !c.is_control() && *c != '/' && *c != ':')
        .collect::<String>()
        .trim()
        .to_owned()
}

/// What a save panel is asked for. See [`save_panel`].
pub struct SaveAsk<'a> {
    /// The line above the browser: "Save the project", "Save Kit".
    pub title: &'a str,
    /// What the name field opens with.
    pub suggested: &'a str,
    /// The folder the panel opens on. `panel_start` makes it exist.
    pub start: &'a std::path::Path,
    /// What the caller will write under the name, for the refusal.
    pub taken: Taken,
}

struct CheckIvars {
    field: objc2::rc::Retained<NSTextField>,
    taken: Taken,
}

define_class!(
    // SAFETY:
    // - NSObject has no subclassing requirements.
    // - The class does not implement `Drop`.
    #[unsafe(super(NSObject))]
    // Main-thread-only because `NSOpenSavePanelDelegate` requires it, and
    // the panel only ever calls it from the thread it runs on.
    #[thread_kind = MainThreadOnly]
    // No fixed `#[name]`, for the reason tangent-record's camera delegate
    // gives: this crate can be loaded twice into one process.
    #[ivars = CheckIvars]
    struct SaveCheck;

    unsafe impl NSObjectProtocol for SaveCheck {}

    unsafe impl NSOpenSavePanelDelegate for SaveCheck {
        // The raw shape of an `error:` method — `BOOL` back, `NSError **`
        // out — because `define_class!` in this objc2 has no `error:_`
        // sugar for a protocol method the way `extern_methods!` does.
        #[unsafe(method(panel:validateURL:error:))]
        fn validate(
            &self,
            _sender: &AnyObject,
            url: &NSURL,
            error: *mut *mut NSError,
        ) -> Bool {
            match self.refusal(url) {
                None => Bool::YES,
                Some(text) => {
                    if !error.is_null() {
                        // Autoreleased, as the convention wants: the caller
                        // owns nothing it did not retain.
                        let err = refusal(&text);
                        // SAFETY: `error` is the out-pointer AppKit hands a
                        // validate method, checked non-null above.
                        unsafe { *error = objc2::rc::Retained::autorelease_return(err) };
                    }
                    Bool::NO
                }
            }
        }
    }
);

impl SaveCheck {
    fn new(mtm: MainThreadMarker, ivars: CheckIvars) -> objc2::rc::Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: `init` on a freshly allocated NSObject subclass whose ivars
        // have been set, which is exactly the initialiser contract.
        unsafe { msg_send![super(this), init] }
    }

    /// Why the Save button must not go through, or `None`.
    fn refusal(&self, folder: &NSURL) -> Option<String> {
        let iv = self.ivars();
        let name = clean(&iv.field.stringValue().to_string());
        if name.is_empty() {
            return Some("Type a name to save under.".to_owned());
        }
        let dir = std::path::PathBuf::from(folder.path()?.to_string());
        iv.taken.problem(&dir, &name)
    }
}

/// An `NSError` the panel shows as a sheet and stays open behind.
fn refusal(text: &str) -> objc2::rc::Retained<NSError> {
    let message = NSString::from_str(text);
    let value: &AnyObject = &message;
    // SAFETY: a `static` from AppKit, read only.
    let key: &NSString = unsafe { NSLocalizedDescriptionKey };
    let info = NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[value]);
    // SAFETY: the dictionary is keyed by the string constants the method
    // documents, and the domain is this app's own.
    unsafe {
        NSError::errorWithDomain_code_userInfo(
            &NSString::from_str("org.codeberg.ganten1998.tangent"),
            1,
            Some(&info),
        )
    }
}

/// **Where to save, asked with an OPEN panel.** `Some(folder/name)` when the
/// hand pressed Save; `None` on Cancel.
///
/// **Why not `NSSavePanel`.** On the owner's machine the save panel refuses
/// any folder under `~/Documents` — the app's whole media root — and opens
/// at home instead, silently. Measured on 2026-09-05 with the programs in
/// `tools/panelprobe`, photographing the panel rather than trusting its
/// `directoryURL`, which reads back whatever was last set while the panel
/// shows something else:
///
/// * `~/Documents`, `~/Desktop`, `~/Music`, a folder under Desktop, under
///   Downloads, under Music: all shown as asked;
/// * a folder under `~/Documents`, new or old, with the folder at 700 or
///   755, given as a path, a `..` path, a firmlink path, a file-reference
///   URL or a symlink from elsewhere: home, every time, with the delegate
///   reporting the move at 280 ms;
/// * saying the directory again — 30 ms on, 1 s on, 2 s on — changes the
///   property and not the panel;
/// * and `NSOpenPanel` in choose-a-folder mode, on the very same folder,
///   opens IN it, listing the projects.
///
/// Neither TCC (the app holds the Documents grant, requirement matching)
/// nor iCloud (Desktop & Documents is not relocating the folder) explains
/// it, and nothing in the unified log names it. The open panels this app
/// already raises — Open Project, Load Kit — have never misbehaved, which is
/// the owner's own report. So the save panel is one of those: a folder
/// chooser with a "Save As" field in its accessory view, "Save" on the
/// button, and a delegate that refuses an empty name or one that is taken
/// (the standard panel's "Replace?", answered no — see [`Taken`]). The
/// answer is `<chosen folder>/<typed name>`, the shape the callers already
/// expect from `rfd`'s save panel, extension handling included.
///
/// Run as a sheet on the main window and then `runModal`, exactly the pair
/// `rfd` uses for the pickers that work.
pub fn save_panel(frame: &eframe::Frame, ask: &SaveAsk<'_>) -> Option<std::path::PathBuf> {
    let mtm = MainThreadMarker::new()?;
    let parent = resolve(frame);
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setCanCreateDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&NSString::from_str("Save")));
    panel.setMessage(Some(&NSString::from_str(ask.title)));
    if let Some(start) = ask.start.to_str() {
        let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(start), true);
        panel.setDirectoryURL(Some(&url));
    }
    // The name field, in the accessory view, disclosed from the start: an
    // open panel has no name field of its own.
    let accessory = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(480.0, 40.0)),
    );
    let label = NSTextField::labelWithString(&NSString::from_str("Save As:"), mtm);
    label.setFrameOrigin(NSPoint::new(10.0, 10.0));
    label.setFrameSize(NSSize::new(70.0, 22.0));
    let field = NSTextField::initWithFrame(
        NSTextField::alloc(mtm),
        NSRect::new(NSPoint::new(85.0, 8.0), NSSize::new(380.0, 24.0)),
    );
    field.setStringValue(&NSString::from_str(ask.suggested));
    field.setEditable(true);
    field.setBezeled(true);
    accessory.addSubview(&label);
    accessory.addSubview(&field);
    panel.setAccessoryView(Some(&accessory));
    panel.setAccessoryViewDisclosed(true);
    let check = SaveCheck::new(
        mtm,
        CheckIvars {
            field: field.clone(),
            taken: ask.taken,
        },
    );
    // SAFETY: a delegate of the protocol the panel asks for, kept alive
    // (`check`) for as long as the panel runs, and taken off again below.
    unsafe { panel.setDelegate(Some(ProtocolObject::from_ref(&*check))) };
    let response: NSModalResponse = match parent {
        Some(window) => {
            let done = block2::StackBlock::new(|_: NSModalResponse| {});
            panel.beginSheetModalForWindow_completionHandler(&window, &done);
            // The name selected for typing over, as the save panel does.
            let _ = panel.makeFirstResponder(Some(&field));
            panel.runModal()
        }
        None => panel.runModal(),
    };
    // SAFETY: as above; the panel outlives nothing here, but a weak
    // delegate is still tidier taken off than left dangling.
    unsafe { panel.setDelegate(None) };
    if response != NSModalResponseOK {
        return None;
    }
    let folder = std::path::PathBuf::from(panel.URL()?.path()?.to_string());
    let name = clean(&field.stringValue().to_string());
    if name.is_empty() {
        return None;
    }
    Some(folder.join(name))
}

#[cfg(test)]
mod save_panel_tests {
    use super::{clean, Taken};

    fn scratch(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "tangent-save-panel-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("scratch");
        root
    }

    /// **A name that is taken is refused with the reason, and one that is
    /// free goes through** — for a project folder, with or without the
    /// extension a hand types out of habit, and for a file with its
    /// extension appended or already there.
    #[test]
    fn a_taken_name_is_refused_and_a_free_one_is_not() {
        let root = scratch("taken");
        std::fs::create_dir_all(root.join("Bossa")).expect("a project");
        std::fs::write(root.join("Room.kit"), b"kit").expect("a kit");
        let project = Taken::Folder {
            noun: "project",
            strip: &["tangent", "tan"],
        };
        assert!(project.problem(&root, "Bossa").is_some_and(|m| m.contains("Bossa")));
        assert!(project.problem(&root, "Bossa.tangent").is_some(), "the typed extension hid the folder");
        assert!(project.problem(&root, "Nocturne").is_none());
        let kit = Taken::File {
            ext: "kit",
            noun: "kit",
        };
        assert!(kit.problem(&root, "Room").is_some_and(|m| m.contains("Room.kit")));
        assert!(kit.problem(&root, "Room.kit").is_some());
        assert!(kit.problem(&root, "room.KIT").is_some(), "the extension is not case-blind");
        assert!(kit.problem(&root, "Hall").is_none());
        assert!(Taken::Never.problem(&root, "Bossa").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_typed_name_is_cleaned_the_way_the_project_window_cleans_one() {
        assert_eq!(clean("  My Song  "), "My Song");
        assert_eq!(clean("a/b:c\u{7}"), "abc");
        assert_eq!(clean("   "), "");
    }
}

/// **Tell macOS this process is doing work that cannot be scheduled late**,
/// from the moment an engine opens to the moment it closes.
///
/// With no declared activity the system is free to apply App Nap to the
/// process: priority reduction, TIMER THROTTLING and I/O throttling, per
/// Apple's own Energy Efficiency Guide, and to coalesce its timers with
/// everybody else's. The CoreAudio IO thread is real-time and safe from
/// that, but nothing else here is: the take writer and the capture ring's
/// drain both poll on a four-millisecond loop (`record::POLL`), and a
/// coalesced four-millisecond timer is a ring that overruns.
///
/// **A precaution, and not the mending of a fault.** No case of App Nap has
/// been seen in this app. `TANGENT_ACTIVITY=0` turns it off, for a machine
/// where it has to be told from something else:
///
/// ```text
/// TANGENT_ACTIVITY=0 /Applications/Tangent.app/Contents/MacOS/tangent
/// ```
///
/// **It does not keep the Mac awake by itself**, and the Mac does not go to
/// sleep under an engine either: `coreaudiod` keeps it awake for whoever has a
/// device open. `pmset -g assertions` lists that, and nothing under the reason
/// given here.
///
/// Called on the main thread with whether there is an engine now: by
/// `start_engine` as it seats one and by `retire_engine` as it drops one.
/// Asked twice for the same thing, it does nothing the second time.
pub fn hold_latency_critical(engine: bool) {
    let wanted = engine && held_by_default(std::env::var("TANGENT_ACTIVITY").ok().as_deref());
    LATENCY_HOLD.with_borrow_mut(|held| {
        if wanted && held.is_none() {
            *held = Some(LatencyHold::begin());
            log::info!(
                "an engine is open: told macOS this process is latency-critical (no App Nap, no \
                 timer coalescing). This does not keep the Mac awake by itself"
            );
        } else if !wanted && held.take().is_some() {
            log::info!("the engine is closed: macOS may treat this process as any other again");
        }
    });
}

/// `TANGENT_ACTIVITY=0` is the off switch, and nothing else is.
fn held_by_default(said: Option<&str>) -> bool {
    said.map(str::trim) != Some("0")
}

/// What is declared: `NSActivityUserInitiatedAllowingIdleSystemSleep` with
/// `NSActivityLatencyCritical`.
///
/// **The bit that must not be in it is `NSActivityIdleSystemSleepDisabled`**,
/// which would keep the Mac awake for as long as Tangent is open. It is bit
/// 20, so it lies INSIDE the low three bytes `NSActivityUserInitiated` is
/// written with, and has to be taken out of them. This used to be the three
/// bytes whole, on the belief that the bit was somewhere above.
const LATENCY_ACTIVITY: u64 = {
    const USER_INITIATED: u64 = 0x00FF_FFFF;
    const IDLE_SYSTEM_SLEEP_DISABLED: u64 = 1 << 20;
    const LATENCY_CRITICAL: u64 = 0xFF_0000_0000;
    (USER_INITIATED & !IDLE_SYSTEM_SLEEP_DISABLED) | LATENCY_CRITICAL
};

/// The activity, for as long as this lives.
struct LatencyHold {
    token: objc2::rc::Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl LatencyHold {
    fn begin() -> Self {
        use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
        let reason = NSString::from_str("Tangent is running an audio engine");
        let token = NSProcessInfo::processInfo()
            .beginActivityWithOptions_reason(NSActivityOptions(LATENCY_ACTIVITY), &reason);
        Self { token }
    }
}

impl Drop for LatencyHold {
    fn drop(&mut self) {
        // SAFETY: the token is the one `beginActivityWithOptions` handed out,
        // and it is ended here and nowhere else.
        unsafe { objc2_foundation::NSProcessInfo::processInfo().endActivity(&self.token) };
    }
}

thread_local! {
    /// The one hold there is, on the main thread with the engine.
    static LATENCY_HOLD: std::cell::RefCell<Option<LatencyHold>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
mod latency_tests {
    use super::*;

    fn held() -> bool {
        LATENCY_HOLD.with_borrow(Option::is_some)
    }

    /// **The token exists exactly while an engine does**, however often either
    /// is said, and only `TANGENT_ACTIVITY=0` keeps it from existing. With the
    /// closing call made to do nothing, the third line fails.
    #[test]
    fn the_hold_is_there_while_an_engine_is() {
        if std::env::var_os("TANGENT_ACTIVITY").is_some() {
            return;
        }
        assert!(!held(), "held before there was an engine");
        for (engine, times) in [(true, 2), (false, 2), (true, 1), (false, 1)] {
            for _ in 0..times {
                hold_latency_critical(engine);
                assert_eq!(held(), engine);
            }
        }
        for (said, on) in [(None, true), (Some("1"), true), (Some(""), true), (Some("0"), false), (Some(" 0 "), false)] {
            assert_eq!(held_by_default(said), on, "TANGENT_ACTIVITY={said:?}");
        }
    }

    /// **The hold itself does not keep the Mac awake.** Bit 20 would, and bit
    /// 40 does the same for the display (`NSProcessInfo.h`). The three low
    /// bytes taken whole carry the first.
    #[test]
    fn the_hold_does_not_keep_the_mac_awake() {
        assert_eq!(LATENCY_ACTIVITY & ((1 << 20) | (1 << 40)), 0, "it keeps the Mac awake");
        assert_eq!(LATENCY_ACTIVITY & 0xFF_0000_0000, 0xFF_0000_0000, "it is not latency-critical");
    }

    /// **The two calls sit where an engine is seated and where one is
    /// dropped**, the one place there is for each. A source scan: both are in
    /// methods of an app that cannot be built in a test.
    #[test]
    fn the_hold_opens_and_closes_with_the_engine() {
        let whole = include_str!("desktop.rs").replace("\r\n", "\n");
        let src = &whole[..whole.find("\nmod tests {").expect("the tests module")];
        for (engine, held) in [("self.recorder.engine = Some(e);", "true"), ("self.recorder.engine = None;", "false")] {
            let call = format!(
                "\n{engine}\n#[cfg(target_os = \"macos\")]\ncrate::macwin::hold_latency_critical({held});\n"
            );
            let flat: String = src.lines().map(|l| format!("{}\n", l.trim_start())).collect();
            assert_eq!(flat.matches(&format!("\n{engine}\n")).count(), 1, "`{engine}` is not in one place");
            assert_eq!(flat.matches(&call).count(), 1, "the latency hold does not follow `{engine}`");
        }
        assert_eq!(src.matches("hold_latency_critical(").count(), 2, "it is called from somewhere else as well");
    }
}

// ───────────────────────────────────────────────────────────────────────────
// The other road out of the app
// ───────────────────────────────────────────────────────────────────────────

/// A termination AppKit has asked for and the frame has not yet turned into
/// an ordinary window close.
///
/// An atomic rather than a `Cell`, because the two halves are written by
/// AppKit and read by the frame; both are the main thread today and a flag
/// that went missing if that ever stopped being true would go missing in the
/// direction of quitting without asking.
static TERMINATION_ASKED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// The context to wake when it has been.
///
/// **Without this the fix does nothing on an idle window.** Cmd+Q is eaten by
/// `-[NSMenu performKeyEquivalent:]` before winit sees a key at all, so no
/// window event arrives, no repaint is requested, and an app resting between
/// frames (see `host_frame_due`) would sit on the flag until the owner moved
/// the mouse. The hook asks for the frame that drains it.
static WAKE: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

thread_local! {
    /// Whether the class patch has been attempted, and what it answered.
    static QUIT_HOOKED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// **Has something asked this process to terminate?** Taken once, like
/// `TangentApp::take_quit_now`.
///
/// Installs the hook on the first call — which is the first frame, and the
/// earliest reachable moment: winit's application delegate does not exist
/// until `EventLoop::new`, which is inside `run_native`.
pub fn quit_requested(ctx: &egui::Context) -> bool {
    install_quit_hook(ctx);
    TERMINATION_ASKED.swap(false, Ordering::AcqRel)
}

/// Add `applicationShouldTerminate:` to winit's application delegate, once.
///
/// # Why this hook and not a swizzle of `-[NSApplication terminate:]`
///
/// Both are reachable and both would catch Cmd+Q. `applicationShouldTerminate:`
/// wins on three counts:
///
/// * It is the extension point AppKit *documents* for exactly this question,
///   and the only one with a documented way to answer "no"
///   (`NSTerminateCancel`). `terminate:` is documented as never returning, so
///   a swizzle of it has to not-call-super and leave AppKit's own teardown
///   bookkeeping in a state nothing describes.
/// * winit's `WinitApplicationDelegate` implements `applicationDidFinishLaunching:`
///   and `applicationWillTerminate:` and nothing else, so the selector can be
///   ADDED to the class — no swizzling, nothing displaced. This is the same
///   move, for the same reason, as `install` above; read its comment.
/// * `terminate:` is a method on `NSApplication`, a class this process shares
///   with every plugin bundle loaded into it. The delegate class is ours to
///   patch in a way a system class is not.
///
/// It is also the wider net: the Quit menu item, Cmd+Q, the Dock's Quit, an
/// AppleScript `quit`, and Log Out / Restart / Shut Down all arrive here.
/// Answering `TerminateCancel` to a log-out is the same thing every document
/// app on the machine does when it has a question to ask first — macOS says
/// "Tangent cancelled logout" and the owner answers the prompt.
///
/// Answers whether the hook is live. A `false` here means Cmd+Q still takes
/// the road through `exit()`, which is worth saying out loud.
fn install_quit_hook(ctx: &egui::Context) -> bool {
    if let Some(done) = QUIT_HOOKED.with(std::cell::Cell::get) {
        return done;
    }
    // Stored before the patch, so the callback can never fire against an
    // empty slot.
    let _ = WAKE.set(ctx.clone());
    let ok = (|| {
        let mtm = MainThreadMarker::new()?;
        let app = NSApplication::sharedApplication(mtm);
        let delegate = app.delegate()?;
        let raw: *const AnyObject = objc2::rc::Retained::as_ptr(&delegate).cast();
        // SAFETY: a live delegate object; `class` reads its isa pointer.
        let cls: &AnyClass = unsafe { (*raw).class() };
        // **Refuse anything that is not the class we studied.** A future winit
        // that renames its delegate, or answers this selector itself, must not
        // be patched blind — its answer would be the one that counted, and
        // ours would be silently dead.
        if cls.name().to_str().ok()? != "WinitApplicationDelegate" {
            return None;
        }
        // SAFETY: `should_terminate` has exactly the signature the encoding
        // describes — `NSUInteger` return, `id` self, `SEL` _cmd, `id` sender
        // — and `Imp` is `extern "C-unwind"`.
        let added = unsafe {
            objc2::ffi::class_addMethod(
                (cls as *const AnyClass).cast_mut().cast(),
                sel!(applicationShouldTerminate:),
                std::mem::transmute::<
                    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize,
                    unsafe extern "C-unwind" fn(),
                >(should_terminate),
                c"Q@:@".as_ptr(),
            )
        };
        if !added.as_bool() {
            return None;
        }
        // AppKit asks a delegate once, when it is SET, which of these methods
        // it responds to, and winit set this one long before the class grew
        // the selector. Re-setting the same object rebuilds that cache.
        // Harmless: winit's `EventLoop` holds the strong reference and the
        // property is weak.
        app.setDelegate(Some(&delegate));
        Some(())
    })()
    .is_some();
    QUIT_HOOKED.with(|h| h.set(Some(ok)));
    if !ok {
        eprintln!(
            "could not hook applicationShouldTerminate:, so Cmd+Q will not ask \
             about unsaved work and will quit through exit(), which is the \
             road a loaded plugin's static destructors can crash on"
        );
    }
    ok
}

/// **The hook. Always says no, and asks for a frame instead.**
///
/// Saying no is the entire point: `NSTerminateNow` hands the process straight
/// back to `-[NSApplication terminate:]`, which calls `exit()` — and `exit()`
/// is the detonator this app already went to the trouble of avoiding once.
/// See the block at the end of `main`.
///
/// # Safety
///
/// Runs on the main thread from AppKit's menu dispatch. A Rust panic unwinding
/// across the Objective-C boundary is undefined behaviour, so the one call
/// here that could panic — egui's context lock — is caught. The flag is set
/// before it either way: waking the app is an optimisation on top of the
/// answer, never the answer itself.
unsafe extern "C-unwind" fn should_terminate(
    _this: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> usize {
    TERMINATION_ASKED.store(true, Ordering::Release);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(ctx) = WAKE.get() {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }));
    objc2_app_kit::NSApplicationTerminateReply::TerminateCancel.0
}

#[cfg(test)]
mod quit_tests {
    use super::{should_terminate, Ordering, TERMINATION_ASKED};
    use objc2::runtime::{AnyClass, AnyObject, NSObject};
    use objc2::{msg_send, sel, ClassType};

    /// **The answer is always "no", and the request is never dropped.**
    ///
    /// A real dispatch and not a direct call: the whole patch rests on
    /// `class_addMethod` accepting this exact function pointer under this
    /// exact type encoding and the Objective-C runtime then calling it with
    /// the ABI the encoding promised. So the test builds a throwaway class,
    /// patches it the way `install_quit_hook` patches winit's delegate, and
    /// sends it the message the menu sends — the one thing about this hook
    /// that can be checked without an `NSApplication` and a Kontakt.
    ///
    /// `NSTerminateNow` here would be the whole fault back: it hands the
    /// process to `-[NSApplication terminate:]`, which calls `exit()`, which
    /// runs the loaded plugins' static destructors.
    #[test]
    fn a_termination_request_is_refused_and_recorded() {
        // A name per process, because a class pair cannot be registered twice
        // and the test binary may be run more than once against one machine.
        let name = std::ffi::CString::new(format!("TangentQuitProbe{}", std::process::id()))
            .expect("a class name");
        // SAFETY: a fresh name under NSObject, registered before any use, and
        // never disposed — the runtime owns it for the life of the process.
        let cls = unsafe {
            objc2::ffi::objc_allocateClassPair(NSObject::class(), name.as_ptr(), 0)
        };
        assert!(!cls.is_null(), "could not allocate the probe class");
        // The same transmute and the same encoding as `install_quit_hook`.
        // If either is wrong, this is where it shows.
        let added = unsafe {
            objc2::ffi::class_addMethod(
                cls,
                sel!(applicationShouldTerminate:),
                std::mem::transmute::<
                    unsafe extern "C-unwind" fn(*mut AnyObject, objc2::runtime::Sel, *mut AnyObject) -> usize,
                    unsafe extern "C-unwind" fn(),
                >(should_terminate),
                c"Q@:@".as_ptr(),
            )
        };
        assert!(added.as_bool(), "class_addMethod refused the hook");
        unsafe { objc2::ffi::objc_registerClassPair(cls) };

        // Nothing owed before the message.
        TERMINATION_ASKED.store(false, Ordering::Release);
        // SAFETY: the class is registered; `new` on an NSObject subclass with
        // no ivars, then one message it now answers.
        let reply: usize = unsafe {
            let cls: &AnyClass = &*cls;
            let obj: *mut AnyObject = msg_send![cls, new];
            let reply: usize =
                msg_send![&*obj, applicationShouldTerminate: std::ptr::null_mut::<AnyObject>()];
            let () = msg_send![&*obj, release];
            reply
        };
        assert_eq!(
            reply,
            objc2_app_kit::NSApplicationTerminateReply::TerminateCancel.0,
            "the hook let AppKit terminate the process, which is the crash"
        );
        assert!(
            TERMINATION_ASKED.swap(false, Ordering::AcqRel),
            "the hook refused the quit and then forgot it was asked, so Cmd+Q \
             would do nothing at all"
        );
    }
}
