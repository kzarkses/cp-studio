//! Le son de Scope, lu au fil de l'eau : la maitre (ce qui sort de la carte,
//! garde par le chargeur), les pistes regardees (leur prise), ce qui entre
//! dans EQ 3.
//!
//! LA MAITRE EST PARTAGEE : une seule [`Source`], que la fenetre, le transport
//! et la tranche Master demandent chacun a son image ([`App::scp_master`]).
//! Chaque echantillon n'y entre qu'une fois, donc sa sonie ne se compte pas
//! deux fois. Sans demande depuis une demi-seconde, plus rien n'est lu, et le
//! fil audio cesse de copier.

use std::time::Instant;

use cp_abi::OutRead;
use cp_scope::{Beat, Source};
use cp_sys::fxc::Tk;
use cp_sys::reaper::Reaper;

use super::ring::{EQ, GMEM, Glide, Got, Heard, Reader, place_key};
use crate::App;

/// Ce que vaut une demande (s).
const ASK_S: f64 = 0.5;
/// Deux vues de la meme image : une seule lecture (s).
const AGAIN_S: f64 = 0.002;
/// Sans un echantillon depuis (s) : ce son s'est tu (la carte fermee, une
/// piste que REAPER ne calcule plus).
const DRY_S: f64 = 0.1;
/// Un ecart plus grand que cela est un saut de la lecture, pas l'imprecision
/// d'un bloc (s).
const SNAP_S: f64 = 0.08;
/// La lecture d'un coup, et la longueur au plus d'un `push`.
const CHUNK: usize = 8192;

/// La musique, en ce moment.
#[derive(Clone, Copy, Debug)]
pub(super) enum Clock {
    /// Le projet joue : ici (s), a cette vitesse.
    Project {
        pos: f64,
        rate: f64,
    },
    /// Lecture arretee, la Session joue sur son horloge (en noires).
    Session {
        beat: f64,
        per_bar: f64,
        bpm: f64,
    },
    Still,
}

impl Clock {
    fn playing(&self) -> bool {
        !matches!(self, Clock::Still)
    }

    /// Ou l'on en est (s, ou noires), et l'avance d'une seconde.
    fn hand(&self) -> (f64, f64) {
        match *self {
            Clock::Project { pos, rate } => (pos, rate),
            Clock::Session { beat, bpm, .. } => (beat, bpm / 60.0),
            Clock::Still => (0.0, 0.0),
        }
    }

    /// La mesure a la place `at` ([`Clock::hand`]).
    fn beat(&self, r: &Reaper, at: f64) -> Beat {
        match *self {
            Clock::Project { rate, .. } => {
                let at = at.max(0.0);
                let (bar, qs, (n, d), bpm) = r.bar_at(at);
                Beat {
                    playing: true,
                    bar: bar as i64,
                    in_bar: (r.time_to_qn(at) - qs).max(0.0),
                    bar_len: n as f64 * 4.0 / d as f64,
                    bpm: bpm * rate,
                }
            }
            Clock::Session { per_bar, bpm, .. } => bar_of(at, per_bar, bpm),
            Clock::Still => Beat::default(),
        }
    }
}

/// La mesure de la noire `at` de l'horloge de la Session.
fn bar_of(at: f64, per_bar: f64, bpm: f64) -> Beat {
    let len = if per_bar > 0.0 { per_bar } else { 4.0 };
    let at = at.max(0.0);
    let bar = (at / len).floor();
    Beat {
        playing: true,
        bar: bar as i64,
        in_bar: at - bar * len,
        bar_len: len,
        bpm,
    }
}

/// Ce qui est arrive, mesure ici : l'auto-test ne depend pas de la vue.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Meter {
    pub n: u64,
    pub sum: f64,
    pub peak: f32,
    pub gaps: u32,
}

/// Une source, et ce qu'elle garde d'une lecture a l'autre.
#[derive(Default)]
pub(super) struct Line {
    pub src: Source,
    glide: Glide,
    srate: f64,
    dry: f64,
    asked: Option<Instant>,
    read: Option<Instant>,
    pub meter: Meter,
}

impl Line {
    fn ask(&mut self) {
        self.asked = Some(Instant::now());
    }

