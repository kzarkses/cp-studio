//! CLAP : la porte d'un plugin a nous vers son hote (REAPER). Les structures
//! de la norme (CLAP 1.2, ecrites ici a la main : aucun crate exterieur), les
//! points d'entree (chacun passe par [`guard`]), et un trait sur, [`ClapPlugin`],
//! que le plugin implemente sans une ligne d'`unsafe`.
//!
//! Le plugin est un INSTRUMENT stereo : une entree de notes (CLAP ou MIDI),
//! une sortie stereo, des reglages, un etat. Pas de fenetre a lui : REAPER
//! montre ses reglages, la WorkStation les mene.
//!
//! [`Bench`] est un faux hote : il passe par les memes pointeurs C que REAPER
//! (entree, fabrique, plugin, extensions), pour que les tests jugent le chemin
//! entier sans REAPER.

use std::ffi::{CStr, c_char, c_void};
use std::marker::PhantomData;
use std::ptr::{null, null_mut};

use crate::guard;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ClapVersion {
    pub major: u32,
    pub minor: u32,
    pub revision: u32,
}

const VERSION: ClapVersion = ClapVersion {
    major: 1,
    minor: 2,
    revision: 0,
};

const NAME_SIZE: usize = 256;
const PATH_SIZE: usize = 1024;

/// `clap_plugin_entry_t` : le symbole `clap_entry` exporte par le plugin.
#[repr(C)]
pub struct ClapEntry {
    pub clap_version: ClapVersion,
    pub init: extern "C" fn(*const c_char) -> bool,
    pub deinit: extern "C" fn(),
    pub get_factory: extern "C" fn(*const c_char) -> *const c_void,
}

#[repr(C)]
struct Factory {
    get_plugin_count: extern "C" fn(*const Factory) -> u32,
    get_plugin_descriptor: extern "C" fn(*const Factory, u32) -> *const Descriptor,
    create_plugin: extern "C" fn(*const Factory, *const Host, *const c_char) -> *const RawPlugin,
}

#[repr(C)]
struct Descriptor {
    clap_version: ClapVersion,
    id: *const c_char,
    name: *const c_char,
    vendor: *const c_char,
    url: *const c_char,
    manual_url: *const c_char,
    support_url: *const c_char,
    version: *const c_char,
    description: *const c_char,
    features: *const *const c_char,
}

// SAFETY: un descripteur ne pointe que vers des chaines statiques, jamais
// ecrites ; le partager entre fils est sans danger.
unsafe impl Sync for Descriptor {}

#[repr(C)]
struct RawPlugin {
    desc: *const Descriptor,
    plugin_data: *mut c_void,
    init: extern "C" fn(*const RawPlugin) -> bool,
    destroy: extern "C" fn(*const RawPlugin),
    activate: extern "C" fn(*const RawPlugin, f64, u32, u32) -> bool,
    deactivate: extern "C" fn(*const RawPlugin),
    start_processing: extern "C" fn(*const RawPlugin) -> bool,
    stop_processing: extern "C" fn(*const RawPlugin),
    reset: extern "C" fn(*const RawPlugin),
    process: extern "C" fn(*const RawPlugin, *const Process) -> i32,
    get_extension: extern "C" fn(*const RawPlugin, *const c_char) -> *const c_void,
    on_main_thread: extern "C" fn(*const RawPlugin),
}

#[repr(C)]
struct Host {
    clap_version: ClapVersion,
    host_data: *mut c_void,
    name: *const c_char,
    vendor: *const c_char,
    url: *const c_char,
    version: *const c_char,
    get_extension: Option<extern "C" fn(*const Host, *const c_char) -> *const c_void>,
    request_restart: Option<extern "C" fn(*const Host)>,
    request_process: Option<extern "C" fn(*const Host)>,
    request_callback: Option<extern "C" fn(*const Host)>,
}

#[repr(C)]
struct Process {
    steady_time: i64,
    frames_count: u32,
    transport: *const TransportEvent,
    audio_inputs: *const AudioBuffer,
    audio_outputs: *mut AudioBuffer,
    audio_inputs_count: u32,
    audio_outputs_count: u32,
    in_events: *const InputEvents,
    out_events: *const OutputEvents,
}

