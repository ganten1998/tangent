# Vendored `linuxvideo`

`linuxvideo/` is [`linuxvideo` 0.3.5](https://github.com/SludgePhD/LinuxVideo)
(0BSD) with three additions and no other changes. Upstream is unmodified
otherwise, deliberately: keeping the diff this small is what makes it
reviewable and what lets us drop the copy the moment the change lands upstream.

## Why

0.3.5 asks V4L2 for two capture buffers and gives the caller no say in it.
`ReadStream::dequeue` holds one buffer for as long as its callback runs, so the
driver has exactly one left to fill; a frame arriving in that window has
nowhere to go and overwrites one nobody has read.

That loss was also *unobservable*. V4L2 counts every frame the hardware
produces in `v4l2_buffer.sequence` whether the application collected it or not,
so a gap between consecutively dequeued buffers is an exact count of what was
lost — but 0.3.5 never surfaces the field. Without it, a camera dropping a
third of its frames and a camera dropping none look identical from up here.

The two are one change, not two: the buffer count is the fix and the sequence
number is the only way to tell whether the fix did anything.

## The diff

| Added | Where | What it is |
| --- | --- | --- |
| `VideoCaptureDevice::into_stream_with(count)` | `src/lib.rs` | `into_stream()` with the buffer count exposed. `into_stream()` now calls it with `DEFAULT_BUFFER_COUNT`, so existing callers are byte-identical in behaviour. |
| `ReadStream::buffer_count()` | `src/stream.rs` | How many buffers the driver actually granted. `VIDIOC_REQBUFS` is a request, not a demand — anything reasoning about queue depth has to read back what it got. |
| `ReadBufferView::sequence()` | `src/stream.rs` | The driver's frame counter for this buffer, already read by `dequeue` and previously discarded. |

`Cargo.toml` additionally carries a note and is excluded from the workspace by
the root `Cargo.toml`, so it stays out of the workspace's lints and
`cargo test --workspace`.

It also now carries `[lints.rust] dead_code = "allow"`. Being excluded from the
workspace keeps its lints off this crate but not rustc's own defaults, and
`dead_code` is on by default — so `ffi_enum!` declaring every V4L2 constant the
kernel defines, against the handful we call, produced six warnings on every
build (`PowerLineFrequency`, `ColorFx`, `TunerType` and their associated
constants). They are dead by construction and always will be. Silencing them in
the manifest is what keeps the line above this one — **`src/` is untouched** —
true; the alternative was scattering `#[allow]` through upstream's source to
suppress warnings about upstream's own completeness.

Regenerate the diff with:

    diff -ru ~/.cargo/registry/src/*/linuxvideo-0.3.5/src tangent-record/vendor/linuxvideo/src

## What it measured

`cargo run --release -p tangent-record --example bufdepth` and `--example
seqprobe`, against the 2012 FaceTime HD at 1280x720 MJPG:

- The steady state loses **nothing at any depth**, two included. With the
  decode moved out of the dequeue closure and VA-API doing it in 2.3 ms, the
  capture thread no longer holds a buffer long enough to matter.
- Under a deliberate 300 ms stall every 15 frames, depth 2 loses 10 frames,
  depth 4 loses 5, and depth 6 and 8 lose none. Six is the knee, which is why
  it is the default.
- `sequence` **is** maintained by uvcvideo — it steps by exactly 1 across 35
  consecutive frames with a fast consumer — so the zeros above are a real
  result and not a dead field. `seqprobe` exists to keep that check honest on
  any other camera.
- A sustained slow consumer is not fixed by depth and cannot be: at a 120 ms
  hold, depth 8 loses 16 frames where depth 2 loses 27. A deeper queue takes
  longer to saturate; it does not stop a consumer that is slower than the
  producer.
- **Buffers cost the uncompressed rate even for MJPEG.** uvcvideo sets
  `sizeimage` to the YUYV worst case — 1,843,200 bytes at 720p, measured — so
  six buffers is 10.5 MB, not the ~1.5 MB a compressed-frame estimate suggests.

## Upstream

The change is small and general and should go back:
<https://github.com/SludgePhD/LinuxVideo>. Once it is released, delete this
directory, drop the `exclude` line from the root `Cargo.toml`, and put
`linuxvideo = "0.3.x"` back in `tangent-record/Cargo.toml`.

---

# Vendored `cpal`

`cpal/` is [`cpal` 0.16.0](https://github.com/RustAudio/cpal) (Apache-2.0) with
**one host added and four things the backends got wrong about their own
errors**. The host is behind `#[cfg(target_os = "freebsd")]`; of the other
four, two are in the JACK backend, which compiles only where the `jack`
feature is on, one is in the ALSA host, which macOS and Windows never
compile, and one is in the ASIO host, which compiles only under
`#[cfg(all(windows, feature = "asio"))]`. So macOS still builds the code it
built from crates.io, but for the seventh change below (thirteen `mut`s in
the CoreAudio host, which is undefined behaviour put right and the one place
this copy knowingly differs where macOS can see it); so does Windows WITHOUT
`asio`, but every Windows build meant for a user has it (`release.sh` fails
a Windows build that lacks the ASIO notice), so the Windows binary Tangent
ships carries the sixth change below. That constraint is the whole discipline
here: `[patch.crates-io]` is not target-conditional, so this copy is what
*every* platform builds, and the moment it diverges where an unfeatured
platform can see it, it stops being a patch and becomes a fork of everybody's
audio.

One later addition does touch a file every platform compiles — a single
`#[allow(dead_code)]` in `src/platform/mod.rs`, described under "The fifth
change" below. It is a lint attribute and emits no code, so "the same binary"
above still holds exactly; it is called out here rather than buried because the
rule it brushes against is the one rule this directory has.

The four are one finding wearing four hats, and it is worth saying once
here: **cpal's backends report their own errors wrongly, each in its own
way.** JACK sends a routine buffer-size NOTIFICATION down the error callback,
so a host that believes a stream error rebuilds forever. ALSA sends nothing at
all for an underrun, so a host cannot see a glitch it is never told about.
ASIO printed a stream-build failure to a stdout a windowed binary does not
have and reported `DeviceNotAvailable`. One backend cries wolf and the others
stay silent, and a host cannot be correct against them without knowing this.

## Why

cpal already runs on FreeBSD — it picks the ALSA host, which works because
FreeBSD's `audio/alsa-lib` port implements the ALSA API over OSS. It is not
fast, and the measurements are in `docs/FREEBSD-5.0-FINDINGS.md` §7. Round trip
through the shim is **27.6 ms and immovable**: buffer sizes from 128 to 1024
frames change nothing, the device's native rate is worth 0.4 ms,
`hw.snd.latency`/`usefrags`/`bitperfect`/vchans are worth under a millisecond
between them, and opening the raw `oss` PCM instead of `default` — which
removes alsa-lib's `plug` conversion layer entirely — lands on the *same*
number with worse jitter.

That last one is what settles it. Two different paths to the same hardware
agree, so `plug` is not the cost; alsa-lib's own buffering is, and it exposes
no knob for it. Speaking OSS directly is the only way past.

## What the host does

`src/host/oss/mod.rs`, plus two wiring lines (`src/host/mod.rs` declares the
module, `src/platform/mod.rs` adds `Oss oss "OSS"` to `impl_platform_host!`).

- **`BufferSize::Fixed(n)` becomes a real `SNDCTL_DSP_SETFRAGMENT`**, so the
  buffer control finally does something. Measured app-to-app, at two fragments:
  256 frames → 20.7 ms, 128 → 12.5 ms, 64 → 8.1 ms, 32 → 8.1 ms (the hardware
  floor). Through the shim every one of those is 27.5 ms.
- **Devices have names.** The shim exposes no ALSA *cards*, and cpal's ALSA
  enumeration iterates cards, so it can only ever return `"default"` and
  `"oss"`. Here each `/dev/dsp*` is a device named from the kernel's own
  `dev.pcm.N.%desc` — "Focusrite Scarlett Solo USB".
- **The reported ranges are probed, not asserted.** The shim claims a buffer
  range of `1..=4294967295` and rates to 4.29 GHz; this asks the driver.

## What it deliberately does not do

It is **not** the platform default. `default_host()` is still ALSA, for two
reasons: this host opens `/dev/dsp` directly and so does not get the shim's
software mixing, which can lock a second application out; and the shim is what
every existing FreeBSD cpal user is already running. Fast is a choice, working
is the default — the same bargain JACK gets.

## The tradeoff, measured

Two fragments is the default because it is what makes an unchanged caller
better off: at cpal's usual 256-frame request it is 20.7 ms against the shim's
27.5. It buys that with less slack. Tangent playing a held chord under four CPU
hogs for 45 seconds:

| | latency at 256 frames | underruns under load |
|---|---|---|
| alsa-lib shim | 27.5 ms | 0 |
| OSS, 2 fragments | 20.7 ms | 28 |
| OSS, 3 fragments (granted 4) | ~31 ms | 7 |

Idle, all three run clean. `CPAL_OSS_FRAGMENTS` raises the count for a machine
that crackles, which is the right direction for an escape hatch: the default is
fast, the override is safe. The real answer for load robustness is realtime
scheduling, which FreeBSD has via `mac_priority(4)`.

## The second change: what the JACK client is called

`host/jack/mod.rs` seeds `Host::name` with `"Tangent"` where upstream has
`"cpal_client"`. cpal appends `_in`/`_out` per client, so this is the
difference between a patchbay showing `Tangent_out:out_0` and showing
`cpal_client_out:out_0` — the name of a library the user has never heard of, on
the ports they are being asked to connect. Naming your client is not an
oversight upstream: `Host::input_device_with_name` exists for exactly this. It
is unreachable here, because it is a method on the concrete backend and
`cpal::Host` is an opaque enum, so an app that gets its host from
`host_from_id` — which is every app that lets the user choose an audio system —
can only take the constant.

It is one line and it touches no behaviour: JACK resolves name collisions
itself and cpal already reads the granted name back out of the client
(`device.rs`, `client.name()`), so two Tangents on one graph work exactly as two
cpal_clients did.

This one wants an upstream fix rather than an upstream copy of the string — a
name on `HostId::Jack` at `host_from_id` time, or a `Host::with_name`. Until
then the constant is the only place it fits.

## The third change: a notification is not an error

`host/jack/stream.rs`'s `NotificationHandler::buffer_size` told the host, through
the ERROR callback, that the graph's buffer size had changed — having already
resized its scratch and gone on to return `Control::Continue`. By cpal's own
account nothing had failed. It reported that way because the JACK backend has no
notification channel and the error one was the only way out.

**It is not a cosmetic miscategorisation.** A host cannot distinguish it from a
real fault, and it fires on EVERY activation: `Stream::new_output` seeds
`buffer_size` from `client.buffer_size()` on a client that has not joined the
graph yet, and under pipewire-jack that is not the size the graph then runs. An
app that reads a stream error as "the device is gone" — the correct reading —
tears its engine down, reopens, and is told the same thing again. Measured here
before the change: **Tangent's JACK path produced no sound at all**, rebuilding
its engine about once a second, while a flat meter and a low idle CPU made it
look like an efficient one.

It now goes to `eprintln!`, which is how this backend already reports (`mod.rs`
prints its device-creation failures) and which costs no dependency — `cpal` does
not pull `log`, and adding one to a vendored copy is a wider divergence than the
message is worth. Deliberately not dropped: losing the fact is a smaller version
of the same mistake, and a graph that resized under you is worth knowing.

This is the most upstream-able of the three, and the one that is least about us:
every host embedding cpal's JACK backend has it.

## The fourth change: the ALSA host stops swallowing underruns

`host/alsa/mod.rs`'s write path had this, and the honesty of it is the problem:

```rust
Err(err) if err.errno() == libc::EPIPE => {
    // buffer underrun
    // TODO: Notify the user of this.
    let _ = stream.channel.try_recover(err, false);
}
```

**An underrun on the ALSA path was audible at the speakers and invisible to the
application.** No error callback, no counter, nothing to log. A host cannot
report a glitch it is never told about, so a session somebody is describing as
crackling looks perfectly healthy from inside the program — which is what
happened here, and what made an afternoon of "no xruns measured" mean much less
than it appeared to.

Note what upstream does two match arms further down: every OTHER write error
reaches `error_callback`. Only the one that happens in normal use was dropped.

It now reports through `BackendSpecific`, the only channel cpal has. Recovery is
attempted first and the stream continues either way, exactly as before — the
behaviour is unchanged, the silence is not.

**There are THREE such sites and the obvious one is the least important.** The
`writei` arm above is where an underrun is easiest to see when reading the
file, and it is not where they arrive. The two that matter are the
`PollDescriptorsFlow::XRun` arms — one per direction — reached when
`snd_pcm_avail` returns `EPIPE`; upstream prepares the stream again, continues,
and reports **only if the recovery itself failed**. So the normal case, the one
that happens whenever a machine cannot keep up with the buffer it was given,
was silent by construction.

That distinction was not free. Patching only the `writei` arm produced an
application whose dropout counter read **zero** while its user described the
output at a 64-frame buffer as "total noise" — an instrument that looked like
it worked, agreed with a broken theory, and would have been believed. All
three arms report now.

**This has a sharp edge worth naming.** A host that treats any stream error as a
dead device will now rebuild on a click, which is worse than the click. That is
not hypothetical — it is what cpal's JACK backend already does to this app by
reporting a buffer-size NOTIFICATION through the same channel. So the
description begins `xrun`, so a host can tell a recovered glitch from a device
that has gone, and Tangent counts it rather than latching it (`Engine::xruns`).
A backend that reports nothing leaves a host no move at all; a backend that
reports everything as fatal leaves it a bad one.

Upstream-able, and the `TODO` says upstream already wanted it.

## The fifth change: three lines of lint housekeeping

Unrelated to the OSS host, and listed separately because it is not a behaviour
change at all — 0.16.0 warns three times on every build here:

| Where | Was | Now |
| --- | --- | --- |
| `src/host/jack/stream.rs:244` | `#[allow(too_many_arguments)]` | `#[allow(clippy::too_many_arguments)]` |
| `src/host/jack/stream.rs:240` | `error_callback_ptr` unread | `#[allow(dead_code)]` on the field |
| `src/platform/mod.rs:779` | `NotSendSyncAcrossAllPlatforms` unconstructed | `#[allow(dead_code)]` on the struct |

The first is a real bug in upstream's source rather than a style point: the lint
is `clippy::too_many_arguments`, so unqualified it names a lint that does not
exist, rustc says so under `unknown_lints`, and the suppression upstream wrote
was never actually suppressing anything.

The other two are genuine dead code in 0.16.0 and are suppressed at the two
sites rather than crate-wide, deliberately. A blanket `dead_code = "allow"` in
this crate's `Cargo.toml` — the approach taken for `linuxvideo` above — would
also cover the OSS host, which is **our** code and the whole reason this copy
exists. Dead code there is a defect we want to hear about.

`#[allow]` and not `#[expect]` for both: which cpal host and which platform
macros compile varies by target, so an expectation fulfilled on FreeBSD/OSS
would be unfulfilled — and so warn — somewhere else.

## The sixth change: the ASIO backend stops printing its errors to nobody

`src/host/asio/stream.rs`, the two `get_or_create_*_stream` tails (the input's
and the output's). Both read:

```rust
.map_err(|ref e| {
    println!("Error preparing stream: {}", e);
    BuildStreamError::DeviceNotAvailable
})
```

and now hand the sentence to the caller instead:

```rust
.map_err(|e| BackendSpecificError { description: e.to_string() }.into())
```

**The same finding as the other three, in a fourth hat.** A requested buffer
size the driver cannot take, a failing `ASIOGetBufferSize`, a driver that
cannot be stopped or have its buffers disposed, and a refused
`ASIOCreateBuffers` are different faults, and all of them arrived at the host
as `DeviceNotAvailable`: three words that say only "there is no device", which
is the one thing that was not true. (A refused sample rate or an unsupported
sample format never reached these two sites: `check_config` runs first and
answers `StreamConfigNotSupported`, or a `build_stream_err` mapping, for
those.) The sentence that named the real fault went to `stdout`, and a windowed
Windows binary has no console attached: it was written to a handle nobody owns
and lost.

That is not a theoretical loss. It is how a user on a Komplete Audio 6 MK2 came
to report only that "ASIO doesn't work" — nothing anywhere on his machine could
have told him, or us, which of them it was. `build_stream_err` at the bottom of
the same file already uses exactly this shape for every OTHER ASIO failure, so
this is the file being made consistent with itself rather than a new idea.

**Inside the discipline this directory is built on.** The ASIO host compiles
only under `#[cfg(all(windows, feature = "asio"))]`, so macOS, Linux and FreeBSD
build the same bytes they built from crates.io. Type-checked for
`x86_64-pc-windows-msvc` with `--features recorder,asio` against the Steinberg
SDK, which is the only configuration that compiles it at all.

## The seventh change: CoreAudio is handed a pointer it is allowed to write through

`src/host/coreaudio/macos/enumerate.rs` and `src/host/coreaudio/macos/mod.rs`,
thirteen call sites over nine locals. Each read:

```rust
let data_size = 0u32;
let status = AudioObjectGetPropertyDataSize(
    /* ... */
    NonNull::from(&data_size),
);
let device_count = data_size / mem::size_of::<AudioDeviceID>() as u32;
```

and now reads `let mut data_size` and `NonNull::from(&mut data_size)`.

**It is undefined behaviour, and an optimised build acts on it.** The local
is immutable and the pointer comes from a shared reference, so the compiler
may assume nothing writes through it: after the call it reads `data_size` as
the zero it was declared with. In the device list that is a list of no
devices, `reserve_exact(0)`, and a dangling pointer handed to
`AudioObjectGetPropertyData`, which writes every device ID on the machine
through it. Found 2026-11-09 by compiling the tests at opt-level 1 and at 2:
`devices::tests::no_chosen_input_means_only_the_outputs_own_box_may_open`
died with EXC_BAD_ACCESS at address 4 inside `HALDeviceList::GetData`, called
from `enumerate.rs:43`, eight devices to write. With the thirteen sites
changed, the whole suite passes at both levels.

At opt-level 0 nothing folds, and the release build that ships has not folded
it on the pinned toolchain either. That is the compiler's choice and not the
code's promise: a toolchain bump can move it, and the build it would break is
the one people run, at the moment it lists their devices. Four of the nine
locals start at zero and are read after CoreAudio fills them (the device
list, the stream configurations' buffer list, and the two sample-rate range
lists); the other five already hold the right size going in, and are changed
with them so the file says one thing.

**This is the one change macOS can see.** It makes the Rust say what the C
call always did, and the machine code of a build that was working is the
same load and store it was. It is still a difference from the crates.io
bytes, which is why it has a section and the opening paragraph names it.

**Upstream already reads this way.** cpal's `master` declares the size
`let mut` and passes `NonNull::from(&mut data_size)` in `audio_devices()`
(`src/host/coreaudio/macos/enumerate.rs`, read 2026-11-10), so this is the
0.16.0 copy brought level with its own upstream at these lines, and the
change goes away by itself the day the vendored version moves past it.

## Upstream

This should go back: <https://github.com/RustAudio/cpal>. FreeBSD is a
first-class cpal target already — the ALSA host is selected there deliberately
— so a native OSS host is filling in a platform cpal has claimed rather than
adding a new one. When it lands, delete this directory, drop the `exclude` and
`[patch.crates-io]` lines from the root `Cargo.toml`, and go back to
`cpal = "0.x"`.


---

# Vendored `jack-sys`

`jack-sys/` is [`jack-sys` 0.5.1](https://github.com/RustAudio/rust-jack)
(MIT OR Apache-2.0) with **one conditional added to `build.rs`** and no other
change. It has its own `PATCH.md`, because unlike the two above it is not about
a platform building — it is about what ends up in the artifact's `DT_NEEDED`.

The short version: `dynamic_loading` is a default feature of the `jack` crate
and means libjack is `dlopen`ed at run time, which is the only reason a shipped
binary can offer JACK without requiring it. `jack-sys`'s build script probed
pkg-config for libjack anyway and `unwrap()`ed the result on Linux, which both
made the build need development files it never reads and — worse, because it is
silent — emitted `cargo:rustc-link-lib=jack`, putting the library back in
`DT_NEEDED` and producing an artifact that will not start on a desktop without
it. The probe now runs only when `dynamic_loading` is off.

Verified on the Linux x86_64 artifact: `readelf -d` gains nothing, and
`jack_sys::library()` opens `libjack.so.0` at run time where one exists.

---

# Why `Cargo.toml.orig` and `.cargo_vcs_info.json` are here

`cpal/` and `jack-sys/` are unpacked crates.io `.crate` tarballs, and those
two files are part of what the tarball ships (`jack-sys` packs only the
first). They are kept on purpose, not forgotten: the whole discipline of
these copies is that each one stays diffable against its upstream tarball,
byte for byte outside the declared patch, and stripping packaging files would
make every such diff open with noise instead of nothing. Do not tidy them
away.

# Vendored `asio-sys`

`asio-sys/` is [`asio-sys` 0.2.6](https://github.com/RustAudio/cpal) (Apache-2.0)
with **one change**: the "which driver is loaded" guard is a process-wide
`static` instead of a field of each `Asio` value. Everything else is
byte-identical to the crates.io copy (`Cargo.toml.orig` and `.cargo_vcs_info`
left out). Regenerate the diff with:

    diff -ru ~/.cargo/registry/src/*/asio-sys-0.2.6/src tangent-record/vendor/asio-sys/src

## Why

The Steinberg SDK keeps the loaded driver in process globals —
`theAsioDriver`, `asioDrivers->curIndex` — and `AsioDrivers::loadDriver`
begins with `removeCurrentDriver()`. Upstream asio-sys guards against loading a
second driver with a `Weak` **per `Asio` instance**, so a second instance, on
a second thread, starts with an empty guard and goes straight to the loader,
which releases the first instance's driver from under its running stream.

That is what the Windows tester's machine was doing on 2026-09-05: Tangent's
rate poll thread asked the chosen host for its rate once a second through a
host of its own, the UI thread's ASIO stream went quiet three seconds after
every open, the app reopened it, and the two threads' `ASIOInit` calls raced
until the UI thread read the SDK's driver pointer back null — the crash at
`ASIOInit+0x17`, `mov rax, [rcx]` with `rcx` = 0, named by the build's PDB.
Tangent no longer asks the chosen host from that thread at all
(`desktop::RatePoll`); this change is the belt to that brace, so that no
second instance can ever do it again.
