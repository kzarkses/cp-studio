//! Le panneau de gauche : une bande d'icones, une section ouverte (une
//! seconde epinglee), pleine hauteur.
//!
//! - [`Panel`] : ce qu'il est (la section, l'epingle, la largeur) et ou il
//!   tombe dans la fenetre ([`Ed::pan_layout`]).
//! - `rows` : ce que chaque section contient, en lignes de 24 px et en
//!   rangees de boutons ronds.
//! - `paint` : son dessin ; `touch` : ses gestes ; `knob` : ses reglages ;
//!   `prev` : ce qu'on entend, et ce qu'un outil donnerait.

pub(crate) mod icons;
mod knob;
pub(crate) mod paint;
mod prev;
pub(crate) mod rows;
mod touch;

use std::time::{Duration, Instant};

use cp_gfx::Color;
use cp_roll::beats::{ALL_PARTS, KINDS};
use cp_roll::feel::Adsr;
use cp_roll::make::{Make, Tool};
use cp_ui::Theme;
use cp_ui::handle::{Corner, TAB_H};

pub use knob::Set;
pub(crate) use prev::Heard;
pub use prev::TimeOp;
pub(crate) use touch::PanDrag;

use crate::{Act, Choice, Clip, Ed, Pick, Rows};

/// La bande d'icones, et le panneau (px a 96 DPI).
const RAIL: f32 = 34.0;
const WIDE: f32 = 250.0;
const MIN_W: f32 = 180.0;
const MAX_W: f32 = 420.0;
/// Deux sections cote a cote a partir de cette largeur, l'une sous l'autre a
/// partir de cette hauteur.
const SIDE_W: f32 = 400.0;
const STACK_H: f32 = 432.0;
/// Ce que le panneau laisse toujours aux notes.
const KEEP: f32 = 230.0;
/// Tire en deca, il se replie.
const FOLD: f32 = 110.0;
/// Un « c'est fait » reste ce temps ; la molette s'ecrit apres ce repos.
const FLASH: Duration = Duration::from_millis(700);
const REST: Duration = Duration::from_millis(350);

/// Une section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sec {
    Clip,
    Feel,
    Notes,
    Time,
    Make,
    Sound,
    Amp,
    Beats,
}

impl Sec {
    /// Celles d'un clip MIDI, ou audio.
    pub(crate) fn list(audio: bool) -> &'static [Sec] {
        if audio {
            &[Sec::Clip, Sec::Sound, Sec::Amp, Sec::Time]
        } else {
            &[
                Sec::Clip,
                Sec::Feel,
                Sec::Notes,
                Sec::Time,
                Sec::Make,
                Sec::Beats,
            ]
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Sec::Clip => "Clip",
            Sec::Feel => "Feel",
            Sec::Notes => "Notes",
            Sec::Time => "Time",
            Sec::Make => "Make",
            Sec::Sound => "Sound",
            Sec::Amp => "Amp",
            Sec::Beats => "Beats",
        }
    }

    fn of_name(s: &str) -> Option<Sec> {
        use Sec::*;
        [Clip, Feel, Notes, Time, Make, Sound, Amp, Beats]
            .into_iter()
            .find(|x| x.name().eq_ignore_ascii_case(s.trim()))
    }

    fn tip(self, audio: bool) -> &'static str {
        match self {
            Sec::Clip => "Clip \u{00b7} name, length, loop, launch",
            Sec::Feel => "Feel \u{00b7} what you hear, the notes stay as written",
            Sec::Notes => "Notes \u{00b7} the selected notes",
            Sec::Time if audio => "Time \u{00b7} follow the tempo",
            Sec::Time => "Time \u{00b7} snap to the grid",
            Sec::Make => "Make \u{00b7} build notes from the selected ones",
            Sec::Sound => "Sound \u{00b7} gain, pitch, pan",
            Sec::Amp => "Amp \u{00b7} envelope and fades",
            Sec::Beats => "Beats \u{00b7} ready drum patterns",
        }
    }
}