#[repr(C)]
struct AudioBuffer {
    data32: *mut *mut f32,
    data64: *mut *mut f64,
    channel_count: u32,
    latency: u32,
    constant_mask: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHeader {
    size: u32,
    time: u32,
    space_id: u16,
    kind: u16,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NoteEvent {
    header: EventHeader,
    note_id: i32,
    port_index: i16,
    channel: i16,
    key: i16,
    velocity: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ParamValueEvent {
    header: EventHeader,
    param_id: u32,
    cookie: *mut c_void,
    note_id: i32,
    port_index: i16,
    channel: i16,
    key: i16,
    value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MidiEvent {
    header: EventHeader,
    port_index: u16,
    data: [u8; 3],
}

/// `clap_event_transport_t` (CLAP 1.2, events.h) : le transport de l'hote
/// pour le bloc. Les positions sont en virgule fixe (`2^31` par temps ou par
/// seconde).
#[repr(C)]
#[derive(Clone, Copy)]
struct TransportEvent {
    header: EventHeader,
    flags: u32,
    song_pos_beats: i64,
    song_pos_seconds: i64,
    tempo: f64,
    tempo_inc: f64,
    loop_start_beats: i64,
    loop_end_beats: i64,
    loop_start_seconds: i64,
    loop_end_seconds: i64,
    bar_start: i64,
    bar_number: i32,
    tsig_num: u16,
    tsig_denom: u16,
}

/// `CLAP_BEATTIME_FACTOR` et `CLAP_SECTIME_FACTOR` : 2^31.
const TIME_FACTOR: f64 = 2_147_483_648.0;

const TRANSPORT_HAS_TEMPO: u32 = 1;
const TRANSPORT_HAS_BEATS_TIMELINE: u32 = 1 << 1;
const TRANSPORT_HAS_SECONDS_TIMELINE: u32 = 1 << 2;
const TRANSPORT_HAS_TIME_SIGNATURE: u32 = 1 << 3;
const TRANSPORT_IS_PLAYING: u32 = 1 << 4;

#[repr(C)]
struct InputEvents {
    ctx: *mut c_void,
    size: Option<extern "C" fn(*const InputEvents) -> u32>,
    get: Option<extern "C" fn(*const InputEvents, u32) -> *const EventHeader>,
}

#[repr(C)]
struct OutputEvents {
    ctx: *mut c_void,
    try_push: Option<extern "C" fn(*const OutputEvents, *const EventHeader) -> bool>,
}

const EV_NOTE_ON: u16 = 0;
const EV_NOTE_OFF: u16 = 1;
const EV_NOTE_CHOKE: u16 = 2;
const EV_PARAM_VALUE: u16 = 5;
const EV_TRANSPORT: u16 = 9;
const EV_MIDI: u16 = 10;

const PROCESS_ERROR: i32 = 0;
const PROCESS_CONTINUE: i32 = 1;
const PROCESS_SLEEP: i32 = 4;

#[repr(C)]
struct AudioPortInfo {
    id: u32,
    name: [c_char; NAME_SIZE],
    flags: u32,
    channel_count: u32,
    port_type: *const c_char,
    in_place_pair: u32,
}

#[repr(C)]
struct ExtAudioPorts {
    count: extern "C" fn(*const RawPlugin, bool) -> u32,
    get: extern "C" fn(*const RawPlugin, u32, bool, *mut AudioPortInfo) -> bool,
}

#[repr(C)]
struct NotePortInfo {
    id: u32,
    supported_dialects: u32,
    preferred_dialect: u32,
    name: [c_char; NAME_SIZE],
}

#[repr(C)]
struct ExtNotePorts {
    count: extern "C" fn(*const RawPlugin, bool) -> u32,
    get: extern "C" fn(*const RawPlugin, u32, bool, *mut NotePortInfo) -> bool,
}

const DIALECT_CLAP: u32 = 1;
const DIALECT_MIDI: u32 = 2;

#[repr(C)]
struct ParamInfo {
    id: u32,
    flags: u32,
    cookie: *mut c_void,
    name: [c_char; NAME_SIZE],
    module: [c_char; PATH_SIZE],
    min_value: f64,
    max_value: f64,
    default_value: f64,
}

const PARAM_IS_STEPPED: u32 = 1;
const PARAM_IS_READONLY: u32 = 1 << 3;
const PARAM_IS_AUTOMATABLE: u32 = 1 << 5;

#[repr(C)]
struct ExtParams {
    count: extern "C" fn(*const RawPlugin) -> u32,
    get_info: extern "C" fn(*const RawPlugin, u32, *mut ParamInfo) -> bool,
    get_value: extern "C" fn(*const RawPlugin, u32, *mut f64) -> bool,
    value_to_text: extern "C" fn(*const RawPlugin, u32, f64, *mut c_char, u32) -> bool,
    text_to_value: extern "C" fn(*const RawPlugin, u32, *const c_char, *mut f64) -> bool,
    flush: extern "C" fn(*const RawPlugin, *const InputEvents, *const OutputEvents),
}

#[repr(C)]
struct IStream {
    ctx: *mut c_void,
    read: Option<extern "C" fn(*const IStream, *mut c_void, u64) -> i64>,
}

#[repr(C)]
struct OStream {
    ctx: *mut c_void,
    write: Option<extern "C" fn(*const OStream, *const c_void, u64) -> i64>,
}

#[repr(C)]
struct ExtState {
    save: extern "C" fn(*const RawPlugin, *const OStream) -> bool,
    load: extern "C" fn(*const RawPlugin, *const IStream) -> bool,
}

// ---------------------------------------------------------------------------
// Le cote sur : ce que le plugin voit.

/// Un reglage du plugin, tel que REAPER le montre.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub id: u32,
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub stepped: bool,
    /// Une SORTIE du plugin (un niveau, un compteur) : l'hote la lit, ne
    /// l'ecrit jamais (`CLAP_PARAM_IS_READONLY`).
    pub readonly: bool,
    /// L'hote peut l'automatiser (`CLAP_PARAM_IS_AUTOMATABLE`). Faux pour un
    /// geste (un bouton tenu) et pour une sortie : rien ne s'enregistre.
    pub automatable: bool,
}

impl Param {
    /// Un reglage ordinaire de 0 a 1 : automatisable, ni pas ni lecture seule.
    pub const fn unit(id: u32, name: &'static str, default: f64) -> Param {
        Param {
            id,
            name,
            min: 0.0,
            max: 1.0,
            default,
            stepped: false,
            readonly: false,
            automatable: true,
        }
    }

    /// Les drapeaux CLAP de ce reglage.
    pub const fn flags(&self) -> u32 {
        let mut f = 0;
        if self.stepped {
            f |= PARAM_IS_STEPPED;
        }
        if self.readonly {
            f |= PARAM_IS_READONLY;
        }
        if self.automatable {
            f |= PARAM_IS_AUTOMATABLE;
        }
        f
    }
}

/// Le transport de l'hote pour un bloc (`clap_event_transport`), decode :
/// positions en temps (noires) et en secondes, tempo, mesure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// Les drapeaux CLAP tels quels (`CLAP_TRANSPORT_*`).
    pub flags: u32,
    /// Le tempo, en noires par minute (valable si [`Transport::has_tempo`]).
    pub tempo: f64,
    /// La position du debut du bloc, en temps (noires).
    pub beats: f64,
    /// La position du debut du bloc, en secondes.
    pub seconds: f64,
    /// Le debut de la mesure courante, en temps.
    pub bar_start: f64,
    pub bar_number: i32,
    pub tsig_num: u16,
    pub tsig_denom: u16,
}

impl Transport {
    pub const fn has_tempo(&self) -> bool {
        self.flags & TRANSPORT_HAS_TEMPO != 0
    }
    pub const fn has_beats(&self) -> bool {
        self.flags & TRANSPORT_HAS_BEATS_TIMELINE != 0
    }
    pub const fn has_seconds(&self) -> bool {
        self.flags & TRANSPORT_HAS_SECONDS_TIMELINE != 0
    }
    pub const fn has_time_signature(&self) -> bool {
        self.flags & TRANSPORT_HAS_TIME_SIGNATURE != 0
    }
    pub const fn playing(&self) -> bool {
        self.flags & TRANSPORT_IS_PLAYING != 0
    }

    fn of(t: &TransportEvent) -> Transport {
        Transport {
            flags: t.flags,
            tempo: t.tempo,
            beats: t.song_pos_beats as f64 / TIME_FACTOR,
            seconds: t.song_pos_seconds as f64 / TIME_FACTOR,
            bar_start: t.bar_start as f64 / TIME_FACTOR,
            bar_number: t.bar_number,
            tsig_num: t.tsig_num,
            tsig_denom: t.tsig_denom,
        }
    }
}

/// Un evenement d'entree, a son echantillon dans le bloc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// `key` -1 : toutes les notes (norme CLAP).
    NoteOn {
        time: u32,
        key: i16,
        channel: i16,
        velocity: f64,
    },
    NoteOff {
        time: u32,
        key: i16,
        channel: i16,
    },
    Param {
        time: u32,
        id: u32,
        value: f64,
    },
    Midi {
        time: u32,
        data: [u8; 3],
    },
}

impl Event {
    pub fn time(&self) -> u32 {
        match *self {
            Event::NoteOn { time, .. }
            | Event::NoteOff { time, .. }
            | Event::Param { time, .. }
            | Event::Midi { time, .. } => time,
        }
    }
}

/// Ce que l'hote apporte a un bloc et ce qu'on lui rend : la liste des
/// evenements (triee par temps, norme CLAP), le transport, et la file de
/// sortie ou le plugin pousse la valeur de ses sorties.
pub struct Events<'a> {
    raw: *const InputEvents,
    transport: *const TransportEvent,
    out: *const OutputEvents,
    _life: PhantomData<&'a ()>,
}

