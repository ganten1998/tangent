//! **How much a helper thread matters, said by the thread itself.**
//!
//! A thread that says nothing runs at the default importance, beside the
//! window and above every program in the background. Tangent's helpers said
//! nothing: a project's decodes, Melody's listening and an encoder all asked
//! for the same cores, on the same terms, as the work somebody was waiting
//! for. Here each one is started with a [`Class`].
//!
//! macOS only. Elsewhere a class is written down and changes nothing.
//!
//! **Not for the threads that make or time the sound.** The audio callbacks,
//! the lane pool, MIDI and the watches on the device keep the terms they were
//! built on. `every_thread_says_how_much_it_matters` lists them, and fails on
//! a thread nobody decided about.

use std::ffi::OsStr;
use std::process::Command;
use std::thread::JoinHandle;

/// What a helper thread's work is worth to somebody at the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Somebody asked for it and is waiting to hear or see it.
    UserInitiated,
    /// It has to be done and nobody is watching: it may take the slower cores
    /// and give way to everything else.
    Utility,
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Class;
    use std::ffi::{c_int, c_uint};

    // `sys/qos.h`.
    const USER_INITIATED: c_uint = 0x19;
    const UTILITY: c_uint = 0x11;

    extern "C" {
        fn pthread_set_qos_class_self_np(class: c_uint, relative: c_int) -> c_int;
        fn qos_class_self() -> c_uint;
    }

    pub fn set(class: Class) -> bool {
        let raw = match class {
            Class::UserInitiated => USER_INITIATED,
            Class::Utility => UTILITY,
        };
        // SAFETY: both take and answer plain numbers, and speak of the calling
        // thread alone.
        unsafe { pthread_set_qos_class_self_np(raw, 0) == 0 }
    }

    pub fn own() -> Option<Class> {
        // SAFETY: as above.
        match unsafe { qos_class_self() } {
            USER_INITIATED => Some(Class::UserInitiated),
            UTILITY => Some(Class::Utility),
            _ => None,
        }
    }
}

/// Start a named thread of this class.
pub fn spawn<T: Send + 'static>(
    name: impl Into<String>,
    class: Class,
    work: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<JoinHandle<T>> {
    std::thread::Builder::new().name(name.into()).spawn(move || {
        set_class(class);
        work()
    })
}

/// **Another hand for the calling thread's own work**: a scoped thread of the
/// class the caller has. A new thread starts at the default whoever starts
/// it, so a quiet worker that spread its work over the machine did most of it
/// loudly.
pub fn beside<'scope, 'env>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    work: impl FnOnce() + Send + 'scope,
) {
    let class = own_class();
    scope.spawn(move || {
        if let Some(class) = class {
            set_class(class);
        }
        work();
    });
}

/// **Give the calling thread this class**, for a worker whose jobs differ.
/// Answers whether it took: a thread with a real-time policy refuses, and a
/// helper that cannot be reclassed still does its work.
pub fn set_class(class: Class) -> bool {
    #[cfg(target_os = "macos")]
    {
        mac::set(class)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = class;
        false
    }
}