/// Un point de l'enveloppe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvPt {
    Attack,
    Decay,
    Release,
}

/// Une cible du panneau (et ce que ses outils posent sur les notes ou sur
/// l'onde).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pb {
    /// L'icone d'une section, son epingle.
    Rail(Sec),
    Pin(Sec),
    /// Le bord droit, le fond, le curseur du defilement d'une colonne.
    Seam,
    Back,
    Thumb(u8),
    Knob(Set),
    // Clip.
    Color,
    Name,
    Lock,
    Start,
    Phase,
    Sig,
    // Feel.
    InScale,
    Bake,
    // Notes.
    OctDown,
    SemiDown,
    SemiUp,
    OctUp,
    Mute,
    Split,
    Glue,
    Delete,
    // Time.
    Legato,
    ToGrid,
    Shorter,
    Longer,
    Quantize,
    Tempo(u8),
    BpmHalf,
    BpmDouble,
    // Make.
    Tool(Tool),
    Dir(u8),
    Chord,
    Dice,
    Apply,
    /// Un point de la rampe, dans la lane (0 le debut, 1 la courbe, 2 la fin).
    Ramp(u8),
    // Beats : une famille, un groupe de sons, un rythme.
    Kind(u8),
    Part(u8),
    Beat(u16),
    // Amp.
    Power,
    Env(EnvPt),
    /// Le meme point, sur l'onde.
    Wave(EnvPt),
}

/// Une colonne montree : sa section et sa place (px a l'ecran).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Col {
    pub sec: Sec,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Peu de hauteur : des boutons plus petits, des lignes plus serrees.
    pub tight: bool,
}

/// Le panneau.
#[derive(Clone, Debug)]
pub(crate) struct Panel {
    pub open: bool,
    pin: bool,
    /// Sa largeur voulue (px a 96 DPI).
    pub w: f32,
    /// La section montree et l'autre (epinglee, ou la derniere vue), pour un
    /// clip MIDI et pour un clip audio.
    midi: [Sec; 2],
    audio: [Sec; 2],
    /// L'enveloppe se montre sur l'onde.
    pub env: bool,
    pub make: Make,
    /// Un outil de MAKE est choisi : ses notes se montrent.
    pub armed: bool,
    seed: u64,
    /// Quantize cale aussi les fins (0..1).
    pub ends: f64,
    /// L'operation de Time survolee.
    pub hov: Option<TimeOp>,
    /// BEATS : la famille montree, les groupes de sons qu'on pose (un bit
    /// chacun), le rythme survole, et le dernier pose avec l'empreinte des
    /// notes qu'il a laissees (tant qu'elles y sont, son dessin est allume).
    pub kind: u8,
    pub parts: u8,
    pub beat: Option<u16>,
    pub placed: Option<(u16, u64)>,
    flash: Option<(Pb, Instant)>,
    /// Un reglage tourne a la molette, pas encore ecrit.
    pub wheel: Option<(Set, Instant)>,
    /// La carte d'aide est ouverte.
    pub help: bool,
    // Ce que le dernier dessin a calcule.
    pub cols: Vec<Col>,
    /// Le bord droit du panneau (px a l'ecran) : la, commence la barre.
    pub right: f32,
    /// La boite de l'enveloppe en petit.
    env_box: (f32, f32, f32, f32),
    /// L'enveloppe eteinte, pour la retrouver.
    pub kept: Option<Adsr>,
    /// Les miettes de cran d'un pave tactile.
    crumbs: f32,
    /// Ou en est le defilement de chaque section.
    scroll: [f32; 8],
    /// Ce que l'ecran montre du panneau (voir [`Ed::take_damage`]).
    pub drawn: u64,
}