impl Events<'_> {
    /// Le transport du bloc, si l'hote en donne un (jamais dans `flush`).
    pub fn transport(&self) -> Option<Transport> {
        if self.transport.is_null() {
            return None;
        }
        // SAFETY: l'hote garantit le transport valide pendant l'appel qui nous
        // l'a donne ; on le copie aussitot.
        let t = unsafe { *self.transport };
        Some(Transport::of(&t))
    }

    /// Pousse la valeur d'un reglage vers l'hote (`CLAP_EVENT_PARAM_VALUE`),
    /// a l'echantillon `time` du bloc. Rend `false` si l'hote n'a pas de file
    /// ou la refuse (pleine).
    pub fn push_param(&self, time: u32, id: u32, value: f64) -> bool {
        if self.out.is_null() {
            return false;
        }
        // SAFETY: la file de sortie est valide pendant l'appel qui nous l'a
        // donnee (comme la liste d'entree).
        let o = unsafe { &*self.out };
        let Some(push) = o.try_push else {
            return false;
        };
        let e = ParamValueEvent {
            header: EventHeader {
                size: size_of::<ParamValueEvent>() as u32,
                time,
                space_id: 0,
                kind: EV_PARAM_VALUE,
                flags: 0,
            },
            param_id: id,
            cookie: null_mut(),
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value,
        };
        push(self.out, &e.header)
    }

    pub fn len(&self) -> u32 {
        if self.raw.is_null() {
            return 0;
        }
        // SAFETY: l'hote garantit la liste valide pendant l'appel qui nous
        // l'a donnee ; `Events` ne vit pas plus longtemps (sa duree 'a).
        let l = unsafe { &*self.raw };
        l.size.map_or(0, |f| f(self.raw))
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// L'evenement `i`, s'il est d'un genre que nous lisons.
    pub fn get(&self, i: u32) -> Option<Event> {
        if self.raw.is_null() {
            return None;
        }
        // SAFETY: comme `len`.
        let l = unsafe { &*self.raw };
        let h = (l.get?)(self.raw, i);
        if h.is_null() {
            return None;
        }
        // SAFETY: l'hote rend un en-tete valide pour l'indice demande ; sa
        // taille (`size`) dit quelle structure le suit, on la verifie avant
        // de lire au-dela de l'en-tete.
        let hd = unsafe { *h };
        if hd.space_id != 0 {
            return None;
        }
        let fits = |n: usize| hd.size as usize >= n;
        match hd.kind {
            EV_NOTE_ON | EV_NOTE_OFF | EV_NOTE_CHOKE if fits(size_of::<NoteEvent>()) => {
                // SAFETY: la taille annoncee couvre un clap_event_note.
                let e = unsafe { *(h as *const NoteEvent) };
                Some(if hd.kind == EV_NOTE_ON {
                    Event::NoteOn {
                        time: hd.time,
                        key: e.key,
                        channel: e.channel,
                        velocity: e.velocity,
                    }
                } else {
                    Event::NoteOff {
                        time: hd.time,
                        key: e.key,
                        channel: e.channel,
                    }
                })
            }
            EV_PARAM_VALUE if fits(size_of::<ParamValueEvent>()) => {
                // SAFETY: la taille annoncee couvre un clap_event_param_value.
                let e = unsafe { *(h as *const ParamValueEvent) };
                Some(Event::Param {
                    time: hd.time,
                    id: e.param_id,
                    value: e.value,
                })
            }
            EV_MIDI if fits(size_of::<MidiEvent>()) => {
                // SAFETY: la taille annoncee couvre un clap_event_midi.
                let e = unsafe { *(h as *const MidiEvent) };
                Some(Event::Midi {
                    time: hd.time,
                    data: e.data,
                })
            }
            _ => None,
        }
    }
}

/// L'hote, pour lui demander un rappel sur son fil principal.
pub struct HostRef {
    raw: *const Host,
}

// SAFETY: la norme CLAP fait de `request_callback` et `request_process` des
// fonctions appelables de n'importe quel fil ; l'hote vit plus longtemps que
// le plugin.
unsafe impl Send for HostRef {}
// SAFETY: comme Send.
unsafe impl Sync for HostRef {}

impl HostRef {
    /// Demande a l'hote d'appeler `on_main_thread` bientot.
    pub fn request_callback(&self) {
        if self.raw.is_null() {
            return;
        }
        // SAFETY: le pointeur vient de `create_plugin` et l'hote le garde
        // valide tant que le plugin existe.
        let h = unsafe { &*self.raw };
        if let Some(f) = h.request_callback {
            f(self.raw);
        }
    }

    /// Demande a l'hote de rappeler `process` (le plugin dormait : un reglage
    /// arrive par `flush` doit s'entendre).
    pub fn request_process(&self) {
        if self.raw.is_null() {
            return;
        }
        // SAFETY: comme `request_callback`.
        let h = unsafe { &*self.raw };
        if let Some(f) = h.request_process {
            f(self.raw);
        }
    }
}

/// Ce qu'un instrument CLAP a nous fournit. Les appels arrivent du fil
/// principal ET du fil audio : `&self` partout, l'etat derriere des atomiques
/// ou des verrous essayes (`try_lock`) sur le fil audio.
pub trait ClapPlugin: Sized + Send + Sync + 'static {
    const ID: &'static CStr;
    const NAME: &'static CStr;
    const VENDOR: &'static CStr;
    const VERSION: &'static CStr;
    const DESCRIPTION: &'static CStr;

    fn new(host: HostRef) -> Self;
    /// Fil principal, avant le premier `process`.
    fn activate(&self, sample_rate: f64, max_frames: u32) -> bool;
    fn deactivate(&self) {}
    fn reset(&self) {}
    /// Fil audio : remplit gauche et droite. Rend `true` tant que ca sonne.
    fn process(&self, events: &Events, left: &mut [f32], right: &mut [f32]) -> bool;
    fn on_main_thread(&self) {}
    fn params(&self) -> &'static [Param];
    fn param_value(&self, id: u32) -> Option<f64>;
    fn param_text(&self, id: u32, value: f64) -> String;
    fn param_parse(&self, _id: u32, text: &str) -> Option<f64> {
        text.trim().parse().ok()
    }
    /// Les reglages arrives hors d'un `process`.
    fn flush(&self, events: &Events);
    fn save(&self) -> Vec<u8>;
    fn load(&self, data: &[u8]) -> bool;
}

/// Exporte `clap_entry` pour le type donne (une ligne dans le plugin).
#[macro_export]
macro_rules! export_clap {
    ($t:ty) => {
        #[allow(unsafe_code, non_upper_case_globals)]
        #[unsafe(no_mangle)]
        pub static clap_entry: $crate::clap::ClapEntry = $crate::clap::entry::<$t>();
    };
}

#[repr(C)]
struct Instance<P> {
    raw: RawPlugin,
    plugin: P,
}

#[repr(transparent)]
struct Features([*const c_char; 5]);

// SAFETY: des pointeurs vers des chaines statiques, jamais ecrites.
unsafe impl Sync for Features {}

static FEATURES: Features = Features([
    c"instrument".as_ptr(),
    c"synthesizer".as_ptr(),
    c"sampler".as_ptr(),
    c"stereo".as_ptr(),
    null(),
]);

struct Glue<P>(PhantomData<P>);

impl<P: ClapPlugin> Glue<P> {
    const DESC: Descriptor = Descriptor {
        clap_version: VERSION,
        id: P::ID.as_ptr(),
        name: P::NAME.as_ptr(),
        vendor: P::VENDOR.as_ptr(),
        url: c"".as_ptr(),
        manual_url: c"".as_ptr(),
        support_url: c"".as_ptr(),
        version: P::VERSION.as_ptr(),
        description: P::DESCRIPTION.as_ptr(),
        features: &FEATURES.0 as *const [*const c_char; 5] as *const *const c_char,
    };
    const FACTORY: Factory = Factory {
        get_plugin_count: f_count,
        get_plugin_descriptor: f_descriptor::<P>,
        create_plugin: f_create::<P>,
    };
    const AUDIO_PORTS: ExtAudioPorts = ExtAudioPorts {
        count: ap_count,
        get: ap_get,
    };
    const NOTE_PORTS: ExtNotePorts = ExtNotePorts {
        count: np_count,
        get: np_get,
    };
    const PARAMS: ExtParams = ExtParams {
        count: pa_count::<P>,
        get_info: pa_info::<P>,
        get_value: pa_value::<P>,
        value_to_text: pa_to_text::<P>,
        text_to_value: pa_from_text::<P>,
        flush: pa_flush::<P>,
    };
    const STATE: ExtState = ExtState {
        save: st_save::<P>,
        load: st_load::<P>,
    };

    fn desc() -> &'static Descriptor {
        &Self::DESC
    }
    fn factory() -> &'static Factory {
        &Self::FACTORY
    }
    fn audio_ports() -> &'static ExtAudioPorts {
        &Self::AUDIO_PORTS
    }
    fn note_ports() -> &'static ExtNotePorts {
        &Self::NOTE_PORTS
    }
    fn params() -> &'static ExtParams {
        &Self::PARAMS
    }
    fn state() -> &'static ExtState {
        &Self::STATE
    }
}

