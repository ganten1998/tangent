//! **A plugin made of plain Rust**: both halves of one, behind the real
//! interfaces, so that what a host does to a plugin is tested without a plugin
//! on the machine.
//!
//! The halves share nothing but this file's record of them, as a plugin's
//! share nothing the host may count on: what the controller is told the
//! processor does not know, and the other way round. A host that forgets one
//! of them is found out here.
//!
//! What it sounds like is one number. An effect multiplies its input by its
//! FIRST parameter, and an instrument plays that parameter as a steady level,
//! notes or no notes.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use vst3::Steinberg::Vst::{
    BusDirection, BusDirections_, BusInfo, IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler,
    IComponentHandlerTrait, IComponentTrait, IEditController, IEditControllerTrait, IParamValueQueueTrait,
    IParameterChangesTrait, IoMode, MediaType, MediaTypes_, ParamID, ParamValue, ParameterInfo, ProcessData,
    ProcessSetup, RoutingInfo, SpeakerArrangement, String128, TChar,
};
use vst3::Steinberg::{
    int32, kInvalidArgument, kResultFalse, kResultOk, tresult, uint32, FIDString, FUnknown, IBStream, IBStreamTrait,
    IPlugView, IPluginBaseTrait, TBool, TUID,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper};

pub use vst3::Steinberg::Vst::ParameterInfo_::ParameterFlags_ as Flags;
pub use vst3::Steinberg::Vst::RestartFlags_ as Restart;

use crate::instance::{Instance, Setup};

/// One parameter the plugin publishes.
#[derive(Debug, Clone, PartialEq)]
pub struct Knob {
    pub id: u32,
    pub title: String,
    /// One less than its positions; 0 for a continuous one.
    pub steps: i32,
    /// [`Flags`].
    pub flags: u32,
    pub default: f64,
}

impl Knob {
    /// A continuous one a host may move, at rest in the middle.
    pub fn new(id: u32, title: &str) -> Self {
        Knob { id, title: title.to_owned(), steps: 0, flags: Flags::kCanAutomate as u32, default: 0.5 }
    }

    /// The same with `steps` steps.
    pub fn stepped(id: u32, title: &str, steps: i32) -> Self {
        Knob { steps, ..Knob::new(id, title) }
    }
}

/// How the controller answers `setParamNormalized`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Answer {
    /// Takes the value and says nothing more.
    #[default]
    Takes,
    /// Takes the value and announces it to the host, as some plugins do.
    Announces,
    /// Takes no more than this and announces what it took: a knob that is
    /// kept below another.
    KeepsBelow(f64),
    /// Rounds to this many positions without having said it is stepped.
    Rounds(f64),
    /// Refuses, and stays where it is.
    Refuses,
}

#[derive(Default)]
struct Record {
    knobs: Vec<Knob>,
    /// What the window shows, by the knob's place in the list.
    shown: Vec<f64>,
    /// What the sound uses, likewise.
    played: Vec<f64>,
    /// Every point the processor was handed: id, offset, value.
    points: Vec<(u32, i32, f64)>,
    /// Every value the controller was set to from outside.
    told: Vec<(u32, f64)>,
    answer: Answer,
    handler: Option<ComPtr<IComponentHandler>>,
}

type Shared = Arc<Mutex<Record>>;

/// A poisoned lock is a test that has failed already, and a panic across the
/// interface would be undefined behaviour instead of its message.
fn open(shared: &Shared) -> MutexGuard<'_, Record> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Record {
    fn at(&self, id: u32) -> Option<usize> {
        self.knobs.iter().position(|k| k.id == id)
    }
}

/// **The plugin as its maker sees it**: its window, its sound, and what it was
/// told.
#[derive(Clone)]
pub struct Fake(Shared);

