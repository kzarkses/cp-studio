//! Harmony ecoute la guitare : l'entree de la piste armee (la choisie
//! d'abord), comme l'accordeur, par le crochet audio du chargeur. L'oreille
//! (`cp_harmony::listen`) nomme l'accord gratte, ou la note jouee en mode
//! Melody ; l'accord devient celui de la carte (sans rejouer notre son par
//! dessus la guitare), avec le doigte que la main a fait.
//!
//! Le delai, de la premiere corde touchee a l'accord a l'ecran : celui de la
//! carte son (entree), plus l'oreille (103 a 109 ms mesures sur des accords
//! grattes, 100 a 110 ms pour une note), plus une image. Il s'ecrit dans le
//! journal a chaque debut d'ecoute.

use cp_harmony::Voicing;
use cp_harmony::listen::{Ear, EarMode, Heard, fresh};
use cp_harmonyview::{Act, Mode};

use crate::App;
use crate::SECTION;

/// L'ecoute de la guitare.
pub(super) struct Listen {
    /// L'ecoute voulue (le bouton de la barre).
    pub on: bool,
    pub ear: Option<Ear>,
    /// L'entree ecoutee (-1 : aucune) et son nom.
    pub ch: (i32, i32),
    pub name: String,
    buf: Vec<f32>,
    tail: Vec<f32>,
    pub capturing: bool,
    pub scan: u32,
    /// Du son arrive.
    pub sound: bool,
    /// La derniere attaque entendue et l'accord joue qu'elle a pose.
    last: Option<(u64, u32)>,
    /// Le delai est-il deja ecrit pour cette entree ?
    said: Option<(i32, i32)>,
}

impl Listen {
    pub fn new(r: &cp_sys::reaper::Reaper) -> Listen {
        Listen {
            on: r.ext_get(SECTION, "hmy_listen").as_deref() != Some("0"),
            ear: None,
            ch: (-1, -1),
            name: String::new(),
            buf: vec![0.0; 16384],
            tail: Vec::new(),
            capturing: false,
            scan: 1000,
            sound: false,
            last: None,
            said: None,
        }
    }
}

/// La hauteur d'une note seule (l'accordeur, YIN), pour les notes liees.
fn yin(x: &[f32], sr: f64) -> Option<f64> {
    cp_tab::tuner::detect(x, sr, 70.0, 1400.0)
        .filter(|p| p.clarity >= 0.85)
        .map(|p| p.freq)
}

impl App {
    /// L'entree de la piste armee (la choisie d'abord).
    fn hmy_ear_scan(&mut self) {
        let tracks = self.r.snapshot_tracks(&[], &[], &|_| false);
        let armed: Vec<_> = tracks
            .iter()
            .filter(|t| t.armed && t.input >= 0 && t.input & 4096 == 0)
            .collect();
        let pick = armed.iter().find(|t| t.selected).or(armed.first()).copied();
        let ear = &mut self.hmy.ear;
        match pick {
            Some(t) => {
                let c0 = t.input & 1023;
                let c1 = if t.input & 1024 != 0 { c0 + 1 } else { -1 };
                ear.ch = (c0, c1);
                let input = if c1 >= 0 {
                    format!("inputs {}/{}", c0 + 1, c1 + 1)
                } else {
                    format!("input {}", c0 + 1)
                };
                ear.name = if t.name.is_empty() {
                    format!("track {}, {input}", t.index + 1)
                } else {
                    format!("{}, {input}", t.name)
                };
            }
            None => {
                ear.ch = (-1, -1);
                ear.name.clear();
            }
        }
    }

    /// L'ecoute s'arrete (la capture aussi, si l'accordeur ne s'en sert pas).
    pub(super) fn hmy_ear_stop(&mut self) {
        let ear = &mut self.hmy.ear;
        ear.ear = None;
        ear.tail.clear();
        ear.last = None;
        if ear.sound {
            ear.sound = false;
            self.hmy.view.refresh_guitar();
        }
        if self.hmy.ear.capturing {
            self.hmy.ear.capturing = false;
            if !self.tp.tu.capturing() {
                self.host.audio_input(-1, -1, &mut []);
            }
        }
    }