/// L'entree d'un plugin de type `P` (via [`export_clap!`]).
pub const fn entry<P: ClapPlugin>() -> ClapEntry {
    ClapEntry {
        clap_version: VERSION,
        init: e_init,
        deinit: e_deinit,
        get_factory: e_factory::<P>,
    }
}

extern "C" fn e_init(_path: *const c_char) -> bool {
    true
}

extern "C" fn e_deinit() {}

/// Une chaine C de l'hote, lue sans la garder.
fn cstr<'a>(p: *const c_char) -> Option<&'a CStr> {
    if p.is_null() {
        return None;
    }
    // SAFETY: l'hote passe des chaines C terminees par un zero, valides pendant
    // l'appel ; on ne les garde jamais au-dela.
    Some(unsafe { CStr::from_ptr(p) })
}

extern "C" fn e_factory<P: ClapPlugin>(id: *const c_char) -> *const c_void {
    guard(|| match cstr(id) {
        Some(s) if s == c"clap.plugin-factory" => {
            Glue::<P>::factory() as *const Factory as *const c_void
        }
        _ => null(),
    })
    .unwrap_or(null())
}

extern "C" fn f_count(_f: *const Factory) -> u32 {
    1
}

extern "C" fn f_descriptor<P: ClapPlugin>(_f: *const Factory, i: u32) -> *const Descriptor {
    if i == 0 { Glue::<P>::desc() } else { null() }
}

extern "C" fn f_create<P: ClapPlugin>(
    _f: *const Factory,
    host: *const Host,
    id: *const c_char,
) -> *const RawPlugin {
    guard(|| {
        if host.is_null() || cstr(id) != Some(P::ID) {
            return null();
        }
        let inst = Box::new(Instance {
            raw: RawPlugin {
                desc: Glue::<P>::desc(),
                plugin_data: null_mut(),
                init: p_init,
                destroy: p_destroy::<P>,
                activate: p_activate::<P>,
                deactivate: p_deactivate::<P>,
                start_processing: p_start,
                stop_processing: p_stop,
                reset: p_reset::<P>,
                process: p_process::<P>,
                get_extension: p_extension::<P>,
                on_main_thread: p_main::<P>,
            },
            plugin: P::new(HostRef { raw: host }),
        });
        let ptr = Box::into_raw(inst);
        // SAFETY: `ptr` vient de Box::into_raw, il est valide et a nous ; le
        // plugin retrouve son instance par `plugin_data`.
        unsafe {
            (*ptr).raw.plugin_data = ptr as *mut c_void;
            &raw const (*ptr).raw
        }
    })
    .unwrap_or(null())
}

/// L'instance derriere le pointeur que l'hote nous rend.
fn inst<'a, P: ClapPlugin>(p: *const RawPlugin) -> Option<&'a Instance<P>> {
    if p.is_null() {
        return None;
    }
    // SAFETY: `p` est le pointeur rendu par `f_create` (l'hote ne nous en
    // passe pas d'autre), valide jusqu'a `destroy` ; `plugin_data` y pointe
    // vers l'instance qui le contient.
    let d = unsafe { (*p).plugin_data };
    if d.is_null() {
        return None;
    }
    // SAFETY: comme ci-dessus ; seul `&` est forme, les appels concurrents
    // passent par l'etat interieur du plugin (Sync).
    Some(unsafe { &*(d as *const Instance<P>) })
}

extern "C" fn p_init(_p: *const RawPlugin) -> bool {
    true
}

extern "C" fn p_destroy<P: ClapPlugin>(p: *const RawPlugin) {
    let _ = guard(|| {
        if p.is_null() {
            return;
        }
        // SAFETY: le pointeur vient de `f_create` ; l'hote n'appelle plus rien
        // sur ce plugin apres `destroy` : on reprend la boite et on la libere.
        unsafe {
            let d = (*p).plugin_data as *mut Instance<P>;
            if !d.is_null() {
                drop(Box::from_raw(d));
            }
        }
    });
}

extern "C" fn p_activate<P: ClapPlugin>(p: *const RawPlugin, sr: f64, _min: u32, max: u32) -> bool {
    guard(|| inst::<P>(p).is_some_and(|i| i.plugin.activate(sr, max))).unwrap_or(false)
}

extern "C" fn p_deactivate<P: ClapPlugin>(p: *const RawPlugin) {
    let _ = guard(|| {
        if let Some(i) = inst::<P>(p) {
            i.plugin.deactivate();
        }
    });
}

extern "C" fn p_start(_p: *const RawPlugin) -> bool {
    true
}

extern "C" fn p_stop(_p: *const RawPlugin) {}

extern "C" fn p_reset<P: ClapPlugin>(p: *const RawPlugin) {
    let _ = guard(|| {
        if let Some(i) = inst::<P>(p) {
            i.plugin.reset();
        }
    });
}

extern "C" fn p_process<P: ClapPlugin>(p: *const RawPlugin, pr: *const Process) -> i32 {
    guard(|| {
        let Some(i) = inst::<P>(p) else {
            return PROCESS_ERROR;
        };
        if pr.is_null() {
            return PROCESS_ERROR;
        }
        // SAFETY: l'hote garantit le bloc valide pendant l'appel.
        let pr = unsafe { &*pr };
        let n = pr.frames_count as usize;
        if pr.audio_outputs_count < 1 || pr.audio_outputs.is_null() {
            return PROCESS_ERROR;
        }
        // SAFETY: au moins une sortie, valide pendant l'appel.
        let out = unsafe { &*pr.audio_outputs };
        if out.channel_count < 2 || out.data32.is_null() {
            return PROCESS_ERROR;
        }
        // SAFETY: deux canaux de `n` flottants chacun, valides pendant
        // l'appel ; nous n'avons aucune entree audio, donc rien ne les lit.
        let (lp, rp) = unsafe { (*out.data32, *out.data32.add(1)) };
        if lp.is_null() || rp.is_null() || lp == rp {
            return PROCESS_ERROR;
        }
        // SAFETY: deux tampons distincts (verifie ci-dessus), de `n` valeurs.
        let (l, r) = unsafe {
            (
                std::slice::from_raw_parts_mut(lp, n),
                std::slice::from_raw_parts_mut(rp, n),
            )
        };
        let ev = Events {
            raw: pr.in_events,
            transport: pr.transport,
            out: pr.out_events,
            _life: PhantomData,
        };
        if i.plugin.process(&ev, l, r) {
            PROCESS_CONTINUE
        } else {
            PROCESS_SLEEP
        }
    })
    .unwrap_or(PROCESS_ERROR)
}

extern "C" fn p_extension<P: ClapPlugin>(_p: *const RawPlugin, id: *const c_char) -> *const c_void {
    guard(|| match cstr(id).map(CStr::to_bytes) {
        Some(b"clap.params") => Glue::<P>::params() as *const ExtParams as *const c_void,
        Some(b"clap.state") => Glue::<P>::state() as *const ExtState as *const c_void,
        Some(b"clap.audio-ports") => {
            Glue::<P>::audio_ports() as *const ExtAudioPorts as *const c_void
        }
        Some(b"clap.note-ports") => Glue::<P>::note_ports() as *const ExtNotePorts as *const c_void,
        _ => null(),
    })
    .unwrap_or(null())
}

extern "C" fn p_main<P: ClapPlugin>(p: *const RawPlugin) {
    let _ = guard(|| {
        if let Some(i) = inst::<P>(p) {
            i.plugin.on_main_thread();
        }
    });
}

/// Copie `s` dans un tampon C de taille fixe (tronque, toujours termine).
fn put_str(dst: &mut [c_char], s: &str) {
    let Some(room) = dst.len().checked_sub(1) else {
        return;
    };
    let b = s.as_bytes();
    let n = b.len().min(room);
    for (d, &c) in dst.iter_mut().zip(&b[..n]) {
        *d = c as c_char;
    }
    dst[n] = 0;
}