    fn wanted(&self) -> bool {
        self.asked
            .is_some_and(|t| t.elapsed().as_secs_f64() < ASK_S)
    }

    /// Le temps passe depuis la derniere lecture (s) ; `None` : elle vient
    /// d'avoir lieu.
    fn due(&mut self) -> Option<f64> {
        let dt = self.read.map(|t| t.elapsed().as_secs_f64());
        if dt.is_some_and(|d| d < AGAIN_S) {
            return None;
        }
        self.read = Some(Instant::now());
        // Une source qui reprend n'a pas « attendu » tout ce temps.
        Some(dt.unwrap_or(0.0).min(ASK_S))
    }

    /// Une autre piste : rien de l'ancienne ne reste.
    fn reset(&mut self) {
        *self = Line {
            asked: self.asked,
            ..Line::default()
        };
    }

    fn gap(&mut self) {
        self.src.gap();
        self.meter.gaps += 1;
    }

    /// Le son neuf. `pos` : la place du projet au dernier echantillon, si on
    /// la connait exactement ; sinon elle suit l'horloge.
    fn give(&mut self, r: &Reaper, c: &Clock, pos: Option<f64>, a: &[f32], b: &[f32]) {
        let n = a.len().min(b.len());
        if n == 0 || self.srate <= 0.0 {
            return;
        }
        let (seen, per_s) = c.hand();
        let end = match (c, pos) {
            (Clock::Project { .. }, Some(p)) => {
                self.glide.clear();
                p
            }
            (Clock::Still, _) => {
                self.glide.clear();
                0.0
            }
            _ => {
                let step = n as f64 / self.srate * per_s;
                self.glide.step(seen, step, SNAP_S * per_s)
            }
        };
        let mut i = 0;
        while i < n {
            let j = (i + CHUNK).min(n);
            let at = end - (n - j) as f64 / self.srate * per_s;
            self.src.push(self.srate, &a[i..j], &b[i..j], c.beat(r, at));
            i = j;
        }
    }

    /// Ce qui vient d'arriver, `dt` secondes apres la lecture d'avant. Rien
    /// depuis un moment : du silence au rythme du temps, sinon l'image resterait
    /// figee sur le dernier son.
    fn take(
        &mut self,
        r: &Reaper,
        c: &Clock,
        pos: Option<f64>,
        dt: f64,
        l: &mut Vec<f32>,
        rr: &mut Vec<f32>,
    ) {
        if !l.is_empty() {
            self.dry = 0.0;
            if crate::gtab::selftest() {
                let m = &mut self.meter;
                m.n += l.len() as u64;
                for v in l.iter().chain(rr.iter()) {
                    m.sum += (*v as f64) * (*v as f64);
                    m.peak = m.peak.max(v.abs());
                }
            }
            self.give(r, c, pos, l, rr);
            return;
        }
        self.dry += dt;
        if self.dry < DRY_S || (self.src.at_rest() && !c.playing()) {
            return;
        }
        let n = (dt.min(DRY_S) * self.srate) as usize;
        l.resize(n, 0.0);
        rr.clear();
        rr.resize(n, 0.0);
        self.give(r, c, None, l, rr);
    }
}

/// Une piste regardee : le creneau de sa prise est son rang ici.
pub(super) struct Track {
    pub guid: String,
    pub tk: Option<Tk>,
    pub line: Line,
    reader: Reader,
    /// Le volume du dernier echantillon (aucun : le premier part au sien).
    gain: Option<f64>,
}

/// Ce qui entre dans une instance d'EQ 3.
struct EqIn {
    of: Option<(Tk, usize)>,
    guid: String,
    line: Line,
    reader: Reader,
}

pub(super) struct Feeds {
    pub master: Line,
    out: OutRead,
    /// Le chargeur sait-il lire ce qui sort de la carte ? (`None` : pas
    /// encore demande.)
    pub knows: Option<bool>,
    pub tracks: [Track; 2],
    eq: EqIn,
    /// L'anneau de la maitre se remplit ; les pistes ecrivent ; EQ 3 aussi.
    live: [bool; 3],
    l: Vec<f32>,
    r: Vec<f32>,
}