impl Default for Panel {
    fn default() -> Panel {
        Panel {
            open: true,
            pin: false,
            w: WIDE,
            midi: [Sec::Feel, Sec::Make],
            audio: [Sec::Sound, Sec::Amp],
            env: true,
            make: Make::default(),
            armed: false,
            seed: 0,
            ends: 0.0,
            hov: None,
            kind: 0,
            parts: ALL_PARTS,
            beat: None,
            placed: None,
            flash: None,
            wheel: None,
            help: false,
            cols: Vec::new(),
            right: 0.0,
            env_box: Default::default(),
            kept: None,
            crumbs: 0.0,
            scroll: [0.0; 8],
            drawn: 0,
        }
    }
}

impl Ed {
    fn is_audio(&self) -> bool {
        matches!(self.clip, Clip::Audio(_))
    }

    fn pair(&self) -> [Sec; 2] {
        if self.is_audio() {
            self.pan.audio
        } else {
            self.pan.midi
        }
    }

    fn set_pair(&mut self, p: [Sec; 2]) {
        if self.is_audio() {
            self.pan.audio = p;
        } else {
            self.pan.midi = p;
        }
    }

    /// La place du panneau dans une fenetre de `w` x `h` : ses colonnes, et
    /// son bord droit. Une fenetre etroite le serre (les notes d'abord).
    pub(crate) fn pan_layout(&mut self, w: f32, h: f32, s: f32) {
        let px = |v: f32| (v * s).round();
        self.pan.cols.clear();
        if !self.pan.open || matches!(self.clip, Clip::None) {
            self.pan.right = px(RAIL);
            return;
        }
        let avail = w / s;
        let pw = self.pan.w.min((avail - KEEP).max(MIN_W)).min(avail);
        let [a, b] = self.pair();
        let side = pw >= SIDE_W;
        // L'epingle demande deux sections : l'une sous l'autre des que la
        // hauteur suffit, ou quand la largeur ne pourra jamais suffire.
        let narrow = avail - KEEP < SIDE_W;
        let stack = self.pan.pin && !side && (h / s >= STACK_H || narrow);
        // Le pied reste aux onglets du docker.
        let foot = if self.dock.shown && self.dock.corner == Corner::BottomLeft {
            px(TAB_H + 2.0)
        } else {
            0.0
        };
        let (x0, x1) = (px(RAIL), px(pw) - 1.0);
        let full = (h - foot).max(0.0);
        let mut put = |sec, x: f32, y: f32, w: f32, h: f32| {
            self.pan.cols.push(Col {
                sec,
                x,
                y,
                w,
                h,
                tight: h / s - 6.0 < 244.0,
            })
        };
        if side {
            let m = ((x0 + x1) * 0.5).round();
            put(a, x0, 0.0, m - x0, full);
            put(b, m, 0.0, x1 - m, full);
        } else if stack {
            let m = (full * 0.5).round();
            put(a, x0, 0.0, x1 - x0, m);
            put(b, x0, m, x1 - x0, full - m);
        } else {
            put(a, x0, 0.0, x1 - x0, full);
        }
        self.pan.right = px(pw);
    }

    /// La section est a l'ecran.
    pub(crate) fn shown(&self, sec: Sec) -> bool {
        self.pan.cols.iter().any(|c| c.sec == sec)
    }

    /// Un clic sur l'icone d'une section : l'ouvre ; montree, la replie ;
    /// epinglee, les deux s'echangent.
    pub(crate) fn pick_sec(&mut self, sec: Sec) {
        let [a, b] = self.pair();
        let two = self.pan.cols.len() == 2;
        if !self.pan.open {
            self.pan.open = true;
            if sec == b && !self.pan.pin && self.pan.w < SIDE_W {
                self.set_pair([b, a]);
            } else if sec != a && sec != b {
                self.set_pair([sec, b]);
            }
        } else if sec == a {
            self.pan.open = false;
        } else if sec == b {
            self.set_pair([b, a]);
        } else if two || self.pan.pin {
            // L'epinglee reste.
            self.set_pair([sec, b]);
        } else {
            self.set_pair([sec, a]);
        }
    }

