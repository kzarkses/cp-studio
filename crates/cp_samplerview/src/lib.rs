//! La vue de CP Sampler : la barre du haut (le kit, ses presets de kit et
//! de pad, comme la WorkStation), la grille des 16 pads, et le pad choisi
//! (son onde avec Start / End, ses sept boutons tournes, ses drapeaux).
//!
//! Ce crate ne connait ni Windows ni REAPER : le module lui donne a chaque
//! image ce qu'il faut montrer ([`Data`]), il dessine, et chaque geste rend
//! des [`Act`] que le module execute. Tout se teste hors de REAPER
//! (`tests.rs`, planches `%TEMP%\cp_sampler_*.png`).
//!
//! Aucune phrase a l'ecran : ce qui s'explique vient au survol
//! ([`View::tip`]).
//!
//! Ancree, la vue porte au pied les onglets de son docker
//! (`cp_ui::handle::DockTabs`, que le module lui donne) : changer de vue,
//! la tirer vers un autre docker, la fermer par sa croix.

#![allow(clippy::too_many_arguments)]

mod bar;
mod draw;
#[cfg(test)]
mod tests;

pub use bar::{NO_PRESET, PresetBar};

use cp_sampler::{BASE_NOTE, PADS, flags, note_name};
pub use cp_sampler::{P, Pad};
use cp_ui::handle::{DockTabs, HANDLE_DRAG_PX, HANDLE_TIP, Press};
use cp_ui::pop::{KeyRoute, Out, Pop, R};
use cp_ui::{Button, Ev, Mods, Pointer, Theme};

/// Ce qu'un pad montre dans la grille.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadInfo<'a> {
    /// Le nom du son ; `None` : le pad est vide.
    pub name: Option<&'a str>,
    /// « C2 », ou « C0-G10 » pour un pad chromatique.
    pub note: String,
    pub loaded: bool,
    /// Une voix de ce pad sonne.
    pub playing: bool,
    /// Son fichier n'a pas pu se lire.
    pub error: bool,
    /// 0..1 pendant le chargement.
    pub loading: Option<f32>,
    /// Une petite onde (min, max par colonne, -1..1), de toute longueur.
    pub mini: Option<&'a [(f32, f32)]>,
    /// Les drapeaux du pad (`cp_sampler::flags`) : Mute barre son nom, Solo
    /// pose un badge.
    pub flags: u32,
}

/// Les deux niveaux de presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// Le kit entier (les 16 pads, leurs sons, tout).
    Kit = 0,
    /// Le pad choisi (ses reglages, son son en option).
    Pad = 1,
}

/// Les parts d'un groupe de presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Prev,
    /// Le champ : son nom, sa liste.
    Field,
    Next,
    Save,
}

/// Les presets poses, pour la barre.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Presets<'a> {
    /// Le preset du kit ; `None` : aucun.
    pub kit: Option<&'a str>,
    /// Le kit s'en est eloigne (le point ambre).
    pub kit_modified: bool,
    /// Le preset du pad choisi.
    pub pad: Option<&'a str>,
    pub pad_modified: bool,
}

/// Ce que le module donne a chaque image.
#[derive(Clone, Copy, Debug)]
pub struct Data<'a> {
    /// Le nom de la piste du kit ; `None` : la piste choisie n'a pas encore
    /// de kit.
    pub track: Option<&'a str>,
    /// La vue reste sur cette piste, quelle que soit celle qu'on choisit.
    pub pinned: bool,
    /// Les 16 pads.
    pub pads: &'a [PadInfo<'a>],
    /// Le pad choisi.
    pub sel: usize,
    /// Les valeurs du pad choisi.
    pub pad: &'a Pad,
    /// L'onde du fichier entier du pad choisi (min, max par colonne, -1..1).
    pub wave: Option<&'a [(f32, f32)]>,
    /// Ou joue le pad choisi (0..1 du fichier) ; `None` : il ne joue pas.
    pub play_pos: Option<f64>,
    /// Un message bref (dans l'en-tete, a droite).
    pub msg: Option<&'a str>,
    /// Les presets du kit et du pad choisi.
    pub presets: Presets<'a>,
    /// Les kits d'usine a proposer (nom, une ligne d'infobulle) quand aucun
    /// pad n'a de son : ils prennent la place du pad choisi. Vide : rien a
    /// proposer.
    pub kits: &'a [(&'a str, &'a str)],
}

/// Les temps d'un geste : `Begin`..`Move`..`End` = un seul pas d'annulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Begin,
    Move,
    End,
}

