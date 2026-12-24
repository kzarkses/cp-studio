//! Une tranche : sa geometrie (ou est chaque chose) et son dessin, la
//! maquette `SideChain.dc.html`.
//!
//! De haut en bas : l'entree et la sortie MIDI, les effets (les notres en
//! mini-appareils), « + », la ligne qu'on tire, les envois et « Send », une
//! autre ligne, le fader et ses boutons, le pan et la sortie.
//!
//! LA PLACE. Un appareil ouvert fait 61 px, plie 21 ; l'ecoute d'une autre
//! piste ajoute sa ligne de 18. Quand tout ne tient pas, la vue plie : les
//! premiers d'abord, le dernier qu'on a ouvert en dernier ; plies et encore
//! trop nombreux, une ligne dit combien il en reste (la chaine). « + » est
//! toujours la.

use cp_fxc::house;
use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color, hex, rgb};
use cp_session::Session;
use cp_ui::paint::{Dial as Knob, rline, rrect};
use cp_ui::pop::{Glyph, draw_ear};
use cp_ui::tokens::{Role, shift};
use cp_ui::{Icon, IconCache, Theme, Tokens};

use crate::draw::Ink;
use crate::{
    Drag, Ears, FADER_BUTTONS, FxRow, Hit, KeyRow, Land, Layout, MASTER_BUTTONS, Part, Strip, View,
    db_of, dev, geo,
};

/// Ce que la geometrie retient d'un effet.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Dev {
    /// Les parametres de ses boutons.
    dials: Vec<usize>,
    kind: Option<house::Kind>,
    ears: Ears,
    key: bool,
    fold: bool,
}

/// Ce que la geometrie retient d'une tranche.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Shape {
    pub(crate) master: bool,
    pub(crate) devs: Vec<Dev>,
    pub(crate) sends: usize,
    pub(crate) feeds: Vec<usize>,
}

impl Shape {
    pub(crate) fn of(st: &Strip) -> Shape {
        Shape {
            master: st.master,
            devs: st
                .fx
                .iter()
                .map(|f| Dev {
                    dials: f.dials.iter().map(|d| d.p).collect(),
                    kind: f.kind,
                    ears: f.ears,
                    key: f.key.is_some(),
                    fold: f.fold,
                })
                .collect(),
            sends: st.sends.len(),
            feeds: st.feeds.clone(),
        }
    }
}

/// Un effet montre : son rang, son haut (depuis celui des effets), sa
/// hauteur, ouvert ou plie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DevRow {
    pub k: usize,
    pub y: f32,
    pub h: f32,
    pub open: bool,
}

/// Les effets d'une tranche, places.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Devs {
    pub rows: Vec<DevRow>,
    /// « +N » : la chaine.
    pub more: Option<f32>,
    pub plus: Option<f32>,
}

impl View {
    /// Les effets de la colonne `col` dans `h` px de haut.
    pub(crate) fn devs(&self, s: f32, col: usize, h: f32) -> Devs {
        let px = |v: f32| (v * s).round();
        let (head, body, key, row, gap) = (
            px(geo::DEV_HEAD),
            px(geo::DEV_BODY),
            px(geo::ROW),
            px(geo::ROW),
            px(geo::DEV_GAP),
        );
        let mut out = Devs::default();
        if h < row {
            return out;
        }
        let none = Vec::new();
        let devs = self.shapes.get(col).map_or(&none, |g| &g.devs);
        let avail = h - row;
        let size = |d: &Dev, open: bool| {
            head + if open { body } else { 0.0 } + if d.key { key } else { 0.0 } + gap
        };
        let mut open: Vec<bool> = devs
            .iter()
            .map(|d| !d.dials.is_empty() && !d.fold)
            .collect();
        let mut total: f32 = devs.iter().zip(&open).map(|(d, o)| size(d, *o)).sum();
        // Ceux qui n'ecoutent rien d'abord, puis ceux qui ecoutent (l'arc de
        // leur bouton se voit), et en dernier celui qu'on vient d'ouvrir.
        let last = self.opened.get(&col).copied();
        let mut order: Vec<usize> = (0..devs.len()).collect();
        order.sort_by_key(|k| (Some(*k) == last, devs[*k].key));
        for k in order {
            if total <= avail {
                break;
            }
            if std::mem::take(&mut open[k]) {
                total -= body;
            }
        }
        let room = if total <= avail {
            avail
        } else {
            avail - row - gap
        };
        let mut y = 0.0;
        for (k, d) in devs.iter().enumerate() {
            let sz = size(d, open[k]);
            if y + sz > room {
                break;
            }
            out.rows.push(DevRow {
                k,
                y,
                h: sz - gap,
                open: open[k],
            });
            y += sz;
        }
        if out.rows.len() < devs.len() && y + row <= avail {
            out.more = Some(y);
            y += row + gap;
        }
        out.plus = Some(y.min(avail));
        out
    }

    /// L'effet `fx` de la colonne `col`, a l'ecran (le panneau d'une ecoute
    /// s'ouvre a cote) : x, y, largeur, hauteur.
    pub fn dev_rect(&self, th: &Theme, col: usize, fx: usize) -> Option<(f32, f32, f32, f32)> {
        let l = self.layout(th, self.size.0, self.size.1);
        let x = self.strip_x(&l, col)? + (geo::PAD * l.s).round();
        let (_, y, h) = self
            .strip_rows(&l, col)
            .into_iter()
            .find(|r| r.0 == Part::Fx(fx))?;
        Some((x, l.mixer_y + y, self.inner(&self.strip_layout(&l, col)), h))
    }

    /// La largeur utile d'une tranche.
    pub(crate) fn inner(&self, l: &Layout) -> f32 {
        l.col_w - 2.0 * (geo::PAD * l.s).round()
    }

    /// Les boutons d'un mini-appareil que la largeur montre.
    pub(crate) fn dials_shown(&self, l: &Layout, n: usize) -> usize {
        n.min((self.inner(l) / (geo::DIAL_MIN * l.s)).floor().max(1.0) as usize)
    }