    /// L'epingle d'une section : elle reste a cote de celle qu'on ouvre.
    pub(crate) fn pin_sec(&mut self, sec: Sec) {
        let [a, b] = self.pair();
        if self.pan.cols.len() == 2 && sec == b {
            self.pan.pin = false;
            self.pan.w = self.pan.w.min(WIDE);
            return;
        }
        self.pan.pin = true;
        self.set_pair(if sec == a { [b, a] } else { [a, b] });
        // Trop bas pour l'une sous l'autre : cote a cote.
        if self.lay.h / self.scale.max(0.5) < STACK_H {
            self.pan.w = MAX_W;
        }
    }

    /// Le bord droit tire a `w` (px a 96 DPI) : trop etroit, il se replie.
    pub(crate) fn seam_to(&mut self, w: f32) {
        self.pan.open = w >= FOLD;
        if self.pan.open {
            self.pan.w = w.round().clamp(MIN_W, MAX_W);
        }
    }

    pub(crate) fn seam_w(&self) -> f32 {
        if self.pan.open {
            self.pan.right / self.scale.max(0.5)
        } else {
            RAIL
        }
    }

    pub(crate) fn seam_reset(&mut self) {
        self.pan.open = true;
        self.pan.pin = false;
        self.pan.w = WIDE;
    }

    /// Un reglage de la section est loin de son defaut (le point sur son
    /// icone).
    pub(crate) fn is_on(&self, sec: Sec) -> bool {
        let info = self.info.as_ref();
        let ne = |l: &[Set]| {
            l.iter()
                .any(|s| (self.val(*s) - self.spec_of(*s).def).abs() > 1e-6)
        };
        match (sec, &self.clip) {
            (_, Clip::None) => false,
            (Sec::Clip, Clip::Midi(m)) => {
                self.lock
                    || info.is_some_and(|i| i.phase || i.once)
                    || (m.cell && m.loop_span() != (0.0, m.qn1 - m.qn0))
            }
            (Sec::Clip, Clip::Audio(a)) => {
                self.lock
                    || info.is_some_and(|i| i.phase)
                    || a.cell.as_ref().is_some_and(|c| !c.looped)
            }
            (Sec::Feel, Clip::Midi(m)) => !m.feel.is_off(),
            (Sec::Make, _) => self.make_on(),
            (Sec::Sound, Clip::Audio(a)) => a.reverse || ne(&[Set::Gain, Set::Pitch, Set::Pan]),
            (Sec::Amp, Clip::Audio(a)) => {
                a.env.is_some() || ne(&[Set::FadeIn, Set::FadeOut, Set::XFade])
            }
            (Sec::Time, Clip::Audio(a)) => match &a.cell {
                Some(c) => c.tempo != 1 || c.bpm_set,
                None => ne(&[Set::Speed]),
            },
            _ => false,
        }
    }

    /// La couleur du clip : celle du panneau, de la boucle et des notes d'une
    /// case. Trop sombre pour se lire, elle s'eclaircit. Un item : l'accent.
    pub(crate) fn tint(&self, th: &Theme) -> Color {
        let Some(i) = &self.info else {
            return th.accent;
        };
        let mut c = cp_gfx::rgb(i.color.0, i.color.1, i.color.2);
        for _ in 0..8 {
            if cp_ui::tokens::luma(c) >= 0.42 {
                break;
            }
            c = c.mix(Color::WHITE, 0.15);
        }
        c
    }

    /// « C'est fait » : une coche, un instant.
    pub(crate) fn blink(&mut self, b: Pb) {
        self.pan.flash = Some((b, Instant::now()));
        self.pan_touch = true;
    }

    pub(crate) fn flashing(&self, b: Pb) -> bool {
        self.pan.flash.is_some_and(|f| f.0 == b)
    }

    /// Le panneau attend quelque chose du battement ([`Ed::tick`]).
    pub(crate) fn pan_waits(&self) -> bool {
        self.pan.wheel.is_some() || self.pan.flash.is_some()
    }

