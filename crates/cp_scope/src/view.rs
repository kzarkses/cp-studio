//! La fenetre de Scope. Les memes noms que `cp_harmonyview::View` : le module
//! la conduit de la meme facon.
//!
//! - Cinq vues choisies, les memes dans toutes les dispositions ([`Lay`]) ;
//!   une seule en grand, ou plein ecran.
//! - Seul ce qui bouge se redessine : chaque panneau dit si son image a
//!   change ([`View::advance`]), le reste de la fenetre ne se repeint pas.
//! - Figee, la vue garde une copie du son : tout se lit encore dessus.

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, IRect};
use cp_ui::handle::{DockTabs, HANDLE_DRAG_PX, HANDLE_TIP, Press};
use cp_ui::icons::SCOPE;
use cp_ui::pop::{Entry, KeyRoute, Out, Pop, R};
use cp_ui::topbar::TopBar;
use cp_ui::{Button, Ev, IconCache, Mods, Pointer, Theme, Tokens, vk};

use crate::ana::{Ana, Need};
use crate::chrome::Bar;
use crate::fft::Fft;
use crate::lay::{Cuts, Lay, SHAPES, SLOTS, Shape};
use crate::vis::{Env, In, Ink, Vis, both, need};
use crate::{Act, Data, Kind, Source};

/// Les cibles de sonie proposees (LUFS).
const TARGETS: [i32; 3] = [-14, -16, -23];
/// La barre du plein ecran s'efface apres ce temps sans souris (s).
const SHOW_S: f32 = 2.0;

/// Les menus de la vue.
mod ctx {
    pub const PLACE: u32 = 1;
    /// Le clic droit d'un panneau.
    pub const PANEL: u32 = 2;
}

/// Ce qui est sous la souris.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum T {
    /// La case d'une piste (son `id`), celles qui n'ont pas tenu.
    Chip(u32),
    More,
    Note,
    Freeze,
    Full,
    /// Le reste de la barre.
    Bar,
    /// Une place : son nom, son bouton agrandir, son dessin.
    Title(usize),
    Enlarge(usize),
    Body(usize),
    Seam(usize),
    /// La barre du plein ecran : une vue, la couleur, sortir.
    Show(usize),
    ShowNote,
    ShowExit,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Dock {
        x0: f32,
        y0: f32,
    },
    Seam {
        shape: Shape,
        cut: usize,
        across: bool,
        from: f32,
        span: f32,
        at: f32,
        moved: bool,
    },
}

/// La palette des neuf vues, ouverte sur une place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pal {
    pub slot: usize,
    pub hot: Option<usize>,
}

/// Ce que la vue garde d'une seance a l'autre.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Keep {
    pub views: [Kind; SLOTS],
    pub cuts: [Cuts; 4],
    pub note: bool,
    pub target: i32,
    /// La derniere vue du plein ecran.
    pub full: Kind,
}

impl Default for Keep {
    fn default() -> Keep {
        Keep {
            views: [
                Kind::Spectrum,
                Kind::Goniometer,
                Kind::Spectrogram,
                Kind::Notes,
                Kind::Loudness,
            ],
            cuts: SHAPES.map(Shape::cuts),
            note: true,
            target: TARGETS[0],
            full: Kind::Bloom,
        }
    }
}

fn kind_of(s: &str) -> Option<Kind> {
    Kind::ALL
        .into_iter()
        .find(|k| k.name().eq_ignore_ascii_case(s))
}

impl Keep {
    fn text(&self) -> String {
        let names: Vec<String> = self.views.iter().map(|k| k.name().to_lowercase()).collect();
        let mut out = format!(
            "scope1|views={}|note={}|target={}|full={}",
            names.join(","),
            u8::from(self.note),
            self.target,
            self.full.name().to_lowercase()
        );
        for (n, (c, sh)) in ["wide", "mid", "side", "low"]
            .iter()
            .zip(self.cuts.iter().zip(SHAPES))
        {
            // Une disposition d'origine ne s'ecrit pas : si elle change un
            // jour, elle changera pour celui qui n'y a pas touche.
            if *c != sh.cuts() {
                let v: Vec<String> = c.iter().map(|v| format!("{v:.4}")).collect();
                out.push_str(&format!("|{n}={}", v.join(",")));
            }
        }
        out
    }

    /// Chaque champ se lit seul : un champ inconnu se saute, un champ abime
    /// garde sa valeur d'origine.
    fn read(s: &str) -> Keep {
        let mut k = Keep::default();
        let mut it = s.trim().split('|');
        if it.next() != Some("scope1") {
            return k;
        }
        for f in it {
            let Some((n, v)) = f.split_once('=') else {
                continue;
            };
            match n {
                "views" => {
                    let v: Option<Vec<Kind>> = v.split(',').map(kind_of).collect();
                    let Some(v) = v.filter(|v| v.len() == SLOTS) else {
                        continue;
                    };
                    // Une vue n'est qu'a une place.
                    if (0..SLOTS).all(|i| !v[..i].contains(&v[i])) {
                        k.views.copy_from_slice(&v);
                    }
                }
                "note" => k.note = v != "0",
                "target" => {
                    k.target = v
                        .parse()
                        .ok()
                        .filter(|t| TARGETS.contains(t))
                        .unwrap_or(k.target);
                }
                "full" => k.full = kind_of(v).unwrap_or(k.full),
                _ => {
                    let Some(i) = ["wide", "mid", "side", "low"].iter().position(|x| *x == n)
                    else {
                        continue;
                    };
                    let v: Option<Vec<f32>> = v.split(',').map(|x| x.parse().ok()).collect();
                    let ok = |v: &Vec<f32>| {
                        let c: Cuts = [v[0], v[1], v[2], v[3]];
                        v.iter().all(|x| x.is_finite())
                            && (0..4).all(|j| (SHAPES[i].bound(j, c[j], &c) - c[j]).abs() < 0.02)
                    };
                    if let Some(v) = v.filter(|v| v.len() == 4).filter(ok) {
                        k.cuts[i].copy_from_slice(&v);
                    }
                }
            }
        }
        k
    }
}

