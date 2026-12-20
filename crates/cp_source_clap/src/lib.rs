//! « CP Source » : la Source de la WorkStation en plugin CLAP. Le moteur est
//! `cp_source` (pur, teste a part) ; ici, seulement ce qui le relie a REAPER :
//! les reglages (ceux du moteur, dont « Sample », « Sample B », « Sample C » :
//! la boite aux lettres du son de chaque couche), les notes (CLAP ou MIDI, a
//! l'echantillon pres), l'etat.
//!
//! Les fils : REAPER appelle depuis son fil principal (reglages lus, etat,
//! rappels) et depuis son fil audio (`process`). Les valeurs vivent dans des
//! atomiques ; le moteur derriere un verrou que le fil audio ESSAIE
//! seulement (jamais d'attente). Un son se charge sur le fil principal et
//! passe au fil audio par une case essayee ; aucun son n'est libere sur le fil
//! audio (le fil principal garde une copie de chacun, et ne lache que ceux
//! que plus personne ne tient).

use std::ffi::CStr;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use cp_source::{Engine, LAYERS, N_PARAMS, PARAMS, Sample, mailbox, param_text};
use cp_sys::clap::{ClapPlugin, Event, Events, HostRef, Param};

const COUNT: usize = N_PARAMS;

const fn param_list() -> [Param; COUNT] {
    let mut out = [Param {
        id: 0,
        name: "",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        stepped: false,
    }; COUNT];
    let mut i = 0;
    while i < N_PARAMS {
        out[i].id = i as u32;
        out[i].name = PARAMS[i].0;
        out[i].default = PARAMS[i].1;
        i += 1;
    }
    out
}

static PARAM_LIST: [Param; COUNT] = param_list();

/// L'amplitude de la roue de hauteur, en demi-tons.
const BEND_RANGE: f64 = 2.0;

type Layered<T> = [T; LAYERS];

pub struct Source {
    host: HostRef,
    values: [AtomicU64; COUNT],
    engine: Mutex<Option<Engine>>,
    /// Les sons prets pour le fil audio, par couche.
    pending: Mutex<Layered<Option<Arc<Sample>>>>,
    /// Le son de chaque couche (fil principal).
    current: Mutex<Layered<Option<Arc<Sample>>>>,
    /// Tous les sons que le fil audio tient peut-etre encore : aucun n'est
    /// libere sur le fil audio.
    keep: Mutex<Vec<Arc<Sample>>>,
    path: Mutex<Layered<String>>,
    /// La boite demandee par le fil audio, et celle deja lue, par couche.
    want: Layered<AtomicU32>,
    loaded: Layered<AtomicU32>,
}

impl Source {
    fn value(&self, i: usize) -> f64 {
        f64::from_bits(self.values[i].load(Ordering::Relaxed))
    }

    fn store(&self, i: usize, v: f64) {
        self.values[i].store(v.to_bits(), Ordering::Relaxed);
    }

    /// Un reglage qui arrive (bloc ou flush) : la valeur, le moteur, la boite.
    fn set_param(&self, e: Option<&mut Engine>, id: u32, v: f64) {
        let i = id as usize;
        if i >= COUNT {
            return;
        }
        let v = v.clamp(0.0, 1.0);
        self.store(i, v);
        if let Some(l) = mailbox::layer_of(i) {
            let n = mailbox::slot_of(v);
            if n != 0 && n != self.loaded[l].load(Ordering::Relaxed) {
                self.want[l].store(n, Ordering::Relaxed);
                self.host.request_callback();
            }
        } else if let Some(e) = e {
            e.params[i] = v;
        }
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
            Event::Param { id, value, .. } => self.set_param(Some(e), id, value),
            Event::Midi { data, .. } => {
                let [st, d1, d2] = data;
                match st & 0xF0 {
                    0x90 if d2 > 0 => e.note_on(d1 & 0x7F, d2 as f32 / 127.0),
                    0x80 | 0x90 => e.note_off(d1 & 0x7F),
                    0xE0 => {
                        let v = ((d2 as i32) << 7 | d1 as i32) - 8192;
                        e.bend_st = v as f64 / 8192.0 * BEND_RANGE;
                    }
                    0xB0 if d1 == 120 => e.all_off(),
                    0xB0 if d1 == 123 => e.release_all(),
                    _ => {}
                }
            }
        }
    }

    /// Charge le son d'une couche (fil principal) et le confie au fil audio.
    fn load_path(&self, layer: usize, path: &str) -> bool {
        if let Ok(mut pth) = self.path.lock() {
            pth[layer] = path.to_string();
        }
        let Some(s) = std::fs::read(Path::new(path))
            .ok()
            .and_then(|b| Sample::from_wav(&b))
        else {
            return false;
        };
        let s = Arc::new(s);
        if let Ok(mut k) = self.keep.lock() {
            k.push(s.clone());
        }
        if let Ok(mut c) = self.current.lock() {
            c[layer] = Some(s.clone());
        }
        if let Ok(mut g) = self.pending.lock() {
            g[layer] = Some(s);
        }
        true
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
}

impl ClapPlugin for Source {
    const ID: &'static CStr = c"studio.cp.source";
    const NAME: &'static CStr = c"CP Source";
    const VENDOR: &'static CStr = c"CP Studio";
    const VERSION: &'static CStr = c"0.2.0";
    const DESCRIPTION: &'static CStr =
        c"La Source de la WorkStation : trois couches (oscillateur, table d'ondes, sample, granulaire)";