impl Fake {
    /// The plugin with these parameters, set up and ready to render, and its
    /// own side of itself.
    pub fn plugin(voice: bool, knobs: &[Knob], setup: Setup) -> Result<(Instance, Fake), String> {
        let rest: Vec<f64> = knobs.iter().map(|k| k.default).collect();
        let record = Record { knobs: knobs.to_vec(), shown: rest.clone(), played: rest, ..Record::default() };
        let shared: Shared = Arc::new(Mutex::new(record));
        let sound = ComWrapper::new(Sound { shared: Arc::clone(&shared), voice })
            .to_com_ptr::<IComponent>()
            .ok_or("the double has no component")?;
        let window = ComWrapper::new(Window { shared: Arc::clone(&shared) })
            .to_com_ptr::<IEditController>()
            .ok_or("the double has no controller")?;
        Ok((Instance::from_halves(sound, Some(window), setup)?, Fake(shared)))
    }

    /// Where the plugin's own window shows a knob.
    pub fn shown(&self, id: u32) -> Option<f64> {
        let r = open(&self.0);
        r.at(id).map(|at| r.shown[at])
    }

    /// What the plugin's sound uses for a knob.
    pub fn played(&self, id: u32) -> Option<f64> {
        let r = open(&self.0);
        r.at(id).map(|at| r.played[at])
    }

    /// The points its processor has been handed since the last look.
    pub fn points(&self) -> Vec<(u32, i32, f64)> {
        std::mem::take(&mut open(&self.0).points)
    }

    /// The values its controller has been set to since the last look.
    pub fn told(&self) -> Vec<(u32, f64)> {
        std::mem::take(&mut open(&self.0).told)
    }

    pub fn answers(&self, answer: Answer) {
        open(&self.0).answer = answer;
    }

    /// Publish other parameters than before, and say so.
    pub fn publish(&self, knobs: &[Knob]) {
        {
            let mut r = open(&self.0);
            r.knobs = knobs.to_vec();
            r.shown = knobs.iter().map(|k| k.default).collect();
            r.played = r.shown.clone();
        }
        if let Some(h) = self.handler() {
            // SAFETY: the host's own handler, alive while this holds a
            // reference to it. It takes a plain number.
            unsafe { h.restartComponent(Restart::kParamTitlesChanged as int32) };
        }
    }

    /// The host's handler, out of the lock: the host may call back in.
    fn handler(&self) -> Option<ComPtr<IComponentHandler>> {
        open(&self.0).handler.clone()
    }

    /// A hand takes a knob in the plugin's window.
    pub fn grab(&self, id: u32) {
        if let Some(h) = self.handler() {
            // SAFETY: as in `publish`.
            unsafe { h.beginEdit(id) };
        }
    }

    /// The window moves a knob to `value`. Answers whether the host took it.
    pub fn drag(&self, id: u32, value: f64) -> bool {
        {
            let mut r = open(&self.0);
            if let Some(at) = r.at(id) {
                r.shown[at] = value;
            }
        }
        // SAFETY: as in `publish`.
        self.handler().is_some_and(|h| unsafe { h.performEdit(id, value) } == kResultOk)
    }

    /// The hand lets go.
    pub fn let_go(&self, id: u32) {
        if let Some(h) = self.handler() {
            // SAFETY: as in `publish`.
            unsafe { h.endEdit(id) };
        }
    }
}

/// One value a knob, eight bytes each, in the order they are published.
fn write_values(state: *mut IBStream, values: &[f64]) -> tresult {
    // SAFETY: the host hands a live stream for the call, or null.
    let Some(stream) = (unsafe { ComRef::from_raw(state) }) else {
        return kInvalidArgument;
    };
    let mut bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut put: int32 = 0;
    // SAFETY: `bytes` is readable for its length and `put` is writable.
    unsafe { stream.write(bytes.as_mut_ptr().cast(), bytes.len() as int32, &mut put) }
}