impl Feeds {
    pub fn new() -> Feeds {
        let track = |k| Track {
            guid: String::new(),
            tk: None,
            line: Line::default(),
            reader: Reader::new(k),
            gain: None,
        };
        Feeds {
            master: Line::default(),
            out: OutRead::default(),
            knows: None,
            tracks: [track(0), track(1)],
            eq: EqIn {
                of: None,
                guid: String::new(),
                line: Line::default(),
                reader: Reader::new(EQ),
            },
            live: [false; 3],
            l: Vec::new(),
            r: Vec::new(),
        }
    }

    /// Les pistes a regarder (deux au plus). Celle qui l'etait deja garde son
    /// son et son creneau, meme si l'ordre change.
    pub fn follow(&mut self, want: &[(String, Tk)], g: Option<&cp_sys::fxc::Gmem>) {
        for (k, t) in self.tracks.iter_mut().enumerate() {
            if !t.guid.is_empty() && !want.iter().any(|w| w.0 == t.guid) {
                t.guid.clear();
                t.tk = None;
                t.line = Line::default();
                t.gain = None;
                if let Some(g) = g {
                    t.reader.stop(g);
                }
                t.reader = Reader::new(k);
            }
        }
        for (guid, tk) in want.iter().take(2) {
            if let Some(t) = self.tracks.iter_mut().find(|t| t.guid == *guid) {
                t.tk = Some(*tk);
            } else if let Some(t) = self.tracks.iter_mut().find(|t| t.guid.is_empty()) {
                t.guid.clone_from(guid);
                t.tk = Some(*tk);
            }
        }
    }

    pub fn eq_meter(&mut self) -> &mut Meter {
        &mut self.eq.line.meter
    }

    /// Le son de cette piste (vide ou « MASTER » : la maitre).
    pub fn of(&self, guid: &str) -> &Line {
        self.tracks
            .iter()
            .find(|t| !guid.is_empty() && t.guid == guid)
            .map_or(&self.master, |t| &t.line)
    }
}

/// Le volume de la piste, glisse d'une lecture a l'autre : un fader tire ne
/// fait pas de marche dans l'image.
fn ramp(l: &mut [f32], r: &mut [f32], from: f64, to: f64) {
    let n = l.len().min(r.len());
    if from == 1.0 && to == 1.0 {
        return;
    }
    let step = (to - from) / n.max(1) as f64;
    for (i, (a, b)) in l.iter_mut().zip(r).enumerate() {
        let g = (from + step * (i + 1) as f64) as f32;
        *a *= g;
        *b *= g;
    }
}

impl App {
    /// Ou en est la musique, a l'instant du bloc que REAPER calcule pour la
    /// carte.
    pub(super) fn scp_clock(&self) -> Clock {
        let ps = self.r.play_state();
        if ps & 1 != 0 && ps & 2 == 0 {
            return Clock::Project {
                pos: self.r.play_position2(),
                rate: self.r.play_rate().max(0.01),
            };
        }
        let tl = &self.ses.ses.tl;
        let sr = self.host.audio_srate();
        if tl.running && tl.fpb > 0.0 && sr > 0.0 {
            return Clock::Session {
                beat: tl.beat(self.host.audio_now()),
                per_bar: tl.qpb,
                bpm: sr * 60.0 / tl.fpb,
            };
        }
        Clock::Still
    }

    /// LE SON DE LA MAITRE, pour toutes les vues : a demander a chaque image
    /// qui le montre (il se lit alors, et continue de se lire une demi-seconde).
    /// `None` : ce chargeur est trop ancien, REAPER est a redemarrer.
    pub(crate) fn scp_master(&mut self) -> Option<&Source> {
        self.scp.snd.master.ask();
        self.scp_pull_master();
        let s = &self.scp.snd;
        (s.knows != Some(false)).then_some(&s.master.src)
    }