/// Ce que le module doit faire.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Select(usize),
    /// Un appui sur un pad : le choisir et le jouer.
    Play(usize),
    /// Le relacher apres `Play` (les pads tenus).
    Release(usize),
    /// Un pad glisse sur un autre.
    Swap(usize, usize),
    /// Ctrl+glisser un pad sur un autre : le copier ; Alt+clic : le vider.
    CopyPad(usize, usize),
    ClearPad(usize),
    /// Un reglage ; `Begin`..`Move`..`End` = un geste (un pas d'annulation).
    Set {
        pad: usize,
        p: P,
        v: f64,
        phase: Phase,
    },
    /// Bascule un drapeau (`cp_sampler::flags`) d'un pad.
    Toggle(usize, u32),
    /// Clic droit sur un pad (le module ouvre un menu).
    Menu {
        pad: usize,
        x: f32,
        y: f32,
    },
    /// Clic sur la puce Choke (le coin bas-gauche de la puce).
    ChokeMenu {
        pad: usize,
        x: f32,
        y: f32,
    },
    /// Clic sur la puce Out.
    OutMenu {
        pad: usize,
        x: f32,
        y: f32,
    },
    Help {
        x: f32,
        y: f32,
    },
    /// L'epingle : rester sur cette piste, ou suivre la piste choisie.
    Pin,
    /// Le nom de la piste : la liste des kits du projet.
    TrackMenu {
        x: f32,
        y: f32,
    },
    /// Les fleches au-dessus de l'onde : le son d'avant (-1) ou d'apres (+1)
    /// du dossier du son du pad, pose sur le meme pad.
    Browse {
        pad: usize,
        dir: i32,
    },
    /// Le preset d'avant (-1) ou d'apres (+1), pose tout de suite (le
    /// kit, ou le pad choisi).
    PresetStep(Level, i32),
    /// Enregistrer : par-dessus le preset pose, sinon sous un nom demande.
    PresetSave(Level),
    /// Le champ : la liste, enregistrer, renommer, supprimer (un menu sous
    /// le champ).
    PresetMenu {
        level: Level,
        x: f32,
        y: f32,
    },
    /// Clic droit sur un groupe : renommer, supprimer.
    PresetContext {
        level: Level,
        x: f32,
        y: f32,
    },
    /// Un kit d'usine propose ([`Data::kits`]) : le poser sur la piste.
    LoadKit(usize),
    /// Ce qu'un popover ouvert a rendu : (son contexte, le resultat).
    Pop(u32, Out),
    /// L'onglet de la vue est tire : le module la deplace de docker.
    DockGrab,
    /// Un autre onglet du docker est clique : montrer sa vue.
    DockSwitch(usize),
    /// La croix d'un onglet du docker (ou le bouton du milieu sur lui) :
    /// fermer sa vue.
    DockClose(usize),
    /// Le clic droit sur les onglets : le menu de la vue (ou elle vit).
    ViewMenu {
        x: f32,
        y: f32,
    },
}

/// Les boutons tournes du pad choisi, dans l'ordre.
pub const KNOBS: [P; 7] = [
    P::Volume,
    P::Pan,
    P::Tune,
    P::Attack,
    P::Decay,
    P::Sustain,
    P::Release,
];

/// Les puces sous les boutons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    Reverse,
    Hold,
    Loop,
    Mute,
    Solo,
    Choke,
    Out,
}

impl Chip {
    pub const ALL: [Chip; 7] = [
        Chip::Reverse,
        Chip::Hold,
        Chip::Loop,
        Chip::Mute,
        Chip::Solo,
        Chip::Choke,
        Chip::Out,
    ];

    /// Le drapeau qu'elle bascule (Choke et Out ouvrent un menu).
    pub fn flag(self) -> Option<u32> {
        match self {
            Chip::Reverse => Some(flags::REVERSE),
            Chip::Hold => Some(flags::GATE),
            Chip::Loop => Some(flags::LOOP),
            Chip::Mute => Some(flags::MUTE),
            Chip::Solo => Some(flags::SOLO),
            Chip::Choke | Chip::Out => None,
        }
    }

    /// Sa largeur a 96 DPI.
    fn width(self) -> f32 {
        match self {
            Chip::Reverse | Chip::Loop => 26.0,
            Chip::Hold => 40.0,
            Chip::Mute | Chip::Solo => 22.0,
            Chip::Choke => 82.0,
            Chip::Out => 70.0,
        }
    }

    fn rank(self) -> usize {
        Chip::ALL.iter().position(|&c| c == self).unwrap_or(0)
    }
}

/// Le nom court d'un reglage (sous son bouton).
pub fn short_name(p: P) -> &'static str {
    match p {
        P::Volume => "Vol",
        P::Pan => "Pan",
        P::Tune => "Tune",
        P::Attack => "A",
        P::Decay => "D",
        P::Sustain => "S",
        P::Release => "R",
        P::Start => "Start",
        P::End => "End",
        P::Key => "Key",
        P::KeyHigh => "High",
        P::Root => "Root",
        P::Choke => "Choke",
        P::Out => "Out",
        P::Flags => "Flags",
    }
}

/// Le nom entier d'un reglage (dans l'infobulle).
pub fn long_name(p: P) -> &'static str {
    match p {
        P::Volume => "Volume",
        P::Pan => "Pan",
        P::Tune => "Tune",
        P::Attack => "Attack",
        P::Decay => "Decay",
        P::Sustain => "Sustain",
        P::Release => "Release",
        P::Start => "Start",
        P::End => "End",
        P::Key => "Key",
        P::KeyHigh => "Highest key",
        P::Root => "Root",
        P::Choke => "Choke",
        P::Out => "Output",
        P::Flags => "Flags",
    }
}

/// Les temps suivent un cube sur leur bouton : les courts (quelques ms) ont
/// de la place, et 10 s restent au bout.
fn cubic(p: P) -> bool {
    matches!(p, P::Attack | P::Decay | P::Release)
}

/// La position (0..1) d'une valeur sur son bouton.
pub fn knob_pos(p: P, v: f64) -> f64 {
    let (lo, hi) = p.range();
    if hi <= lo || !v.is_finite() {
        return 0.0;
    }
    let k = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    if cubic(p) { k.cbrt() } else { k }
}

/// La valeur d'une position (0..1) du bouton, ramenee dans la plage.
pub fn knob_value(p: P, n: f64) -> f64 {
    let (lo, hi) = p.range();
    let n = if n.is_finite() {
        n.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let k = if cubic(p) { n * n * n } else { n };
    p.clamp(lo + (hi - lo) * k)
}

/// Ce qui est sous la souris.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hit {
    #[default]
    None,
    /// Le nom du kit, dans l'en-tete.
    Track,
    Pin,
    Help,
    Pad(usize),
    /// L'onde, loin des poignees.
    Wave,
    /// La poignee Start ou End.
    Handle(P),
    Knob(P),
    Chip(Chip),
    /// Une fleche du titre : -1 le son d'avant du dossier, +1 celui d'apres.
    Browse(i32),
    /// Les onglets du docker, au pied de la vue ancree.
    DockHandle,
    /// Une part d'un groupe de presets de la barre.
    Preset(Level, Part),
    /// Un kit d'usine propose.
    Kit(usize),
}