    /// Lit ce que l'entree a recu depuis la derniere fois et l'ecoute (au
    /// battement, et a chaque image tant qu'une ecoute attend son son).
    pub(super) fn hmy_ear_poll(&mut self) {
        self.hmy.ear.scan += 1;
        if self.hmy.ear.scan >= 30 {
            self.hmy.ear.scan = 0;
            let before = (self.hmy.ear.ch, self.hmy.ear.name.clone());
            self.hmy_ear_scan();
            if (self.hmy.ear.ch, self.hmy.ear.name.clone()) != before {
                self.hmy_ear_show();
            }
        }
        let (c0, c1) = self.hmy.ear.ch;
        if !self.hmy.ear.on || self.hmy.win.is_none() || c0 < 0 {
            if self.hmy.ear.ear.is_some() || self.hmy.ear.capturing {
                self.hmy_ear_stop();
            }
            return;
        }
        let sr = self.host.audio_srate();
        if sr <= 1000.0 {
            return;
        }
        if self.hmy.ear.ear.as_ref().is_none_or(|e| e.sr() != sr) {
            self.hmy.ear.ear = Some(Ear::new(sr));
            self.hmy.ear.tail.clear();
        }
        if self.hmy.ear.said != Some((c0, c1)) {
            self.hmy.ear.said = Some((c0, c1));
            let (lat_in, _) = cp_sys::audio::AudioHook::io_latency(&self.r);
            self.host.info(&format!(
                "Harmony : ecoute {} ; delai d'un accord : carte {:.0} ms + oreille 103 a 109 ms + une image",
                self.hmy.ear.name,
                f64::from(lat_in) / sr * 1000.0
            ));
        }
        let mut buf = std::mem::take(&mut self.hmy.ear.buf);
        let n = self.host.audio_input(c0, c1, &mut buf);
        self.hmy.ear.capturing = true;
        let fresh_part = if n > 0 {
            let snap = &buf[..n];
            let k = fresh(&self.hmy.ear.tail, snap);
            self.hmy.ear.tail = snap[n - n.min(32)..].to_vec();
            snap[n - k..].to_vec()
        } else {
            Vec::new()
        };
        self.hmy.ear.buf = buf;
        if !fresh_part.is_empty() {
            self.hmy_hear(&fresh_part);
        }
    }

    /// Le son neuf de la guitare : l'oreille l'ecoute, ce qu'elle entend
    /// s'applique.
    pub(super) fn hmy_hear(&mut self, x: &[f32]) {
        let Some(mut ear) = self.hmy.ear.ear.take() else {
            return;
        };
        ear.mode = if self.hmy.st.mode == Mode::Melody {
            EarMode::Notes
        } else {
            EarMode::Chords
        };
        ear.sharp = self.hmy.st.home.key.sharp();
        let heard = ear.push(x, &yin);
        let sound = ear.level() > 0.003;
        let waiting = ear.waiting();
        self.hmy.ear.ear = Some(ear);
        if sound != self.hmy.ear.sound {
            self.hmy.ear.sound = sound;
            self.hmy_ear_show();
        }
        for h in heard {
            self.hmy_heard(h);
        }
        if waiting {
            self.hmy_want_frames(true);
        }
    }

    /// Le bouton de la guitare dit ce qui est ecoute.
    fn hmy_ear_show(&mut self) {
        let st = &mut self.hmy.st;
        st.guitar = self.hmy.ear.name.clone();
        st.listen = self.hmy.ear.on;
        st.sound_in = self.hmy.ear.sound;
        self.hmy.view.refresh_guitar();
        self.hmy_kick();
    }

    fn hmy_heard(&mut self, h: Heard) {
        match h {
            Heard::Note { midi, .. } => {
                if self.hmy.st.mode == Mode::Melody {
                    self.hmy_act(vec![Act::AddNote(midi)]);
                }
            }
            Heard::Chord {
                frets,
                chord,
                at,
                late,
                ..
            } => {
                if self.hmy.st.mode != Mode::Chords {
                    return;
                }
                // La seconde ecoute corrige la premiere : l'accord qu'elle
                // avait pose s'en va (une seule annulation pour les deux).
                let mut fix = false;
                if late {
                    if let Some((a, id)) = self.hmy.ear.last {
                        let top = self.hmy.st.board.played.last().map(|p| p.id);
                        if a == at && top == Some(id) {
                            self.hmy.st.board.remove_played(&[id]);
                            fix = true;
                        }
                    }
                }
                if !fix && chord.same(&self.hmy.st.cur) {
                    return;
                }
                if !fix {
                    self.hmy_snap();
                }
                self.hmy_commit(chord, None, None, "", true);
                // Le doigte que la main a fait.
                let v = Voicing::from_frets(frets);
                let st = &mut self.hmy.st;
                st.vs.retain(|x| x.frets != v.frets);
                st.vs.insert(0, v);
                st.vi = 0;
                st.recompute();
                if let Some(p) = st.board.played.last_mut() {
                    p.frets = Some(frets);
                }
                self.hmy.ear.last = st.board.played.last().map(|p| (at, p.id));
                self.hmy_save();
                self.hmy_kick();
            }
        }
    }

    /// Le bouton de la barre : ecouter la guitare, ou plus.
    pub(super) fn hmy_listen_toggle(&mut self) {
        self.hmy.ear.on = !self.hmy.ear.on;
        let on = self.hmy.ear.on;
        self.hmy_keep("hmy_listen", if on { "1" } else { "0" });
        if !on {
            self.hmy_ear_stop();
        }
        self.hmy.ear.said = None;
        self.hmy_ear_show();
    }
}
