//! « CP Source » : la Source de la WorkStation en plugin CLAP. Le moteur est
//! `cp_source` (pur, teste a part) ; ici, seulement ce qui le relie a REAPER :
//! les reglages (ceux du moteur, dont « Sample », « Sample B », « Sample C » :
//! la boite aux lettres du son de chaque couche), les notes (CLAP ou MIDI, a
//! l'echantillon pres), le transport, les sorties, l'etat.
//!
//! Les fils : REAPER appelle depuis son fil principal (reglages lus, etat,
//! rappels) et depuis son fil audio (`process`). Les valeurs vivent dans des
//! atomiques : le fil principal n'ecrit QUE la, et le fil audio les recopie
//! dans le moteur au debut de chaque bloc (un HOLD pose pendant que le plugin
//! dormait n'est pas perdu) ; les evenements du bloc, eux, tombent a leur
//! echantillon. Le moteur est derriere un verrou que le fil audio ESSAIE
//! seulement (jamais d'attente) et que le fil principal ne prend qu'a
//! l'activation. Un son se charge sur le fil principal (lu hors de tout
//! verrou du moteur) et passe au fil audio par une case essayee ; aucun son
//! n'est libere sur le fil audio (le fil principal garde une copie de chacun,
//! et ne lache que ceux que plus personne ne tient).
//!
//! LA MODULATION INTERNE (`cp_source::modu`) : 33 reglages apres les 128
//! premiers. « Mod Table » (128) est la porte de la table : le module poste son
//! texte dans la memoire partagee du processus (`cp_source::modlive`), au
//! numero de ce plugin, puis demande le texte du reglage ; repondre la prend
//! et la valide, sur le fil principal (aucun reglage ecrit, aucun fichier,
//! aucun pas d'annulation ; a defaut `mod_<n>.txt`, puis `n` dans le
//! reglage) ; « Depth 1 » a « Depth 32 » (129..160)
//! sont les profondeurs des routes, des parametres CLAP comme les autres : a
//! l'echantillon de leur evenement, automatisables, enregistres. La table
//! passe au fil audio par une case essayee, avec son numero : le fil audio
//! la COPIE dans le moteur (aucune allocation) et la laisse dans la case ;
//! le fil principal seul la remplace et la libere. Un reglage venu apres elle
//! (« A On », 161) se pose a la fin : aucun rang ne bouge jamais.
//!
//! L'etat « CPSRC4 » : une ligne `nom=valeur` par reglage enregistre (ni les
//! boites aux lettres, ni les sorties, ni HOLD ; les profondeurs oui), puis
//! `slot<l>` et `path<l>` par couche, puis `modslot=<n>` et la table, chaque
//! ligne precedee de `mod ` (un projet rouvert n'a besoin d'aucun fichier).
//! CPSRC1, CPSRC2 et CPSRC3 se relisent : tout reglage absent reprend son
//! defaut (un etat v0.2 sonne comme en v0.2), sans table (aucune route).
//! L'accord accroche du bourdon Keys n'y est pas : un etat relu (projet,
//! preset) le relache, le silence jusqu'a la prochaine note.

use std::ffi::CStr;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex};

use cp_source::modlive;
use cp_source::modu::{self, Table};
use cp_source::{
    Engine, LAYERS, N_PARAMS, OUTPUTS, PARAMS, Sample, Transport as SrcTransport, is_output,
    is_saved, mailbox, p, param_parse, param_text,
};
use cp_sys::clap::{ClapPlugin, Event, Events, HostRef, Param, Transport};
use cp_sys::shm::Shared;

const fn param_list() -> [Param; N_PARAMS] {
    let mut out = [Param::unit(0, "", 0.0); N_PARAMS];
    let mut i = 0;
    while i < N_PARAMS {
        out[i] = Param::unit(i as u32, PARAMS[i].0, PARAMS[i].1);
        // Les sorties se lisent seulement ; HOLD est un geste, « Mod Table »
        // une boite : aucun ne s'automatise.
        if i >= p::ENV_OUT && i <= p::VOICES_OUT {
            out[i].readonly = true;
            out[i].automatable = false;
        }
        if i == p::HOLD || i == modu::MAILBOX {
            out[i].automatable = false;
        }
        i += 1;
    }
    out
}

/// Un reglage que l'etat garde : ceux du son ([`is_saved`]) et les
/// profondeurs.
fn saved(i: usize) -> bool {
    is_saved(i) || modu::route_of(i).is_some()
}

static PARAM_LIST: [Param; N_PARAMS] = param_list();

type Layered<T> = [T; LAYERS];

/// Un changement de son pour une couche : un nouveau, ou aucun.
type SampleSwap = Option<Option<Arc<Sample>>>;

pub struct Source {
    host: HostRef,
    values: [AtomicU64; N_PARAMS],
    engine: Mutex<Option<Engine>>,
    /// Les sons prets pour le fil audio, par couche.
    pending: Mutex<Layered<SampleSwap>>,
    /// Le son de chaque couche (fil principal).
    current: Mutex<Layered<Option<Arc<Sample>>>>,
    /// Tous les sons que le fil audio tient peut-etre encore : aucun n'est
    /// libere sur le fil audio.
    keep: Mutex<Vec<Arc<Sample>>>,
    path: Mutex<Layered<String>>,
    /// La boite demandee par le fil audio, et celle deja lue, par couche.
    want: Layered<AtomicU32>,
    loaded: Layered<AtomicU32>,
    /// Le compte des relectures d'etat, impair pendant qu'un etat se pose :
    /// le fil audio ne recopie jamais des reglages a moitie poses (un verrou
    /// de sequence, sans attente).
    generation: AtomicU32,
    /// Le compte des relectures que le fil audio a deja vu passer (lui seul
    /// l'ecrit) : un compte neuf, un etat relu, l'accord accroche s'oublie.
    seen: AtomicU32,
    /// La valeur des sorties deja dite a l'hote.
    sent: [AtomicU64; 3],
    /// La table de la modulation pour le fil audio, et son numero (le fil
    /// audio la copie et la laisse ; le fil principal la remplace).
    mod_next: Mutex<(u32, Option<Box<Table>>)>,
    /// Le numero de la derniere table copiee par le fil audio.
    mod_seen: AtomicU32,
    /// Le texte de la table (l'etat), et la boite deja lue.
    mod_text: Mutex<String>,
    mod_want: AtomicU32,
    mod_loaded: AtomicU32,
    /// L'empreinte de la table qui joue (`modlive::hash`), dite au module.
    mod_hash: AtomicU64,
    /// La memoire partagee ou le module poste les tables (jamais lue par le
    /// fil audio), le numero de ce plugin dans elle (0 : aucune), et le
    /// compte de la derniere table prise.
    shm: Option<Shared>,
    live_id: u64,
    live_seen: AtomicU64,
}

impl Source {
    fn value(&self, i: usize) -> f64 {
        f64::from_bits(self.values[i].load(Ordering::Relaxed))
    }

    fn store(&self, i: usize, v: f64) {
        self.values[i].store(v.to_bits(), Ordering::Relaxed);
    }

    /// Les reglages tels que les atomiques les tiennent.
    fn snapshot(&self) -> [f64; N_PARAMS] {
        std::array::from_fn(|i| self.value(i))
    }

    /// Les reglages et le compte des relectures, s'ils ne sont pas en train
    /// d'etre poses par un etat (`None` : ce bloc garde ceux qu'il a, le
    /// suivant les prendra).
    fn consistent_snapshot(&self) -> Option<([f64; N_PARAMS], u32)> {
        let g0 = self.generation.load(Ordering::Acquire);
        if g0 % 2 == 1 {
            return None;
        }
        let snap = self.snapshot();
        fence(Ordering::Acquire);
        (self.generation.load(Ordering::Relaxed) == g0).then_some((snap, g0))
    }