    fn scp_pull_master(&mut self) {
        let Some(dt) = self.scp.snd.master.due() else {
            return;
        };
        let clock = self.scp_clock();
        let (a, b) = self.r.master_outs();
        let r = self.r;
        let host = self.host;
        let s = &mut self.scp.snd;
        s.live[0] = true;
        s.l.clear();
        s.r.clear();
        loop {
            let at = s.l.len();
            s.l.resize(at + CHUNK, 0.0);
            s.r.resize(at + CHUNK, 0.0);
            let n = host.out_read(a, b, &mut s.out, &mut s.l[at..], &mut s.r[at..]);
            if s.knows != Some(n.is_some()) {
                s.knows = Some(n.is_some());
                if n.is_none() {
                    host.info(
                        "Scope : ce chargeur ne donne pas la maitre, REAPER est a redemarrer",
                    );
                }
            }
            let n = n.unwrap_or(0);
            if n > 0 && s.out.gap != 0 {
                // Ce qui suit un trou ne se melange pas a ce qui precede.
                s.master.gap();
            }
            s.l.truncate(at + n);
            s.r.truncate(at + n);
            if n < CHUNK {
                break;
            }
        }
        if s.out.srate > 0.0 {
            s.master.srate = s.out.srate;
        }
        s.master.take(&r, &clock, None, dt, &mut s.l, &mut s.r);
    }

    /// Le son neuf des pistes regardees, au niveau qu'on entend.
    pub(super) fn scp_pull_tracks(&mut self) {
        if self.scp.snd.tracks.iter().all(|t| t.guid.is_empty()) {
            return;
        }
        let r = self.r;
        let Some(g) = r.xc_gmem(GMEM) else {
            return;
        };
        let clock = self.scp_clock();
        let s = &mut self.scp.snd;
        s.live[1] = true;
        for t in s.tracks.iter_mut().filter(|t| !t.guid.is_empty()) {
            let Some(dt) = t.line.due() else {
                continue;
            };
            s.l.clear();
            s.r.clear();
            let key = t.tk.and_then(|k| r.tap_key(k)).filter(|k| *k > 0.0);
            let got = key.and_then(|k| t.reader.read(g, k, heard(&clock, dt), &mut s.l, &mut s.r));
            if !s.l.is_empty() {
                let to = t.tk.map_or(0.0, |k| r.heard_gain(k));
                ramp(&mut s.l, &mut s.r, t.gain.unwrap_or(to), to);
                t.gain = Some(to);
            }
            arrived(&mut t.line, &got);
            let pos = got.and_then(|g| g.pos);
            t.line.take(&r, &clock, pos, dt, &mut s.l, &mut s.r);
        }
    }

    /// CE QUI ENTRE DANS EQ 3 (piste `guid`, effet `fx` de sa chaine) : a
    /// demander a chaque image de sa fenetre. Une seule instance a la fois ;
    /// une autre repart de zero. Silencieuse si l'effet est d'avant cette
    /// version (REAPER le recharge au prochain projet).
    pub(crate) fn scp_eq(&mut self, guid: &str, fx: usize) -> Option<&Source> {
        let r = self.r;
        let known = self.scp.snd.eq.of.filter(|(t, _)| {
            // Le GUID coute la lecture du projet : relu quand la piste change.
            self.scp.snd.eq.guid == guid && r.xc_track_number(*t) >= 0
        });
        let t = known.map(|k| k.0).or_else(|| r.xc_track(guid))?;
        let e = &mut self.scp.snd.eq;
        if e.of != Some((t, fx)) || e.guid != guid {
            e.of = Some((t, fx));
            e.guid = guid.to_string();
            e.line.reset();
            e.reader = Reader::new(EQ);
        }
        e.line.ask();
        self.scp_pull_eq();
        Some(&self.scp.snd.eq.line.src)
    }

    fn scp_pull_eq(&mut self) {
        let r = self.r;
        let clock = self.scp_clock();
        let s = &mut self.scp.snd;
        let (Some((t, fx)), Some(g)) = (s.eq.of, r.xc_gmem(GMEM)) else {
            return;
        };
        let Some(dt) = s.eq.line.due() else {
            return;
        };
        let num = r.xc_track_number(t);
        if num < 0 {
            return;
        }
        s.live[2] = true;
        let got =
            s.eq.reader
                .read(g, place_key(num, fx), heard(&clock, dt), &mut s.l, &mut s.r);
        arrived(&mut s.eq.line, &got);
        let pos = got.and_then(|g| g.pos);
        s.eq.line.take(&r, &clock, pos, dt, &mut s.l, &mut s.r);
    }