/// The calling thread's class, or `None` for one that was never given one of
/// these: the window's own, and every thread off macOS.
pub fn own_class() -> Option<Class> {
    #[cfg(target_os = "macos")]
    {
        mac::own()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// **A child process that matters as much as the thread starting it.**
///
/// macOS does not hand a thread's class on to a child: a converter started by
/// a utility thread ran at the default importance, which left the thread
/// quiet and its work loud. So a utility thread's child is started through
/// the system's own `taskpolicy`, which becomes the program (same process,
/// same pipes, same exit code) with a ceiling on it. There is no such road
/// upwards, so any other thread's child starts as it always did.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(target_os = "macos")]
    if own_class() == Some(Class::Utility) && std::path::Path::new(TASKPOLICY).exists() {
        let mut cmd = crate::proc::command(TASKPOLICY);
        cmd.args(["-c", "utility"]).arg(program);
        return cmd;
    }
    crate::proc::command(program)
}

#[cfg(target_os = "macos")]
const TASKPOLICY: &str = "/usr/sbin/taskpolicy";

#[cfg(test)]
mod tests {
    use super::*;

    /// **A thread has the class it was started with**, asked of the system
    /// from inside it, and can change it between jobs. A thread nobody
    /// classed has none. Without the call in `spawn` the first answer is
    /// `None`.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_thread_is_what_it_was_started_as() {
        for class in [Class::Utility, Class::UserInitiated] {
            let other = if class == Class::Utility { Class::UserInitiated } else { Class::Utility };
            let seen = spawn("classed", class, move || {
                let first = own_class();
                (first, set_class(other), own_class(), std::thread::current().name().map(str::to_owned))
            });
            let seen = seen.expect("a thread").join().expect("its answer");
            assert_eq!(seen, (Some(class), true, Some(other), Some("classed".to_owned())));
        }
        assert_eq!(std::thread::spawn(own_class).join().expect("its answer"), None);
    }

    /// **A second hand matters as much as the first**, and one lent by a
    /// thread nobody classed is of no class either. Without the class handed
    /// on, all of them read `None`.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_hand_beside_a_thread_is_of_its_class() {
        let beside_one = || {
            let seen = std::sync::Mutex::new(Some(Class::Utility));
            std::thread::scope(|s| beside(s, || *seen.lock().expect("the answer") = own_class()));
            seen.into_inner().expect("the answer")
        };
        for class in [Class::Utility, Class::UserInitiated] {
            assert_eq!(spawn("lends one", class, beside_one).expect("a thread").join().expect("its answer"), Some(class));
        }
        assert_eq!(std::thread::spawn(beside_one).join().expect("its answer"), None);
    }

    /// **A utility thread's child runs under the same ceiling**, and any
    /// other thread's is started as before. Read off the command, and then
    /// off the child itself: it is the program and not a wrapper around it,
    /// so its output, its pid and its exit code are its own.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_quiet_threads_child_is_quiet() {
        let made = |class| {
            let ask = move || {
                let mut cmd = command("/bin/sh");
                let program = cmd.get_program().to_string_lossy().into_owned();
                let child = cmd.args(["-c", "echo $$; exit 7"]).stdout(std::process::Stdio::piped()).spawn().expect("a shell");
                let pid = child.id();
                let out = child.wait_with_output().expect("its end");
                (program, String::from_utf8_lossy(&out.stdout).trim() == pid.to_string(), out.status.code())
            };
            spawn("starts one", class, ask).expect("a thread").join().expect("its answer")
        };
        assert_eq!(made(Class::Utility), (TASKPOLICY.to_owned(), true, Some(7)));
        assert_eq!(made(Class::UserInitiated), ("/bin/sh".to_owned(), true, Some(7)));
    }

    /// The threads that are started without a class, and why each may be.
    /// `(file, what its own lines say, why)`.
    const BARE: [(&str, &str, &str); 10] = [
        ("tangent-record/src/background.rs", "name(name.into())", "`spawn` itself"),
        ("tangent-record/src/reastream.rs", "reastream-send", "audio on its way out, on time or not at all"),
        ("tangent-record/src/audio.rs", "graph-dropouts", "Linux only, where a class changes nothing"),
        ("tangent-record/src/camera/linux.rs", "camera", "a camera's pictures, off macOS"),
        ("tangent-record/src/camera/windows.rs", "camera", "a camera's pictures, off macOS"),
        ("tangent/src/desktop.rs", "tangent-rate-watch", "watches the device the sound goes to"),
        ("tangent/src/desktop.rs", "audio-reprobe", "watches for the device the sound should go to"),
        ("tangent/src/rtwork.rs", "tangent-lane-", "the lane pool, which takes a real-time policy of its own"),
        ("tangent/src/umidi.rs", "tangent-umidi", "MIDI on its way in"),
        ("tangent-ui/src/melody_panel.rs", "melody drifts", "takes its class from the binary: this crate may not see `background`"),
    ];

    /// The threads that are started with one, and which: a class is a
    /// decision, so changing one is changing this.
    const CLASSED: [(&str, &str, Class); 6] = [
        ("tangent-record/src/encode/ffmpeg.rs", "tangent-encode", Class::Utility),
        ("tangent/src/desktop.rs", "tangent-decode-", Class::Utility),
        ("tangent/src/desktop.rs", "tangent-ir", Class::Utility),
        ("tangent/src/melody_host.rs", "melody-{n}", Class::Utility),
        ("tangent/src/record.rs", "tangent-writer", Class::UserInitiated),
        ("tangent/src/record.rs", "tangent-instrument-writer", Class::UserInitiated),
    ];

    /// **Every thread says how much it matters, or is on the list of those
    /// that need not.** A source scan of every crate's shipped code: a bare
    /// `thread::spawn` compiles, runs and competes with the window for the
    /// fast cores, and nobody sees it. A new one fails here until somebody
    /// has decided which class it is.
    #[test]
    fn every_thread_says_how_much_it_matters() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the workspace");
        let mut files = Vec::new();
        for krate in ["tangent", "tangent-ui", "tangent-record", "tangent-core", "tangent-host", "tangent-melody"] {
            rust_files(&root.join(krate).join("src"), &mut files);
        }
        assert!(files.len() > 100, "the scan found {} files, so it proves nothing", files.len());
        let mut bare: Vec<&(&str, &str, &str)> = BARE.iter().collect();
        let mut classed: Vec<_> = CLASSED.iter().collect();
        let mut undecided = Vec::new();
        for path in files {
            let name = path.strip_prefix(root).expect("under the root").to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(&path).expect("a source file");
            if is_a_test_module(root, &path) {
                continue;
            }
            let lines = shipped(&text);
            for (i, line) in lines.iter().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                // The name is on the same line or the next few, and the class
                // may be the line before's.
                let after = lines[i..lines.len().min(i + 6)].join("\n");
                let around = lines[i.saturating_sub(2)..=i].join("\n");
                let decided = if code.contains("thread::scope(") {
                    after.contains("background::beside(")
                } else if code.contains("thread::spawn(") || code.contains("thread::Builder::new()") {
                    let at = bare.iter().position(|(file, says, _)| *file == name && after.contains(says));
                    at.map(|at| bare.remove(at)).is_some()
                } else if code.contains("background::spawn(") {
                    let at = classed.iter().position(|(file, says, class)| {
                        *file == name && line.contains(says) && around.contains(&format!("Class::{class:?}"))
                    });
                    at.map(|at| classed.remove(at)).is_some()
                } else {
                    true
                };
                if !decided {
                    undecided.push(format!("{name}:{}: {}", i + 1, line.trim()));
                }
            }
        }
        assert!(
            undecided.is_empty(),
            "a thread is started and nobody has written down how much it matters. Start it with \
             `tangent_record::background::spawn` (a scoped one with `beside`) and list its class, or \
             list it with the reason it needs none:\n{}",
            undecided.join("\n")
        );
        assert!(bare.is_empty() && classed.is_empty(), "listed, and no longer there: {bare:?} {classed:?}");
    }

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("a source folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// A file's lines with its test modules' own left blank.
    fn shipped(text: &str) -> Vec<&str> {
        let mut lines: Vec<&str> = text.lines().collect();
        let mut i = 1;
        while i < lines.len() {
            if for_tests(lines[i - 1]) && lines[i].starts_with("mod ") && lines[i].ends_with('{') {
                while i < lines.len() && lines[i] != "}" {
                    lines[i] = "";
                    i += 1;
                }
            }
            i += 1;
        }
        lines
    }

    fn for_tests(attribute: &str) -> bool {
        ["#[cfg(test)]", "#[cfg(all(test,"].iter().any(|a| attribute.starts_with(a))
    }

    /// Whether whoever declares this file as a module does it for tests
    /// alone.
    fn is_a_test_module(root: &std::path::Path, path: &std::path::Path) -> bool {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let dir = path.parent().unwrap_or(root);
        let declares = format!("mod {stem};");
        [dir.join("main.rs"), dir.join("lib.rs"), dir.join("mod.rs"), dir.with_extension("rs")]
            .iter()
            .filter(|up| up.as_path() != path)
            .filter_map(|up| std::fs::read_to_string(up).ok())
            .any(|text| {
                let lines: Vec<&str> = text.lines().map(str::trim).collect();
                (1..lines.len()).any(|i| {
                    lines[i].trim_start_matches("pub(crate) ").trim_start_matches("pub ") == declares
                        && for_tests(lines[i - 1])
                })
            })
    }
}