extern "C" fn ap_count(_p: *const RawPlugin, is_input: bool) -> u32 {
    if is_input { 0 } else { 1 }
}

extern "C" fn ap_get(
    _p: *const RawPlugin,
    i: u32,
    is_input: bool,
    info: *mut AudioPortInfo,
) -> bool {
    if is_input || i != 0 || info.is_null() {
        return false;
    }
    // SAFETY: l'hote passe une structure a remplir, valide pendant l'appel.
    let info = unsafe { &mut *info };
    info.id = 0;
    put_str(&mut info.name, "Out");
    info.flags = 1;
    info.channel_count = 2;
    info.port_type = c"stereo".as_ptr();
    info.in_place_pair = u32::MAX;
    true
}

extern "C" fn np_count(_p: *const RawPlugin, is_input: bool) -> u32 {
    if is_input { 1 } else { 0 }
}

extern "C" fn np_get(
    _p: *const RawPlugin,
    i: u32,
    is_input: bool,
    info: *mut NotePortInfo,
) -> bool {
    if !is_input || i != 0 || info.is_null() {
        return false;
    }
    // SAFETY: l'hote passe une structure a remplir, valide pendant l'appel.
    let info = unsafe { &mut *info };
    info.id = 0;
    info.supported_dialects = DIALECT_CLAP | DIALECT_MIDI;
    info.preferred_dialect = DIALECT_MIDI;
    put_str(&mut info.name, "Notes");
    true
}

extern "C" fn pa_count<P: ClapPlugin>(p: *const RawPlugin) -> u32 {
    guard(|| inst::<P>(p).map_or(0, |i| i.plugin.params().len() as u32)).unwrap_or(0)
}

extern "C" fn pa_info<P: ClapPlugin>(p: *const RawPlugin, idx: u32, info: *mut ParamInfo) -> bool {
    guard(|| {
        let Some(i) = inst::<P>(p) else { return false };
        let Some(pm) = i.plugin.params().get(idx as usize) else {
            return false;
        };
        if info.is_null() {
            return false;
        }
        // SAFETY: l'hote passe une structure a remplir, valide pendant l'appel.
        let info = unsafe { &mut *info };
        info.id = pm.id;
        info.flags = pm.flags();
        info.cookie = null_mut();
        put_str(&mut info.name, pm.name);
        put_str(&mut info.module, "");
        info.min_value = pm.min;
        info.max_value = pm.max;
        info.default_value = pm.default;
        true
    })
    .unwrap_or(false)
}

extern "C" fn pa_value<P: ClapPlugin>(p: *const RawPlugin, id: u32, out: *mut f64) -> bool {
    guard(|| {
        let Some(v) = inst::<P>(p).and_then(|i| i.plugin.param_value(id)) else {
            return false;
        };
        if out.is_null() {
            return false;
        }
        // SAFETY: l'hote passe ou ecrire la valeur, valide pendant l'appel.
        unsafe { *out = v };
        true
    })
    .unwrap_or(false)
}

extern "C" fn pa_to_text<P: ClapPlugin>(
    p: *const RawPlugin,
    id: u32,
    v: f64,
    buf: *mut c_char,
    cap: u32,
) -> bool {
    guard(|| {
        let Some(i) = inst::<P>(p) else { return false };
        if buf.is_null() || cap == 0 {
            return false;
        }
        let s = i.plugin.param_text(id, v);
        // SAFETY: l'hote passe un tampon de `cap` caracteres, valide pendant
        // l'appel.
        let dst = unsafe { std::slice::from_raw_parts_mut(buf, cap as usize) };
        put_str(dst, &s);
        true
    })
    .unwrap_or(false)
}

extern "C" fn pa_from_text<P: ClapPlugin>(
    p: *const RawPlugin,
    id: u32,
    text: *const c_char,
    out: *mut f64,
) -> bool {
    guard(|| {
        let Some(i) = inst::<P>(p) else { return false };
        let Some(t) = cstr(text).and_then(|c| c.to_str().ok()) else {
            return false;
        };
        let Some(v) = i.plugin.param_parse(id, t) else {
            return false;
        };
        if out.is_null() {
            return false;
        }
        // SAFETY: l'hote passe ou ecrire la valeur, valide pendant l'appel.
        unsafe { *out = v };
        true
    })
    .unwrap_or(false)
}

extern "C" fn pa_flush<P: ClapPlugin>(
    p: *const RawPlugin,
    ev: *const InputEvents,
    out: *const OutputEvents,
) {
    let _ = guard(|| {
        if let Some(i) = inst::<P>(p) {
            i.plugin.flush(&Events {
                raw: ev,
                transport: null(),
                out,
                _life: PhantomData,
            });
        }
    });
}

extern "C" fn st_save<P: ClapPlugin>(p: *const RawPlugin, s: *const OStream) -> bool {
    guard(|| {
        let Some(i) = inst::<P>(p) else { return false };
        if s.is_null() {
            return false;
        }
        // SAFETY: le flux est valide pendant l'appel.
        let Some(write) = (unsafe { (*s).write }) else {
            return false;
        };
        let data = i.plugin.save();
        let mut at = 0;
        while at < data.len() {
            let rest = &data[at..];
            let n = write(s, rest.as_ptr() as *const c_void, rest.len() as u64);
            if n <= 0 {
                return false;
            }
            at += n as usize;
        }
        true
    })
    .unwrap_or(false)
}

/// Un etat ne depasse jamais cette taille (un garde contre un flux sans fin).
const STATE_MAX: usize = 64 << 20;

extern "C" fn st_load<P: ClapPlugin>(p: *const RawPlugin, s: *const IStream) -> bool {
    guard(|| {
        let Some(i) = inst::<P>(p) else { return false };
        if s.is_null() {
            return false;
        }
        // SAFETY: le flux est valide pendant l'appel.
        let Some(read) = (unsafe { (*s).read }) else {
            return false;
        };
        let mut data = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = read(s, buf.as_mut_ptr() as *mut c_void, buf.len() as u64);
            if n < 0 {
                return false;
            }
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..(n as usize).min(buf.len())]);
            if data.len() > STATE_MAX {
                return false;
            }
        }
        i.plugin.load(&data)
    })
    .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Le faux hote des tests.

/// Ce que le faux hote envoie dans un bloc.
#[derive(Clone, Copy, Debug)]
pub enum BenchEvent {
    NoteOn { time: u32, key: i16, velocity: f64 },
    NoteOff { time: u32, key: i16 },
    Param { time: u32, id: u32, value: f64 },
    Midi { time: u32, data: [u8; 3] },
}

/// Un evenement tel que l'hote le range (assez grand pour chaque genre).
#[repr(C)]
#[derive(Clone, Copy)]
union RawEvent {
    header: EventHeader,
    note: NoteEvent,
    param: ParamValueEvent,
    midi: MidiEvent,
}

fn raw_event(e: BenchEvent) -> RawEvent {
    let head = |time: u32, kind: u16, size: usize| EventHeader {
        size: size as u32,
        time,
        space_id: 0,
        kind,
        flags: 0,
    };
    match e {
        BenchEvent::NoteOn {
            time,
            key,
            velocity,
        } => RawEvent {
            note: NoteEvent {
                header: head(time, EV_NOTE_ON, size_of::<NoteEvent>()),
                note_id: -1,
                port_index: 0,
                channel: 0,
                key,
                velocity,
            },
        },
        BenchEvent::NoteOff { time, key } => RawEvent {
            note: NoteEvent {
                header: head(time, EV_NOTE_OFF, size_of::<NoteEvent>()),
                note_id: -1,
                port_index: 0,
                channel: 0,
                key,
                velocity: 0.0,
            },
        },
        BenchEvent::Param { time, id, value } => RawEvent {
            param: ParamValueEvent {
                header: head(time, EV_PARAM_VALUE, size_of::<ParamValueEvent>()),
                param_id: id,
                cookie: null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value,
            },
        },
        BenchEvent::Midi { time, data } => RawEvent {
            midi: MidiEvent {
                header: head(time, EV_MIDI, size_of::<MidiEvent>()),
                port_index: 0,
                data,
            },
        },
    }
}