    /// Au battement : ce que quelqu'un regarde se lit meme entre ses images ;
    /// le reste s'arrete a la source. `tracks` : la fenetre les montre.
    pub(super) fn scp_feeds_tick(&mut self, tracks: bool) {
        if self.scp.snd.master.wanted() {
            self.scp_pull_master();
        } else if self.scp.snd.live[0] {
            self.scp.snd.live[0] = false;
            let _ = self
                .host
                .out_read(-1, -1, &mut self.scp.snd.out, &mut [], &mut []);
        }
        if tracks {
            self.scp_pull_tracks();
        } else if self.scp.snd.live[1] {
            self.scp_tracks_rest();
        }
        if self.scp.snd.eq.line.wanted() {
            self.scp_pull_eq();
        } else if self.scp.snd.live[2] {
            self.scp.snd.live[2] = false;
            if let Some(g) = self.r.xc_gmem(GMEM) {
                self.scp.snd.eq.reader.stop(g);
            }
        }
    }

    /// Plus personne ne regarde les pistes : leurs prises n'ecrivent plus.
    pub(super) fn scp_tracks_rest(&mut self) {
        self.scp.snd.live[1] = false;
        if let Some(g) = self.r.xc_gmem(GMEM) {
            for t in &mut self.scp.snd.tracks {
                t.reader.stop(g);
            }
        }
    }

    /// Tout s'arrete (le module s'en va).
    pub(super) fn scp_feeds_stop(&mut self) {
        self.scp.snd.master.asked = None;
        self.scp.snd.eq.line.asked = None;
        self.scp_feeds_tick(false);
    }
}

fn heard(c: &Clock, dt: f64) -> Heard {
    match *c {
        Clock::Project { pos, rate } => Heard {
            playing: true,
            pos,
            rate,
            dt,
        },
        _ => Heard {
            playing: false,
            pos: 0.0,
            rate: 1.0,
            dt,
        },
    }
}

fn arrived(line: &mut Line, got: &Option<Got>) {
    if let Some(g) = got {
        line.srate = g.srate;
        if g.gap {
            line.gap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_volume_glisse_sans_marche() {
        let (mut l, mut r) = (vec![1.0f32; 100], vec![-1.0f32; 100]);
        ramp(&mut l, &mut r, 0.0, 1.0);
        assert!(l.windows(2).all(|w| w[1] > w[0] && w[1] - w[0] < 0.011));
        assert!((l[99] - 1.0).abs() < 1e-6 && (r[99] + 1.0).abs() < 1e-6);
        // La suite part de la.
        let (mut l, mut r) = (vec![0.3f32; 8], vec![0.3f32; 8]);
        ramp(&mut l, &mut r, 1.0, 1.0);
        assert_eq!(l, vec![0.3f32; 8]);
        // Muette : rien.
        ramp(&mut l, &mut r, 0.0, 0.0);
        assert!(l.iter().chain(&r).all(|v| *v == 0.0));
    }

    #[test]
    fn la_mesure_de_la_session() {
        let b = bar_of(9.5, 4.0, 120.0);
        assert_eq!((b.bar, b.in_bar, b.bar_len), (2, 1.5, 4.0));
        assert!(b.playing);
        // Une horloge pas encore partie, une signature absente.
        assert_eq!(bar_of(-0.2, 0.0, 120.0).bar, 0);
        assert_eq!(bar_of(6.0, 3.0, 90.0).bar, 2);
    }

    #[test]
    fn deux_demandes_de_la_meme_image_ne_lisent_qu_une_fois() {
        let mut l = Line::default();
        assert_eq!(l.due(), Some(0.0));
        assert_eq!(l.due(), None);
        assert!(!l.wanted());
        l.ask();
        assert!(l.wanted());
    }

    #[test]
    fn une_piste_gardee_garde_son_creneau() {
        let mut f = Feeds::new();
        let t = Tk::default();
        let w = |g: &str| (g.to_string(), t);
        f.follow(&[w("a"), w("b")], None);
        f.tracks[1].gain = Some(0.5);
        // « b » passe devant, « a » part, « c » arrive.
        f.follow(&[w("b"), w("c")], None);
        assert_eq!(f.tracks[1].guid, "b");
        assert_eq!(f.tracks[1].gain, Some(0.5));
        assert_eq!(f.tracks[0].guid, "c");
        assert_eq!(f.tracks[0].gain, None);
        f.follow(&[], None);
        assert!(f.tracks.iter().all(|t| t.guid.is_empty()));
    }
}