    /// La partie d'un effet sous le point (x, y), depuis son coin.
    fn dev_part(&self, l: &Layout, col: usize, k: usize, x: f32, y: f32, h: f32) -> Part {
        let px = |v: f32| (v * l.s).round();
        let Some(d) = self.shapes.get(col).and_then(|g| g.devs.get(k)) else {
            return Part::Fx(k);
        };
        let w = self.inner(l);
        if y < px(geo::DEV_HEAD) {
            if x < px(geo::DEV_FOLD) && !d.dials.is_empty() {
                return Part::FxFold(k);
            }
            if x >= w - px(geo::DEV_EAR) && (d.ears != Ears::None || d.key) {
                return Part::FxEar(k);
            }
            return Part::Fx(k);
        }
        if d.key && y >= h - px(geo::ROW) {
            return Part::FxKey(k);
        }
        let n = self.dials_shown(l, d.dials.len());
        if n == 0 {
            return Part::Fx(k);
        }
        let j = ((x / (w / n as f32)).floor().max(0.0) as usize).min(n - 1);
        Part::FxDial(k, j)
    }

    /// Les rangees d'une tranche : (partie, y, hauteur), relatives a la
    /// tranche. Comme la console de REAPER, les effets et les envois ont
    /// chacun leur hauteur (on tire la ligne sous eux), le fader prend le
    /// reste.
    pub fn strip_rows(&self, l: &Layout, col: usize) -> Vec<(Part, f32, f32)> {
        let s = l.s;
        let px = |v: f32| (v * s).round();
        let mut y = px(4.0);
        // L'entree a gauche, la sortie MIDI a droite.
        let master = Some(col) == self.master_col();
        let head = if master { Part::Title } else { Part::Input };
        let mut v = vec![(head, y, px(16.0))];
        y += px(16.0) + px(4.0);
        let tail = px(22.0);
        let split = px(geo::SPLIT);
        let fader_min = px(geo::FADER_MIN);
        let free = (l.mixer_h - y - tail - fader_min - 2.0 * split).max(0.0);
        let mut fx_px = px(self.fx_h).max(0.0);
        let mut snd_px = px(self.sends_h).max(0.0);
        // Pas la place : les envois cedent d'abord, puis les effets.
        if fx_px + snd_px > free {
            fx_px = fx_px.min(free);
            snd_px = (free - fx_px).max(0.0);
        }
        let row = px(geo::ROW);
        let d = self.devs(s, col, fx_px);
        for r in &d.rows {
            v.push((Part::Fx(r.k), y + r.y, r.h));
        }
        if let Some(m) = d.more {
            v.push((Part::FxMore, y + m, row));
        }
        if let Some(p) = d.plus {
            v.push((Part::FxEmpty, y + p, row));
            let mut rest = fx_px - p - row;
            // Le son du master, en petit : dans ce que ses effets laissent
            // (les lignes des autres tranches ne bougent pas).
            if master && self.scope.is_some() {
                let g = (self.inner(l) - px(6.0)).min(rest - px(4.0));
                if g >= px(36.0) {
                    v.push((Part::Scope(0), y + fx_px - g, g));
                    rest -= g + px(2.0);
                }
            }
            if rest > 0.0 {
                v.push((Part::FxRest, y + p + row, rest));
            }
        }
        y += fx_px;
        v.push((Part::SplitFx, y, split));
        y += split;
        // Les envois, puis « Send », toujours la des qu'une ligne tient.
        let pitch = row + px(geo::DEV_GAP);
        let nsends = self.shapes.get(col).map_or(0, |g| g.sends);
        let rows = ((snd_px + px(geo::DEV_GAP)) / pitch).floor() as usize;
        let shown = nsends.min(rows.saturating_sub(1));
        for k in 0..shown {
            v.push((Part::Send(k), y + k as f32 * pitch, row));
        }
        if master && self.scope.is_some() && snd_px >= px(12.0) {
            v.push((Part::Scope(1), y, snd_px));
        }
        // (Le master n'envoie rien.)
        if rows > 0 && !master {
            let at = shown as f32 * pitch;
            v.push((Part::SendEmpty, y + at, row));
            let rest = snd_px - at - row;
            if rest > 0.0 {
                v.push((Part::SendRest, y + at + row, rest));
            }
        }
        y += snd_px;
        v.push((Part::SplitSends, y, split));
        y += split;
        let fh = (l.mixer_h - y - tail).max(0.0);
        v.push((Part::Fader, y, fh));
        v.push((Part::Pan, y + fh + px(3.0), px(14.0)));
        v
    }

    pub(crate) fn strip_hit(&self, l: &Layout, col: usize, x: f32, y: f32) -> Hit {
        let s = l.s;
        let px = |v: f32| (v * s).round();
        let master = Some(col) == self.master_col();
        for (p, py, ph) in self.strip_rows(l, col) {
            if y < py || y >= py + ph {
                continue;
            }
            let p = match p {
                Part::Input if x >= self.midi_x(l) => Part::MidiOut,
                Part::Fx(k) => self.dev_part(l, col, k, x - px(geo::PAD), y - py, ph),
                Part::SendRest => Part::SendEmpty,
                // A droite du pan, sous les boutons du fader : la sortie.
                Part::Pan if x >= l.col_w - px(geo::BTN_W + 4.0) && !master => Part::Out,
                Part::Fader => {
                    let buttons = self.fader_buttons(col);
                    let f = FaderGeo::of(l, ph, buttons.len());
                    if x >= f.bx {
                        let at = (0..buttons.len())
                            .find(|k| f.button(*k).is_some_and(|by| y - py < by + f.bh + f.gap));
                        at.map_or(Part::Body, |k| buttons[k])
                    } else if x < f.gx - px(10.0) || x >= f.mx + f.mw + px(3.0) {
                        // Le fader se prend sur sa glissiere ; a cote, c'est
                        // vide (un clic choisit la piste).
                        Part::Body
                    } else {
                        Part::Fader
                    }
                }
                p => p,
            };
            return Hit::Strip(col, p);
        }
        Hit::Strip(col, Part::Body)
    }