/// Ce que le faux hote compte : les rappels demandes sur le fil principal,
/// et les `process` demandes.
#[derive(Default)]
struct BenchHost {
    callbacks: std::sync::atomic::AtomicU32,
    processes: std::sync::atomic::AtomicU32,
}

/// Le compteur du banc derriere `host_data`.
fn bench_host<'a>(h: *const Host) -> Option<&'a BenchHost> {
    if h.is_null() {
        return None;
    }
    // SAFETY: `host_data` pointe vers les compteurs du banc, qui vivent plus
    // longtemps que le plugin (le banc detruit le plugin d'abord).
    unsafe {
        let d = (*h).host_data as *const BenchHost;
        (!d.is_null()).then(|| &*d)
    }
}

extern "C" fn bh_callback(h: *const Host) {
    if let Some(b) = bench_host(h) {
        b.callbacks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

extern "C" fn bh_process(h: *const Host) {
    if let Some(b) = bench_host(h) {
        b.processes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

extern "C" fn be_size(l: *const InputEvents) -> u32 {
    // SAFETY: `ctx` pointe vers le Vec du bloc en cours (voir `Bench::events`).
    unsafe { (*((*l).ctx as *const Vec<RawEvent>)).len() as u32 }
}

extern "C" fn be_get(l: *const InputEvents, i: u32) -> *const EventHeader {
    // SAFETY: comme `be_size` ; l'indice est verifie.
    unsafe {
        let v = &*((*l).ctx as *const Vec<RawEvent>);
        v.get(i as usize).map_or(null(), |e| &raw const e.header)
    }
}

/// Ce que le plugin a pousse vers l'hote : (echantillon, reglage, valeur).
type OutLog = std::cell::RefCell<Vec<(u32, u32, f64)>>;

extern "C" fn bo_push(l: *const OutputEvents, e: *const EventHeader) -> bool {
    if l.is_null() || e.is_null() {
        return false;
    }
    // SAFETY: `ctx` pointe vers le journal du banc (`Bench::out`), qui vit
    // plus longtemps que l'appel ; `e` vers un evenement du plugin, valide
    // pendant l'appel, dont la taille annoncee est verifiee avant la lecture.
    unsafe {
        let log = (*l).ctx as *const OutLog;
        let h = *e;
        if !log.is_null()
            && h.kind == EV_PARAM_VALUE
            && h.size as usize >= size_of::<ParamValueEvent>()
        {
            let p = *(e as *const ParamValueEvent);
            (*log).borrow_mut().push((h.time, p.param_id, p.value));
        }
    }
    true
}

extern "C" fn bs_write(s: *const OStream, buf: *const c_void, n: u64) -> i64 {
    // SAFETY: `ctx` pointe vers le Vec de `Bench::save`, `buf` vers `n`
    // octets du plugin. On n'en prend que 7 a la fois : la boucle d'ecriture
    // du plugin est jugee avec.
    unsafe {
        let v = &mut *((*s).ctx as *mut Vec<u8>);
        let k = (n as usize).min(7);
        v.extend_from_slice(std::slice::from_raw_parts(buf as *const u8, k));
        k as i64
    }
}

struct ReadCursor<'a> {
    data: &'a [u8],
    at: usize,
}

extern "C" fn bs_read(s: *const IStream, buf: *mut c_void, n: u64) -> i64 {
    // SAFETY: `ctx` pointe vers le curseur de `Bench::load`, `buf` vers `n`
    // octets a remplir. 100 au plus : la boucle de lecture est jugee avec.
    unsafe {
        let c = &mut *((*s).ctx as *mut ReadCursor);
        let k = (n as usize).min(100).min(c.data.len() - c.at);
        std::ptr::copy_nonoverlapping(c.data.as_ptr().add(c.at), buf as *mut u8, k);
        c.at += k;
        k as i64
    }
}

/// Un reglage tel que le faux hote le lit.
#[derive(Clone, Debug, PartialEq)]
pub struct BenchParam {
    pub id: u32,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// Les drapeaux CLAP (`flags` de `clap_param_info`).
    pub flags: u32,
}

impl BenchParam {
    pub fn readonly(&self) -> bool {
        self.flags & PARAM_IS_READONLY != 0
    }
    pub fn automatable(&self) -> bool {
        self.flags & PARAM_IS_AUTOMATABLE != 0
    }
}

/// Le faux hote : un plugin `P` mene par ses pointeurs C, comme REAPER le
/// ferait (entree, fabrique, creation, activation, blocs, extensions).
pub struct Bench<P: ClapPlugin> {
    plugin: *const RawPlugin,
    host: Box<Host>,
    counts: Box<BenchHost>,
    transport: std::cell::Cell<Option<Transport>>,
    out: Box<OutLog>,
    _p: PhantomData<P>,
}

impl<P: ClapPlugin> Bench<P> {
    pub fn new(sample_rate: f64, max_frames: u32) -> Option<Bench<P>> {
        let e = entry::<P>();
        if !(e.init)(c"bench".as_ptr()) {
            return None;
        }
        let f = (e.get_factory)(c"clap.plugin-factory".as_ptr()) as *const Factory;
        if f.is_null() || !(e.get_factory)(c"other".as_ptr()).is_null() {
            return None;
        }
        // SAFETY: la fabrique rendue est statique.
        let fac = unsafe { &*f };
        if (fac.get_plugin_count)(f) != 1 {
            return None;
        }
        let d = (fac.get_plugin_descriptor)(f, 0);
        // SAFETY: le descripteur rendu est statique, ses chaines aussi.
        if d.is_null() || cstr(unsafe { (*d).id }) != Some(P::ID) {
            return None;
        }
        let counts = Box::new(BenchHost::default());
        let host = Box::new(Host {
            clap_version: VERSION,
            host_data: &*counts as *const BenchHost as *mut c_void,
            name: c"bench".as_ptr(),
            vendor: c"cp".as_ptr(),
            url: c"".as_ptr(),
            version: c"1".as_ptr(),
            get_extension: None,
            request_restart: None,
            request_process: Some(bh_process),
            request_callback: Some(bh_callback),
        });
        if !(fac.create_plugin)(f, &*host, c"not.this.one".as_ptr()).is_null() {
            return None;
        }
        let p = (fac.create_plugin)(f, &*host, P::ID.as_ptr());
        if p.is_null() {
            return None;
        }
        let b = Bench {
            plugin: p,
            host,
            counts,
            transport: std::cell::Cell::new(None),
            out: Box::new(OutLog::default()),
            _p: PhantomData,
        };
        let r = b.raw();
        let ok =
            (r.init)(p) && (r.activate)(p, sample_rate, 1, max_frames) && (r.start_processing)(p);
        ok.then_some(b)
    }

    fn raw(&self) -> &RawPlugin {
        // SAFETY: le plugin vit jusqu'au Drop du banc.
        unsafe { &*self.plugin }
    }

    fn ext<T>(&self, id: &CStr) -> Option<&T> {
        let x = (self.raw().get_extension)(self.plugin, id.as_ptr());
        // SAFETY: une extension rendue est statique, du type que la norme
        // associe a son nom.
        (!x.is_null()).then(|| unsafe { &*(x as *const T) })
    }

    /// Combien de fois le plugin a demande un rappel sur le fil principal.
    pub fn callbacks(&self) -> u32 {
        let _ = &self.host;
        self.counts
            .callbacks
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Combien de fois le plugin a demande un `process` (`request_process`).
    pub fn process_requests(&self) -> u32 {
        self.counts
            .processes
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Le transport donne aux blocs suivants (`None` : l'hote n'en donne pas).
    pub fn set_transport(&self, t: Option<Transport>) {
        self.transport.set(t);
    }

    /// Ce que le plugin a pousse vers l'hote depuis le dernier appel :
    /// (echantillon, reglage, valeur), dans l'ordre.
    pub fn take_out(&self) -> Vec<(u32, u32, f64)> {
        std::mem::take(&mut *self.out.borrow_mut())
    }

    fn out_events(&self) -> OutputEvents {
        OutputEvents {
            ctx: &*self.out as *const OutLog as *mut c_void,
            try_push: Some(bo_push),
        }
    }

    pub fn main_thread(&self) {
        (self.raw().on_main_thread)(self.plugin);
    }

    fn with_events<T>(events: &[BenchEvent], f: impl FnOnce(&InputEvents) -> T) -> T {
        let v: Vec<RawEvent> = events.iter().map(|e| raw_event(*e)).collect();
        let list = InputEvents {
            ctx: &v as *const Vec<RawEvent> as *mut c_void,
            size: Some(be_size),
            get: Some(be_get),
        };
        f(&list)
    }

    /// Un bloc : (gauche, droite, statut CLAP).
    pub fn process(&self, frames: u32, events: &[BenchEvent]) -> (Vec<f32>, Vec<f32>, i32) {
        let mut l = vec![9.0f32; frames as usize];
        let mut r = vec![9.0f32; frames as usize];
        let mut ptrs = [l.as_mut_ptr(), r.as_mut_ptr()];
        let mut out = AudioBuffer {
            data32: ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let oe = self.out_events();
        let tr = self.transport.get().map(|t| TransportEvent {
            header: EventHeader {
                size: size_of::<TransportEvent>() as u32,
                time: 0,
                space_id: 0,
                kind: EV_TRANSPORT,
                flags: 0,
            },
            flags: t.flags,
            song_pos_beats: (t.beats * TIME_FACTOR).round() as i64,
            song_pos_seconds: (t.seconds * TIME_FACTOR).round() as i64,
            tempo: t.tempo,
            tempo_inc: 0.0,
            loop_start_beats: 0,
            loop_end_beats: 0,
            loop_start_seconds: 0,
            loop_end_seconds: 0,
            bar_start: (t.bar_start * TIME_FACTOR).round() as i64,
            bar_number: t.bar_number,
            tsig_num: t.tsig_num,
            tsig_denom: t.tsig_denom,
        });
        let st = Self::with_events(events, |ie| {
            let pr = Process {
                steady_time: -1,
                frames_count: frames,
                transport: tr.as_ref().map_or(null(), |t| t as *const TransportEvent),
                audio_inputs: null(),
                audio_outputs: &mut out,
                audio_inputs_count: 0,
                audio_outputs_count: 1,
                in_events: ie,
                out_events: &oe,
            };
            (self.raw().process)(self.plugin, &pr)
        });
        (l, r, st)
    }

    pub fn params(&self) -> Vec<BenchParam> {
        let Some(e) = self.ext::<ExtParams>(c"clap.params") else {
            return Vec::new();
        };
        (0..(e.count)(self.plugin))
            .filter_map(|i| {
                let mut info = ParamInfo {
                    id: 0,
                    flags: 0,
                    cookie: null_mut(),
                    name: [0; NAME_SIZE],
                    module: [0; PATH_SIZE],
                    min_value: 0.0,
                    max_value: 0.0,
                    default_value: 0.0,
                };
                (e.get_info)(self.plugin, i, &mut info).then(|| BenchParam {
                    id: info.id,
                    name: cstr(info.name.as_ptr())
                        .map(|c| c.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    min: info.min_value,
                    max: info.max_value,
                    default: info.default_value,
                    flags: info.flags,
                })
            })
            .collect()
    }

    pub fn value(&self, id: u32) -> Option<f64> {
        let e = self.ext::<ExtParams>(c"clap.params")?;
        let mut v = 0.0;
        (e.get_value)(self.plugin, id, &mut v).then_some(v)
    }

    pub fn text(&self, id: u32, v: f64) -> Option<String> {
        let e = self.ext::<ExtParams>(c"clap.params")?;
        let mut buf = [0 as c_char; 64];
        (e.value_to_text)(self.plugin, id, v, buf.as_mut_ptr(), buf.len() as u32)
            .then(|| cstr(buf.as_ptr()).map(|c| c.to_string_lossy().into_owned()))
            .flatten()
    }

    pub fn parse(&self, id: u32, text: &str) -> Option<f64> {
        let e = self.ext::<ExtParams>(c"clap.params")?;
        let c = std::ffi::CString::new(text).ok()?;
        let mut v = 0.0;
        (e.text_to_value)(self.plugin, id, c.as_ptr(), &mut v).then_some(v)
    }

    pub fn flush(&self, events: &[BenchEvent]) {
        let Some(e) = self.ext::<ExtParams>(c"clap.params") else {
            return;
        };
        let oe = self.out_events();
        Self::with_events(events, |ie| (e.flush)(self.plugin, ie, &oe));
    }

    pub fn save(&self) -> Option<Vec<u8>> {
        let e = self.ext::<ExtState>(c"clap.state")?;
        let mut v: Vec<u8> = Vec::new();
        let s = OStream {
            ctx: &mut v as *mut Vec<u8> as *mut c_void,
            write: Some(bs_write),
        };
        (e.save)(self.plugin, &s).then_some(v)
    }

    pub fn load(&self, data: &[u8]) -> bool {
        let Some(e) = self.ext::<ExtState>(c"clap.state") else {
            return false;
        };
        let mut c = ReadCursor { data, at: 0 };
        let s = IStream {
            ctx: &mut c as *mut ReadCursor as *mut c_void,
            read: Some(bs_read),
        };
        (e.load)(self.plugin, &s)
    }

    /// (sorties audio, canaux de la premiere, entrees de notes, dialecte
    /// prefere).
    pub fn ports(&self) -> (u32, u32, u32, u32) {
        let (mut outs, mut ch, mut notes, mut dialect) = (0, 0, 0, 0);
        if let Some(a) = self.ext::<ExtAudioPorts>(c"clap.audio-ports") {
            outs = (a.count)(self.plugin, false);
            let mut info = AudioPortInfo {
                id: 9,
                name: [0; NAME_SIZE],
                flags: 0,
                channel_count: 0,
                port_type: null(),
                in_place_pair: 0,
            };
            if (a.get)(self.plugin, 0, false, &mut info) {
                ch = info.channel_count;
            }
        }
        if let Some(n) = self.ext::<ExtNotePorts>(c"clap.note-ports") {
            notes = (n.count)(self.plugin, true);
            let mut info = NotePortInfo {
                id: 9,
                supported_dialects: 0,
                preferred_dialect: 0,
                name: [0; NAME_SIZE],
            };
            if (n.get)(self.plugin, 0, true, &mut info) {
                dialect = info.preferred_dialect;
            }
        }
        (outs, ch, notes, dialect)
    }
}

impl<P: ClapPlugin> Drop for Bench<P> {
    fn drop(&mut self) {
        let r = self.raw();
        (r.stop_processing)(self.plugin);
        (r.deactivate)(self.plugin);
        (r.destroy)(self.plugin);
        (entry::<P>().deinit)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Un plugin minuscule : un reglage (le volume d'un bruit constant), les
    /// notes comptees.
    struct Tiny {
        host: HostRef,
        level: AtomicU64,
        notes: Mutex<Vec<i16>>,
    }

    static TINY_PARAMS: [Param; 2] = [
        Param::unit(7, "Level", 0.5),
        Param {
            readonly: true,
            automatable: false,
            ..Param::unit(8, "Tempo Out", 0.0)
        },
    ];

    impl ClapPlugin for Tiny {
        const ID: &'static CStr = c"cp.test.tiny";
        const NAME: &'static CStr = c"Tiny";
        const VENDOR: &'static CStr = c"CP Studio";
        const VERSION: &'static CStr = c"0.1";
        const DESCRIPTION: &'static CStr = c"test";

        fn new(host: HostRef) -> Tiny {
            Tiny {
                host,
                level: AtomicU64::new(0.5f64.to_bits()),
                notes: Mutex::new(Vec::new()),
            }
        }
        fn activate(&self, _sr: f64, _max: u32) -> bool {
            true
        }
        fn process(&self, ev: &Events, l: &mut [f32], r: &mut [f32]) -> bool {
            for i in 0..ev.len() {
                match ev.get(i) {
                    Some(Event::NoteOn { key, .. }) => self.notes.lock().unwrap().push(key),
                    Some(Event::Param { id: 7, value, .. }) => {
                        self.level.store(value.to_bits(), Ordering::Relaxed)
                    }
                    Some(Event::Midi { data, .. }) => {
                        self.notes.lock().unwrap().push(-(data[1] as i16));
                        self.host.request_callback();
                    }
                    _ => {}
                }
            }
            // Le tempo du transport, rendu a l'hote comme une sortie.
            if let Some(t) = ev.transport().filter(|t| t.has_tempo()) {
                ev.push_param(l.len() as u32 - 1, 8, t.tempo / 1000.0);
                if t.playing() {
                    self.host.request_process();
                }
            }
            let v = f64::from_bits(self.level.load(Ordering::Relaxed)) as f32;
            l.fill(v);
            r.fill(-v);
            v > 0.0
        }
        fn params(&self) -> &'static [Param] {
            &TINY_PARAMS
        }
        fn param_value(&self, id: u32) -> Option<f64> {
            (id == 7).then(|| f64::from_bits(self.level.load(Ordering::Relaxed)))
        }
        fn param_text(&self, _id: u32, v: f64) -> String {
            format!("{:.0} %", v * 100.0)
        }
        fn flush(&self, ev: &Events) {
            for i in 0..ev.len() {
                if let Some(Event::Param { id: 7, value, .. }) = ev.get(i) {
                    self.level.store(value.to_bits(), Ordering::Relaxed);
                }
            }
        }
        fn save(&self) -> Vec<u8> {
            format!(
                "level={}",
                f64::from_bits(self.level.load(Ordering::Relaxed))
            )
            .into_bytes()
        }
        fn load(&self, d: &[u8]) -> bool {
            let Some(v) = std::str::from_utf8(d)
                .ok()
                .and_then(|s| s.strip_prefix("level="))
                .and_then(|s| s.parse::<f64>().ok())
            else {
                return false;
            };
            self.level.store(v.to_bits(), Ordering::Relaxed);
            true
        }
    }

    #[test]
    fn the_whole_clap_path_through_the_c_pointers() {
        let b = Bench::<Tiny>::new(48000.0, 512).expect("plugin cree et active");
        assert_eq!(b.ports(), (1, 2, 1, DIALECT_MIDI));
        let ps = b.params();
        assert_eq!(ps.len(), 2);
        assert_eq!(
            (ps[0].id, ps[0].name.as_str(), ps[0].default),
            (7, "Level", 0.5)
        );
        // Les drapeaux : un reglage ordinaire s'automatise, une sortie se lit.
        assert!(ps[0].automatable() && !ps[0].readonly());
        assert!(ps[1].readonly() && !ps[1].automatable());
        assert_eq!(ps[0].flags, PARAM_IS_AUTOMATABLE);
        assert_eq!(ps[1].flags, PARAM_IS_READONLY);
        assert_eq!(b.text(7, 0.25).as_deref(), Some("25 %"));
        assert_eq!(b.parse(7, " 0.3 "), Some(0.3));
        let (l, r, st) = b.process(
            64,
            &[BenchEvent::NoteOn {
                time: 3,
                key: 60,
                velocity: 0.8,
            }],
        );
        assert_eq!(st, PROCESS_CONTINUE);
        assert!(l.iter().all(|&x| x == 0.5) && r.iter().all(|&x| x == -0.5));
        b.flush(&[BenchEvent::Param {
            time: 0,
            id: 7,
            value: 0.0,
        }]);
        assert_eq!(b.value(7), Some(0.0));
        let (_, _, st) = b.process(
            16,
            &[BenchEvent::Midi {
                time: 0,
                data: [0x90, 64, 100],
            }],
        );
        assert_eq!(st, PROCESS_SLEEP);
        assert_eq!(b.callbacks(), 1);
        // L'etat traverse les flux par petits morceaux.
        b.flush(&[BenchEvent::Param {
            time: 0,
            id: 7,
            value: 0.123456789,
        }]);
        let saved = b.save().unwrap();
        assert!(saved.len() > 7);
        b.flush(&[BenchEvent::Param {
            time: 0,
            id: 7,
            value: 1.0,
        }]);
        assert!(b.load(&saved));
        assert_eq!(b.value(7), Some(0.123456789));
        assert!(!b.load(b"garbage"));
        assert_eq!(b.value(99), None);
    }

    #[test]
    fn the_transport_reaches_the_plugin_and_outputs_come_back() {
        let b = Bench::<Tiny>::new(44100.0, 256).unwrap();
        // Sans transport : rien a rendre.
        let _ = b.process(64, &[]);
        assert!(b.take_out().is_empty());
        // Un transport qui joue a 128 BPM, en 3/4, a la mesure 5.
        let t = Transport {
            flags: TRANSPORT_HAS_TEMPO
                | TRANSPORT_HAS_BEATS_TIMELINE
                | TRANSPORT_HAS_TIME_SIGNATURE
                | TRANSPORT_IS_PLAYING,
            tempo: 128.0,
            beats: 12.75,
            seconds: 0.0,
            bar_start: 12.0,
            bar_number: 4,
            tsig_num: 3,
            tsig_denom: 4,
        };
        assert!(t.playing() && t.has_beats() && t.has_time_signature());
        assert!(!t.has_seconds());
        b.set_transport(Some(t));
        let _ = b.process(64, &[]);
        assert_eq!(b.take_out(), vec![(63, 8, 0.128)]);
        assert_eq!(b.process_requests(), 1);
        // La position traverse la virgule fixe sans perte (2^31 par temps).
        let tr = TransportEvent {
            header: EventHeader {
                size: size_of::<TransportEvent>() as u32,
                time: 0,
                space_id: 0,
                kind: EV_TRANSPORT,
                flags: 0,
            },
            flags: t.flags,
            song_pos_beats: (12.75 * TIME_FACTOR) as i64,
            song_pos_seconds: 0,
            tempo: 128.0,
            tempo_inc: 0.0,
            loop_start_beats: 0,
            loop_end_beats: 0,
            loop_start_seconds: 0,
            loop_end_seconds: 0,
            bar_start: (12.0 * TIME_FACTOR) as i64,
            bar_number: 4,
            tsig_num: 3,
            tsig_denom: 4,
        };
        assert_eq!(Transport::of(&tr), t);
        // La disposition de la norme : 104 octets, le tempo a 40.
        assert_eq!(size_of::<TransportEvent>(), 104);
        assert_eq!(std::mem::offset_of!(TransportEvent, tempo), 40);
        assert_eq!(std::mem::offset_of!(TransportEvent, tsig_denom), 102);
        b.set_transport(None);
        let _ = b.process(64, &[]);
        assert!(b.take_out().is_empty());
    }
}