fn read_values(state: *mut IBStream, values: &mut [f64]) -> tresult {
    // SAFETY: the host hands a live stream for the call, or null.
    let Some(stream) = (unsafe { ComRef::from_raw(state) }) else {
        return kInvalidArgument;
    };
    for v in values {
        let mut raw = [0u8; 8];
        let mut got: int32 = 0;
        // SAFETY: `raw` is writable for its length and `got` is writable.
        unsafe { stream.read(raw.as_mut_ptr().cast(), raw.len() as int32, &mut got) };
        if got != raw.len() as int32 {
            return kResultFalse;
        }
        *v = f64::from_le_bytes(raw);
    }
    kResultOk
}

/// The controller: what the plugin's window shows.
struct Window {
    shared: Shared,
}

impl Class for Window {
    type Interfaces = (IEditController,);
}

impl IPluginBaseTrait for Window {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IEditControllerTrait for Window {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        read_values(state, &mut open(&self.shared).shown)
    }
    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getParameterCount(&self) -> int32 {
        open(&self.shared).knobs.len() as int32
    }
    unsafe fn getParameterInfo(&self, index: int32, info: *mut ParameterInfo) -> tresult {
        let r = open(&self.shared);
        let Some(k) = usize::try_from(index).ok().and_then(|i| r.knobs.get(i)) else {
            return kInvalidArgument;
        };
        // SAFETY: the host hands a valid out-parameter.
        let out = unsafe { &mut *info };
        out.id = k.id;
        out.title.fill(0);
        for (to, from) in out.title.iter_mut().zip(k.title.encode_utf16().take(127)) {
            *to = from as TChar;
        }
        out.shortTitle.fill(0);
        out.units.fill(0);
        out.stepCount = k.steps;
        out.defaultNormalizedValue = k.default;
        out.unitId = 0;
        out.flags = k.flags as int32;
        kResultOk
    }
    unsafe fn getParamStringByValue(&self, _id: ParamID, _value: ParamValue, _string: *mut String128) -> tresult {
        kResultFalse
    }
    unsafe fn getParamValueByString(&self, _id: ParamID, _string: *mut TChar, _value: *mut ParamValue) -> tresult {
        kResultFalse
    }
    unsafe fn normalizedParamToPlain(&self, _id: ParamID, value: ParamValue) -> ParamValue {
        value
    }
    unsafe fn plainParamToNormalized(&self, _id: ParamID, value: ParamValue) -> ParamValue {
        value
    }
    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        let r = open(&self.shared);
        r.at(id).map_or(0.0, |at| r.shown[at])
    }
    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        let (took, says) = {
            let mut r = open(&self.shared);
            let Some(at) = r.at(id) else {
                return kResultFalse;
            };
            r.told.push((id, value));
            let (took, says) = match r.answer {
                Answer::Refuses => return kResultFalse,
                Answer::Takes => (value, None),
                Answer::Rounds(n) => ((value * n).round() / n, None),
                Answer::Announces => (value, r.handler.clone()),
                Answer::KeepsBelow(top) => (value.min(top), r.handler.clone()),
            };
            r.shown[at] = took;
            (took, says)
        };
        if let Some(h) = says {
            // SAFETY: as in `Fake::publish`; no lock of ours is held.
            unsafe { h.performEdit(id, took) };
        }
        kResultOk
    }
    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        // SAFETY: the host hands a live handler, or null to take it back.
        open(&self.shared).handler = unsafe { ComRef::from_raw(handler) }.map(|h| h.to_com_ptr());
        kResultOk
    }
    unsafe fn createView(&self, _name: FIDString) -> *mut IPlugView {
        std::ptr::null_mut()
    }
}

/// The component and its processor: what the plugin plays.
struct Sound {
    shared: Shared,
    voice: bool,
}

impl Class for Sound {
    type Interfaces = (IComponent, IAudioProcessor);
}