    /// Un reglage qui arrive (bloc ou flush) : la valeur, la boite, le moteur
    /// s'il est la (a l'echantillon de l'evenement). Rend s'il a change. Une
    /// sortie ne s'ecrit pas de dehors.
    fn set_param(&self, e: Option<&mut Engine>, id: u32, v: f64) -> bool {
        let i = id as usize;
        if i >= N_PARAMS || is_output(i) {
            return false;
        }
        let v = if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let changed = self.value(i) != v;
        self.store(i, v);
        if let Some(l) = mailbox::layer_of(i) {
            let n = mailbox::slot_of(v);
            if n != 0 && n != self.loaded[l].load(Ordering::Relaxed) {
                self.want[l].store(n, Ordering::Relaxed);
                self.host.request_callback();
            }
        } else if i == modu::MAILBOX {
            let n = mailbox::slot_of(v);
            if n != 0 && n != self.mod_loaded.load(Ordering::Relaxed) {
                self.mod_want.store(n, Ordering::Relaxed);
                self.host.request_callback();
            }
        } else if let Some(e) = e {
            match modu::route_of(i) {
                Some(k) => e.set_depth(k, v),
                None => e.set_param(i, v),
            }
        }
        changed
    }

    fn apply(&self, e: &mut Engine, ev: Event) {
        match ev {
            Event::NoteOn { key, velocity, .. } if (0..128).contains(&key) => {
                e.note_on(key as u8, velocity as f32)
            }
            Event::NoteOn { .. } => {}
            Event::NoteOff { key, .. } if key < 0 => e.release_all(),
            Event::NoteOff { key, .. } => {
                if key < 128 {
                    e.note_off(key as u8)
                }
            }
            Event::Param { id, value, .. } => {
                self.set_param(Some(e), id, value);
            }
            Event::Midi { data, .. } => e.midi(data),
        }
    }

    /// Charge le son d'une couche (fil principal, hors de tout verrou du
    /// moteur) et le confie au fil audio. Un chemin vide vide la couche ; un
    /// fichier disparu garde son chemin, pour le dire, et vide la couche.
    fn load_path(&self, layer: usize, path: &str) -> bool {
        if let Ok(mut pth) = self.path.lock() {
            pth[layer] = path.to_string();
        }
        let s = if path.is_empty() {
            None
        } else {
            std::fs::read(Path::new(path))
                .ok()
                .and_then(|b| Sample::from_wav(&b))
                .map(Arc::new)
        };
        let ok = s.is_some() || path.is_empty();
        if let Some(s) = &s
            && let Ok(mut k) = self.keep.lock()
        {
            k.push(s.clone());
        }
        if let Ok(mut c) = self.current.lock() {
            c[layer] = s.clone();
        }
        if let Ok(mut g) = self.pending.lock() {
            g[layer] = Some(s);
        }
        ok
    }

    /// Lache les sons que plus personne ne tient (ni une couche, ni le fil
    /// audio, ni une case en attente).
    fn sweep(&self) {
        if let Ok(mut k) = self.keep.lock() {
            k.retain(|s| Arc::strong_count(s) > 1);
        }
    }

    fn file_name(&self, layer: usize) -> String {
        self.path
            .lock()
            .ok()
            .and_then(|pth| {
                Path::new(pth[layer].as_str())
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .unwrap_or_default()
    }

    /// UNE TABLE NEUVE (fil principal) : validee, gardee pour l'etat, posee
    /// dans la case du fil audio avec un numero neuf (l'ancienne se libere
    /// ici).
    fn put_table(&self, text: &str) -> bool {
        let Some(t) = Table::from_text(text) else {
            return false;
        };
        // L'empreinte du texte RECU : celle que le module compare (le notre
        // peut avoir perdu une route refusee).
        self.mod_hash.store(modlive::hash(text), Ordering::Relaxed);
        if let Ok(mut m) = self.mod_text.lock() {
            *m = t.to_text();
        }
        if let Ok(mut g) = self.mod_next.lock() {
            g.0 = g.0.wrapping_add(1);
            g.1 = Some(Box::new(t));
        }
        true
    }

    /// La table que le module a postee pour ce plugin, si une neuve attend
    /// (fil principal).
    fn take_posted(&self) {
        let seen = self.live_seen.load(Ordering::Relaxed);
        if let Some((seq, text)) = self
            .shm
            .as_ref()
            .and_then(|m| modlive::fetch(m.words(), self.live_id, seen))
        {
            self.live_seen.store(seq, Ordering::Relaxed);
            if self.put_table(&text) {
                self.host.request_process();
            }
        }
    }

    /// Le fil audio copie la table neuve dans le moteur (sans attendre : la
    /// case occupee, le bloc suivant la prendra).
    fn take_table(&self, e: &mut Engine) {
        if let Ok(g) = self.mod_next.try_lock()
            && g.0 != self.mod_seen.load(Ordering::Relaxed)
        {
            if let Some(t) = g.1.as_deref() {
                e.set_mod_table(t);
            }
            self.mod_seen.store(g.0, Ordering::Relaxed);
        }
    }

    /// Les sorties du moteur : dans les atomiques, et poussees vers l'hote
    /// quand elles ont bouge (une fois par bloc au plus).
    fn publish(&self, ev: &Events, time: u32, outs: [f64; 3]) {
        for (k, (&i, v)) in OUTPUTS.iter().zip(outs).enumerate() {
            self.store(i, v);
            let sent = f64::from_bits(self.sent[k].load(Ordering::Relaxed));
            let moved = (v - sent).abs() > 1e-4 || (v == 0.0 && sent != 0.0);
            if moved && ev.push_param(time, i as u32, v) {
                self.sent[k].store(v.to_bits(), Ordering::Relaxed);
            }
        }
    }
}

/// Le transport de l'hote, dans les mots du moteur (120 BPM en 4/4 s'il ne
/// dit rien).
fn transport(t: Option<Transport>) -> SrcTransport {
    let Some(t) = t else {
        return SrcTransport::default();
    };
    SrcTransport {
        tempo: if t.has_tempo() { t.tempo } else { 120.0 },
        playing: t.playing(),
        beats: t.has_beats().then_some(t.beats),
        bar_start: t.has_beats().then_some(t.bar_start),
        tsig: if t.has_time_signature() {
            (t.tsig_num, t.tsig_denom)
        } else {
            (4, 4)
        },
    }
}

impl ClapPlugin for Source {
    const ID: &'static CStr = c"studio.cp.source";
    const NAME: &'static CStr = c"CP Source";
    const VENDOR: &'static CStr = c"CP Studio";
    const VERSION: &'static CStr = c"0.3.0";
    const DESCRIPTION: &'static CStr = c"La Source de la WorkStation : trois couches (oscillateur, table d'ondes, sample, granulaire), notes, mono, bourdon";

    fn new(host: HostRef) -> Source {
        let values = std::array::from_fn(|i| AtomicU64::new(PARAM_LIST[i].default.to_bits()));
        // La memoire partagee des tables : le plugin y prend son numero.
        let shm = Shared::open(&modlive::name(cp_sys::shm::process_id()), modlive::WORDS);
        let live_id = shm.as_ref().map_or(0, |m| modlive::register(m.words()));
        Source {
            host,
            values,
            engine: Mutex::new(None),
            pending: Mutex::new([None, None, None]),
            current: Mutex::new([None, None, None]),
            keep: Mutex::new(Vec::new()),
            path: Mutex::new(Default::default()),
            want: std::array::from_fn(|_| AtomicU32::new(0)),
            loaded: std::array::from_fn(|_| AtomicU32::new(0)),
            generation: AtomicU32::new(0),
            seen: AtomicU32::new(0),
            sent: std::array::from_fn(|_| AtomicU64::new(0)),
            mod_next: Mutex::new((0, None)),
            mod_seen: AtomicU32::new(0),
            mod_text: Mutex::new(String::new()),
            mod_want: AtomicU32::new(0),
            mod_loaded: AtomicU32::new(0),
            mod_hash: AtomicU64::new(0),
            shm,
            live_id,
            live_seen: AtomicU64::new(0),
        }
    }

    fn activate(&self, sample_rate: f64, _max_frames: u32) -> bool {
        let mut e = Engine::new(sample_rate);
        if let Ok(c) = self.current.lock() {
            for (l, s) in c.iter().enumerate() {
                e.set_sample(l, s.clone());
            }
        }
        let snap = self.snapshot();
        e.init_params(&snap);
        e.init_depths(&snap[modu::DEPTH0..modu::END]);
        if let Ok(g) = self.mod_next.lock() {
            if let Some(t) = g.1.as_deref() {
                e.set_mod_table(t);
            }
            self.mod_seen.store(g.0, Ordering::Relaxed);
        }
        if let Ok(mut g) = self.pending.lock() {
            *g = [None, None, None];
        }
        match self.engine.lock() {
            Ok(mut g) => {
                *g = Some(e);
                true
            }
            Err(_) => false,
        }
    }

    fn deactivate(&self) {
        if let Ok(mut g) = self.engine.lock() {
            *g = None;
        }
    }

    fn reset(&self) {
        if let Ok(mut g) = self.engine.try_lock()
            && let Some(e) = g.as_mut()
        {
            e.kill();
        }
    }

    fn process(&self, ev: &Events, l: &mut [f32], r: &mut [f32]) -> bool {
        let Ok(mut g) = self.engine.try_lock() else {
            l.fill(0.0);
            r.fill(0.0);
            return true;
        };
        let Some(e) = g.as_mut() else {
            l.fill(0.0);
            r.fill(0.0);
            return false;
        };
        if let Ok(mut pd) = self.pending.try_lock() {
            for (layer, slot) in pd.iter_mut().enumerate() {
                if let Some(s) = slot.take() {
                    e.set_sample(layer, s);
                }
            }
        }
        // Le transport d'abord (un bourdon allume par ce qui suit se cale
        // dessus), puis ce que le fil principal a pose depuis le bloc d'avant.
        // Un etat relu depuis : l'accord accroche ne s'enregistre pas, il
        // s'oublie.
        e.set_transport(transport(ev.transport()));
        if let Some((vals, relu)) = self.consistent_snapshot() {
            e.sync(&vals);
            e.sync_depths(&vals[modu::DEPTH0..modu::END]);
            if self.seen.swap(relu, Ordering::Relaxed) != relu {
                e.forget_latch();
            }
        }
        // La table de la modulation, si une neuve attend.
        self.take_table(e);
        let n = l.len().min(r.len());
        let mut at = 0;
        for i in 0..ev.len() {
            let Some(x) = ev.get(i) else { continue };
            let t = (x.time() as usize).clamp(at, n);
            if t > at {
                e.process(&mut l[at..t], &mut r[at..t]);
                at = t;
            }
            self.apply(e, x);
        }
        if at < n {
            e.process(&mut l[at..n], &mut r[at..n]);
        }
        let sounding = e.is_sounding();
        let o = e.outputs();
        let outs = if sounding {
            [o.env, o.peak, o.voices]
        } else {
            [0.0; 3]
        };
        self.publish(ev, n.saturating_sub(1) as u32, outs);
        sounding
    }

    fn on_main_thread(&self) {
        let n = self.mod_want.swap(0, Ordering::Relaxed);
        if n != 0 && n != self.mod_loaded.load(Ordering::Relaxed) {
            let text = std::fs::read_to_string(modu::path(n)).unwrap_or_default();
            if self.put_table(&text) {
                self.mod_loaded.store(n, Ordering::Relaxed);
                self.host.request_process();
            }
        }
        for layer in 0..LAYERS {
            let n = self.want[layer].swap(0, Ordering::Relaxed);
            if n != 0 && n != self.loaded[layer].load(Ordering::Relaxed) {
                // Un chemin le charge, `mailbox::NONE` vide la couche (Init),
                // une boite vide ou absente ne change rien.
                let text = std::fs::read_to_string(mailbox::path(n)).unwrap_or_default();
                if let Some(path) = mailbox::request(&text)
                    && self.load_path(layer, path)
                {
                    self.loaded[layer].store(n, Ordering::Relaxed);
                }
            }
        }
        self.sweep();
    }

    fn params(&self) -> &'static [Param] {
        &PARAM_LIST
    }