    /// Les boutons a droite d'un fader.
    fn fader_buttons(&self, col: usize) -> &'static [Part] {
        if Some(col) == self.master_col() {
            &MASTER_BUTTONS
        } else {
            &FADER_BUTTONS
        }
    }

    /// Ou commence la sortie MIDI, sur la ligne de l'entree.
    fn midi_x(&self, l: &Layout) -> f32 {
        (l.col_w * 0.64).round()
    }

    // -----------------------------------------------------------------------
    // Le cable
    // -----------------------------------------------------------------------

    /// La colonne `src` envoyee dans `dest` tournerait en rond (`dest`
    /// arrive deja, de pres ou de loin, dans `src`).
    pub fn loops(&self, src: usize, dest: usize) -> bool {
        src == dest
            || self
                .shapes
                .get(dest)
                .is_some_and(|g| g.feeds.contains(&src))
    }

    /// Ou la sortie de la colonne `src` portee arriverait, au point (x, y) :
    /// un effet qui ecoute (ou un de ses boutons), une case vide (un
    /// Compressor neuf), ailleurs dans une autre colonne un envoi ; nulle
    /// part si ca tournerait en rond.
    pub fn route_target(
        &self,
        ses: &Session,
        th: &Theme,
        src: usize,
        x: f32,
        y: f32,
    ) -> Option<Land> {
        let dest = self.col_under(ses, th, x, y)?;
        if dest == src {
            return None;
        }
        if self.loops(src, dest) {
            return Some(Land::Loop { dest });
        }
        let dev = |k: usize| self.shapes.get(dest).and_then(|g| g.devs.get(k));
        let hears = |k: usize| dev(k).is_some_and(|d| d.ears != Ears::None);
        Some(match self.hit(ses, th, x, y) {
            Hit::Strip(_, Part::FxDial(fx, j)) if hears(fx) => {
                // Pile sur un bouton que la cle sait bouger : celui-la.
                let param = dev(fx).and_then(|d| {
                    let p = *d.dials.get(j)?;
                    dev::target_of(d.kind?, p).map(|_| p)
                });
                Land::Fx { dest, fx, param }
            }
            Hit::Strip(_, Part::Fx(fx) | Part::FxFold(fx) | Part::FxEar(fx) | Part::FxKey(fx))
                if hears(fx) =>
            {
                Land::Fx {
                    dest,
                    fx,
                    param: None,
                }
            }
            Hit::Strip(_, Part::FxEmpty) => Land::New { dest },
            _ => Land::Send { dest },
        })
    }

    // -----------------------------------------------------------------------
    // Le dessin
    // -----------------------------------------------------------------------

    pub(crate) fn draw_mixer(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        ses: &Session,
        strips: &[Strip],
        l: &Layout,
    ) {
        let tk = Tokens::of(th);
        cv.push_clip(0.0, l.mixer_y, l.w, l.mixer_h);
        let empty = Strip::default();
        let cable = self.route_drag().map(|src| {
            (
                src,
                self.route_target(ses, th, src, self.mouse.0, self.mouse.1),
            )
        });
        let moving = self
            .fx_drag()
            .and_then(|_| self.fx_target(ses, th, self.mouse.0, self.mouse.1));
        let master = self.master_col();
        if master.is_some() {
            cv.fill_rect(0.0, l.mixer_y, l.gutter - l.gap, l.mixer_h, tk.c.bg);
        }
        for i in (0..ses.cols.len()).chain(master) {
            let Some(x) = self.strip_x(l, i) else {
                continue;
            };
            if x > l.w || ses.cols.get(i).is_some_and(|c| c.held) {
                continue;
            }
            let own = self.strip_layout(l, i);
            let l = &own;
            let st = strips.get(i).unwrap_or(&empty);
            if st.selected {
                cv.fill_rect(x, l.mixer_y, l.col_w, l.mixer_h, shift(tk.c.bg, 6));
            }
            let d = StripDraw {
                v: self,
                l,
                tk: &tk,
                x,
                col: i,
                st,
                cable,
                armed: ses.cols.get(i).is_some_and(|c| c.track.armed),
            };
            d.draw(cv, text, icons, th);
            // Un effet porte : un trait a la place ou il arriverait.
            if let Some((_, at)) = moving.filter(|(c, _)| *c == i) {
                d.draw_drop(cv, at);
            }
        }
        cv.pop_clip();
    }

    /// Le cable d'un envoi porte, par-dessus tout : de la prise a la souris,
    /// a la couleur de sa piste.
    pub(crate) fn draw_cable(&self, cv: &mut Canvas<'_>, th: &Theme, ses: &Session, l: &Layout) {
        let Some(Drag::Route {
            col,
            x0,
            y0,
            moved: true,
        }) = self.drag
        else {
            return;
        };
        let c = track_color(th, ses, col);
        let (mx, my) = self.mouse;
        let k = 30.0 * l.s;
        let mut p = Path::new();
        p.move_to(x0, y0).cubic_to(x0, y0 + k, mx, my + k, mx, my);
        cv.stroke_path(&p, 3.0 * l.s, c);
        cv.fill_circle(x0, y0, 3.5 * l.s, c);
        cv.fill_circle(mx, my, 3.5 * l.s, c);
    }
}

/// La couleur d'une colonne (sa piste, sinon un gris).
pub(crate) fn track_color(th: &Theme, ses: &Session, col: usize) -> Color {
    ses.cols
        .get(col)
        .and_then(|c| c.track.color)
        .map_or_else(|| cp_ui::pop::plain_track(th), |(r, g, b)| rgb(r, g, b))
}

/// La zone du fader : la glissiere, le vu-metre, les boutons.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FaderGeo {
    /// Le milieu de la glissiere.
    gx: f32,
    /// Le vu-metre : son bord, sa largeur.
    mx: f32,
    mw: f32,
    top: f32,
    bot: f32,
    /// Les boutons.
    bx: f32,
    bw: f32,
    bh: f32,
    gap: f32,
    h: f32,
}

impl FaderGeo {
    fn of(l: &Layout, h: f32, buttons: usize) -> FaderGeo {
        let px = |v: f32| (v * l.s).round();
        let bw = px(geo::BTN_W);
        let bx = l.col_w - bw - px(6.0);
        let gap = px(2.0);
        let n = buttons as f32;
        // Les boutons tiennent des que la place le permet.
        let bh = ((h - gap * (n - 1.0)) / n)
            .floor()
            .clamp(px(15.0), px(20.0));
        // La glissiere et le vu-metre, au milieu de ce qui reste.
        let mid = ((bx - px(4.0)) * 0.5).round();
        FaderGeo {
            gx: mid - px(5.0),
            mx: mid + px(9.0),
            mw: px(7.0),
            top: px(3.0),
            bot: h - px(16.0),
            bx,
            bw,
            bh,
            gap,
            h,
        }
    }