impl IPluginBaseTrait for Sound {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IComponentTrait for Sound {
    unsafe fn getControllerClassId(&self, _class_id: *mut TUID) -> tresult {
        kResultFalse
    }
    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }
    unsafe fn getBusCount(&self, media: MediaType, dir: BusDirection) -> int32 {
        let out = dir == BusDirections_::kOutput as BusDirection;
        int32::from(if media == MediaTypes_::kAudio as MediaType { out || !self.voice } else { !out && self.voice })
    }
    unsafe fn getBusInfo(&self, media: MediaType, dir: BusDirection, _index: int32, bus: *mut BusInfo) -> tresult {
        // SAFETY: the host hands a valid out-parameter.
        let out = unsafe { &mut *bus };
        out.mediaType = media;
        out.direction = dir;
        out.channelCount = 2;
        out.name.fill(0);
        out.busType = 0;
        out.flags = 0;
        kResultOk
    }
    unsafe fn getRoutingInfo(&self, _from: *mut RoutingInfo, _to: *mut RoutingInfo) -> tresult {
        kResultFalse
    }
    unsafe fn activateBus(&self, _media: MediaType, _dir: BusDirection, _index: int32, _state: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setActive(&self, _state: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        read_values(state, &mut open(&self.shared).played)
    }
    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        let played = open(&self.shared).played.clone();
        write_values(state, &played)
    }
}

impl IAudioProcessorTrait for Sound {
    unsafe fn setBusArrangements(
        &self,
        _inputs: *mut SpeakerArrangement,
        _num_ins: int32,
        _outputs: *mut SpeakerArrangement,
        _num_outs: int32,
    ) -> tresult {
        kResultOk
    }
    unsafe fn getBusArrangement(&self, _dir: BusDirection, _index: int32, _arr: *mut SpeakerArrangement) -> tresult {
        kResultFalse
    }
    unsafe fn canProcessSampleSize(&self, _size: int32) -> tresult {
        kResultOk
    }
    unsafe fn getLatencySamples(&self) -> uint32 {
        0
    }
    unsafe fn setupProcessing(&self, _setup: *mut ProcessSetup) -> tresult {
        kResultOk
    }
    unsafe fn setProcessing(&self, _state: TBool) -> tresult {
        kResultOk
    }
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        // SAFETY: the host hands a valid `ProcessData` for the call.
        let data = unsafe { &mut *data };
        let mut r = open(&self.shared);
        // SAFETY: the parameter list is alive for the call, or null, and every
        // index asked for is below the count it answered.
        if let Some(list) = unsafe { ComRef::from_raw(data.inputParameterChanges) } {
            for i in 0..unsafe { list.getParameterCount() } {
                let Some(queue) = (unsafe { ComRef::from_raw(list.getParameterData(i)) }) else {
                    continue;
                };
                let id = unsafe { queue.getParameterId() };
                for p in 0..unsafe { queue.getPointCount() } {
                    let (mut offset, mut value) = (0, 0.0);
                    if unsafe { queue.getPoint(p, &mut offset, &mut value) } == kResultOk {
                        r.points.push((id, offset, value));
                        if let Some(at) = r.at(id) {
                            r.played[at] = value;
                        }
                    }
                }
            }
        }
        let level = r.played.first().copied().unwrap_or(0.0) as f32;
        let frames = data.numSamples.max(0) as usize;
        if data.numOutputs < 1 {
            return kResultOk;
        }
        for c in 0..2 {
            // SAFETY: the host bound two channels of `numSamples` frames to
            // the one stereo bus each way that this plugin declares, which is
            // the format's promise, and input and output never overlap here.
            unsafe {
                let out = *(*data.outputs).__field0.channelBuffers32.add(c);
                let input = (data.numInputs > 0).then(|| *(*data.inputs).__field0.channelBuffers32.add(c));
                for f in 0..frames {
                    *out.add(f) = level * input.map_or(1.0, |i| *i.add(f));
                }
            }
        }
        kResultOk
    }
    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}
