//! **How much a helper thread matters, said by the thread itself.**
//!
//! A thread that says nothing runs at the default importance, above every
//! program in the background, whatever its work is worth. Tangent's helpers
//! said nothing, so work somebody was waiting for and work done ahead for
//! nobody asked for the same cores on the same terms. Here a helper is started
//! with a [`Class`].
//!
//! **`Utility` is only for work nobody waits for.** On a busy Mac it is not a
//! little slower but many times: with the machine full, a project of twenty
//! files whose decodes were `Utility` took 16.8 s to read where it had taken
//! 0.8 s, and 2.3 s against 0.6 s on a less busy one. So what a person waits
//! for is `UserInitiated` or has no class at all.
//!
//! macOS only. Elsewhere a class is written down and changes nothing.
//!
//! **Not for the threads that make or time the sound.** The audio callbacks,
//! the lane pool, MIDI and the watches on the device keep the terms they were
//! built on. `every_thread_says_how_much_it_matters` lists them, and fails on
//! a thread nobody decided about.

use std::thread::JoinHandle;

/// What a helper thread's work is worth to somebody at the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Somebody asked for it and is waiting to hear or see it.
    UserInitiated,
    /// It has to be done and nobody is waiting: it may take the slower cores
    /// and give way to everything else, for as long as that lasts.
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
/// it, so a worker that spread its work over the machine did most of it at
/// another class than its own.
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

/// **Give the calling thread this class**, for one that is already running.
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
/// these: the window's own, a decode's, and every thread off macOS.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// **A thread has the class it was started with**, asked of the system
    /// from inside it, and can change it while it runs. A thread nobody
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

    /// The threads that are started without a class, and why each may be.
    /// `(file, what its own lines say, why)`.
    const BARE: [(&str, &str, &str); 11] = [
        ("tangent-record/src/background.rs", "name(name.into())", "`spawn` itself"),
        ("tangent-record/src/reastream.rs", "reastream-send", "audio on its way out, on time or not at all"),
        ("tangent-record/src/audio.rs", "graph-dropouts", "Linux only, where a class changes nothing"),
        ("tangent-record/src/camera/linux.rs", "camera", "a camera's pictures, off macOS"),
        ("tangent-record/src/camera/windows.rs", "camera", "a camera's pictures, off macOS"),
        ("tangent/src/desktop.rs", "tangent-decode-", "a project opening waits for these: see `DecodePool::hire`"),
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
        ("tangent/src/desktop.rs", "tangent-ir", Class::UserInitiated),
        ("tangent/src/melody_host.rs", "melody-{n}", Class::UserInitiated),
        ("tangent/src/melody_host/hold.rs", "melody-hold", Class::UserInitiated),
        ("tangent/src/record.rs", "tangent-writer", Class::UserInitiated),
        ("tangent/src/record.rs", "tangent-instrument-writer", Class::UserInitiated),
    ];

    /// The scan below passes a file of tests by, however it is declared, and no
    /// other.
    ///
    /// Undone (`is_pathed_for_tests` left out), the host's file of tests counts
    /// as shipped; with the look at the line above the path left out, nothing
    /// that is declared by a path does; with the folders left out, the players
    /// among the engine's tests count as shipped.
    #[test]
    fn a_file_of_tests_is_known_however_it_is_declared() {
        let dir = std::env::temp_dir().join(format!("tangent-scan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let put = |name: &str, text: &str| std::fs::write(dir.join(name), text).expect("a file");
        put("lib.rs", "#[cfg(test)]\nmod named;\nmod shipped;\n");
        put("one.rs", "#[cfg(test)]\n#[path = \"one_tests.rs\"]\nmod tests;\n#[path = \"odd.rs\"]\nmod odd;\n");
        // The same file for the tests of one and in the build of another.
        put("two.rs", "#[cfg(test)]\n#[path = \"both.rs\"]\nmod tests;\n");
        put("three.rs", "\n#[path = \"both.rs\"]\nmod both;\n");
        // A folder that hangs from tests written out in the file above it, and
        // one that hangs from what ships.
        put("four.rs", "#[cfg(test)]\nmod tests {\n    mod deep;\n}\nmod parts {\n    mod deep;\n}\n");
        for folder in ["four/tests", "four/parts"] {
            std::fs::create_dir_all(dir.join(folder)).expect("a folder");
            put(&format!("{folder}/deep.rs"), "fn f() { std::thread::spawn(|| ()); }\n");
        }
        for name in ["named.rs", "shipped.rs", "one_tests.rs", "odd.rs", "both.rs", "nobody.rs"] {
            put(name, "fn f() { std::thread::spawn(|| ()); }\n");
        }
        let known = |name: &str| is_a_test_module(&dir, &dir.join(name));
        let tests = ["named.rs", "one_tests.rs", "four/tests/deep.rs"].map(known);
        let shipped = ["shipped.rs", "odd.rs", "both.rs", "nobody.rs", "one.rs", "four/parts/deep.rs"].map(known);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((tests, shipped), ([true; 3], [false; 6]));
    }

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
    /// alone: by its name from the file above, by its path from one beside it,
    /// or by standing in the folder of a module that is there for tests.
    fn is_a_test_module(root: &std::path::Path, path: &std::path::Path) -> bool {
        let named = |path: &std::path::Path| is_named_for_tests(root, path);
        let folders = path.ancestors().skip(1).take_while(|dir| *dir != root);
        named(path) || is_pathed_for_tests(root, path) || folders.into_iter().any(named)
    }

    /// `#[cfg(test)]`, `#[path = "this.rs"]`, `mod tests;` in a file beside it,
    /// and nobody there who names the path without the first of them.
    fn is_pathed_for_tests(root: &std::path::Path, path: &std::path::Path) -> bool {
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let names = format!("#[path = \"{file}\"]");
        let mut beside = Vec::new();
        for up in std::fs::read_dir(path.parent().unwrap_or(root)).into_iter().flatten().flatten() {
            if up.path() != path && up.path().extension().is_some_and(|e| e == "rs") {
                beside.extend(std::fs::read_to_string(up.path()).ok());
            }
        }
        let mut said = beside.iter().flat_map(|text| {
            let lines: Vec<&str> = text.lines().map(str::trim).collect();
            let at = (0..lines.len()).filter(|i| lines[*i] == names);
            at.map(|i| i > 0 && for_tests(lines[i - 1])).collect::<Vec<_>>()
        });
        said.next().is_some_and(|first| first && said.all(|s| s))
    }

    fn is_named_for_tests(root: &std::path::Path, path: &std::path::Path) -> bool {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let dir = path.parent().unwrap_or(root);
        // In a file of its own, or written out where it is declared, which is
        // what a folder of tests hangs from.
        let declares = [format!("mod {stem};"), format!("mod {stem} {{")];
        [dir.join("main.rs"), dir.join("lib.rs"), dir.join("mod.rs"), dir.with_extension("rs")]
            .iter()
            .filter(|up| up.as_path() != path)
            .filter_map(|up| std::fs::read_to_string(up).ok())
            .any(|text| {
                let lines: Vec<&str> = text.lines().map(str::trim).collect();
                (1..lines.len()).any(|i| {
                    let line = lines[i].trim_start_matches("pub(crate) ").trim_start_matches("pub ");
                    declares.iter().any(|d| line == d) && for_tests(lines[i - 1])
                })
            })
    }
}
