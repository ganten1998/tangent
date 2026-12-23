//! **What a MIDI port is called here**, where the system's own name does not
//! last.
//!
//! A track and an assignment keep the name of the device they are for, and
//! find it by that name for ever after. On Linux the MIDI library puts the
//! port's address at the end of the name, `Keys:Keys MIDI 1 24:0`, and the
//! address goes by the order the devices were plugged in. So there the
//! address is left off, but for two ports that would have the same name
//! without it, and a name that was kept with an address is still the name of
//! its device ([`same_port`]).
//!
//! On every other system a name is what the system says and two names are the
//! same when they are equal. FreeBSD's are made in `tangent/src/umidi.rs`.
//!
//! The rules are plain functions of text, so they are tested everywhere. Only
//! whether they are asked for goes by the system.

/// Whether this system's names end in an address.
fn addressed() -> bool {
    #[cfg(test)]
    if AS_ON_LINUX.get() {
        return true;
    }
    cfg!(target_os = "linux")
}

#[cfg(test)]
thread_local! {
    static AS_ON_LINUX: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// For a test of the app as it is on Linux, on whatever it runs on: until
/// this is dropped, on this thread.
#[cfg(test)]
pub(crate) struct AsOnLinux(());

#[cfg(test)]
impl AsOnLinux {
    pub(crate) fn new() -> Self {
        AS_ON_LINUX.set(true);
        AsOnLinux(())
    }
}

#[cfg(test)]
impl Drop for AsOnLinux {
    fn drop(&mut self) {
        AS_ON_LINUX.set(false);
    }
}

/// The names a person sees and a file keeps, from all the names the system
/// gives, in the same order.
pub fn shown(raw: Vec<String>) -> Vec<String> {
    if addressed() {
        without_addresses(&raw)
    } else {
        raw
    }
}

/// **Whether two names are one device's.** An address counts only where both
/// have one: without it a name is any port's of that name. So a track keeps
/// its device when a second one like it is plugged in or taken away, and one
/// saved with an address finds the device at whatever address it has now.
pub fn same_port(a: &str, b: &str) -> bool {
    a == b || (addressed() && same_but_for_an_address(a, b))
}

/// Which of the ports a name that was kept means, by the names the system
/// gives.
pub fn find(wanted: &str, raw: Vec<String>) -> Option<usize> {
    let shown = shown(raw);
    let exactly = shown.iter().position(|n| n == wanted);
    exactly.or_else(|| shown.iter().position(|n| same_port(wanted, n)))
}

/// **The number of the sound card that has this port**, from the port's
/// address (`24:0`). The kernel gives each card four client numbers from 16
/// on, and the numbers from 128 on to programs.
pub fn card_at(address: &str) -> Option<u32> {
    let client: u32 = address.split_once(':')?.0.parse().ok()?;
    (16..128).contains(&client).then(|| (client - 16) / 4)
}

/// A name without the address at its end, or the name as it is.
///
/// One address and no more: what is before it is the device's own, digits and
/// colons and all.
fn bare(name: &str) -> &str {
    let number = |n: &str| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit());
    match name.rsplit_once(' ') {
        Some((rest, end)) if end.split_once(':').is_some_and(|(client, port)| number(client) && number(port)) => rest,
        _ => name,
    }
}

fn without_addresses(raw: &[String]) -> Vec<String> {
    let alone = |name: &str| raw.iter().filter(|r| bare(r) == name).count() == 1 && raw.iter().all(|r| r != name);
    raw.iter().map(|r| if alone(bare(r)) { bare(r) } else { r }.to_owned()).collect()
}