    /// Une empreinte de tout ce que le panneau montre : la meme, il n'a pas a
    /// se redessiner quand les notes bougent.
    pub(crate) fn pan_sig(&self, w: i32, h: i32) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut s = std::hash::DefaultHasher::new();
        (w, h, self.scale.to_bits()).hash(&mut s);
        let kind = match &self.clip {
            Clip::None => 0,
            Clip::Midi(_) => 1,
            Clip::Audio(_) => 2,
        };
        (kind, self.pan.right.to_bits(), self.pan.pin).hash(&mut s);
        self.info.as_ref().map(|i| i.color).hash(&mut s);
        for sec in Sec::list(self.is_audio()) {
            self.is_on(*sec).hash(&mut s);
        }
        for c in &self.pan.cols {
            format!("{c:?}").hash(&mut s);
            self.pan.scroll[c.sec as usize].to_bits().hash(&mut s);
            format!("{:?}", self.section(c)).hash(&mut s);
        }
        s.finish()
    }

    // -----------------------------------------------------------------------
    // Ce que l'appelant garde et montre
    // -----------------------------------------------------------------------

    /// L'etat a garder d'une fois a l'autre : la section, l'epingle, la
    /// largeur ([`Act::PanelKeep`]).
    pub fn panel_text(&self) -> String {
        let p = &self.pan;
        let two = |v: [Sec; 2]| format!("{},{}", v[0].name(), v[1].name()).to_lowercase();
        format!(
            "v1;open={};pin={};w={};midi={};audio={};env={};beats={}",
            p.open as u8,
            p.pin as u8,
            p.w,
            two(p.midi),
            two(p.audio),
            p.env as u8,
            p.kind
        )
    }

    /// Relit [`Ed::panel_text`] ; un texte vide ou d'une autre version : le
    /// panneau par defaut.
    pub fn set_panel_text(&mut self, s: &str) {
        let d = Panel::default();
        let p = &mut self.pan;
        (p.open, p.pin, p.w) = (d.open, d.pin, d.w);
        (p.midi, p.audio, p.env) = (d.midi, d.audio, d.env);
        p.kind = d.kind;
        self.mark();
        let mut it = s.split(';');
        if it.next() != Some("v1") {
            return;
        }
        let two = |v: &str, audio: bool| -> Option<[Sec; 2]> {
            let (a, b) = v.split_once(',')?;
            let (a, b) = (Sec::of_name(a)?, Sec::of_name(b)?);
            let l = Sec::list(audio);
            (a != b && l.contains(&a) && l.contains(&b)).then_some([a, b])
        };
        let p = &mut self.pan;
        for (k, v) in it.filter_map(|x| x.split_once('=')) {
            match k {
                "open" => p.open = v != "0",
                "pin" => p.pin = v == "1",
                "w" => {
                    if let Some(w) = v.parse::<f32>().ok().filter(|w| w.is_finite()) {
                        p.w = w.clamp(MIN_W, MAX_W);
                    }
                }
                "midi" => p.midi = two(v, false).unwrap_or(p.midi),
                "audio" => p.audio = two(v, true).unwrap_or(p.audio),
                "env" => p.env = v != "0",
                "beats" => {
                    let k = v.parse::<u8>().unwrap_or(0);
                    p.kind = if (k as usize) < KINDS.len() { k } else { 0 };
                }
                _ => {}
            }
        }
    }

    /// Les lignes de la liste demandee par [`Act::Pick`].
    pub fn pick_list(&self, what: Pick) -> Vec<Choice> {
        match what {
            Pick::Eye => self.eye_list().into_iter().map(|x| x.0).collect(),
            Pick::Make(_) => cp_roll::CHORDS
                .iter()
                .enumerate()
                .map(|(i, (name, _))| Choice {
                    text: name.to_string(),
                    on: i == self.pan.make.chord,
                    ..Choice::default()
                })
                .collect(),
        }
    }

    /// La ligne `i` de [`Ed::pick_list`] est choisie.
    pub fn pick(&mut self, what: Pick, i: usize) -> Vec<Act> {
        match what {
            Pick::Eye => {
                let Some(op) = self.eye_list().get(i).and_then(|x| x.1) else {
                    return Vec::new();
                };
                self.eye(op)
            }
            Pick::Make(_) => {
                if i < cp_roll::CHORDS.len() {
                    self.pan.make.chord = i;
                    self.pan.armed = true;
                    self.dirty = true;
                }
                Vec::new()
            }
        }
    }

    /// L'oeil : ce qu'on montre.
    fn eye_list(&self) -> Vec<(Choice, Option<EyeOp>)> {
        let head = |t: &str| {
            let c = Choice {
                text: t.into(),
                head: true,
                ..Choice::default()
            };
            (c, None)
        };
        let row = |t: &str, on: bool, stay: bool, op: EyeOp| {
            let c = Choice {
                text: t.into(),
                on,
                stay,
                ..Choice::default()
            };
            (c, Some(op))
        };
        let mut v = Vec::new();
        match &self.clip {
            Clip::None => return v,
            Clip::Midi(m) => {
                use crate::Colors as C;
                v.push(head("Colour"));
                let first = if m.cell { "Clip" } else { "Channel" };
                for (t, c) in [
                    (first, C::Channel),
                    ("Pitch", C::Pitch),
                    ("Velocity", C::Velocity),
                ] {
                    v.push(row(t, self.colors == c, false, EyeOp::Color(c)));
                }
                v.push(head("Rows"));
                for (t, r) in [("All", Rows::Fit), ("Only what plays", Rows::Notes)] {
                    v.push(row(t, self.rows_mode == r, false, EyeOp::Rows(r)));
                }
                v.push(head("Show"));
                v.push(row("Bottom lane", self.vel_lane, true, EyeOp::Lane));
                if m.cell {
                    let on = self.chance_lane();
                    v.push(row("Chance in the lane", on, true, EyeOp::Chance));
                } else {
                    v.push(row(
                        "Bars from the item",
                        self.isolate,
                        true,
                        EyeOp::Isolate,
                    ));
                }
                v.push(row("Hear the notes", self.hear, true, EyeOp::Hear));
            }
            Clip::Audio(a) => {
                v.push(head("Show"));
                if a.cell.is_some() {
                    v.push(row("Envelope", self.pan.env, true, EyeOp::Env));
                } else {
                    v.push(row(
                        "Bars from the item",
                        self.isolate,
                        true,
                        EyeOp::Isolate,
                    ));
                }
            }
        }
        v.push(head(""));
        v.push(row("Show everything", false, false, EyeOp::Fit));
        v.push(row("Show the loop", false, false, EyeOp::FitLoop));
        v.push(row("Help", false, false, EyeOp::Help));
        v
    }

    fn eye(&mut self, op: EyeOp) -> Vec<Act> {
        self.dirty = true;
        match op {
            EyeOp::Color(c) => self.colors = c,
            EyeOp::Rows(r) => {
                self.rows_mode = r;
                self.rows_pref = r;
                // Un changement de vue demande : on recadre.
                self.want_fit = true;
            }
            EyeOp::Lane => self.vel_lane = !self.vel_lane,
            EyeOp::Chance => {
                self.lane_chance = !self.lane_chance;
                self.vel_lane = true;
            }
            EyeOp::Hear => {
                self.hear = !self.hear;
                if !self.hear {
                    return vec![Act::AuditionOff];
                }
            }
            EyeOp::Isolate => {
                self.isolate = !self.isolate;
                self.fit();
            }
            EyeOp::Env => {
                self.pan.env = !self.pan.env;
                return vec![Act::PanelKeep];
            }
            EyeOp::Fit => self.fit(),
            EyeOp::FitLoop => self.fit_loop(),
            EyeOp::Help => {
                self.pan.help = true;
                self.mark();
            }
        }
        Vec::new()
    }
}

/// Une ligne de l'oeil.
#[derive(Clone, Copy, Debug, PartialEq)]
enum EyeOp {
    Color(crate::Colors),
    Rows(Rows),
    Lane,
    Chance,
    Hear,
    Isolate,
    Env,
    Fit,
    FitLoop,
    Help,
}