    fn param_value(&self, id: u32) -> Option<f64> {
        ((id as usize) < N_PARAMS).then(|| self.value(id as usize))
    }

    fn param_text(&self, id: u32, v: f64) -> String {
        let i = id as usize;
        if i == modu::MAILBOX {
            // Repondre prend la table postee (voir `modlive`).
            self.take_posted();
            let n = self
                .mod_next
                .lock()
                .ok()
                .and_then(|g| g.1.as_ref().map(|t| t.routes.iter().flatten().count()))
                .unwrap_or(0);
            return modlive::reply(n, self.live_id, self.mod_hash.load(Ordering::Relaxed));
        }
        if modu::route_of(i).is_some() {
            return format!("{:+.3}", modu::depth_of(v));
        }
        match mailbox::layer_of(i) {
            Some(layer) => {
                let name = self.file_name(layer);
                if name.is_empty() { "-".into() } else { name }
            }
            None => param_text(i, v),
        }
    }

    fn param_parse(&self, id: u32, text: &str) -> Option<f64> {
        let i = id as usize;
        if modu::route_of(i).is_some() {
            return text.trim().parse::<f64>().ok().map(modu::depth_value);
        }
        if i >= N_PARAMS || i == modu::MAILBOX {
            return None;
        }
        param_parse(i, text)
    }

    /// Les reglages arrives hors d'un `process` : dans les atomiques (le
    /// prochain bloc les recopie), et l'hote est prie de rappeler `process`
    /// (un HOLD, un bourdon allume pendant que le plugin dort doivent
    /// s'entendre).
    fn flush(&self, ev: &Events) {
        let mut changed = false;
        for i in 0..ev.len() {
            if let Some(Event::Param { id, value, .. }) = ev.get(i) {
                changed |= self.set_param(None, id, value);
            }
        }
        if changed {
            self.host.request_process();
        }
    }

    fn save(&self) -> Vec<u8> {
        let mut s = String::from("CPSRC4\n");
        for (i, pm) in PARAM_LIST.iter().enumerate() {
            if saved(i) {
                s.push_str(&format!("{}={}\n", pm.name, self.value(i)));
            }
        }
        let paths = self.path.lock().map(|p| p.clone()).unwrap_or_default();
        for layer in 0..LAYERS {
            s.push_str(&format!(
                "slot{layer}={}\n",
                self.loaded[layer].load(Ordering::Relaxed)
            ));
            s.push_str(&format!("path{layer}={}\n", paths[layer]));
        }
        // La table de la modulation, ligne par ligne.
        s.push_str(&format!(
            "modslot={}\n",
            self.mod_loaded.load(Ordering::Relaxed)
        ));
        if let Ok(t) = self.mod_text.lock() {
            for line in t.lines() {
                s.push_str("mod ");
                s.push_str(line);
                s.push('\n');
            }
        }
        s.into_bytes()
    }