/// La geometrie d'une image (en pixels de la vue).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layout {
    pub s: f32,
    pub w: f32,
    pub h: f32,
    pub header: R,
    /// L'epingle, apres le nom de la piste (sans kit : aucune).
    pub pin: R,
    pub help: R,
    /// Le tambour et le nom de la piste.
    pub track: R,
    /// La place du nom de la piste (vide : il se tait).
    pub name: R,
    /// Les groupes de presets : KIT puis PAD ([`Level`]).
    pub bars: [PresetBar; 2],
    /// Les 16 pads (4 x 4).
    pub grid: R,
    /// Le cote d'un pad.
    pub pad: f32,
    pub gap: f32,
    /// Le pad choisi.
    pub panel: R,
    pub title: R,
    pub wave: R,
    /// La case de chaque bouton tourne ([`KNOBS`]).
    pub knobs: [R; 7],
    /// Chaque puce ([`Chip::ALL`]).
    pub chips: [R; 7],
    /// Les deux zones l'une sous l'autre (vue etroite).
    pub stacked: bool,
}

impl Layout {
    pub fn new(th: &Theme, w: f32, h: f32, d: &Data) -> Layout {
        let k = |v: f32| th.s(v);
        let (w, h) = (w.max(0.0).floor(), h.max(0.0).floor());
        let head = bar::head(th, w, d);
        let hh = head.header.h;
        let m = k(8.0);
        let gap = k(6.0);
        let top = hh + m;
        let avail = (h - top - m).max(0.0);
        let stacked = w < k(640.0);
        // Le panneau : marge, titre, onde (le reste), boutons, puces.
        let pi = k(10.0);
        let title_h = k(20.0);
        let knob_h = k(66.0);
        let chip_h = k(22.0);
        let wave_min = k(70.0);
        let above = k(6.0) + title_h + k(6.0);
        let below = k(10.0) + knob_h + k(8.0) + chip_h + pi;
        let (gx, side, panel) = if stacked {
            let ph = (above + wave_min + below).max((avail * 0.42).round());
            let side = (avail - ph - m).min(w - 2.0 * m).max(0.0).floor();
            let gx = ((w - side) * 0.5).round();
            let py = top + side + m;
            (
                gx,
                side,
                R::new(m, py, (w - 2.0 * m).max(0.0), (h - m - py).max(0.0)),
            )
        } else {
            // La grille prend pres de la moitie, le panneau garde de quoi
            // poser ses puces.
            let side = avail
                .min(((w - 3.0 * m) * 0.48).floor())
                .min(w - 3.0 * m - k(340.0))
                .max(0.0);
            let px = m + side + m;
            (m, side, R::new(px, top, (w - px - m).max(0.0), avail))
        };
        let pad = ((side - 3.0 * gap) / 4.0).floor().max(0.0);
        let gs = 4.0 * pad + 3.0 * gap;
        let grid = R::new(gx + ((side - gs) * 0.5).floor(), top, gs, gs);
        let ix = panel.x + pi;
        let iw = (panel.w - 2.0 * pi).max(0.0);
        let title = R::new(ix, panel.y + k(6.0), iw, title_h);
        let wy = title.bottom() + k(6.0);
        let wh = (panel.bottom() - below - wy).max(wave_min).floor();
        let wave = R::new(ix, wy, iw, wh);
        let ky = wave.bottom() + k(10.0);
        let cw = (iw / 7.0).floor();
        let off = ((iw - 7.0 * cw) * 0.5).floor();
        let mut knobs = [R::default(); 7];
        for (i, r) in knobs.iter_mut().enumerate() {
            *r = R::new(ix + off + i as f32 * cw, ky, cw, knob_h);
        }
        // Les puces : les drapeaux a gauche, Choke et Out a droite ; serrees
        // si le panneau est trop etroit.
        let cy = ky + knob_h + k(8.0);
        let cg = k(4.0);
        let total: f32 = Chip::ALL.iter().map(|c| k(c.width())).sum::<f32>() + 5.0 * cg + k(8.0);
        let shrink = if total > iw && total > 0.0 {
            iw / total
        } else {
            1.0
        };
        let cwid = |c: Chip| (k(c.width()) * shrink).floor();
        let mut chips = [R::default(); 7];
        let mut x = ix;
        for c in [
            Chip::Reverse,
            Chip::Hold,
            Chip::Loop,
            Chip::Mute,
            Chip::Solo,
        ] {
            chips[c.rank()] = R::new(x, cy, cwid(c), chip_h);
            x += cwid(c) + cg;
        }
        let mut x = ix + iw;
        for c in [Chip::Out, Chip::Choke] {
            x -= cwid(c);
            chips[c.rank()] = R::new(x, cy, cwid(c), chip_h);
            x -= cg;
        }
        Layout {
            s: th.scale,
            w,
            h,
            header: head.header,
            help: head.help,
            track: head.track,
            name: head.name,
            pin: head.pin,
            bars: head.bars,
            grid,
            pad,
            gap,
            panel,
            title,
            wave,
            knobs,
            chips,
            stacked,
        }
    }

    /// Les deux fleches du titre (le son d'avant, d'apres), a droite.
    pub fn browse_rects(&self) -> [R; 2] {
        let t = self.title;
        let bw = (22.0 * self.s).round();
        let gap = (2.0 * self.s).round();
        let x1 = t.right() - bw;
        let x0 = x1 - gap - bw;
        [R::new(x0, t.y, bw, t.h), R::new(x1, t.y, bw, t.h)]
    }