fn same_but_for_an_address(a: &str, b: &str) -> bool {
    a == b || bare(a) == b || a == bare(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| (*n).to_owned()).collect()
    }

    /// The names as the library writes them, `client:port client:port`, the
    /// second pair in numbers.
    ///
    /// Bites: with the names passed on as they are, each still had its address.
    #[test]
    fn the_address_is_left_off() {
        let raw = names(&[
            "Midi Through:Midi Through Port-0 14:0",
            "Keystation 88:Keystation 88 MIDI 1 24:0",
            "Box:Box MIDI 1 28:0",
            "Box:Box MIDI 2 28:1",
            "synth:out 128:0",
        ]);
        let said = names(&[
            "Midi Through:Midi Through Port-0",
            "Keystation 88:Keystation 88 MIDI 1",
            "Box:Box MIDI 1",
            "Box:Box MIDI 2",
            "synth:out",
        ]);
        assert_eq!(without_addresses(&raw), said);
        // Plugged in in another order, it is called the same.
        assert_eq!(without_addresses(&names(&["Keystation 88:Keystation 88 MIDI 1 32:0"])), said[1..2]);
    }

    /// What the device calls itself is left as it is, however like an address
    /// it looks, and a name without one is not cut.
    #[test]
    fn a_devices_own_digits_and_colons_stay() {
        for (raw, said) in [
            ("Seq 16:4:Seq 16:4 Port 1:2 24:0", "Seq 16:4:Seq 16:4 Port 1:2"),
            (":out 129:0", ":out"),
            (": 129:0", ":"),
            ("A 1: 20:0", "A 1:"),
            ("Two  spaces:x  20:11", "Two  spaces:x "),
            ("Tāvola:Ünï 24:0", "Tāvola:Ünï"),
            ("Keys", "Keys"),
            ("Keys 24", "Keys 24"),
            ("Keys 24:", "Keys 24:"),
            ("Keys :0", "Keys :0"),
            ("Keys 2024:0", "Keys 2024:0"),
            ("Keys 24:0a", "Keys 24:0a"),
            ("Keys 1:2:3", "Keys 1:2:3"),
            ("24:0", "24:0"),
            ("", ""),
        ] {
            assert_eq!(without_addresses(&names(&[raw])), names(&[said]), "{raw:?}");
        }
    }

    /// Two alike keep their addresses, and nobody else does. No two ports are
    /// ever called the same.
    ///
    /// Bites: with every address left off, both were `Pads:Pads MIDI 1`.
    #[test]
    fn two_alike_are_told_apart() {
        let raw = names(&["Pads:Pads MIDI 1 24:0", "Keys:Keys MIDI 1 28:0", "Pads:Pads MIDI 1 32:0"]);
        assert_eq!(
            without_addresses(&raw),
            names(&["Pads:Pads MIDI 1 24:0", "Keys:Keys MIDI 1", "Pads:Pads MIDI 1 32:0"])
        );
        // A device whose own name is what one of the two is called with its
        // address.
        let raw = names(&["A:B 24:0", "A:B 28:0", "A:B 24:0 32:0"]);
        assert_eq!(without_addresses(&raw), raw);
    }

    /// **A name kept with an address is still its device's**, and so is one
    /// kept without when a second device like it comes. Two that are there
    /// together are two.
    #[test]
    fn a_name_that_was_kept_finds_its_device() {
        let same = same_but_for_an_address;
        assert!(same("Keys:Keys MIDI 1 24:0", "Keys:Keys MIDI 1"));
        assert!(same("Keys:Keys MIDI 1", "Keys:Keys MIDI 1 28:0"));
        assert!(!same("Keys:Keys MIDI 1 24:0", "Keys:Keys MIDI 1 28:0"));
        assert!(!same("Keys:Keys MIDI 1 24:0", "Keys:Keys MIDI 2"));
        assert!(same("Seq:Port 1:2", "Seq:Port 1:2"));

        let _linux = AsOnLinux::new();
        let raw = || names(&["Pads:Pads 24:0", "Keys:Keys 28:0", "Pads:Pads 32:0"]);
        assert_eq!(find("Keys:Keys", raw()), Some(1));
        assert_eq!(find("Keys:Keys 20:0", raw()), Some(1), "one saved with another address");
        assert_eq!(find("Pads:Pads 32:0", raw()), Some(2));
        assert_eq!(find("Pads:Pads", raw()), Some(0));
        assert_eq!(find("Pads:Pads 20:0", raw()), None, "nobody knows which of the two it was");
        assert_eq!(find("Knobs:Knobs", raw()), None);
    }

    /// Everywhere else a name is what the system says, to the letter.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn no_other_system_changes_a_name() {
        let raw = || names(&["Keys MIDI 1 24:0", "Pads", "Pads", "MIDIIN2 (Box 1:2)", " 1:2"]);
        assert_eq!(shown(raw()), raw());
        assert!(!same_port("Keys MIDI 1 24:0", "Keys MIDI 1"));
        assert_eq!(find("Keys MIDI 1", raw()), None);
        assert_eq!(find("Keys MIDI 1 24:0", raw()), Some(0));
        assert_eq!(find("Pads", raw()), Some(1), "the first of two alike, as ever");
    }

    #[test]
    fn a_port_is_on_the_card_its_number_says() {
        for (address, card) in [
            ("16:0", Some(0)),
            ("24:0", Some(2)),
            ("27:1", Some(2)),
            ("127:0", Some(27)),
            ("14:0", None),
            ("128:0", None),
            ("", None),
            ("x:0", None),
        ] {
            assert_eq!(card_at(address), card, "{address}");
        }
    }
}