    fn load(&self, data: &[u8]) -> bool {
        let Ok(text) = std::str::from_utf8(data) else {
            return false;
        };
        let mut lines = text.lines();
        if !matches!(
            lines.next().map(str::trim),
            Some("CPSRC1" | "CPSRC2" | "CPSRC3" | "CPSRC4")
        ) {
            return false;
        }
        // D'abord les defauts : un reglage absent de l'etat (un etat ancien)
        // ne garde jamais la valeur d'avant. Le compte passe impair le temps
        // de tout poser.
        self.generation.fetch_add(1, Ordering::Relaxed);
        fence(Ordering::Release);
        for i in (0..N_PARAMS).filter(|&i| saved(i)) {
            self.store(i, PARAM_LIST[i].default);
        }
        let mut paths: Layered<String> = Default::default();
        let mut slots = [0u32; LAYERS];
        let mut table = String::new();
        let mut mod_slot = 0u32;
        for line in lines {
            // La table de la modulation (CPSRC4).
            if let Some(rest) = line.strip_prefix("mod ") {
                table.push_str(rest);
                table.push('\n');
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            if k == "modslot" {
                mod_slot = v.trim().parse().unwrap_or(0);
                continue;
            }
            // « path » et « slot » sans numero : la couche A (CPSRC1).
            let layer_key = |base: &str| -> Option<usize> {
                let rest = k.strip_prefix(base)?;
                if rest.is_empty() {
                    Some(0)
                } else {
                    rest.parse::<usize>().ok().filter(|&l| l < LAYERS)
                }
            };
            if let Some(layer) = layer_key("path") {
                paths[layer] = v.to_string();
            } else if let Some(layer) = layer_key("slot") {
                slots[layer] = v.trim().parse().unwrap_or(0);
            } else if let Some(i) = PARAM_LIST.iter().position(|pm| pm.name == k)
                && saved(i)
                && let Ok(x) = v.trim().parse::<f64>()
            {
                // Une cle inconnue (un etat plus recent) est ignoree.
                self.store(
                    i,
                    if x.is_finite() {
                        x.clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                );
            }
        }
        for (layer, &n) in slots.iter().enumerate() {
            self.loaded[layer].store(n, Ordering::Relaxed);
            self.store(mailbox::PARAMS[layer], mailbox::value_of(n));
        }
        self.mod_loaded.store(mod_slot, Ordering::Relaxed);
        self.store(modu::MAILBOX, mailbox::value_of(mod_slot));
        self.generation.fetch_add(1, Ordering::Release);
        // La table (aucune dans un etat d'avant : aucune route).
        if table.is_empty() || !self.put_table(&table) {
            self.put_table(&Table::default().to_text());
        }
        // Les sons, hors de tout verrou du moteur : un chemin inchange ne se
        // relit pas.
        let cur = self.path.lock().map(|p| p.clone()).unwrap_or_default();
        for (layer, path) in paths.iter().enumerate() {
            if *path != cur[layer] {
                self.load_path(layer, path);
            }
        }
        self.sweep();
        self.host.request_process();
        true
    }
}

cp_sys::export_clap!(Source);

#[cfg(test)]
mod tests {
    use super::*;
    use cp_shape::{Mode, Preset};
    use cp_source::modu::{Route, To};
    use cp_source::{bins, enum_names, enum_value, g, layer_param, layer_x, x};
    use cp_sys::clap::{Bench, BenchEvent};

    fn saved_param(i: usize) -> bool {
        saved(i)
    }

    /// Une table : une boucle carree a `hz` sur le niveau.
    fn am_table(hz: f64) -> Table {
        let mut sh = Preset::Square.shape();
        sh.mode = Mode::Loop;
        sh.sync = None;
        sh.hz = hz;
        let mut t = Table::default();
        t.slots[0] = Some(sh);
        t.routes[0] = Some(Route {
            slot: 0,
            to: To::Param(p::LEVEL),
            center: 0.5,
        });
        t
    }

    /// Le niveau le plus haut sur le plus bas, par fenetres de 600
    /// echantillons (un quart de cycle a 20 Hz, cinq periodes et demie du la
    /// 440) : pres de 1 pour un son tenu, bien plus sous une modulation
    /// d'amplitude carree a 20 Hz.
    fn swing(x: &[f32]) -> f64 {
        let w: Vec<f64> = x.chunks(600).map(rms).collect();
        let hi = w.iter().cloned().fold(0.0, f64::max);
        let lo = w.iter().cloned().fold(f64::MAX, f64::min);
        hi / lo.max(1e-9)
    }

    fn note(time: u32) -> BenchEvent {
        BenchEvent::NoteOn {
            time,
            key: 69,
            velocity: 1.0,
        }
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
    }

    fn wav_file(name: &str) -> std::path::PathBuf {
        let sr = 44100u32;
        let body: Vec<u8> = (0..sr / 2)
            .flat_map(|i| {
                let v =
                    ((i as f64 * 330.0 / sr as f64 * std::f64::consts::TAU).sin() * 20000.0) as i16;
                v.to_le_bytes()
            })
            .collect();
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend(((36 + body.len()) as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(sr.to_le_bytes());
        b.extend((sr * 2).to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend((body.len() as u32).to_le_bytes());
        b.extend(body);
        let dir = std::env::temp_dir().join("cp_source_clap_tests");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, b).unwrap();
        p
    }

    fn param(id: usize, value: f64) -> BenchEvent {
        BenchEvent::Param {
            time: 0,
            id: id as u32,
            value,
        }
    }

    #[test]
    fn the_plugin_plays_a_note_then_rests() {
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        let ps = b.params();
        assert_eq!(ps.len(), N_PARAMS);
        assert_eq!(ps[p::CUTOFF].name, "Cutoff");
        assert_eq!(ps[mailbox::PARAM].name, "Sample");
        assert_eq!(ps[p::TRIGGER].name, "Trigger");
        assert_eq!(b.text(p::MODE as u32, 0.6).as_deref(), Some("SAMPLE"));
        let (l, _, st) = b.process(512, &[]);
        assert_eq!((rms(&l), st), (0.0, 4));
        // Une note au milieu du bloc : le silence avant, le son apres.
        let (l, r, st) = b.process(
            512,
            &[BenchEvent::Midi {
                time: 256,
                data: [0x90, 57, 110],
            }],
        );
        assert_eq!(st, 1);
        assert_eq!(rms(&l[..256]), 0.0);
        assert!(rms(&l[256..]) > 0.0 && rms(&r[256..]) > 0.0);
        let (l, _, _) = b.process(512, &[]);
        assert!(rms(&l) > 0.01, "{}", rms(&l));
        let mut st = 1;
        for k in 0..800 {
            let evs = if k == 0 {
                vec![BenchEvent::NoteOff { time: 0, key: 57 }]
            } else {
                vec![]
            };
            st = b.process(512, &evs).2;
            if st == 4 {
                break;
            }
        }
        assert_eq!(st, 4, "la voix s'eteint apres le relachement");
    }

    #[test]
    fn a_sample_arrives_by_the_mailbox_and_stays_in_the_state() {
        let wav = wav_file("mailbox.wav");
        let n = 3901;
        std::fs::create_dir_all(mailbox::dir()).unwrap();
        std::fs::write(mailbox::path(n), wav.to_string_lossy().as_bytes()).unwrap();
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        b.flush(&[param(p::MODE, 0.6)]);
        let _ = b.process(64, &[param(mailbox::PARAM, mailbox::value_of(n))]);
        assert_eq!(b.callbacks(), 1);
        b.main_thread();
        assert_eq!(
            b.text(mailbox::PARAM as u32, 0.0).as_deref(),
            Some("mailbox")
        );
        let (l, _, _) = b.process(
            512,
            &[BenchEvent::NoteOn {
                time: 0,
                key: 60,
                velocity: 1.0,
            }],
        );
        assert!(rms(&l) > 0.01, "le sample sonne : {}", rms(&l));
        // L'etat garde le chemin et les reglages ; un plugin neuf les reprend.
        let saved = b.save().unwrap();
        let text = String::from_utf8(saved.clone()).unwrap();
        assert!(
            text.contains("Mode=0.6") && text.contains("mailbox.wav"),
            "{text}"
        );
        let c = Bench::<Source>::new(44100.0, 256).unwrap();
        assert!(c.load(&saved));
        assert_eq!(c.value(p::MODE as u32), Some(0.6));
        assert_eq!(c.value(mailbox::PARAM as u32), Some(mailbox::value_of(n)));
        let (l, _, _) = c.process(
            256,
            &[BenchEvent::NoteOn {
                time: 0,
                key: 60,
                velocity: 1.0,
            }],
        );
        assert!(rms(&l) > 0.01);
        // La meme boite redonnee ne relit rien.
        let _ = c.process(16, &[param(mailbox::PARAM, mailbox::value_of(n))]);
        assert_eq!(c.callbacks(), 0);
    }

    /// Init retire le son d'une couche par une boite `NONE` ; l'etat d'avant
    /// (ce que l'annulation de REAPER rend) le ramene. Une boite vide, ou un
    /// reglage tourne vers une boite qui n'existe pas, ne retire rien.
    #[test]
    fn a_none_box_takes_the_sound_away_and_the_state_brings_it_back() {
        let wav = wav_file("init_none.wav");
        let (n, none, empty) = (3601, 3602, 3603);
        std::fs::create_dir_all(mailbox::dir()).unwrap();
        std::fs::write(mailbox::path(n), wav.to_string_lossy().as_bytes()).unwrap();
        std::fs::write(mailbox::path(none), mailbox::NONE).unwrap();
        std::fs::write(mailbox::path(empty), "").unwrap();
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        b.flush(&[param(p::MODE, 0.6)]);
        let _ = b.process(64, &[param(mailbox::PARAM, mailbox::value_of(n))]);
        b.main_thread();
        assert_eq!(
            b.text(mailbox::PARAM as u32, 0.0).as_deref(),
            Some("init_none")
        );
        let before = b.save().unwrap();
        // Une boite vide, puis une boite absente : le son reste.
        for k in [empty, 3604] {
            let _ = b.process(16, &[param(mailbox::PARAM, mailbox::value_of(k))]);
            b.main_thread();
            assert_eq!(
                b.text(mailbox::PARAM as u32, 0.0).as_deref(),
                Some("init_none")
            );
        }
        // La boite NONE : la couche se vide, l'etat ne garde plus de chemin.
        let _ = b.process(16, &[param(mailbox::PARAM, mailbox::value_of(none))]);
        b.main_thread();
        assert_eq!(b.text(mailbox::PARAM as u32, 0.0).as_deref(), Some("-"));
        let note = [BenchEvent::NoteOn {
            time: 0,
            key: 60,
            velocity: 1.0,
        }];
        let (l, _, _) = b.process(512, &note);
        assert!(rms(&l) < 1e-6, "plus de son : {}", rms(&l));
        let after = String::from_utf8(b.save().unwrap()).unwrap();
        assert!(after.contains("path0=\n"), "{after}");
        assert!(!after.contains("init_none"), "{after}");
        // L'annulation : l'etat d'avant rend le son.
        assert!(b.load(&before));
        assert_eq!(
            b.text(mailbox::PARAM as u32, 0.0).as_deref(),
            Some("init_none")
        );
        // Une autre touche (la premiere tient encore une voix muette).
        let (l, _, _) = b.process(
            512,
            &[BenchEvent::NoteOn {
                time: 0,
                key: 64,
                velocity: 1.0,
            }],
        );
        assert!(rms(&l) > 0.01, "le son revient : {}", rms(&l));
        for k in [n, none, empty] {
            let _ = std::fs::remove_file(mailbox::path(k));
        }
    }

    #[test]
    fn each_layer_has_its_own_sound() {
        let wav = wav_file("layer_b.wav");
        let n = 3777;
        std::fs::create_dir_all(mailbox::dir()).unwrap();
        std::fs::write(mailbox::path(n), wav.to_string_lossy().as_bytes()).unwrap();
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        // A muette, B allumee en sample.
        b.flush(&[
            param(p::A_LEVEL, 0.0),
            param(p::B_ON, 1.0),
            param(layer_param(1, g::MODE), 0.6),
        ]);
        let _ = b.process(64, &[param(mailbox::PARAMS[1], mailbox::value_of(n))]);
        b.main_thread();
        assert_eq!(
            b.text(mailbox::PARAMS[1] as u32, 0.0).as_deref(),
            Some("layer_b")
        );
        assert_eq!(b.text(mailbox::PARAMS[0] as u32, 0.0).as_deref(), Some("-"));
        let (l, _, _) = b.process(
            512,
            &[BenchEvent::NoteOn {
                time: 0,
                key: 60,
                velocity: 1.0,
            }],
        );
        assert!(rms(&l) > 0.01, "B joue son son : {}", rms(&l));
        let saved = String::from_utf8(b.save().unwrap()).unwrap();
        assert!(
            saved.starts_with("CPSRC4")
                && saved.contains("path1=")
                && saved.contains("layer_b.wav"),
            "{saved}"
        );
        let c = Bench::<Source>::new(44100.0, 256).unwrap();
        assert!(c.load(saved.as_bytes()));
        assert_eq!(
            c.text(mailbox::PARAMS[1] as u32, 0.0).as_deref(),
            Some("layer_b")
        );
        // L'ancien etat (une couche) se relit encore, et vide B.
        assert!(c.load(b"CPSRC1\nMode=0.3\nslot=0\npath=\n"));
        assert_eq!(c.value(p::MODE as u32), Some(0.3));
        assert_eq!(c.value(p::B_ON as u32), Some(0.0));
        assert_eq!(c.text(mailbox::PARAMS[1] as u32, 0.0).as_deref(), Some("-"));
    }

    #[test]
    fn cpsrc4_round_trips_and_old_states_load_with_defaults() {
        let b = Bench::<Source>::new(48000.0, 256).unwrap();
        let fine = layer_x(1, x::FINE);
        b.flush(&[
            param(p::TRIGGER, 0.75),
            param(p::FILTER_TYPE, enum_value(p::FILTER_TYPE, 3).unwrap()),
            param(fine, 0.1234),
            param(p::HOLD, 1.0),
            param(p::CUTOFF, 0.5),
        ]);
        let saved = String::from_utf8(b.save().unwrap()).unwrap();
        assert!(saved.starts_with("CPSRC4\n"), "{saved}");
        assert!(saved.contains("Trigger=0.75") && saved.contains("B Fine=0.1234"));
        // Ni geste, ni sortie, ni boite aux lettres dans l'etat.
        for k in ["Hold=", "Env Out=", "Peak Out=", "Voices Out=", "Sample="] {
            assert!(!saved.contains(&format!("\n{k}")), "{k}");
        }
        assert!(saved.contains("\nAmp Hold="));
        let c = Bench::<Source>::new(44100.0, 256).unwrap();
        assert!(c.load(saved.as_bytes()));
        for (i, pm) in PARAM_LIST.iter().enumerate() {
            if saved_param(i) {
                assert_eq!(c.value(i as u32), b.value(i as u32), "{}", pm.name);
            }
        }
        assert_eq!(c.value(p::HOLD as u32), Some(0.0));
        // Un etat v0.2 sur une instance reglee : tout ce qu'il ne dit pas
        // reprend son defaut (la v0.3 sonne alors comme la v0.2).
        assert!(c.load(b"CPSRC2\nCutoff=0.4\nslot0=0\npath0=\n"));
        assert_eq!(c.value(p::CUTOFF as u32), Some(0.4));
        for i in [p::TRIGGER, p::FILTER_TYPE, fine] {
            assert_eq!(c.value(i as u32), Some(PARAMS[i].1), "{}", PARAMS[i].0);
        }
        // Une cle inconnue (un etat plus recent) ne gene pas.
        assert!(c.load(b"CPSRC3\nFuture Knob=0.3\nShape=0.25\n"));
        assert_eq!(c.value(p::SHAPE as u32), Some(0.25));
        assert!(!c.load(b"CPSRC9\nShape=0.1\n"));
    }

    /// UN PROJET D'AVANT NE CHANGE PAS DE SON : chaque format ecrivait tous
    /// les reglages d'alors, la forme comprise (0,5 au lieu de la sinus), et
    /// rien de « A On » : A y est allumee, meme sur une instance ou elle
    /// etait eteinte. Le son est au bit pres celui de ces reglages.
    #[test]
    fn an_older_state_keeps_its_sound() {
        let set = [
            (p::SHAPE, 0.5),
            (layer_param(1, g::SHAPE), 0.5),
            (layer_param(2, g::SHAPE), 0.5),
            (p::B_ON, 1.0),
            (layer_param(1, g::PITCH), 0.65),
            (layer_x(0, x::FM), 0.4),
            (p::CUTOFF, 0.6),
        ];
        // Le format, et combien de reglages le plugin d'alors avait : une
        // couche, trois couches, la v0.3, la modulation interne.
        for (format, n) in [
            ("CPSRC1", 22),
            ("CPSRC2", 56),
            ("CPSRC3", 128),
            ("CPSRC4", 161),
        ] {
            let set: Vec<(usize, f64)> = set.into_iter().filter(|x| x.0 < n).collect();
            let mut s = format!("{format}\n");
            for i in (0..n).filter(|&i| saved(i)) {
                let v = set.iter().find(|x| x.0 == i).map_or(PARAMS[i].1, |x| x.1);
                s.push_str(&format!("{}={v}\n", PARAMS[i].0));
            }
            assert!(!s.contains("A On"));
            for block in [64usize, 512] {
                let play = |b: &Bench<Source>| -> Vec<f32> {
                    let mut out = b.process(block as u32, &[note(0)]).0;
                    for _ in 0..8192 / block {
                        out.extend(b.process(block as u32, &[]).0);
                    }
                    out
                };
                let old = Bench::<Source>::new(48000.0, 512).unwrap();
                old.flush(&[param(p::A_ON, 0.0), param(p::DRIVE, 0.9)]);
                assert!(old.load(s.as_bytes()));
                assert_eq!(old.value(p::A_ON as u32), Some(1.0));
                assert_eq!(old.value(p::SHAPE as u32), Some(0.5));
                let new = Bench::<Source>::new(48000.0, 512).unwrap();
                let evs: Vec<BenchEvent> = set.iter().map(|&(i, v)| param(i, v)).collect();
                new.flush(&evs);
                // L'activation prend les reglages d'un coup dans les deux cas.
                let same = new.save().unwrap();
                assert!(new.load(&same));
                let (a, b) = (play(&old), play(&new));
                assert!(rms(&a) > 0.01);
                assert_eq!(a, b, "{format}, bloc {block}");
            }
        }
    }

    /// Le plugin neuf : la couche A allumee, B et C pretes et eteintes, les
    /// trois en sinus.
    #[test]
    fn a_fresh_instance_is_one_sine_layer() {
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        for l in 0..LAYERS {
            let at = |i: usize| b.value(i as u32);
            assert_eq!(at(layer_param(l, g::SHAPE)), Some(0.0));
            assert_eq!(at(layer_param(l, g::MODE)), Some(0.0));
            let on = if l == 0 { 1.0 } else { 0.0 };
            assert_eq!(at(cp_source::layer_on(l)), Some(on));
        }
    }

    /// « A On » par l'hote : eteinte a l'echantillon de l'evenement, en
    /// fondu ; l'etat la garde eteinte.
    #[test]
    fn layer_a_switches_off_by_its_param_and_stays_off_in_the_state() {
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        b.flush(&[param(p::SUSTAIN, 1.0)]);
        let _ = b.process(512, &[note(0)]);
        for _ in 0..20 {
            let _ = b.process(512, &[]);
        }
        let off = BenchEvent::Param {
            time: 256,
            id: p::A_ON as u32,
            value: 0.0,
        };
        let (l, _, st) = b.process(512, &[off]);
        assert_eq!(st, 1);
        assert!(rms(&l[..256]) > 0.01 && rms(&l[256..320]) > 0.001);
        for _ in 0..20 {
            let _ = b.process(512, &[]);
        }
        let (l, _, st) = b.process(512, &[]);
        assert_eq!((rms(&l), st), (0.0, 1), "la note tient, muette");
        assert_eq!(b.text(p::A_ON as u32, 0.0).as_deref(), Some("Off"));
        let s = b.save().unwrap();
        assert!(String::from_utf8_lossy(&s).contains("\nA On=0\n"));
        let c = Bench::<Source>::new(48000.0, 512).unwrap();
        assert!(c.load(&s));
        assert_eq!(c.value(p::A_ON as u32), Some(0.0));
        // (Un etat charge en marche se pose en fondu, comme tout reglage.)
        for _ in 0..20 {
            let _ = c.process(512, &[]);
        }
        let (l, _, _) = c.process(512, &[note(0)]);
        assert_eq!(rms(&l), 0.0);
    }

    /// Le plus grand angle (difference seconde) d'un son.
    fn bend(x: &[f32]) -> f64 {
        x.windows(3)
            .map(|w| (w[2] as f64 - 2.0 * w[1] as f64 + w[0] as f64).abs())
            .fold(0.0, f64::max)
    }

    /// Un etat relu pendant qu'un bourdon sonne (un autre mode, un autre
    /// filtre, un autre son, d'autres boutons), puis l'ancien rendu : l'un se
    /// fond dans l'autre, sans saut ni angle. (Tous les autres gestes :
    /// `cp_source::tests_clicks`.)
    #[test]
    fn a_state_loaded_under_a_drone_fades_in() {
        let b = Bench::<Source>::new(48000.0, 256).unwrap();
        let first = [
            param(p::TRIGGER, 0.75),
            param(p::DRONE_PITCH, enum_value(p::DRONE_PITCH, 0).unwrap()),
            param(p::DRONE_NOTE, 45.0 / 127.0),
            param(p::PHASE, enum_value(p::PHASE, 1).unwrap()),
        ];
        b.flush(&first);
        let one = String::from_utf8(b.save().unwrap()).unwrap();
        let wav = wav_file("etat.wav");
        let set = |t: &str, name: &str, v: &str| -> String {
            t.lines()
                .map(|l| match l.split_once('=') {
                    Some((k, _)) if k == name => format!("{name}={v}\n"),
                    _ => format!("{l}\n"),
                })
                .collect()
        };
        let mut two = one.clone();
        for (i, v) in [
            (p::MODE, enum_value(p::MODE, 2).unwrap()),
            (p::LOOP, 1.0),
            (p::FILTER_TYPE, enum_value(p::FILTER_TYPE, 1).unwrap()),
            (p::CUTOFF, 0.6),
            (p::LEVEL, 0.7),
            (layer_x(0, x::PAN), 0.3),
            (layer_x(0, x::XFADE), 0.2),
        ] {
            let name = PARAM_LIST[i].name;
            assert!(two.contains(&format!("\n{name}=")), "{name}");
            two = set(&two, name, &v.to_string());
        }
        two.push_str(&format!("path={}\n", wav.display()));
        let run = |blocks: usize| -> Vec<f32> {
            (0..blocks).flat_map(|_| b.process(256, &[]).0).collect()
        };
        run(100);
        let x = run(40);
        assert!(rms(&x) > 0.01, "le bourdon sonne");
        let mut refs = vec![bend(&x)];
        let mut passes = Vec::new();
        for state in [&two, &one] {
            assert!(b.load(state.as_bytes()));
            // (Le raccord d'un bloc a l'autre compte : tout d'un trait.)
            let x = run(120);
            passes.push(bend(&x[..256 * 40]));
            assert!(rms(&x[256 * 80..]) > 0.01, "le bourdon sonne encore");
            refs.push(bend(&x[256 * 80..]));
        }
        let still = refs.iter().copied().fold(0.0, f64::max);
        for t in passes {
            assert!(t < 1.5 * still + 1e-3, "angle {t:.5}, au repos {refs:.5?}");
        }
    }

    #[test]
    fn a_state_with_the_same_sound_does_not_read_it_again() {
        let wav = wav_file("same.wav");
        let b = Bench::<Source>::new(48000.0, 256).unwrap();
        let state = format!("CPSRC3\nMode=0.6\nslot0=0\npath0={}\n", wav.display());
        assert!(b.load(state.as_bytes()));
        assert_eq!(b.text(mailbox::PARAM as u32, 0.0).as_deref(), Some("same"));
        // Le meme etat relu : le fichier n'est pas relu (il a disparu entre
        // temps, et le son reste).
        std::fs::remove_file(&wav).unwrap();
        assert!(b.load(state.as_bytes()));
        let (l, _, _) = b.process(
            512,
            &[BenchEvent::NoteOn {
                time: 0,
                key: 60,
                velocity: 1.0,
            }],
        );
        assert!(rms(&l) > 0.01, "le son charge joue toujours");
        // Un autre chemin vide la couche.
        assert!(b.load(b"CPSRC3\nMode=0.6\nslot0=0\npath0=\n"));
        assert_eq!(b.text(mailbox::PARAM as u32, 0.0).as_deref(), Some("-"));
    }

    #[test]
    fn every_list_decodes_at_the_centre_of_its_bins() {
        let b = Bench::<Source>::new(48000.0, 256).unwrap();
        for i in 0..N_PARAMS {
            let Some(n) = bins(i) else { continue };
            let names = enum_names(i).unwrap();
            for (k, name) in names.iter().enumerate() {
                let v = (k as f64 + 0.5) / n as f64;
                assert_eq!(b.text(i as u32, v).as_deref(), Some(*name));
                assert_eq!(b.parse(i as u32, name), Some(v));
            }
        }
        assert_eq!(b.parse(p::GATE as u32, "on"), Some(1.0));
        assert_eq!(b.parse(p::CUTOFF as u32, "0.25"), Some(0.25));
    }

    #[test]
    fn outputs_are_read_only_and_reach_the_host() {
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        let ps = b.params();
        for (i, pm) in ps.iter().enumerate() {
            let out = (p::ENV_OUT..=p::VOICES_OUT).contains(&i);
            assert_eq!(pm.readonly(), out, "{}", pm.name);
            assert_eq!(
                pm.automatable(),
                !out && i != p::HOLD && i != modu::MAILBOX,
                "{}",
                pm.name
            );
        }
        let _ = b.process(
            512,
            &[BenchEvent::NoteOn {
                time: 0,
                key: 60,
                velocity: 1.0,
            }],
        );
        let _ = b.process(512, &[]);
        let out = b.take_out();
        let env = out.iter().rev().find(|o| o.1 == p::ENV_OUT as u32).unwrap();
        assert!(env.2 > 0.5 && env.0 == 511, "{out:?}");
        let voices = out.iter().find(|o| o.1 == p::VOICES_OUT as u32).unwrap();
        assert_eq!(voices.2, 1.0 / 16.0);
        assert!(b.value(p::PEAK_OUT as u32).unwrap() > 0.0);
        // L'hote n'ecrit pas une sortie.
        b.flush(&[param(p::ENV_OUT, 0.0)]);
        assert!(b.value(p::ENV_OUT as u32).unwrap() > 0.5);
        // Rien ne bouge : rien n'est repousse.
        let _ = b.process(512, &[]);
        let again = b.take_out();
        assert!(
            again.iter().all(|o| o.1 != p::VOICES_OUT as u32),
            "{again:?}"
        );
    }

    #[test]
    fn hold_through_flush_wakes_the_sleeping_plugin() {
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        let (_, _, st) = b.process(512, &[]);
        assert_eq!(st, 4);
        b.flush(&[param(p::HOLD, 1.0)]);
        assert_eq!(b.process_requests(), 1);
        let (l, _, st) = b.process(512, &[]);
        assert_eq!(st, 1);
        assert!(rms(&l) > 0.0, "HOLD joue au bloc suivant");
        b.flush(&[param(p::HOLD, 0.0)]);
        let mut st = 1;
        for _ in 0..800 {
            st = b.process(512, &[]).2;
            if st == 4 {
                break;
            }
        }
        assert_eq!(st, 4);
    }

    #[test]
    fn the_host_transport_drives_the_drone_gate() {
        use cp_sys::clap::Transport;
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        b.flush(&[
            param(p::TRIGGER, 0.75),
            param(p::DRONE_PITCH, enum_value(p::DRONE_PITCH, 0).unwrap()),
            param(p::GATE, 1.0),
            param(p::GATE_SYNC, enum_value(p::GATE_SYNC, 7).unwrap()),
            param(p::ATTACK, 0.0),
            param(p::RELEASE, 0.05),
        ]);
        // Le bourdon Fixed, 120 BPM en lecture, a la moitie d'un temps : la
        // porte est fermee jusqu'au temps suivant (12000 echantillons plus
        // loin).
        let mut out = Vec::new();
        for k in 0..60 {
            b.set_transport(Some(Transport {
                flags: 1 | 2 | 8 | 16,
                tempo: 120.0,
                beats: 3.5 + (k * 512) as f64 / 24000.0,
                seconds: 0.0,
                bar_start: 0.0,
                bar_number: 0,
                tsig_num: 4,
                tsig_denom: 4,
            }));
            let (l, _, st) = b.process(512, &[]);
            assert_eq!(st, 1, "le bourdon ne dort jamais");
            out.extend(l);
        }
        let first = out.iter().position(|x| x.abs() > 1e-4).unwrap();
        assert!(first.abs_diff(12000) < 600, "{first}");
    }

    /// Le bourdon Keys : le silence (et le sommeil) avant la premiere note,
    /// la note accrochee apres son note-off, et un etat relu qui l'oublie
    /// (l'accord ne s'enregistre pas).
    #[test]
    fn the_keys_drone_waits_for_a_note_and_a_state_forgets_its_chord() {
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        b.flush(&[
            param(p::TRIGGER, 0.75),
            param(p::DRONE_PITCH, enum_value(p::DRONE_PITCH, 1).unwrap()),
        ]);
        let (l, _, st) = b.process(512, &[]);
        assert_eq!((rms(&l), st), (0.0, 4), "rien avant la premiere note");
        let (l, _, st) = b.process(
            512,
            &[
                BenchEvent::Midi {
                    time: 0,
                    data: [0x90, 60, 100],
                },
                BenchEvent::Midi {
                    time: 0,
                    data: [0x90, 64, 100],
                },
                BenchEvent::Midi {
                    time: 200,
                    data: [0x80, 60, 0],
                },
                BenchEvent::Midi {
                    time: 200,
                    data: [0x80, 64, 0],
                },
            ],
        );
        assert_eq!(st, 1);
        assert!(rms(&l) > 0.0);
        for _ in 0..40 {
            let (l, _, st) = b.process(512, &[]);
            assert_eq!(st, 1, "l'accord accroche tient");
            assert!(rms(&l) > 0.01, "{}", rms(&l));
        }
        assert_eq!(b.value(p::VOICES_OUT as u32), Some(2.0 / 16.0));
        // L'etat relu (un preset, le meme projet) : l'accord se relache.
        let saved = b.save().unwrap();
        assert!(b.load(&saved));
        let mut st = 1;
        for _ in 0..800 {
            st = b.process(512, &[]).2;
            if st == 4 {
                break;
            }
        }
        assert_eq!(st, 4, "l'accord ne survit pas a un etat relu");
        // Un plugin neuf sur cet etat : le silence aussi.
        let c = Bench::<Source>::new(48000.0, 512).unwrap();
        assert!(c.load(&saved));
        let (l, _, st) = c.process(512, &[]);
        assert_eq!((rms(&l), st), (0.0, 4));
        // CLAP « toutes les notes » (touche -1) vide l'accord.
        let _ = c.process(
            512,
            &[BenchEvent::NoteOn {
                time: 0,
                key: 67,
                velocity: 1.0,
            }],
        );
        let mut st = 1;
        for k in 0..800 {
            let evs = if k == 0 {
                vec![BenchEvent::NoteOff { time: 0, key: -1 }]
            } else {
                vec![]
            };
            st = c.process(512, &evs).2;
            if st == 4 {
                break;
            }
        }
        assert_eq!(st, 4);
    }

    /// Ce que « Mod Table » repond : ses routes, son numero, son empreinte.
    fn says(b: &Bench<Source>) -> (String, u64, u64) {
        let t = b.text(modu::MAILBOX as u32, 0.0).unwrap();
        let (id, h) = modlive::parse(&t).expect("un numero");
        (t.split(" #").next().unwrap_or("").to_string(), id, h)
    }

    /// LE MODULE POSTE LA TABLE au numero du plugin, puis lui demande ce
    /// qu'il joue : il la prend en repondant. Aucun reglage n'est ecrit (un
    /// reglage ecrit fait un pas d'annulation dans REAPER), aucun fichier.
    #[test]
    fn the_mod_table_arrives_by_shared_memory_without_a_parameter() {
        let m = Shared::open(&modlive::name(cp_sys::shm::process_id()), modlive::WORDS)
            .expect("la memoire partagee");
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        let other = Bench::<Source>::new(48000.0, 512).unwrap();
        b.flush(&[
            param(p::SUSTAIN, 1.0),
            param(modu::DEPTH0, modu::depth_value(1.0)),
        ]);
        let (routes, id, _) = says(&b);
        assert_eq!(routes, "0 routes");
        assert_ne!(id, says(&other).1, "chacun son numero");
        let text = am_table(20.0).to_text();
        assert!(modlive::post(m.words(), id, &text));
        let box_before = b.value(modu::MAILBOX as u32);
        assert_eq!(says(&b), ("1 routes".into(), id, modlive::hash(&text)));
        assert_eq!(b.value(modu::MAILBOX as u32), box_before, "rien d'ecrit");
        assert_eq!(says(&other).0, "0 routes", "pas pour l'autre");
        // Il la joue.
        b.process(512, &[note(0)]);
        let modded = b.process(9600, &[]).0;
        assert!(swing(&modded) > 3.0, "{}", swing(&modded));
        // L'etat la garde (un pas d'annulation pris ici la contient) ; une
        // table postee ensuite, puis l'etat relu (Ctrl+Z) : l'ancienne
        // revient, et l'empreinte le dit.
        let saved = b.save().unwrap();
        let txt = String::from_utf8(saved.clone()).unwrap();
        assert!(txt.contains("\nmod cpsrcmod 1\nmod slot 1\n"), "{txt}");
        let two = am_table(7.0).to_text();
        assert!(modlive::post(m.words(), id, &two));
        assert_eq!(says(&b).2, modlive::hash(&two));
        assert!(b.load(&saved));
        assert_eq!(says(&b), ("1 routes".into(), id, modlive::hash(&text)));
        // Une table illisible ne change rien a ce qui joue.
        assert!(modlive::post(m.words(), id, "n'importe quoi"));
        assert_eq!(says(&b).2, modlive::hash(&text));
    }

    #[test]
    fn the_mod_table_arrives_by_its_mailbox_and_stays_in_the_state() {
        let n = 3555;
        std::fs::create_dir_all(mailbox::dir()).unwrap();
        std::fs::write(modu::path(n), am_table(20.0).to_text()).unwrap();
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        b.flush(&[param(p::SUSTAIN, 1.0)]);
        assert_eq!(b.params().len(), 168);
        // Les rangs que REAPER tient (automations, liens) : ils ne bougent
        // pas, un reglage neuf se pose a la fin.
        for (i, n) in [
            (p::B_ON, "B On"),
            (p::VOICES_OUT, "Voices Out"),
            (128, "Mod Table"),
            (129, "Depth 1"),
            (160, "Depth 32"),
            (161, "A On"),
            (162, "A FM From"),
            (167, "C FM Type"),
        ] {
            assert_eq!(b.params()[i].name, n);
        }
        assert_eq!(b.params()[modu::DEPTH0].name, "Depth 1");
        let plain = {
            let c = Bench::<Source>::new(48000.0, 512).unwrap();
            c.flush(&[param(p::SUSTAIN, 1.0)]);
            c.process(512, &[note(0)]);
            c.process(9600, &[]).0
        };
        let _ = b.process(
            64,
            &[
                param(modu::MAILBOX, mailbox::value_of(n)),
                param(modu::DEPTH0, modu::depth_value(1.0)),
            ],
        );
        assert_eq!(b.callbacks(), 1);
        b.main_thread();
        assert_eq!(says(&b).0, "1 routes");
        assert_eq!(b.text(modu::DEPTH0 as u32, 0.75).as_deref(), Some("+1.000"));
        b.process(512, &[note(0)]);
        let modded = b.process(9600, &[]).0;
        assert!(swing(&plain) < 1.2, "{}", swing(&plain));
        assert!(swing(&modded) > 3.0, "{}", swing(&modded));
        // L'etat garde la table et la profondeur ; le fichier disparu, un
        // plugin neuf sonne pareil.
        let saved = String::from_utf8(b.save().unwrap()).unwrap();
        assert!(saved.contains("\nDepth 1=0.75\n"), "{saved}");
        assert!(saved.contains("\nmod cpsrcmod 1\nmod slot 1\n"), "{saved}");
        std::fs::remove_file(modu::path(n)).unwrap();
        let c = Bench::<Source>::new(48000.0, 512).unwrap();
        assert!(c.load(saved.as_bytes()));
        assert_eq!(c.value(modu::DEPTH0 as u32), Some(0.75));
        c.process(64, &[]);
        c.process(512, &[note(0)]);
        let again = c.process(9600, &[]).0;
        assert!(swing(&again) > 3.0, "{}", swing(&again));
        // L'etat relu se relit a l'identique.
        assert_eq!(String::from_utf8(c.save().unwrap()).unwrap(), saved);
        // Un etat d'avant (CPSRC3) : aucune table, les profondeurs a zero.
        assert!(c.load(b"CPSRC3\nCutoff=0.4\nslot0=0\npath0=\n"));
        assert_eq!(c.value(modu::DEPTH0 as u32), Some(0.5));
        assert_eq!(says(&c).0, "0 routes");
        assert!(
            !String::from_utf8(c.save().unwrap())
                .unwrap()
                .contains("mod route")
        );
    }

    /// L'AMPLI DESSINE ARRIVE PAR LA BOITE (la bande AMP de la WorkStation
    /// l'y ecrit) : la note suit le dessin (un creux au milieu de la chute,
    /// que la forme generee n'a pas), et l'etat le garde.
    #[test]
    fn the_drawn_amp_arrives_by_the_mailbox_and_stays_in_the_state() {
        use cp_shape::amp;
        // La forme generee des reglages par defaut, un creux de plus au
        // milieu de la chute (le geste de la bande).
        let t = amp::Times {
            dly: 0.0,
            atk: cp_source::time_s(PARAMS[p::ATTACK].1),
            hld: 0.0,
            dec: cp_source::time_s(PARAMS[p::DECAY].1),
            sus: PARAMS[p::SUSTAIN].1,
            rel: cp_source::time_s(PARAMS[p::RELEASE].1),
        };
        let mut d = amp::free(&t);
        let sec = amp::sections(&d);
        let (a, b) = (d.points()[sec.decay.0].x, d.points()[sec.decay.1].x);
        let mid = 0.5 * (a + b);
        d.add_point(mid, 0.05).unwrap();
        let at = (mid * d.ms / 1000.0 * 48000.0) as usize;
        let table = Table {
            amp: Some(d.clone()),
            ..Table::default()
        };
        // Une boite a lui (les tests tournent ensemble).
        let n = 3557;
        std::fs::create_dir_all(mailbox::dir()).unwrap();
        std::fs::write(modu::path(n), table.to_text()).unwrap();
        let level = |x: &[f32]| rms(&x[at - 300..at + 300]);
        let plain = {
            let c = Bench::<Source>::new(48000.0, 512).unwrap();
            c.process(64, &[note(0)]);
            c.process((at + 2000) as u32, &[]).0
        };
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        b.process(64, &[param(modu::MAILBOX, mailbox::value_of(n))]);
        b.main_thread();
        b.process(64, &[note(0)]);
        let drawn = b.process((at + 2000) as u32, &[]).0;
        assert!(
            level(&drawn) < 0.3 * level(&plain),
            "{} {}",
            level(&drawn),
            level(&plain)
        );
        // L'etat garde l'ampli ; le fichier parti, un plugin neuf le joue.
        let saved = String::from_utf8(b.save().unwrap()).unwrap();
        assert!(saved.contains("\nmod amp\n"), "{saved}");
        std::fs::remove_file(modu::path(n)).unwrap();
        let c = Bench::<Source>::new(48000.0, 512).unwrap();
        assert!(c.load(saved.as_bytes()));
        c.process(64, &[note(0)]);
        let again = c.process((at + 2000) as u32, &[]).0;
        assert!((level(&again) - level(&drawn)).abs() < 0.05 * level(&plain));
    }

    /// LA PROFONDEUR A L'ECHANTILLON : un evenement de profondeur au milieu
    /// d'un bloc agit a son echantillon (avant lui, le son sans modulation).
    #[test]
    fn a_depth_event_acts_at_its_sample() {
        let mk = || {
            let b = Bench::<Source>::new(48000.0, 512).unwrap();
            let n = 3556;
            std::fs::create_dir_all(mailbox::dir()).unwrap();
            std::fs::write(modu::path(n), am_table(300.0).to_text()).unwrap();
            let _ = b.process(64, &[param(modu::MAILBOX, mailbox::value_of(n))]);
            b.main_thread();
            b.process(512, &[note(0)]);
            b.process(2048, &[]);
            b
        };
        let (a, b) = (mk(), mk());
        let (la, _, _) = a.process(512, &[]);
        let (lb, _, _) = b.process(
            512,
            &[BenchEvent::Param {
                time: 300,
                id: modu::DEPTH0 as u32,
                value: modu::depth_value(1.0),
            }],
        );
        assert_eq!(&la[..300], &lb[..300], "rien ne change avant l'echantillon");
        let moved = (300..512).find(|&i| la[i] != lb[i]).unwrap();
        assert!(moved <= 302, "{moved}");
    }
}