pub struct View {
    pub pop: Option<Pop>,
    pub mouse: (f32, f32),
    /// Les onglets du docker de la vue ancree (le module les pose).
    pub dock: DockTabs,
    dirty: bool,
    damage: Vec<R>,
    pub(crate) w: f32,
    pub(crate) h: f32,
    pub(crate) s: f32,
    pub(crate) ink: Ink,
    pub(crate) keep: Keep,
    /// La place agrandie.
    pub(crate) big: Option<usize>,
    pub(crate) full: bool,
    /// Le son fige : une copie, une par source.
    held: Option<Vec<(u32, Source)>>,
    pub(crate) vis: Vis,
    fft: Fft,
    anas: [Ana; 2],
    /// Les sources regardees a l'image d'avant.
    on: [Option<u32>; 2],
    /// Les vues tenues a jour, et a quelle taille.
    live: [bool; 9],
    size: [(i32, i32); 9],
    pub(crate) bar: Bar,
    pub(crate) hover: Option<T>,
    drag: Option<Drag>,
    pub(crate) pal: Option<Pal>,
    /// La place du menu ouvert.
    menu_on: usize,
    /// Le plein ecran : depuis quand la souris ne bouge plus, et ce qu'on
    /// voit de sa barre.
    idle: f32,
    pub(crate) show: f32,
}

impl Default for View {
    fn default() -> View {
        View::new()
    }
}

fn hit(r: IRect, x: f32, y: f32) -> bool {
    r.contains(x.floor() as i32, y.floor() as i32)
}