    /// Le haut du bouton `k`, s'il tient.
    fn button(&self, k: usize) -> Option<f32> {
        let y = k as f32 * (self.bh + self.gap);
        (y + self.bh <= self.h + 2.0).then_some(y)
    }

    /// Le y d'un niveau : 0 dB aux trois quarts, -60 dB en bas.
    fn at(&self, db: f64) -> f32 {
        let k = if db >= 0.0 {
            0.75 + 0.25 * (db / 12.0).min(1.0)
        } else {
            0.75 * (1.0 + db / 60.0).max(0.0)
        };
        self.bot - (self.bot - self.top).max(1.0) * k as f32
    }
}

/// Une tranche en train de se dessiner.
struct StripDraw<'a> {
    v: &'a View,
    l: &'a Layout,
    tk: &'a Tokens,
    x: f32,
    col: usize,
    st: &'a Strip,
    /// Un cable porte : sa colonne, ou il arriverait.
    cable: Option<(usize, Option<Land>)>,
    armed: bool,
}

impl StripDraw<'_> {
    fn s(&self, v: f32) -> f32 {
        (v * self.l.s).round()
    }

    fn hot(&self, p: Part) -> bool {
        self.v.hover == Hit::Strip(self.col, p) && self.cable.is_none()
    }

    fn put(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        role: Role,
        r: (f32, f32, f32, f32),
        t: &str,
        c: Color,
        a: Align,
    ) {
        let f = self.tk.font(role);
        text.draw_in_t(cv, f.font, r.0, r.1, r.2, r.3, t, c, a, f.track);
    }

    /// Une petite fleche vers la droite (un envoi).
    fn arrow(&self, cv: &mut Canvas<'_>, x: f32, cy: f32, c: Color) {
        let u = self.l.s;
        let mut a = Path::new();
        a.move_to(x, cy).line_to(x + 8.0 * u, cy);
        a.move_to(x + 5.0 * u, cy - 3.0 * u)
            .line_to(x + 8.0 * u, cy)
            .line_to(x + 5.0 * u, cy + 3.0 * u);
        cv.stroke_path(&a, 1.2 * u, c);
    }

    fn draw(&self, cv: &mut Canvas<'_>, text: &mut TextCache, icons: &mut IconCache, th: &Theme) {
        let tk = self.tk;
        let (px, w) = (self.x + self.s(geo::PAD), self.v.inner(self.l));
        let rows = self.v.strip_rows(self.l, self.col);
        // Un cable porte : ce qui n'ecoute pas s'efface, la tranche entiere
        // si ca tournerait en rond.
        let loops = self
            .cable
            .is_some_and(|(src, _)| self.v.loops(src, self.col));
        let nshown = rows.iter().filter(|r| matches!(r.0, Part::Fx(_))).count();
        for (p, py, h) in rows {
            let y = self.l.mixer_y + py;
            match p {
                Part::Title => {
                    let c = if self.hot(p) { tk.c.bright } else { tk.c.text };
                    let r = (px + self.s(5.0), y, w - self.s(8.0), h);
                    self.put(cv, text, Role::LabelSemi, r, "Master", c, Align::Left);
                }
                Part::Input => self.draw_io(cv, text, icons, y, h),
                Part::Fx(k) => {
                    if let Some(f) = self.st.fx.get(k) {
                        self.draw_dev(cv, text, icons, f, k, px, y, w, h, loops);
                    }
                }
                Part::FxMore => {
                    let hot = self.hot(p);
                    let c = if hot { tk.c.bright } else { tk.c.dim };
                    let bg = if hot { tk.c.panel } else { shift(tk.c.bg, -4) };
                    rrect(cv, px, y, w, h, tk.r.chip, bg);
                    let t = format!("+{} more", self.st.fx.len().saturating_sub(nshown));
                    self.put(cv, text, Role::Small, (px, y, w, h), &t, c, Align::Center);
                }
                Part::FxEmpty => self.draw_plus(cv, text, px, y, w, h, loops),
                Part::Scope(k) => self.draw_scope(cv, text, k, px, y, w, h),
                Part::Send(k) => self.draw_send(cv, text, icons, k, px, y, w, h),
                Part::SendEmpty => {
                    let src = self.cable.is_some_and(|(c, _)| c == self.col);
                    let hot = self.hot(p) || src;
                    let (bg, line) = if hot {
                        (tk.c.panel, tk.c.accent)
                    } else {
                        (shift(tk.c.bg, -4), tk.c.panel)
                    };
                    rrect(cv, px, y, w, h, tk.r.chip, bg);
                    rline(cv, px, y, w, h, tk.r.chip, 1.0, line);
                    let c = if hot { tk.c.bright } else { tk.c.dim };
                    self.arrow(cv, px + self.s(6.0), y + h * 0.5, c);
                    let tx = px + self.s(20.0);
                    let hid = self.st.sends.len()
                        - self
                            .v
                            .strip_rows(self.l, self.col)
                            .iter()
                            .filter(|r| matches!(r.0, Part::Send(_)))
                            .count();
                    let t = if hid > 0 {
                        format!("Send  +{hid}")
                    } else {
                        "Send".to_string()
                    };
                    let r = (tx, y, px + w - tx, h);
                    self.put(cv, text, Role::Small, r, &t, c, Align::Left);
                }
                Part::SplitFx | Part::SplitSends => {
                    let c = if self.hot(p) { tk.c.accent } else { tk.c.seam };
                    cv.fill_rect(px, (y + h * 0.5).floor(), w, 1.0, c);
                }
                Part::Fader => self.draw_fader(cv, text, icons, y, h),
                Part::Pan => self.draw_pan(cv, y, h),
                _ => {}
            }
        }
        if self.st.selected {
            cv.fill_rect(self.x, self.l.mixer_y, self.l.col_w, self.s(2.0), th.accent);
        }
        // Un envoi simple : toute la tranche.
        if let Some((_, Some(Land::Send { dest } | Land::Loop { dest }))) = self.cable {
            if dest == self.col && !loops {
                let (x, y) = (self.x + 0.5, self.l.mixer_y + 0.5);
                let (w, h) = (self.l.col_w - 1.0, self.l.mixer_h - 1.0);
                cv.stroke_rect(x, y, w, h, self.s(2.0), tk.c.accent);
            }
        }
    }

    /// Le son du master, en petit : son image stereo, ou son spectre et sa
    /// sonie dessous.
    fn draw_scope(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        k: u8,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        let Some(sc) = &self.v.scope else { return };
        let tk = self.tk;
        let hot = self.hot(Part::Scope(0)) || self.hot(Part::Scope(1));
        let well = |cv: &mut Canvas<'_>, r: cp_ui::pop::R| {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.chip, tk.c.field);
            if hot {
                rline(cv, r.x, r.y, r.w, r.h, tk.r.chip, 1.0, tk.c.seam);
            }
        };
        if k == 0 {
            let r = cp_ui::pop::R::new(x + ((w - h) * 0.5).round(), y, h, h);
            well(cv, r);
            sc.mini.gonio(cv, tk, r, tk.c.accent);
            return;
        }
        // La sonie d'abord : c'est elle qui reste quand la place manque.
        let th = self.s(13.0);
        let bars = h - th - self.s(1.0);
        if bars >= self.s(10.0) {
            let r = cp_ui::pop::R::new(x + self.s(3.0), y, w - self.s(6.0), bars);
            well(cv, r);
            sc.mini.bars(cv, tk, r, None);
        }
        let t = sc
            .lufs
            .map_or("-".into(), |v| format!("{v:.1}").replace('-', "\u{2212}"));
        let c = if hot { tk.c.bright } else { tk.c.text };
        // Le nombre et son unite, centres ensemble.
        let (fv, fu) = (tk.font(Role::LabelSemi), tk.font(Role::Small));
        let (a, b) = (
            text.measure_t(fv.font, &t, fv.track),
            text.measure_t(fu.font, "LUFS", fu.track),
        );
        let gap = self.s(4.0);
        let x0 = x + ((w - a - gap - b) * 0.5).round();
        let ty = y + h - th;
        self.put(
            cv,
            text,
            Role::LabelSemi,
            (x0, ty, a + 2.0, th),
            &t,
            c,
            Align::Left,
        );
        let r = (x0 + a + gap, ty, b + 2.0, th);
        self.put(cv, text, Role::Small, r, "LUFS", tk.c.dim, Align::Left);
    }

    /// L'entree, et a droite la sortie MIDI : discretes.
    fn draw_io(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        y: f32,
        h: f32,
    ) {
        let tk = self.tk;
        let (x0, xm) = (self.x + self.s(geo::PAD), self.x + self.v.midi_x(self.l));
        let right = x0 + self.v.inner(self.l);
        for (p, x, x1) in [(Part::Input, x0, xm), (Part::MidiOut, xm, right)] {
            if self.hot(p) {
                rrect(cv, x, y, x1 - x, h, tk.r.chip, tk.c.panel);
            }
        }
        let c = |p: Part, set: bool| {
            if self.hot(p) {
                tk.c.bright
            } else if set {
                tk.c.label
            } else {
                tk.c.faint
            }
        };
        let st = self.st;
        // Une entree MIDI : un temoin, qui s'allume a chaque note.
        let mut x = x0 + self.s(5.0);
        if st.midi_in {
            let d = self.s(6.0);
            let ly = y + ((h - d) * 0.5).round();
            rrect(cv, x, ly, d, d, d * 0.5, shift(tk.c.bg, -19));
            if st.midi > 0.01 {
                let c = hex(Ink::PLAY).fade(0.25 + 0.75 * st.midi.min(1.0));
                rrect(cv, x, ly, d, d, d * 0.5, c);
            }
            x += d + self.s(4.0);
        }
        let set = !st.input.is_empty();
        let t = if set { &st.input } else { "No input" };
        let r = (x, y, xm - x, h);
        self.put(
            cv,
            text,
            Role::Small,
            r,
            t,
            c(Part::Input, set),
            Align::Left,
        );
        // La sortie MIDI : le clavier, son nom quand elle est branchee.
        let set = !st.midi_out.is_empty();
        let z = self.s(10.0);
        let gc = c(Part::MidiOut, set);
        let gy = y + ((h - z) * 0.5).round();
        if set {
            let gx = xm + self.s(3.0);
            Glyph::Instrument.draw(cv, icons, gx, gy, z, gc);
            let tx = gx + z + self.s(3.0);
            let r = (tx, y, right - tx, h);
            self.put(cv, text, Role::Small, r, &st.midi_out, gc, Align::Left);
        } else {
            Glyph::Instrument.draw(cv, icons, right - z - self.s(4.0), gy, z, gc);
        }
    }

    /// Un effet : un mini-appareil (un des notres) ou une ligne (un tiers).
    fn draw_dev(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        f: &FxRow,
        k: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        loops: bool,
    ) {
        let tk = self.tk;
        let rad = tk.r.ctl;
        let head = self.s(geo::DEV_HEAD);
        let ours = f.kind.is_some();
        let hears = f.ears != Ears::None;
        // Le cable passe : ce qui ecoute s'eclaire.
        let lit = self.cable.is_some() && hears && !loops;
        let aimed = matches!(
            self.cable,
            Some((_, Some(Land::Fx { dest, fx, .. }))) if dest == self.col && fx == k
        );
        let bg = if ours { shift(tk.c.bg, 16) } else { tk.c.bar };
        // Son panneau est ouvert : on voit de qui il parle.
        let open = self.v.pop_from == Some(Hit::Strip(self.col, Part::FxKey(k)));
        let line = match (aimed, lit, open) {
            (true, ..) => tk.c.accent,
            (_, true, _) => tk.c.accent_dark,
            (.., true) => tk.c.label,
            _ => tk.c.seam,
        };
        rrect(cv, x, y, w, h, rad, bg);
        // Un effet contourne : son nom et ses boutons palissent.
        let ink = |c: Color| if f.on { c } else { c.mix(bg, 0.55) };
        // L'en-tete : le signe, le nom, l'oreille.
        let z = self.s(11.0);
        let gy = y + ((head - z) * 0.5).round();
        let gx = x + self.s(5.0);
        let glyph = f.kind.map_or(Glyph::Plug, |k| {
            Glyph::FAMILIES[(k.spec().cat as usize).min(Glyph::FAMILIES.len() - 1)]
        });
        let gc = match (self.hot(Part::FxFold(k)), ours) {
            (true, _) => tk.c.bright,
            (_, true) => tk.c.accent,
            _ => tk.c.dim,
        };
        glyph.draw(cv, icons, gx, gy, z, ink(gc));
        let ear = hears || f.key.is_some();
        let tx = x + self.s(geo::DEV_FOLD);
        let tr = x + w
            - if ear {
                self.s(geo::DEV_EAR)
            } else {
                self.s(4.0)
            };
        let nc = if self.hot(Part::Fx(k)) {
            tk.c.accent
        } else {
            tk.c.bright
        };
        let r = (tx, y, tr - tx, head);
        self.put(cv, text, Role::Label, r, &f.name, ink(nc), Align::Left);
        if ear {
            let ex = x + w - self.s(5.0) - z;
            // On n'entend que ce qu'il ecoute : cela se voit d'ici, panneau
            // ferme ou non.
            let solo = f.key.as_ref().is_some_and(|q| q.listen);
            if solo {
                let m = self.s(3.0);
                rrect(
                    cv,
                    ex - m,
                    gy - m,
                    z + 2.0 * m,
                    z + 2.0 * m,
                    rad,
                    tk.c.accent,
                );
            }
            let c = if solo {
                tk.c.on_accent
            } else if f.key.is_some() {
                tk.c.value
            } else if self.hot(Part::FxEar(k)) || lit {
                tk.c.bright
            } else {
                tk.c.dim
            };
            draw_ear(cv, icons, ex, gy, z, if solo { c } else { ink(c) });
        }
        // Les boutons.
        let key_h = if f.key.is_some() {
            self.s(geo::ROW)
        } else {
            0.0
        };
        if h - key_h > head + 1.0 {
            let n = self.v.dials_shown(self.l, f.dials.len());
            let cw = w / n.max(1) as f32;
            for (j, d) in f.dials.iter().take(n).enumerate() {
                let cx = (x + (j as f32 + 0.5) * cw).round();
                self.draw_dial(cv, text, f, k, j, d, cx, y + head, cw, &ink, lit);
            }
        }
        // L'ecoute d'une autre piste.
        if let Some(key) = &f.key {
            self.draw_key(cv, text, key, k, x, y + h - key_h, w, key_h);
        }
        rline(cv, x, y, w, h, rad, 1.0, line);
        if self.cable.is_some() && !(hears && !loops) {
            // Ce qui ne peut pas ecouter s'efface.
            cv.fill_rect(x, y, w, h, self.ground().fade(0.6));
        }
        if self
            .v
            .fx_drag()
            .is_some_and(|(c, fx, _)| (c, fx) == (self.col, k))
        {
            cv.fill_rect(x, y, w, h, self.ground().fade(0.5));
        }
    }

    fn ground(&self) -> Color {
        if self.st.selected {
            shift(self.tk.c.bg, 6)
        } else {
            self.tk.c.bg
        }
    }

    fn draw_dial(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        f: &FxRow,
        k: usize,
        j: usize,
        d: &dev::Dial,
        cx: f32,
        y: f32,
        cw: f32,
        ink: &dyn Fn(Color) -> Color,
        lit: bool,
    ) {
        let tk = self.tk;
        let hot = self.hot(Part::FxDial(k, j)) || self.v.knob_drag() == Some((self.col, k, j));
        let dd = self.s(26.0);
        // Un cable au-dessus d'un bouton que la cle bouge : celui-la.
        let aim = matches!(
            self.cable,
            Some((_, Some(Land::Fx { dest, fx, param: Some(p) })))
                if dest == self.col && fx == k && p == d.p
        );
        let target = lit && f.kind.is_some_and(|q| dev::target_of(q, d.p).is_some());
        let to = f
            .key
            .as_ref()
            .and_then(|q| q.push.map(|(p, by)| (p, by, q.color)))
            .filter(|(p, by, _)| *p == d.p && by.abs() > 1e-3)
            .map(|(_, by, c)| ((d.v + by).clamp(0.0, 1.0), ink(c)));
        Knob {
            v: d.v,
            from: if d.bip { 0.5 } else { 0.0 },
            to,
            weight: 4.5,
            track: tk.c.seam,
            arc: ink(tk.c.accent),
            cap: if hot || aim {
                shift(tk.c.raised, 34)
            } else {
                shift(tk.c.raised, 16)
            },
            hand: ink(tk.c.bright),
        }
        .draw(cv, cx, y + dd * 0.5, dd);
        if aim {
            cv.stroke_circle(cx, y + dd * 0.5, dd * 0.5, 1.5 * self.l.s, tk.c.accent);
        }
        let pushed = f
            .key
            .as_ref()
            .and_then(|q| q.push)
            .is_some_and(|(p, _)| p == d.p);
        let c = if aim || target || pushed {
            tk.c.value
        } else if hot {
            tk.c.bright
        } else {
            tk.c.text
        };
        let r = (cx - cw * 0.5 - 2.0, y + dd - 1.0, cw + 4.0, self.s(13.0));
        // Une colonne etroite : trois lettres plutot qu'un mot coupe.
        let sf = tk.font(Role::Small);
        let fits = text.measure_t(sf.font, d.label, sf.track) <= cw;
        let label = match d.label.get(..3) {
            Some(s) if !fits => s,
            _ => d.label,
        };
        self.put(cv, text, Role::Small, r, label, ink(c), Align::Center);
    }

    /// La ligne sous l'effet : la piste ecoutee, combien, et en direct ce
    /// qu'elle fait.
    fn draw_key(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        q: &KeyRow,
        k: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        let tk = self.tk;
        let hot = self.hot(Part::FxKey(k));
        let bg = if hot { tk.c.bg } else { tk.c.field };
        cp_ui::paint::rrect_c(cv, x, y, w, h, tk.r.ctl, cp_ui::paint::Corners::BOTTOM, bg);
        cv.fill_rect(x, y, w, 1.0, tk.c.seam);
        let cy = y + h * 0.5 + 0.5;
        cv.fill_circle(x + self.s(8.5), cy, 3.5 * self.l.s, q.color);
        // Le nom prend ce qu'il lui faut, la barre le reste (la moitie au
        // moins).
        let f = tk.font(Role::Small);
        let nx = x + self.s(16.0);
        let room = x + w - self.s(6.0) - nx;
        let nw = (text.measure_t(f.font, &q.name, f.track).ceil() + 1.0)
            .min(room * 0.5)
            .max(self.s(26.0).min(room * 0.5));
        let c = if hot { tk.c.bright } else { tk.c.text };
        self.put(
            cv,
            text,
            Role::Small,
            (nx, y, nw, h),
            &q.name,
            c,
            Align::Left,
        );
        let bx = nx + nw + self.s(5.0);
        let bw = (x + w - self.s(6.0) - bx).max(4.0);
        let bh = self.s(6.0);
        let by = (cy - bh * 0.5).round();
        rrect(cv, bx, by, bw, bh, bh * 0.5, tk.c.raised);
        let a = bw * q.amount.abs().min(1.0) as f32;
        if a >= 1.0 {
            rrect(cv, bx, by, a.max(bh), bh, bh * 0.5, tk.c.accent_dark);
            let v = a * q.level.clamp(0.0, 1.0);
            if v >= 1.0 {
                rrect(cv, bx, by, v.max(bh.min(a)), bh, bh * 0.5, tk.c.value);
            }
        }
    }

    fn draw_plus(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        loops: bool,
    ) {
        let tk = self.tk;
        let lit = self.cable.is_some() && !loops;
        let aimed = matches!(self.cable, Some((_, Some(Land::New { dest }))) if dest == self.col);
        let hot = self.hot(Part::FxEmpty) || self.hot(Part::FxRest);
        let bg = if aimed {
            tk.c.accent.mix(tk.c.bg, 0.68)
        } else if hot {
            tk.c.panel
        } else {
            shift(tk.c.bg, -4)
        };
        rrect(cv, x, y, w, h, tk.r.chip, bg);
        if aimed {
            rline(cv, x, y, w, h, tk.r.chip, 1.0, tk.c.accent);
        } else if lit {
            let d = 3.0 * self.l.s;
            cv.dash_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, d, d, tk.c.accent_dark);
        } else {
            rline(cv, x, y, w, h, tk.r.chip, 1.0, tk.c.panel);
        }
        let (t, c) = if aimed {
            ("New", tk.c.bright)
        } else if hot || lit {
            ("+", tk.c.bright)
        } else {
            ("+", tk.c.dim)
        };
        self.put(cv, text, Role::Label, (x, y, w, h), t, c, Align::Center);
    }

    fn draw_send(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        k: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        let tk = self.tk;
        let Some(sd) = self.st.sends.get(k) else {
            return;
        };
        let hot = self.hot(Part::Send(k));
        let bg = shift(tk.c.bg, if hot { 14 } else { 8 });
        rrect(cv, x, y, w, h, tk.r.chip, bg);
        let ink = |c: Color| if sd.mute { c.mix(bg, 0.6) } else { c };
        // Le niveau : un filet au pied (0 dB aux trois quarts).
        let db = db_of(sd.vol);
        let v = if db >= 0.0 {
            0.75 + 0.25 * (db / 12.0).min(1.0)
        } else {
            0.75 * (1.0 + db / 60.0).max(0.0)
        };
        let lw = (w - self.s(6.0)) * v as f32;
        let t = self.s(2.0).max(1.0);
        let c = ink(tk.c.accent_dark);
        cv.fill_rect(x + self.s(3.0), y + h - t - 1.0, lw, t, c);
        rline(cv, x, y, w, h, tk.r.chip, 1.0, tk.c.seam);
        // L'oreille : cet envoi se fait ecouter ; la fleche : on l'entend.
        let z = self.s(10.0);
        let (gx, gy) = (x + self.s(5.0), y + ((h - z) * 0.5).round() - 1.0);
        if sd.key.is_some() {
            draw_ear(cv, icons, gx, gy, z, ink(tk.c.accent));
        } else {
            self.arrow(cv, gx, y + h * 0.5 - 1.0, ink(tk.c.dim));
        }
        let tx = x + self.s(19.0);
        let r = (tx, y - 1.0, x + w - self.s(3.0) - tx, h);
        self.put(
            cv,
            text,
            Role::Small,
            r,
            &sd.name,
            ink(tk.c.text),
            Align::Left,
        );
    }

    fn draw_pan(&self, cv: &mut Canvas<'_>, y: f32, h: f32) {
        let tk = self.tk;
        let x = self.x + self.s(6.0);
        let bw = if self.st.master {
            self.s(2.0)
        } else {
            self.s(geo::BTN_W + 4.0)
        };
        let w = self.x + self.l.col_w - bw - self.s(4.0) - x;
        let cy = (y + h * 0.5).round();
        let t = self.s(3.0);
        rrect(cv, x, cy - t * 0.5, w, t, t * 0.5, shift(tk.c.bg, -19));
        let cx = x + w * 0.5;
        let vx = cx + self.st.pan as f32 * w * 0.5;
        let (a, b) = if vx < cx { (vx, cx) } else { (cx, vx) };
        cv.fill_rect(a, cy - t * 0.5, (b - a).max(1.0), t, tk.c.accent);
        let (kw, kh) = (self.s(4.0), h - self.s(3.0));
        let c = if self.hot(Part::Pan) {
            tk.c.bright
        } else {
            tk.c.label
        };
        rrect(cv, vx - kw * 0.5, cy - kh * 0.5, kw, kh, tk.r.cell, c);
        if self.st.master {
            return;
        }
        // La sortie : une prise a droite (on la porte).
        let hot = self.hot(Part::Out) || self.v.route_drag() == Some(self.col);
        let ox = self.x + self.l.col_w - self.s(6.0) - self.s(geo::BTN_W) * 0.5;
        let r = (h * 0.5 - 1.0).max(3.0);
        let c = if hot { tk.c.accent } else { tk.c.dim };
        cv.stroke_circle(ox, cy, r - 0.5, 1.2 * self.l.s, c);
        cv.fill_circle(ox, cy, (r * 0.42).max(1.5), c);
    }

    fn draw_fader(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        y: f32,
        h: f32,
    ) {
        let (tk, st) = (self.tk, self.st);
        let buttons = self.v.fader_buttons(self.col);
        let g = FaderGeo::of(self.l, h, buttons.len());
        let deep = shift(tk.c.bg, -19);
        let (top, span) = (y + g.top, (g.bot - g.top).max(1.0));
        // Le vu-metre : deux voies dans une gorge.
        rrect(cv, self.x + g.mx, top, g.mw, span, tk.r.cell, deep);
        let half = ((g.mw - 1.0) * 0.5).max(1.0);
        for (k, &m) in st.meter.iter().enumerate() {
            let db = if m > 1e-6 {
                20.0 * (m as f64).log10()
            } else {
                -150.0
            };
            let my = g.at(db);
            let c = if db > -0.1 {
                hex(Ink::REC)
            } else if db > -6.0 {
                hex(Ink::QUEUE)
            } else {
                hex(Ink::PLAY)
            };
            if my < g.bot {
                let x = self.x + g.mx + k as f32 * (half + 1.0);
                cv.fill_rect(x, y + my, half, g.bot - my, c);
            }
        }
        // L'entree MIDI d'une piste armee : une barre de plus, a gauche de
        // la glissiere (la velocite de la derniere note, qui retombe).
        if self.armed && st.midi_in {
            let (mx, mw) = (self.x + g.gx - self.s(15.0), self.s(3.0));
            cv.fill_rect(mx, top, mw, span, deep);
            if st.midi > 0.01 {
                let v = span * st.midi.min(1.0);
                let c = hex(Ink::PLAY).mix(tk.c.accent, 0.5);
                cv.fill_rect(mx, y + g.bot - v, mw, v, c);
            }
        }
        let rw = self.s(4.0);
        let gx = self.x + g.gx;
        rrect(cv, gx - rw * 0.5, top, rw, span, rw * 0.5, deep);
        // 0 dB : un petit trait de part et d'autre.
        cv.fill_rect(
            gx - self.s(7.0),
            y + g.at(0.0),
            self.s(3.0),
            1.0,
            tk.c.faint,
        );
        let db = db_of(st.vol);
        let (kw, kh) = (self.s(20.0), self.s(10.0));
        let ky = (y + g.at(db) - kh * 0.5).round();
        let c = if self.hot(Part::Fader) {
            tk.c.bright
        } else {
            tk.c.label
        };
        rrect(cv, gx - kw * 0.5, ky, kw, kh, tk.r.cell, c);
        cv.fill_rect(
            gx - kw * 0.5 + 2.0,
            ky + (kh * 0.5).floor(),
            kw - 4.0,
            1.0,
            deep,
        );
        let label = if db <= -149.0 {
            "-inf".to_string()
        } else if db.abs() < 0.05 {
            "0.0".to_string()
        } else {
            format!("{db:+.1}")
        };
        let r = (self.x, y + g.bot + 2.0, g.bx, self.s(14.0));
        self.put(cv, text, Role::Small, r, &label, tk.c.text, Align::Center);
        // Comme REAPER : l'armement, l'ecoute, M, S, l'automation (ceux qui
        // tiennent).
        let auto = ["T", "R", "Tc", "W", "L", "LP"];
        let auto = auto
            .get(st.auto.clamp(0, 5) as usize)
            .copied()
            .unwrap_or("R");
        for (k, &part) in buttons.iter().enumerate() {
            let Some(by) = g.button(k) else { break };
            let (bx, by) = (self.x + g.bx, y + by);
            let hot = self.hot(part);
            let (on, col, fg) = match part {
                Part::Arm => (self.armed, tk.c.raised, hex(Ink::REC)),
                Part::Monitor => (st.monitor != 0, tk.c.accent_dark, tk.c.bright),
                Part::Mute => (st.mute, hex(0xC0504A), tk.c.bright),
                Part::Solo => (st.solo, hex(0xD6B34C), hex(0x2B2413)),
                _ => (st.auto >= 2, tk.c.accent_dark, tk.c.bright),
            };
            let bg = match (on, hot) {
                (true, false) => col,
                (true, true) => tk.hover(col),
                (false, true) => tk.hover(tk.c.raised),
                _ => tk.c.raised,
            };
            rrect(cv, bx, by, g.bw, g.bh, tk.r.chip, bg);
            let (cx, cy) = (bx + g.bw * 0.5, by + g.bh * 0.5);
            let quiet = if hot { tk.c.bright } else { tk.c.text };
            match part {
                Part::Arm => {
                    let r = (g.bh * 0.26).round();
                    if self.armed {
                        cv.fill_circle(cx, cy, r, fg);
                    } else {
                        cv.stroke_circle(cx, cy, r - 0.5, 1.2 * self.l.s, quiet);
                    }
                }
                Part::Monitor => {
                    let z = self.s(11.0);
                    let c = if on { fg } else { quiet };
                    let (ix, iy) = ((cx - z * 0.5).round(), (cy - z * 0.5).round());
                    icons.draw(cv, Icon::Volume, ix, iy, z as u16, c, false);
                    // Auto : un point.
                    if st.monitor == 2 {
                        let d = 1.5 * self.l.s;
                        cv.fill_circle(bx + g.bw - 2.5 * d, by + 2.5 * d, d, c);
                    }
                }
                _ => {
                    let t = match part {
                        Part::Mute => "M",
                        Part::Solo => "S",
                        _ => auto,
                    };
                    let c = if on { fg } else { quiet };
                    let r = (bx, by, g.bw, g.bh);
                    self.put(cv, text, Role::LabelSemi, r, t, c, Align::Center);
                }
            }
        }
    }

    /// Le trait d'un effet porte.
    fn draw_drop(&self, cv: &mut Canvas<'_>, at: Option<usize>) {
        let rows = self.v.strip_rows(self.l, self.col);
        let gap = self.s(geo::DEV_GAP);
        let y = match at {
            Some(k) => rows.iter().find(|r| r.0 == Part::Fx(k)).map(|r| r.1 - gap),
            None => rows
                .iter()
                .find(|r| matches!(r.0, Part::FxMore | Part::FxEmpty))
                .map(|r| r.1 - gap),
        };
        let Some(y) = y else { return };
        let t = self.s(3.0);
        let (x, w) = (self.x + self.s(geo::PAD), self.v.inner(self.l));
        let y = (self.l.mixer_y + y).round();
        rrect(cv, x, y, w, t, t * 0.5, self.tk.c.accent);
    }
}