    fn new(host: HostRef) -> Source {
        let values = std::array::from_fn(|i| AtomicU64::new(PARAM_LIST[i].default.to_bits()));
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
        }
    }

    fn activate(&self, sample_rate: f64, _max_frames: u32) -> bool {
        let mut e = Engine::new(sample_rate);
        for (i, v) in e.params.iter_mut().enumerate() {
            *v = self.value(i);
        }
        if let Ok(c) = self.current.lock() {
            for (l, s) in c.iter().enumerate() {
                e.set_sample(l, s.clone());
            }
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
            e.all_off();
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
                    e.set_sample(layer, Some(s));
                }
            }
        }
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
        e.active_voices() > 0
    }

    fn on_main_thread(&self) {
        for layer in 0..LAYERS {
            let n = self.want[layer].swap(0, Ordering::Relaxed);
            if n != 0 && n != self.loaded[layer].load(Ordering::Relaxed) {
                let path = std::fs::read_to_string(mailbox::path(n)).unwrap_or_default();
                let path = path.trim();
                if !path.is_empty() && self.load_path(layer, path) {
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
        ((id as usize) < COUNT).then(|| self.value(id as usize))
    }

    fn param_text(&self, id: u32, v: f64) -> String {
        let i = id as usize;
        match mailbox::layer_of(i) {
            Some(layer) => {
                let name = self.file_name(layer);
                if name.is_empty() { "-".into() } else { name }
            }
            None => param_text(i, v),
        }
    }

    fn flush(&self, ev: &Events) {
        let mut g = self.engine.try_lock().ok();
        for i in 0..ev.len() {
            if let Some(Event::Param { id, value, .. }) = ev.get(i) {
                let e = g.as_mut().and_then(|g| g.as_mut());
                self.set_param(e, id, value);
            }
        }
    }

    fn save(&self) -> Vec<u8> {
        let mut s = String::from("CPSRC2\n");
        for (i, pm) in PARAM_LIST.iter().enumerate() {
            if mailbox::layer_of(i).is_none() {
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
        s.into_bytes()
    }

    fn load(&self, data: &[u8]) -> bool {
        let Ok(text) = std::str::from_utf8(data) else {
            return false;
        };
        let mut lines = text.lines();
        if !matches!(lines.next(), Some("CPSRC1" | "CPSRC2")) {
            return false;
        }
        let mut g = self.engine.try_lock().ok();
        for line in lines {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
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
                if !v.is_empty() {
                    // Un fichier disparu garde son chemin, pour le dire.
                    self.load_path(layer, v);
                }
            } else if let Some(layer) = layer_key("slot") {
                let n = v.parse().unwrap_or(0);
                self.loaded[layer].store(n, Ordering::Relaxed);
                self.store(mailbox::PARAMS[layer], mailbox::value_of(n));
            } else if let Some(i) = PARAM_LIST.iter().position(|pm| pm.name == k)
                && mailbox::layer_of(i).is_none()
                && let Ok(x) = v.parse::<f64>()
            {
                let x = x.clamp(0.0, 1.0);
                self.store(i, x);
                if let Some(e) = g.as_mut().and_then(|g| g.as_mut()) {
                    e.params[i] = x;
                }
            }
        }
        true
    }
}

cp_sys::export_clap!(Source);

#[cfg(test)]
mod tests {
    use super::*;
    use cp_source::p;
    use cp_sys::clap::{Bench, BenchEvent};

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

    #[test]
    fn the_plugin_plays_a_note_then_rests() {
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        let ps = b.params();
        assert_eq!(ps.len(), COUNT);
        assert_eq!(ps[p::CUTOFF].name, "Cutoff");
        assert_eq!(ps[mailbox::PARAM].name, "Sample");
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
        for k in 0..400 {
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
        b.flush(&[BenchEvent::Param {
            time: 0,
            id: p::MODE as u32,
            value: 0.6,
        }]);
        let _ = b.process(
            64,
            &[BenchEvent::Param {
                time: 0,
                id: mailbox::PARAM as u32,
                value: mailbox::value_of(n),
            }],
        );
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
        let _ = c.process(
            16,
            &[BenchEvent::Param {
                time: 0,
                id: mailbox::PARAM as u32,
                value: mailbox::value_of(n),
            }],
        );
        assert_eq!(c.callbacks(), 0);
    }

    #[test]
    fn each_layer_has_its_own_sound() {
        use cp_source::{g, layer_param};
        let wav = wav_file("layer_b.wav");
        let n = 3777;
        std::fs::create_dir_all(mailbox::dir()).unwrap();
        std::fs::write(mailbox::path(n), wav.to_string_lossy().as_bytes()).unwrap();
        let b = Bench::<Source>::new(48000.0, 512).unwrap();
        // A muette, B allumee en sample.
        b.flush(&[
            BenchEvent::Param {
                time: 0,
                id: p::A_LEVEL as u32,
                value: 0.0,
            },
            BenchEvent::Param {
                time: 0,
                id: p::B_ON as u32,
                value: 1.0,
            },
            BenchEvent::Param {
                time: 0,
                id: layer_param(1, g::MODE) as u32,
                value: 0.6,
            },
        ]);
        let _ = b.process(
            64,
            &[BenchEvent::Param {
                time: 0,
                id: mailbox::PARAMS[1] as u32,
                value: mailbox::value_of(n),
            }],
        );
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
            saved.starts_with("CPSRC2")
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
        // L'ancien etat (une couche) se relit encore.
        assert!(c.load(b"CPSRC1\nMode=0.3\nslot=0\npath=\n"));
        assert_eq!(c.value(p::MODE as u32), Some(0.3));
    }
}