fn whole(r: IRect) -> R {
    R::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

impl View {
    pub fn new() -> View {
        View {
            pop: None,
            mouse: (-1.0, -1.0),
            dock: DockTabs::new("Scope"),
            dirty: true,
            damage: Vec::new(),
            w: 0.0,
            h: 0.0,
            s: 1.0,
            ink: Ink::of(&Tokens::of(&Theme::dark(1.0))),
            keep: Keep::default(),
            big: None,
            full: false,
            held: None,
            vis: Vis::default(),
            fft: Fft::default(),
            anas: Default::default(),
            on: [None; 2],
            live: [false; 9],
            size: [(0, 0); 9],
            bar: Bar::default(),
            hover: None,
            drag: None,
            pal: None,
            menu_on: 0,
            idle: 0.0,
            show: 0.0,
        }
    }

    pub fn mark(&mut self) {
        self.dirty = true;
    }

    pub fn dirty(&self) -> bool {
        self.dirty || !self.damage.is_empty()
    }

    /// Ce que la vue garde d'une seance a l'autre (les vues choisies, leurs
    /// parts, la couleur par note), en une ligne ; une ligne inconnue ou
    /// abimee rend les valeurs d'origine.
    pub fn text(&self) -> String {
        self.keep.text()
    }

    pub fn set_text(&mut self, s: &str) {
        self.keep = Keep::read(s);
        self.big = None;
        self.pal = None;
        self.dirty = true;
    }

    /// Ce qu'il faut redessiner (px), puis plus rien : la vue entiere, ou les
    /// panneaux qui ont bouge.
    pub fn take_damage(&mut self, w: f32, h: f32) -> Vec<R> {
        let all = std::mem::take(&mut self.dirty) || self.w != w || self.h != h;
        if all {
            self.damage.clear();
            return vec![R::new(0.0, 0.0, w, h)];
        }
        let mut v: Vec<R> = Vec::with_capacity(self.damage.len());
        for r in self.damage.drain(..) {
            // Le meme panneau deux fois (il a bouge, la souris aussi).
            let same = |o: &R| {
                o.x <= r.x && o.y <= r.y && o.right() >= r.right() && o.bottom() >= r.bottom()
            };
            if r.w > 0.0 && r.h > 0.0 && !v.iter().any(same) {
                v.push(r);
            }
        }
        v
    }

    fn hurt(&mut self, r: R) {
        if self.damage.len() < 32 {
            self.damage.push(r);
        } else {
            self.dirty = true;
        }
    }

    // --- Les places ---

    /// Ce que les onglets du docker prennent au pied de la vue.
    fn foot(&self) -> f32 {
        if self.dock.shown && !self.full {
            self.dock.bounds(self.w, self.h, self.s).3 + (4.0 * self.s).round()
        } else {
            0.0
        }
    }

    /// Le bas de la barre du haut.
    pub(crate) fn head(&self) -> f32 {
        if self.full {
            0.0
        } else {
            TopBar::at(self.s).below(1)
        }
    }

    /// La place des panneaux.
    fn body(&self) -> IRect {
        let m = (6.0 * self.s).round();
        let top = self.head();
        let foot = self.foot().max(m);
        IRect::new(
            m as i32,
            top as i32,
            (self.w - 2.0 * m).max(1.0) as i32,
            (self.h - top - foot).max(1.0) as i32,
        )
    }

    pub(crate) fn lay(&self) -> Lay {
        if self.full {
            return Lay::one(0, IRect::new(0, 0, self.w as i32, self.h as i32));
        }
        let b = self.body();
        if let Some(i) = self.big {
            return Lay::one(i, b);
        }
        let sh = Shape::of(b.w as f32 / self.s, b.h as f32 / self.s);
        Lay::of(b, self.s, sh, &self.keep.cuts[sh.id()])
    }

    /// La vue d'une place.
    pub(crate) fn kind(&self, slot: usize) -> Kind {
        if self.full {
            self.keep.full
        } else {
            self.keep.views[slot]
        }
    }

    fn panel(&self, slot: usize) -> Option<IRect> {
        self.lay().cells().iter().find(|c| c.0 == slot).map(|c| c.1)
    }

    fn hurt_panel(&mut self, slot: usize) {
        if let Some(r) = self.panel(slot) {
            self.hurt(whole(r));
        }
    }

    fn hurt_bar(&mut self) {
        let r = if self.full {
            let r = self.show_rect();
            let m = 2.0 * self.s;
            R::new(r.x - m, r.y - m, r.w + 2.0 * m, r.h + 2.0 * m)
        } else {
            R::new(0.0, 0.0, self.w, self.head())
        };
        self.hurt(r);
    }

    fn hurt_tabs(&mut self) {
        let (x, y, w, h) = self.tab_rect();
        let m = 4.0 * self.s;
        self.hurt(R::new(x - m, y - m, w + 2.0 * m, h + 2.0 * m));
    }

    // --- L'avance ---

    /// Les sources que montrent les vues : figees, ou celles du moment.
    fn feeds<'a>(
        held: &'a Option<Vec<(u32, Source)>>,
        d: &'a Data,
    ) -> [Option<(u32, &'a Source)>; 2] {
        let mut out = [None; 2];
        match held {
            Some(v) => out
                .iter_mut()
                .zip(v)
                .for_each(|(o, s)| *o = Some((s.0, &s.1))),
            None => out.iter_mut().zip(d.srcs).for_each(|(o, s)| *o = Some(*s)),
        }
        out
    }

    /// Une autre source, ou la meme qui recommence : tout repart.
    fn watch(&mut self, d: &Data) {
        let mut on = [None; 2];
        on.iter_mut().zip(d.srcs).for_each(|(o, s)| *o = Some(s.0));
        let again =
            self.held.is_none() && d.srcs.iter().zip(&self.anas).any(|(s, a)| a.restarted(s.1));
        if on != self.on || again {
            self.on = on;
            self.held = None;
            self.live = [false; 9];
            self.dirty = true;
        }
    }

    /// Avance les vues ; `stale` : seulement celles qui viennent d'apparaitre
    /// ou de changer de taille, sans que le temps passe. Vrai si quelque
    /// chose bouge.
    fn run(&mut self, d: &Data, dt: f32, stale: bool) -> bool {
        let lay = self.lay();
        let old = |v: &View, slot: usize, r: &IRect| {
            let k = v.kind(slot) as usize;
            !v.live[k] || v.size[k] != (r.w, r.h)
        };
        if stale && !lay.cells().iter().any(|(i, r)| old(self, *i, r)) {
            return false;
        }
        let feeds = View::feeds(&self.held, d);
        for (j, (a, f)) in self.anas.iter_mut().zip(feeds).enumerate() {
            let Some((id, src)) = f else { continue };
            let mut n = Need::default();
            for (i, _) in lay.cells() {
                let k = if self.full {
                    self.keep.full
                } else {
                    self.keep.views[*i]
                };
                let q = need(k, j == 0);
                n = Need {
                    short: n.short | q.short,
                    pan: n.pan | q.pan,
                    long: n.long | q.long,
                };
            }
            a.step(id, src, &mut self.fft, n, dt);
        }
        let mut live = [false; 9];
        let mut moved = false;
        let mut hurt = [None; SLOTS];
        for (h, (i, r)) in hurt.iter_mut().zip(lay.cells()) {
            let k = if self.full {
                self.keep.full
            } else {
                self.keep.views[*i]
            };
            let z = k as usize;
            live[z] = true;
            let fresh = !self.live[z];
            if stale && !fresh && self.size[z] == (r.w, r.h) {
                continue;
            }
            self.size[z] = (r.w, r.h);
            let v = ins(&feeds, &self.anas, &self.ink, d);
            let on = if both(k) {
                &v.0[..v.1]
            } else {
                &v.0[..v.1.min(1)]
            };
            let e = Env {
                on,
                note: self.keep.note,
                dt,
                target: self.keep.target as f32,
                show: self.full,
                s: self.s,
                u: self.s,
                fresh,
                still: self.held.is_some(),
            };
            if self.vis.advance(k, &e, &mut self.fft, r.w, r.h) {
                moved = true;
                *h = Some(whole(*r));
            }
        }
        self.live = live;
        if !stale {
            hurt.into_iter().flatten().for_each(|r| self.hurt(r));
        }
        moved
    }

    /// Avance de `dt` secondes (les traces, les chutes, les figures) ; vrai
    /// tant que quelque chose bouge. Figee, ou au silence retombe : faux.
    /// `dt` nul : rien n'avance, vrai s'il faut des images.
    pub fn advance(&mut self, d: &Data, dt: f32) -> bool {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let more = self.advance_show(dt);
        if self.bar.changed(d, self.on) {
            self.hurt_bar();
        }
        if self.w <= 0.0 {
            return more;
        }
        self.watch(d);
        let frozen = self.held.is_some();
        if dt <= 0.0 || frozen {
            let behind = |(s, a): (&(u32, &Source), &Ana)| a.behind(s.1) && !s.1.at_rest();
            return more || (!frozen && d.srcs.iter().zip(&self.anas).any(behind));
        }
        let moved = self.run(d, dt, false);
        // Une image sans son neuf n'arrete rien : il arrive par paquets.
        let awake = |(s, a): (&(u32, &Source), &Ana)| !a.mute() && !s.1.at_rest();
        more || moved || d.srcs.iter().zip(&self.anas).any(awake)
    }

    /// La barre du plein ecran : elle vient avec la souris, s'efface sans
    /// elle.
    fn advance_show(&mut self, dt: f32) -> bool {
        if !self.full {
            return false;
        }
        self.idle += dt;
        let to = if self.idle < SHOW_S { 1.0 } else { 0.0 };
        if self.show != to {
            let v = self.show + (to - self.show) * (dt * 14.0).min(1.0);
            self.show = if (v - to).abs() < 0.02 { to } else { v };
            self.hurt_bar();
        }
        self.idle < SHOW_S || self.show != to
    }

    // --- Le dessin ---

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        d: &Data,
        w: f32,
        h: f32,
    ) {
        let tk = Tokens::of(th);
        (self.w, self.h, self.s) = (w, h, th.scale);
        self.ink = Ink::of(&tk);
        self.watch(d);
        // Une vue choisie, une autre taille : a jour avant de se montrer.
        self.run(d, 0.0, true);
        self.bar.build(d, self.on, text, w, self.s);
        let clip = cv.pixels().bounds();
        let lay = self.lay();
        let one = |r: &IRect| {
            let i = r.intersect(&clip);
            (i.x, i.y, i.w, i.h) == (clip.x, clip.y, clip.w, clip.h)
        };
        // Un panneau seul se redessine sans peindre ce qu'il recouvre.
        if !lay.cells().iter().any(|(_, r)| one(r)) {
            cv.fill_rect(0.0, 0.0, w, h, tk.c.bg);
        }
        if !self.full && (clip.y as f32) < self.head() {
            self.draw_bar(cv, text, icons, &tk, d);
        }
        let feeds = View::feeds(&self.held, d);
        for (i, r) in lay.cells() {
            if r.intersect(&clip).is_empty() {
                continue;
            }
            let k = if self.full {
                self.keep.full
            } else {
                self.keep.views[*i]
            };
            let v = ins(&feeds, &self.anas, &self.ink, d);
            let on = if both(k) {
                &v.0[..v.1]
            } else {
                &v.0[..v.1.min(1)]
            };
            let e = Env {
                on,
                note: self.keep.note,
                dt: 0.0,
                target: self.keep.target as f32,
                show: self.full,
                s: self.s,
                u: self.s,
                fresh: false,
                still: self.held.is_some(),
            };
            let cur = (self.hover == Some(T::Body(*i)))
                .then_some((self.mouse.0 - r.x as f32, self.mouse.1 - r.y as f32));
            let seen = cv.push_clip(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
            if seen {
                let mut p = crate::vis::Pen {
                    cv: &mut *cv,
                    tx: &mut *text,
                    k: self.ink,
                    s: self.s,
                    u: self.s,
                };
                self.vis.draw(k, &mut p, *r, &e, cur);
                if !self.full {
                    self.draw_frame(cv, text, icons, &tk, *i, *r);
                }
            }
            cv.pop_clip();
        }
        if self.full {
            self.draw_show(cv, icons, &tk);
        } else if self.dock.shown {
            let grabbed = matches!(self.drag, Some(Drag::Dock { .. }));
            self.dock.draw(cv, text, th, w, h, grabbed);
        }
        if self.pal.is_some() {
            self.draw_pal(cv, text, icons, &tk);
        }
        if let Some(p) = &mut self.pop {
            p.layout(th, text, w, h);
            p.draw(cv, th, text, icons);
        }
    }

    // --- Les gestes ---

    fn target(&self, x: f32, y: f32) -> Option<T> {
        if x < 0.0 || y < 0.0 || x >= self.w || y >= self.h || self.on_tab(x, y) {
            return None;
        }
        if self.full {
            if self.show > 0.0 {
                for i in 0..11 {
                    if self.show_cell(i).has(x, y) {
                        return Some(match i {
                            9 => T::ShowNote,
                            10 => T::ShowExit,
                            _ => T::Show(i),
                        });
                    }
                }
                if self.show_rect().has(x, y) {
                    return None;
                }
            }
            return Some(T::Body(0));
        }
        if y < self.head() {
            return Some(self.bar.at(x, y));
        }
        let lay = self.lay();
        for (i, s) in lay.seams().iter().enumerate() {
            if hit(s.hit, x, y) {
                return Some(T::Seam(i));
            }
        }
        for (i, r) in lay.cells() {
            if hit(*r, x, y) {
                return Some(if self.title_rect(*r, *i).has(x, y) {
                    T::Title(*i)
                } else if self.enlarge_rect(*r).has(x, y) {
                    T::Enlarge(*i)
                } else {
                    T::Body(*i)
                });
            }
        }
        None
    }

    /// Ce que montre un point ne se montre plus (ou se montre).
    fn touch(&mut self, t: Option<T>) {
        match t {
            Some(T::Title(i) | T::Enlarge(i) | T::Body(i)) => self.hurt_panel(i),
            Some(T::Seam(_)) | None => {}
            Some(_) => self.hurt_bar(),
        }
    }

    fn set_hover(&mut self, t: Option<T>) {
        if t != self.hover {
            let old = std::mem::replace(&mut self.hover, t);
            self.touch(old);
            self.touch(t);
        } else if matches!(t, Some(T::Body(_))) {
            // La lecture suit la souris.
            self.touch(t);
        }
    }

    pub fn event(&mut self, d: &Data, th: &Theme, ev: &Ev) -> Vec<Act> {
        let _ = th;
        self.watch(d);
        if self.pop.is_some() {
            return self.pop_event(d, ev);
        }
        if self.full && matches!(ev, Ev::Move { .. } | Ev::Down { .. } | Ev::Wheel { .. }) {
            // Windows redit parfois une place sans que la souris bouge.
            let still = matches!(*ev, Ev::Move { x, y, .. } if (x, y) == self.mouse);
            if !still {
                self.idle = 0.0;
                self.show = 1.0;
                self.hurt_bar();
            }
        }
        if self.pal.is_some() {
            return self.pal_event(ev);
        }
        // Une fermeture armee sur les onglets : son lacher leur revient.
        if let Ev::Up { x, y, b, .. } = *ev {
            if self.dock.armed_by(b) {
                self.mouse = (x, y);
                self.hurt_tabs();
                let (w, h, s) = (self.w, self.h, self.s);
                let shut = self.dock.release(b, w, h, s, x, y);
                return shut.map(Act::DockClose).into_iter().collect();
            }
        }
        match *ev {
            Ev::Move { x, y, .. } => {
                self.mouse = (x, y);
                let (w, h, s) = (self.w, self.h, self.s);
                if !self.full && self.dock.track(w, h, s, x, y) {
                    self.hurt_tabs();
                }
                if self.drag.is_some() {
                    return self.drag_move(x, y);
                }
                let t = self.target(x, y);
                self.set_hover(t);
                Vec::new()
            }
            Ev::Down { x, y, b, dbl, mods } => {
                self.mouse = (x, y);
                let t = self.target(x, y);
                self.set_hover(t);
                self.down(d, x, y, b, dbl, mods)
            }
            Ev::Up { x, y, b, .. } => {
                self.mouse = (x, y);
                let out = match self.drag {
                    Some(Drag::Seam { moved, .. }) if b == Button::Left => {
                        self.drag = None;
                        if moved { vec![Act::Keep] } else { Vec::new() }
                    }
                    Some(Drag::Dock { .. }) if b == Button::Left => {
                        self.drag = None;
                        self.hurt_tabs();
                        Vec::new()
                    }
                    _ => Vec::new(),
                };
                let t = self.target(x, y);
                self.set_hover(t);
                out
            }
            Ev::Key { vk, mods, .. } => self.key(vk, mods),
            Ev::Leave => {
                if self.dock.leave() {
                    self.hurt_tabs();
                }
                if self.drag.is_none() {
                    self.mouse = (-1.0, -1.0);
                    self.set_hover(None);
                }
                Vec::new()
            }
            Ev::Wheel { .. } | Ev::Char(_) => Vec::new(),
        }
    }

    fn drag_move(&mut self, x: f32, y: f32) -> Vec<Act> {
        match self.drag {
            Some(Drag::Dock { x0, y0 }) => {
                let far = HANDLE_DRAG_PX * self.s;
                if (x - x0).abs() > far || (y - y0).abs() > far {
                    self.drag = None;
                    self.hurt_tabs();
                    return vec![Act::DockGrab];
                }
            }
            Some(Drag::Seam {
                shape,
                cut,
                across,
                from,
                span,
                at,
                ..
            }) => {
                let v = ((if across { x } else { y }) - at - from) / span;
                let c = &mut self.keep.cuts[shape.id()];
                let v = shape.bound(cut, v, c);
                if c[cut] != v {
                    c[cut] = v;
                    self.drag = Some(Drag::Seam {
                        shape,
                        cut,
                        across,
                        from,
                        span,
                        at,
                        moved: true,
                    });
                    self.dirty = true;
                }
            }
            None => {}
        }
        Vec::new()
    }

    fn down(&mut self, d: &Data, x: f32, y: f32, b: Button, dbl: bool, mods: Mods) -> Vec<Act> {
        if self.on_tab(x, y) {
            if b == Button::Right {
                return vec![Act::PlaceMenu { x, y }];
            }
            let (w, h, s) = (self.w, self.h, self.s);
            self.hurt_tabs();
            return match self.dock.down(b, w, h, s, x, y) {
                Some(Press::Switch(i)) => vec![Act::DockSwitch(i)],
                Some(Press::Grab) => {
                    self.drag = Some(Drag::Dock { x0: x, y0: y });
                    Vec::new()
                }
                // Armee : la vue se ferme au lacher sur la meme cible.
                Some(Press::Close(_)) | None => Vec::new(),
            };
        }
        let Some(t) = self.hover else {
            return Vec::new();
        };
        if b == Button::Right {
            return match t {
                T::Title(i) | T::Enlarge(i) | T::Body(i) => {
                    self.panel_menu(i, x, y);
                    Vec::new()
                }
                _ if self.full => Vec::new(),
                T::Seam(_) => Vec::new(),
                _ => vec![Act::PlaceMenu { x, y }],
            };
        }
        if b != Button::Left {
            return Vec::new();
        }
        match t {
            T::Chip(id) => self.pick(d, id, mods.ctrl),
            T::More => {
                let r = self.bar.more_rect();
                let (x, y) = (r.x, r.bottom() + (4.0 * self.s).round());
                vec![Act::Tracks {
                    x,
                    y,
                    add: mods.ctrl,
                }]
            }
            T::Note | T::ShowNote => {
                self.keep.note = !self.keep.note;
                self.dirty = true;
                vec![Act::Keep]
            }
            T::Freeze => {
                self.freeze(d);
                Vec::new()
            }
            T::Full => {
                if let Some(i) = self.big {
                    self.keep.full = self.keep.views[i];
                }
                vec![Act::Full(true)]
            }
            T::Title(i) => {
                self.pal = Some(Pal { slot: i, hot: None });
                self.set_hover(None);
                self.dirty = true;
                Vec::new()
            }
            T::Enlarge(i) => self.enlarge(i),
            T::Body(i) if dbl => self.enlarge(i),
            T::Seam(i) => {
                let lay = self.lay();
                let Some(s) = lay.seams().get(i).copied() else {
                    return Vec::new();
                };
                if dbl {
                    let v = lay.shape.cuts();
                    self.keep.cuts[lay.shape.id()] = v;
                    self.dirty = true;
                    return vec![Act::Keep];
                }
                let now = s.from + self.keep.cuts[lay.shape.id()][s.cut] * s.span;
                self.drag = Some(Drag::Seam {
                    shape: lay.shape,
                    cut: s.cut,
                    across: s.across,
                    from: s.from,
                    span: s.span,
                    at: (if s.across { x } else { y }) - now,
                    moved: false,
                });
                Vec::new()
            }
            T::Show(i) => self.show_kind(Kind::ALL[i]),
            T::ShowExit => vec![Act::Full(false)],
            T::Bar | T::Body(_) => Vec::new(),
        }
    }

    /// Une vue en grand, ou toutes ; dans le plein ecran, en sortir.
    fn enlarge(&mut self, i: usize) -> Vec<Act> {
        if self.full {
            return vec![Act::Full(false)];
        }
        self.big = if self.big.is_some() { None } else { Some(i) };
        self.hover = None;
        self.dirty = true;
        Vec::new()
    }

    /// La case d'une piste : elle seule ; Ctrl : par-dessus l'autre, ou
    /// retiree.
    fn pick(&mut self, d: &Data, id: u32, add: bool) -> Vec<Act> {
        let on: Vec<u32> = d.srcs.iter().map(|s| s.0).collect();
        let next = if !add || on.is_empty() {
            vec![id]
        } else if on.contains(&id) {
            if on.len() < 2 {
                return Vec::new();
            }
            on.iter().copied().filter(|x| *x != id).collect()
        } else {
            vec![on[0], id]
        };
        if next == on {
            Vec::new()
        } else {
            vec![Act::Watch(next)]
        }
    }

    fn freeze(&mut self, d: &Data) {
        self.held = match self.held {
            Some(_) => None,
            None => Some(
                d.srcs
                    .iter()
                    .take(2)
                    .map(|(i, s)| (*i, (*s).clone()))
                    .collect(),
            ),
        };
        if self.held.is_none() {
            // Le son a continue sans l'image : les traces repartent.
            self.live = [false; 9];
        }
        self.dirty = true;
    }

    pub(crate) fn frozen(&self) -> bool {
        self.held.is_some()
    }

    fn show_kind(&mut self, k: Kind) -> Vec<Act> {
        if self.keep.full == k {
            return Vec::new();
        }
        self.keep.full = k;
        self.dirty = true;
        vec![Act::Keep]
    }

    /// La vue `k` a la place `slot` ; si elle etait ailleurs, les deux
    /// s'echangent.
    fn choose(&mut self, slot: usize, k: Kind) -> Vec<Act> {
        self.pal = None;
        self.dirty = true;
        let was = self.keep.views[slot];
        if was == k {
            return Vec::new();
        }
        if let Some(j) = self.keep.views.iter().position(|v| *v == k) {
            self.keep.views[j] = was;
        }
        self.keep.views[slot] = k;
        vec![Act::Keep]
    }

    fn panel_menu(&mut self, slot: usize, x: f32, y: f32) {
        self.menu_on = slot;
        let mut v = Vec::new();
        if self.kind(slot) == Kind::Loudness {
            v.push(Entry::item(2, "Reset"));
            v.push(Entry::Sep);
            v.push(Entry::head("Target"));
            for (i, t) in TARGETS.iter().enumerate() {
                let on = self.keep.target == *t;
                v.push(Entry::check(10 + i as u32, format!("−{} LUFS", -t), on));
            }
            v.push(Entry::Sep);
        }
        if self.full {
            v.push(Entry::item(4, "Exit full screen").hint("Esc"));
        } else {
            let t = if self.big.is_some() {
                "Show all views"
            } else {
                "Enlarge"
            };
            v.push(Entry::item(3, t));
            v.push(Entry::item(1, "Full screen"));
        }
        self.open_pop(Pop::menu(ctx::PANEL, v, x, y));
    }

    fn pop_event(&mut self, d: &Data, ev: &Ev) -> Vec<Act> {
        let Some(p) = self.pop.as_mut() else {
            return Vec::new();
        };
        if let Ev::Move { x, y, .. } = *ev {
            self.mouse = (x, y);
        }
        let before = p.stamp();
        let out = p.event(ev);
        let c = p.ctx;
        if p.stamp() != before {
            self.dirty = true;
        }
        let Some(o) = out else {
            return Vec::new();
        };
        if o.closes() {
            self.pop = None;
        }
        self.dirty = true;
        match (c, o) {
            (ctx::PLACE, Out::Pick(id)) => vec![Act::PlacePick(id)],
            (ctx::PANEL, Out::Pick(id)) => match id {
                1 => {
                    self.keep.full = self.kind(self.menu_on);
                    vec![Act::Full(true)]
                }
                2 => {
                    // Figee, elle repart aussi de zero a l'image.
                    if self.frozen() {
                        self.freeze(d);
                    }
                    vec![Act::ResetLoudness]
                }
                3 => self.enlarge(self.menu_on),
                4 => vec![Act::Full(false)],
                10..=12 => {
                    self.keep.target = TARGETS[(id - 10) as usize];
                    vec![Act::Keep]
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    fn pal_event(&mut self, ev: &Ev) -> Vec<Act> {
        let Some(mut p) = self.pal else {
            return Vec::new();
        };
        let at = |v: &View, x: f32, y: f32| (0..9).find(|&i| v.pal_cell(i).has(x, y));
        match *ev {
            Ev::Move { x, y, .. } => {
                self.mouse = (x, y);
                let hot = at(self, x, y);
                if hot != p.hot {
                    p.hot = hot;
                    self.pal = Some(p);
                    self.hurt(self.pal_rect());
                }
            }
            Ev::Down { x, y, b, .. } => {
                self.mouse = (x, y);
                if let (Some(i), Button::Left) = (at(self, x, y), b) {
                    return self.choose(p.slot, Kind::ALL[i]);
                }
                if !self.pal_rect().has(x, y) {
                    self.pal = None;
                    self.dirty = true;
                }
            }
            Ev::Key { vk, .. } => {
                if let Some(i) = digit(vk) {
                    return self.choose(p.slot, Kind::ALL[i]);
                }
                if vk == vk::ESCAPE {
                    self.pal = None;
                    self.dirty = true;
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn key(&mut self, k: u32, m: Mods) -> Vec<Act> {
        if m.ctrl || m.alt || m.win {
            return Vec::new();
        }
        if self.full {
            let now = self.keep.full as usize;
            return match k {
                vk::ESCAPE => vec![Act::Full(false)],
                vk::LEFT => self.show_kind(Kind::ALL[(now + 8) % 9]),
                vk::RIGHT => self.show_kind(Kind::ALL[(now + 1) % 9]),
                _ => digit(k).map_or(Vec::new(), |i| self.show_kind(Kind::ALL[i])),
            };
        }
        if k == vk::ESCAPE && self.big.is_some() {
            self.big = None;
            self.hover = None;
            self.dirty = true;
        }
        Vec::new()
    }

    /// Le plein ecran est entre ou sorti (le module le dit).
    pub fn set_full(&mut self, on: bool) {
        self.full = on;
        self.idle = 0.0;
        self.show = 1.0;
        self.pal = None;
        self.pop = None;
        self.drag = None;
        self.hover = None;
        self.dirty = true;
    }

    /// Un geste est en cours (un bord, l'onglet).
    pub fn holding(&self) -> bool {
        self.drag.is_some()
    }

    pub fn open_pop(&mut self, p: Pop) {
        self.pal = None;
        self.drag = None;
        self.pop = Some(p);
        self.dirty = true;
    }

    /// Le menu de la fenetre (ou elle vit) : le choix revient en
    /// [`Act::PlacePick`].
    pub fn open_place_menu(&mut self, items: Vec<Entry>, x: f32, y: f32) {
        self.open_pop(Pop::menu(ctx::PLACE, items, x, y));
    }

    pub fn key_route(&self, vk: u32, m: Mods) -> KeyRoute {
        if let Some(p) = &self.pop {
            return p.key_route(vk, m);
        }
        if m.ctrl || m.alt || m.win {
            return KeyRoute::Pass;
        }
        let ours = match vk {
            vk::ESCAPE => self.full || self.big.is_some() || self.pal.is_some(),
            vk::LEFT | vk::RIGHT => self.full,
            _ => digit(vk).is_some() && (self.full || self.pal.is_some()),
        };
        if ours { KeyRoute::Eat } else { KeyRoute::Pass }
    }

    /// Le point est-il sur les onglets du docker ?
    pub fn on_tab(&self, x: f32, y: f32) -> bool {
        !self.full && self.dock.shown && self.dock.at(self.w, self.h, self.s, x, y).is_some()
    }

    pub fn tab_rect(&self) -> (f32, f32, f32, f32) {
        self.dock.bounds(self.w, self.h, self.s)
    }

    pub fn tip(&self, d: &Data) -> Option<String> {
        if self.pop.is_some() || self.pal.is_some() || self.drag.is_some() {
            return None;
        }
        let (x, y) = self.mouse;
        if self.on_tab(x, y) {
            return Some(HANDLE_TIP.into());
        }
        let s = match self.hover? {
            T::Chip(id) => {
                let n = d.chips.iter().find(|c| c.id == id)?;
                format!("{} \u{00b7} Ctrl+click: on top of the other", n.name)
            }
            T::More => format!("{} more tracks", self.bar.hidden()),
            T::Note | T::ShowNote => "One color per note, or the track's".into(),
            T::Freeze if self.frozen() => "Let it run again".into(),
            T::Freeze => "Freeze the picture, to read it".into(),
            T::Full => "Full screen \u{00b7} 1 to 9 and arrows change the view".into(),
            T::Title(_) => "Choose what is shown here".into(),
            T::Enlarge(_) if self.big.is_some() => "Back to all the views".into(),
            T::Enlarge(_) => "Enlarge this view \u{00b7} or double-click it".into(),
            T::Seam(_) => "Drag: resize \u{00b7} double-click: default".into(),
            T::Show(i) => format!("{} \u{00b7} {}", Kind::ALL[i].name(), i + 1),
            T::ShowExit => "Exit full screen \u{00b7} Esc".into(),
            T::Bar | T::Body(_) => return None,
        };
        Some(s)
    }

    pub fn cursor(&self) -> Pointer {
        if self.pop.is_some() || self.pal.is_some() {
            return Pointer::Arrow;
        }
        let turn = |a: bool| {
            if a {
                Pointer::ResizeWE
            } else {
                Pointer::ResizeNS
            }
        };
        match self.drag {
            Some(Drag::Dock { .. }) => return Pointer::ItemMove,
            Some(Drag::Seam { across, .. }) => return turn(across),
            None => {}
        }
        let (x, y) = self.mouse;
        if self.on_tab(x, y) {
            return self.dock.pointer(self.w, self.h, self.s, x, y);
        }
        match self.hover {
            Some(T::Seam(i)) => self
                .lay()
                .seams()
                .get(i)
                .map_or(Pointer::Arrow, |s| turn(s.across)),
            _ => Pointer::Arrow,
        }
    }
}

/// Une touche de 1 a 9 (la rangee du haut ou le pave) : son rang.
fn digit(k: u32) -> Option<usize> {
    match k {
        0x31..=0x39 => Some((k - 0x31) as usize),
        0x61..=0x69 => Some((k - 0x61) as usize),
        _ => None,
    }
}

/// Les sources telles que les vues les lisent, et combien.
fn ins<'a>(
    feeds: &[Option<(u32, &'a Source)>; 2],
    anas: &'a [Ana; 2],
    ink: &Ink,
    d: &Data,
) -> ([In<'a>; 2], usize) {
    static NONE: std::sync::OnceLock<(Source, Ana)> = std::sync::OnceLock::new();
    let (src, ana) = NONE.get_or_init(Default::default);
    let mut v = [In {
        src,
        ana,
        c: ink.accent,
    }; 2];
    let mut n = 0;
    for (f, a) in feeds.iter().zip(anas) {
        let Some((id, src)) = f else { break };
        let c = d.chips.iter().find(|c| c.id == *id).and_then(|c| c.color);
        v[n] = In {
            src,
            ana: a,
            c: ink.track(*id, c),
        };
        n += 1;
    }
    (v, n)
}

const _: () = assert!(SCOPE.len() == Kind::ALL.len());

#[cfg(test)]
pub(crate) mod test_access {
    use super::*;

    impl View {
        /// L'accord que montre la vue des notes.
        pub(crate) fn chord(&self) -> Option<String> {
            self.vis
                .notes
                .name()
                .map(|(r, q)| format!("{}{q}", crate::tone::NOTES[r]))
        }

        pub(crate) fn spot(&self, t: T) -> Option<(f32, f32)> {
            let (w, h) = (self.w as i32, self.h as i32);
            (0..h)
                .flat_map(|y| (0..w).map(move |x| (x as f32 + 0.5, y as f32 + 0.5)))
                .find(|&(x, y)| self.target(x, y) == Some(t))
        }

        /// Il reste quelque chose de l'ancien son dans l'analyse.
        pub(crate) fn data_left(&self) -> bool {
            self.anas[0].bands.b.iter().any(|v| *v > -100.0)
        }
    }
}