    /// La tuile du kit d'usine `i` sur `n`, dans le panneau : deux colonnes,
    /// quatre si le panneau est large et bas.
    pub fn kit_rect(&self, i: usize, n: usize) -> R {
        let t = self.title;
        let gap = (6.0 * self.s).round();
        let top = t.bottom() + gap;
        let room = (self.panel.bottom() - (10.0 * self.s).round() - top).max(0.0);
        let cols = if t.w > room * 2.2 { 4 } else { 2 };
        let rows = n.div_ceil(cols).max(1);
        let w = ((t.w - (cols - 1) as f32 * gap) / cols as f32).floor();
        let h = ((room - (rows - 1) as f32 * gap) / rows as f32)
            .min(44.0 * self.s)
            .floor()
            .max(0.0);
        R::new(
            t.x + (i % cols) as f32 * (w + gap),
            top + (i / cols) as f32 * (h + gap),
            w.max(0.0),
            h,
        )
    }

    /// Le rectangle du pad `i` : le pad 1 (0) en bas a gauche, 13..16 en
    /// haut (MPC, Drum Rack).
    pub fn pad_rect(&self, i: usize) -> R {
        let (col, row) = ((i % 4) as f32, (i / 4).min(3) as f32);
        let step = self.pad + self.gap;
        R::new(
            self.grid.x + col * step,
            self.grid.y + (3.0 - row) * step,
            self.pad,
            self.pad,
        )
    }

    /// Le pad sous un point (les interstices n'en sont pas).
    pub fn pad_at(&self, x: f32, y: f32) -> Option<usize> {
        if self.pad <= 0.0 || !self.grid.has(x, y) {
            return None;
        }
        (0..PADS).find(|&i| self.pad_rect(i).has(x, y))
    }

    /// Le x d'une fraction (0..1) du fichier dans l'onde.
    pub fn wave_x(&self, f: f64) -> f32 {
        self.wave.x + self.wave.w * f.clamp(0.0, 1.0) as f32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// Un pad presse : un glisser commence au-dela de 6 px.
    Pad {
        from: usize,
        x0: f32,
        y0: f32,
        moved: bool,
        /// Ctrl a l'appui : copier au lieu d'echanger.
        copy: bool,
    },
    /// Un bouton tourne : la loi est absolue depuis l'ancre (`y0`, `n0`),
    /// ancre reposee quand Maj change ou que la valeur bute.
    Knob {
        pad: usize,
        p: P,
        y0: f32,
        n0: f64,
        fine: bool,
        /// Le y du dernier mouvement (l'ancre quand Maj change).
        ly: f32,
        v: f64,
    },
    /// Une poignee de l'onde : la valeur `v0` quand la souris etait en `x0`
    /// (elle ne saute pas ; Shift : dix fois plus fin).
    Handle {
        pad: usize,
        p: P,
        x0: f32,
        v0: f64,
        fine: bool,
        v: f64,
    },
    /// L'onglet de la vue, appuye : au-dela de quelques pixels, le module la
    /// deplace de docker.
    Dock { x0: f32, y0: f32 },
}

/// L'etat de la vue (ce que le kit ne garde pas).
pub struct View {
    /// Un popover ouvert (menu) : il prend la souris et le clavier, il se
    /// dessine par-dessus.
    pub pop: Option<Pop>,
    /// La souris (le fantome d'un glisser).
    pub mouse: (f32, f32),
    pub hover: Hit,
    /// Les onglets du docker de la vue ancree (le module les pose).
    pub dock: DockTabs,
    lay: Layout,
    /// La taille de la vue a la derniere image (les onglets se posent a son
    /// pied ; `lay` s'arrete au-dessus d'eux).
    size: (f32, f32),
    drag: Option<Drag>,
    dirty: bool,
}

impl Default for View {
    fn default() -> View {
        View::new()
    }
}

impl View {
    pub fn new() -> View {
        View {
            pop: None,
            mouse: (0.0, 0.0),
            hover: Hit::None,
            dock: DockTabs::new("Sampler"),
            lay: Layout::default(),
            size: (0.0, 0.0),
            drag: None,
            dirty: true,
        }
    }

    /// La hauteur que les onglets prennent au pied de la vue de taille `w`
    /// x `h` (0 sans onglets).
    pub fn foot(&self, w: f32, h: f32, s: f32) -> f32 {
        if self.dock.shown {
            self.dock.bounds(w, h, s).3 + (4.0 * s).round()
        } else {
            0.0
        }
    }

    /// Le point est-il sur les onglets du docker ?
    pub fn on_tab(&self, x: f32, y: f32) -> bool {
        let (w, h) = self.size;
        self.dock.at(w, h, self.lay.s, x, y).is_some()
    }

    /// Les onglets, en rangee (au pied de la vue).
    pub fn tab_rect(&self) -> (f32, f32, f32, f32) {
        let (w, h) = self.size;
        self.dock.bounds(w, h, self.lay.s)
    }

    pub fn mark(&mut self) {
        self.dirty = true;
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn clean(&mut self) {
        self.dirty = false;
    }

    /// Un geste tient la souris (bouton, poignee, pad presse).
    pub fn holding(&self) -> bool {
        self.drag.is_some()
    }

    /// La geometrie de la derniere image.
    pub fn layout(&self) -> &Layout {
        &self.lay
    }

    /// Le pad sous un point (un fichier depose de l'Explorateur ou du
    /// navigateur).
    pub fn pad_at(&self, x: f32, y: f32) -> Option<usize> {
        self.lay.pad_at(x, y)
    }

    /// Un pad glisse : (d'ou, le pad sous la souris).
    pub fn pad_drag(&self) -> Option<(usize, Option<usize>)> {
        match self.drag {
            Some(Drag::Pad {
                from, moved: true, ..
            }) => Some((from, self.lay.pad_at(self.mouse.0, self.mouse.1))),
            _ => None,
        }
    }

    /// La valeur montree d'un reglage du pad choisi : celle du geste en
    /// cours (posee tout de suite), sinon celle du kit.
    pub fn value(&self, d: &Data, p: P) -> f64 {
        match self.drag {
            Some(Drag::Knob { pad, p: q, v, .. }) | Some(Drag::Handle { pad, p: q, v, .. })
                if pad == d.sel && q == p =>
            {
                v
            }
            _ => d.pad.get(p),
        }
    }

    /// Le pad choisi a-t-il un son ?
    fn has_sound(d: &Data) -> bool {
        d.pad.path.is_some() || d.pads.get(d.sel).is_some_and(|p| p.name.is_some())
    }

    /// Ce qui est sous le point (x, y).
    pub fn hit(&self, d: &Data, x: f32, y: f32) -> Hit {
        let l = &self.lay;
        // Les onglets d'abord : ils sont dessines par-dessus.
        if self.on_tab(x, y) {
            return Hit::DockHandle;
        }
        if l.help.has(x, y) {
            return Hit::Help;
        }
        if l.header.has(x, y) {
            for lv in [Level::Kit, Level::Pad] {
                if let Some(p) = l.bars[lv as usize].part_at(x, y) {
                    return Hit::Preset(lv, p);
                }
            }
            return if l.pin.has(x, y) {
                Hit::Pin
            } else if l.track.has(x, y) {
                Hit::Track
            } else {
                Hit::None
            };
        }
        if let Some(i) = l.pad_at(x, y) {
            return Hit::Pad(i);
        }
        if !l.panel.has(x, y) {
            return Hit::None;
        }
        // Les kits proposes tiennent tout le panneau.
        if !d.kits.is_empty() {
            let n = d.kits.len();
            return (0..n)
                .find(|&i| l.kit_rect(i, n).has(x, y))
                .map_or(Hit::None, Hit::Kit);
        }
        if Self::has_sound(d) {
            for (r, dir) in l.browse_rects().iter().zip([-1, 1]) {
                if r.has(x, y) {
                    return Hit::Browse(dir);
                }
            }
        }
        let tol = (5.0 * l.s).round();
        let w = l.wave;
        if Self::has_sound(d) && y >= w.y && y < w.bottom() && x >= w.x - tol && x < w.right() + tol
        {
            let sx = l.wave_x(self.value(d, P::Start));
            let ex = l.wave_x(self.value(d, P::End));
            // Le drapeau de chaque poignee, en haut, cote interieur.
            let (fw, fh) = ((9.0 * l.s).round(), (11.0 * l.s).round());
            if y < w.y + fh {
                let in_s = x >= sx && x < sx + fw;
                let in_e = x >= ex - fw && x < ex;
                match (in_s, in_e) {
                    (true, true) if x - sx > ex - x => return Hit::Handle(P::End),
                    (true, _) => return Hit::Handle(P::Start),
                    (false, true) => return Hit::Handle(P::End),
                    _ => {}
                }
            }
            let (ds, de) = ((x - sx).abs(), (x - ex).abs());
            if ds.min(de) <= tol {
                let start = if ds != de { ds < de } else { x < sx };
                return Hit::Handle(if start { P::Start } else { P::End });
            }
        }
        if w.has(x, y) {
            return Hit::Wave;
        }
        for (k, r) in l.knobs.iter().enumerate() {
            if r.has(x, y) {
                return Hit::Knob(KNOBS[k]);
            }
        }
        for (k, r) in l.chips.iter().enumerate() {
            if r.has(x, y) {
                return Hit::Chip(Chip::ALL[k]);
            }
        }
        Hit::None
    }

    /// Ouvre un popover (il remplace celui qui l'etait) ; le geste en cours
    /// s'arrete.
    pub fn open_pop(&mut self, p: Pop) {
        self.drag = None;
        self.pop = Some(p);
        self.dirty = true;
    }

    /// Un evenement pour le popover ouvert : ce qu'il rend devient une
    /// [`Act::Pop`] ; ferme, il se retire.
    pub fn pop_event(&mut self, ev: &Ev) -> Option<Act> {
        let p = self.pop.as_mut()?;
        if let Ev::Move { x, y, .. } = *ev {
            self.mouse = (x, y);
        }
        let before = p.stamp();
        let out = p.event(ev);
        let ctx = p.ctx;
        if p.stamp() != before {
            self.dirty = true;
        }
        let o = out?;
        if o.closes() {
            self.pop = None;
        }
        self.dirty = true;
        Some(Act::Pop(ctx, o))
    }

    /// Ou va une touche : au popover ouvert selon sa regle ; sinon les
    /// fleches sont a la grille, le reste a REAPER.
    pub fn key_route(&self, vk: u32, m: Mods) -> KeyRoute {
        if let Some(p) = &self.pop {
            return p.key_route(vk, m);
        }
        use cp_ui::vk::*;
        match vk {
            LEFT | RIGHT | UP | DOWN if !(m.ctrl || m.alt || m.win) => KeyRoute::Eat,
            _ => KeyRoute::Pass,
        }
    }

    /// Un evenement de souris ou de clavier (en pixels de la vue). Rend ce
    /// qu'il a produit (souvent rien).
    pub fn event(&mut self, d: &Data, th: &Theme, ev: &Ev) -> Vec<Act> {
        if self.pop.is_some() {
            return self.pop_event(ev).into_iter().collect();
        }
        // Une fermeture armee sur les onglets : son lacher leur revient (la
        // vue se ferme s'il tombe sur la meme cible).
        if let Ev::Up { x, y, b, .. } = *ev {
            if self.dock.armed_by(b) {
                let (w, h) = self.size;
                self.mouse = (x, y);
                self.dirty = true;
                let out = self.dock.release(b, w, h, self.lay.s, x, y);
                self.rehover(d, x, y);
                return out.map(Act::DockClose).into_iter().collect();
            }
        }
        match *ev {
            Ev::Move { x, y, mods } => {
                self.mouse = (x, y);
                let (w, h) = self.size;
                if self.dock.track(w, h, self.lay.s, x, y) {
                    self.dirty = true;
                }
                let out = self.drag_move(d, th, x, y, mods);
                self.rehover(d, x, y);
                out
            }
            Ev::Down { x, y, b, dbl, mods } => {
                self.mouse = (x, y);
                self.down(d, x, y, b, dbl, mods)
            }
            Ev::Up { x, y, b, .. } => {
                self.mouse = (x, y);
                let out = self.up(x, y, b);
                self.rehover(d, x, y);
                out
            }
            Ev::Wheel { x, y, dy, mods, .. } => self.wheel(d, x, y, dy, mods),
            Ev::Key { vk, mods, .. } => self.key(d, vk, mods),
            Ev::Leave => {
                if self.dock.leave() {
                    self.dirty = true;
                }
                if self.hover != Hit::None && self.drag.is_none() {
                    self.hover = Hit::None;
                    self.dirty = true;
                }
                Vec::new()
            }
            Ev::Char(_) => Vec::new(),
        }
    }

    /// Le survol : pendant un geste, ce que le geste tient.
    fn rehover(&mut self, d: &Data, x: f32, y: f32) {
        let hv = match self.drag {
            Some(Drag::Knob { p, .. }) => Hit::Knob(p),
            Some(Drag::Handle { p, .. }) => Hit::Handle(p),
            _ => self.hit(d, x, y),
        };
        if hv != self.hover {
            self.hover = hv;
            self.dirty = true;
        }
    }

    fn down(&mut self, d: &Data, x: f32, y: f32, b: Button, dbl: bool, mods: Mods) -> Vec<Act> {
        let hit = self.hit(d, x, y);
        if hit != self.hover {
            self.hover = hit;
        }
        self.dirty = true;
        // Les onglets : changer de vue, la tirer, la fermer (la croix, ou le
        // bouton du milieu), son menu.
        if hit == Hit::DockHandle {
            if b == Button::Right {
                return vec![Act::ViewMenu { x, y }];
            }
            let (w, h) = self.size;
            return match self.dock.down(b, w, h, self.lay.s, x, y) {
                Some(Press::Switch(i)) => vec![Act::DockSwitch(i)],
                Some(Press::Grab) => {
                    self.drag = Some(Drag::Dock { x0: x, y0: y });
                    Vec::new()
                }
                // Armee : la vue se ferme au lacher sur la meme cible.
                Some(Press::Close(_)) | None => Vec::new(),
            };
        }
        if b == Button::Right {
            return match hit {
                Hit::Pad(pad) => vec![Act::Menu { pad, x, y }],
                Hit::Preset(level, _) => vec![Act::PresetContext { level, x, y }],
                _ => Vec::new(),
            };
        }
        if b != Button::Left || self.drag.is_some() {
            return Vec::new();
        }
        let set = |pad: usize, p: P, v: f64, phase: Phase| Act::Set { pad, p, v, phase };
        let pad = d.sel;
        match hit {
            Hit::Help => vec![Act::Help {
                x: self.lay.help.x,
                y: self.lay.help.bottom(),
            }],
            Hit::Browse(dir) => vec![Act::Browse { pad, dir }],
            Hit::Kit(i) => vec![Act::LoadKit(i)],
            Hit::Preset(level, part) => vec![match part {
                Part::Prev => Act::PresetStep(level, -1),
                Part::Next => Act::PresetStep(level, 1),
                Part::Save => Act::PresetSave(level),
                Part::Field => {
                    let f = self.lay.bars[level as usize].field;
                    Act::PresetMenu {
                        level,
                        x: f.x,
                        y: f.bottom(),
                    }
                }
            }],
            // Alt+clic : la gomme, comme ailleurs.
            Hit::Pad(i) if mods.alt => vec![Act::Select(i), Act::ClearPad(i)],
            Hit::Pad(i) => {
                self.drag = Some(Drag::Pad {
                    from: i,
                    x0: x,
                    y0: y,
                    moved: false,
                    copy: mods.ctrl,
                });
                vec![Act::Select(i), Act::Play(i)]
            }
            Hit::Knob(p) | Hit::Handle(p) if dbl => {
                // Le double-clic : la valeur par defaut, en un pas.
                let v = p.default_for(pad);
                vec![set(pad, p, v, Phase::Begin), set(pad, p, v, Phase::End)]
            }
            Hit::Knob(p) => {
                let v = d.pad.get(p);
                self.drag = Some(Drag::Knob {
                    pad,
                    p,
                    y0: y,
                    n0: knob_pos(p, v),
                    fine: mods.shift,
                    ly: y,
                    v,
                });
                vec![set(pad, p, v, Phase::Begin)]
            }
            Hit::Handle(p) => {
                let v = d.pad.get(p);
                self.drag = Some(Drag::Handle {
                    pad,
                    p,
                    x0: x,
                    v0: v,
                    fine: mods.shift,
                    v,
                });
                vec![set(pad, p, v, Phase::Begin)]
            }
            Hit::Chip(c) => match c.flag() {
                Some(f) => vec![Act::Toggle(pad, f)],
                None => {
                    let r = self.lay.chips[c.rank()];
                    let (x, y) = (r.x, r.bottom());
                    vec![if c == Chip::Choke {
                        Act::ChokeMenu { pad, x, y }
                    } else {
                        Act::OutMenu { pad, x, y }
                    }]
                }
            },
            Hit::Pin => vec![Act::Pin],
            Hit::Track => vec![Act::TrackMenu {
                x: self.lay.track.x + 9.0 * self.lay.s,
                y: self.lay.track.bottom(),
            }],
            Hit::None | Hit::Wave | Hit::DockHandle => Vec::new(),
        }
    }

    fn drag_move(&mut self, d: &Data, th: &Theme, x: f32, y: f32, mods: Mods) -> Vec<Act> {
        let Some(mut dr) = self.drag else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match &mut dr {
            Drag::Dock { x0, y0 } => {
                let far = HANDLE_DRAG_PX * self.lay.s;
                if (x - *x0).abs() > far || (y - *y0).abs() > far {
                    self.drag = None;
                    self.dirty = true;
                    return vec![Act::DockGrab];
                }
            }
            Drag::Pad { x0, y0, moved, .. } => {
                let thr = th.s(6.0);
                if !*moved && ((x - *x0).abs() > thr || (y - *y0).abs() > thr) {
                    *moved = true;
                }
                if *moved {
                    self.dirty = true;
                }
            }
            Drag::Knob {
                pad,
                p,
                y0,
                n0,
                fine,
                ly,
                v,
            } => {
                let span = th.s(200.0).max(1.0) as f64;
                let k = |f: bool| if f { 0.1 } else { 1.0 };
                if mods.shift != *fine {
                    // La finesse change : on repart du dernier point, sans
                    // saut.
                    *n0 += (*y0 - *ly) as f64 / span * k(*fine);
                    *y0 = *ly;
                    *fine = mods.shift;
                }
                *ly = y;
                let n = *n0 + (*y0 - y) as f64 / span * k(*fine);
                if !(0.0..=1.0).contains(&n) {
                    // Au bout : l'ancre suit, le retour repart tout de suite.
                    *n0 = n.clamp(0.0, 1.0);
                    *y0 = y;
                }
                let nv = knob_value(*p, n);
                if nv != *v {
                    *v = nv;
                    self.dirty = true;
                    out.push(Act::Set {
                        pad: *pad,
                        p: *p,
                        v: nv,
                        phase: Phase::Move,
                    });
                }
            }
            Drag::Handle {
                pad,
                p,
                x0,
                v0,
                fine,
                v,
            } => {
                let k = if *fine { 0.1 } else { 1.0 };
                let f = *v0 + ((x - *x0) / self.lay.wave.w.max(1.0)) as f64 * k;
                let nv = handle_clamp(*p, f, d.pad);
                if mods.shift != *fine {
                    (*x0, *v0, *fine) = (x, nv, mods.shift);
                }
                if nv != *v {
                    *v = nv;
                    self.dirty = true;
                    out.push(Act::Set {
                        pad: *pad,
                        p: *p,
                        v: nv,
                        phase: Phase::Move,
                    });
                }
            }
        }
        self.drag = Some(dr);
        out
    }

    fn up(&mut self, x: f32, y: f32, b: Button) -> Vec<Act> {
        if b != Button::Left {
            return Vec::new();
        }
        let Some(dr) = self.drag.take() else {
            return Vec::new();
        };
        self.dirty = true;
        match dr {
            Drag::Pad {
                from, moved, copy, ..
            } => {
                let mut out = vec![Act::Release(from)];
                if moved {
                    if let Some(to) = self.lay.pad_at(x, y).filter(|&to| to != from) {
                        out.push(if copy {
                            Act::CopyPad(from, to)
                        } else {
                            Act::Swap(from, to)
                        });
                    }
                }
                out
            }
            Drag::Knob { pad, p, v, .. } | Drag::Handle { pad, p, v, .. } => vec![Act::Set {
                pad,
                p,
                v,
                phase: Phase::End,
            }],
            Drag::Dock { .. } => Vec::new(),
        }
    }

    fn wheel(&mut self, d: &Data, x: f32, y: f32, dy: f32, mods: Mods) -> Vec<Act> {
        if self.drag.is_some() || dy == 0.0 || !dy.is_finite() {
            return Vec::new();
        }
        let Hit::Knob(p) = self.hit(d, x, y) else {
            return Vec::new();
        };
        let fine = if mods.shift { 0.1 } else { 1.0 };
        let v0 = d.pad.get(p);
        // Un cran : 1 % de la course ; la hauteur, un demi-ton.
        let v = if p == P::Tune {
            p.clamp(v0 + dy as f64 * fine)
        } else {
            knob_value(p, knob_pos(p, v0) + dy as f64 * 0.01 * fine)
        };
        if v == v0 {
            return Vec::new();
        }
        self.dirty = true;
        let pad = d.sel;
        vec![
            Act::Set {
                pad,
                p,
                v,
                phase: Phase::Begin,
            },
            Act::Set {
                pad,
                p,
                v,
                phase: Phase::End,
            },
        ]
    }

    /// Les fleches deplacent le choix dans la grille (le haut = +4).
    fn key(&mut self, d: &Data, vk: u32, m: Mods) -> Vec<Act> {
        if m.ctrl || m.alt || m.win {
            return Vec::new();
        }
        use cp_ui::vk::*;
        let sel = d.sel.min(PADS - 1);
        let (c, r) = (sel % 4, sel / 4);
        let n = match vk {
            LEFT if c > 0 => sel - 1,
            RIGHT if c < 3 => sel + 1,
            UP if r < 3 => sel + 4,
            DOWN if r > 0 => sel - 4,
            _ => return Vec::new(),
        };
        self.dirty = true;
        vec![Act::Select(n)]
    }

    /// Le texte de l'infobulle de ce qui est sous la souris.
    pub fn tip(&self, d: &Data) -> Option<String> {
        if self.pop.is_some() || self.pad_drag().is_some() {
            return None;
        }
        Some(match self.hover {
            Hit::None | Hit::Wave => return None,
            Hit::Track => match d.track {
                Some(t) => format!("{t}\nClick: the kits of this project"),
                None => "No kit\nDrop a sound on a pad, or pick a drum kit".into(),
            },
            Hit::Pin => if d.pinned {
                "Pinned: it stays on this kit \u{00b7} click: follow the selected track"
            } else {
                "Pin: stay on this kit whatever track you select"
            }
            .into(),
            Hit::Help => "Keys and gestures".into(),
            Hit::Pad(i) => pad_tip(d, i),
            Hit::Knob(p) => format!(
                "{}: {}\nDrag (Shift: fine) · double-click: default",
                long_name(p),
                p.format(self.value(d, p))
            ),
            Hit::Handle(p) => format!(
                "{}: {}\nDrag (Shift: fine) · double-click: default",
                long_name(p),
                p.format(self.value(d, p))
            ),
            Hit::Chip(c) => chip_tip(c, d.pad),
            Hit::DockHandle => HANDLE_TIP.into(),
            Hit::Browse(dir) => if dir < 0 {
                "Previous sound in this folder"
            } else {
                "Next sound in this folder"
            }
            .into(),
            Hit::Preset(lv, part) => preset_tip(d, lv, part),
            Hit::Kit(i) => format!("{}\nClick: load this kit", d.kits.get(i)?.1),
        })
    }

    /// Le curseur a montrer.
    pub fn cursor(&self) -> Pointer {
        if self.pop.is_some() {
            return Pointer::Arrow;
        }
        match self.drag {
            Some(Drag::Knob { .. }) => Pointer::ResizeNS,
            Some(Drag::Handle { .. }) => Pointer::ResizeWE,
            Some(Drag::Pad { moved: true, .. }) | Some(Drag::Dock { .. }) => Pointer::ItemMove,
            Some(Drag::Pad { .. }) => Pointer::Arrow,
            None => match self.hover {
                Hit::Knob(_) => Pointer::ResizeNS,
                Hit::Handle(_) => Pointer::ResizeWE,
                Hit::DockHandle => {
                    let (w, h) = self.size;
                    let (x, y) = self.mouse;
                    self.dock.pointer(w, h, self.lay.s, x, y)
                }
                _ => Pointer::Arrow,
            },
        }
    }
}

/// Start reste avant End (et l'inverse), d'un millieme au moins.
fn handle_clamp(p: P, f: f64, pad: &Pad) -> f64 {
    let f = if f.is_finite() { f } else { 0.0 };
    match p {
        P::Start => f.clamp(0.0, (pad.get(P::End) - 0.001).max(0.0)),
        P::End => f.clamp((pad.get(P::Start) + 0.001).min(1.0), 1.0),
        _ => p.clamp(f),
    }
}

/// La note d'un pad (celle que le module donne, sinon celle par defaut).
fn note_of(d: &Data, i: usize) -> String {
    match d.pads.get(i) {
        Some(p) if !p.note.is_empty() => p.note.clone(),
        _ => note_name(BASE_NOTE as i32 + i as i32),
    }
}

fn pad_tip(d: &Data, i: usize) -> String {
    let info = d.pads.get(i);
    let note = note_of(d, i);
    match info.and_then(|p| p.name) {
        None => format!("Empty · {note}: drop a sound"),
        Some(n) => {
            let info = info.cloned().unwrap_or_default();
            let more = if info.error {
                "File not found".to_string()
            } else if let Some(k) = info.loading {
                format!("Loading {:.0}%", k.clamp(0.0, 1.0) * 100.0)
            } else {
                "Drag onto a pad: swap (Ctrl: copy) · Alt+click: clear · right-click: menu"
                    .to_string()
            };
            format!("{n} · {note}\n{more}")
        }
    }
}

fn preset_tip(d: &Data, lv: Level, part: Part) -> String {
    let what = match lv {
        Level::Kit => "kit preset".to_string(),
        Level::Pad => "pad preset".to_string(),
    };
    match part {
        Part::Prev => format!("Previous {what}"),
        Part::Next => format!("Next {what}"),
        Part::Save => format!("Save the {what}"),
        Part::Field => {
            let (name, modified) = match lv {
                Level::Kit => (d.presets.kit, d.presets.kit_modified),
                Level::Pad => (d.presets.pad, d.presets.pad_modified),
            };
            let head = match lv {
                Level::Kit => "Kit preset".to_string(),
                Level::Pad => format!("Pad {} preset", d.sel + 1),
            };
            let name = match name.filter(|n| !n.is_empty()) {
                Some(n) if modified => format!("{n} (modified)"),
                Some(n) => n.to_string(),
                None => "none".into(),
            };
            format!("{head}: {name}\nClick: load, save · right-click: rename, delete")
        }
    }
}

fn chip_tip(c: Chip, pad: &Pad) -> String {
    match c {
        Chip::Reverse => "Reverse: play the sound backwards".into(),
        Chip::Hold => "Hold: the pad stops when the key is released".into(),
        Chip::Loop => "Loop: repeat Start..End while the key is held".into(),
        Chip::Mute => "Mute".into(),
        Chip::Solo => "Solo: only soloed pads sound".into(),
        Chip::Choke => format!(
            "Choke: {}\nA pad cuts the other pads of its group",
            P::Choke.format(pad.get(P::Choke))
        ),
        Chip::Out => format!(
            "Output: {}\nThe track channels this pad plays to",
            P::Out.format(pad.get(P::Out))
        ),
    }
}
