//! La barre du haut : le kit (le tambour, le nom de la piste) et ses deux
//! groupes de presets, KIT puis PAD, comme la barre de la WorkStation :
//! ‹ le champ › enregistrer, sur un fond commun ; le point ambre d'un preset
//! modifie ; les memes jetons (`cp_ui::tokens`) pour les memes tailles et
//! les memes teintes.

use cp_gfx::Canvas;
use cp_gfx::text::{Align, TextCache};
use cp_ui::paint::rrect;
use cp_ui::pop::R;
use cp_ui::{Icon, IconCache, Role, Theme, Tokens};

use crate::{Data, Hit, Level, Part, View};

/// Le champ d'un groupe sans preset.
pub const NO_PRESET: &str = "No preset";

/// Un groupe de presets de la barre : son mot, puis ‹ le champ › et
/// enregistrer sur un fond commun.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PresetBar {
    /// Le mot (KIT, PAD) ; vide quand la place manque.
    pub label: R,
    /// Le fond commun.
    pub group: R,
    pub prev: R,
    pub field: R,
    pub next: R,
    pub save: R,
}

impl PresetBar {
    /// La part du groupe sous un point.
    pub fn part_at(&self, x: f32, y: f32) -> Option<Part> {
        if !self.group.has(x, y) {
            return None;
        }
        [
            (self.prev, Part::Prev),
            (self.field, Part::Field),
            (self.next, Part::Next),
            (self.save, Part::Save),
        ]
        .into_iter()
        .find(|(r, _)| r.has(x, y))
        .map(|(_, p)| p)
    }
}

/// La geometrie de la barre.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Head {
    pub header: R,
    pub help: R,
    /// Le tambour et le nom de la piste (le nom peut etre tu : il ne reste
    /// que le tambour).
    pub track: R,
    /// La place du nom de la piste.
    pub name: R,
    pub pin: R,
    /// KIT puis PAD ([`Level`]).
    pub bars: [PresetBar; 2],
}

/// Le texte d'un champ.
pub(crate) fn field_text(name: Option<&str>) -> &str {
    name.filter(|n| !n.is_empty()).unwrap_or(NO_PRESET)
}

/// Le mot d'un groupe.
pub(crate) fn word(l: Level) -> &'static str {
    match l {
        Level::Kit => "KIT",
        Level::Pad => "PAD",
    }
}

/// La barre pour une vue de largeur `w`. Ce qui manque de place cede dans
/// cet ordre : le nom de la piste se serre puis se tait, les champs se
/// serrent (70 px), les mots KIT / PAD se taisent, les champs se serrent
/// encore (40 px).
pub(crate) fn head(th: &Theme, w: f32, d: &Data) -> Head {
    let tk = Tokens::of(th);
    let hh = tk.h.bar;
    let ch = tk.h.lg;
    let y = ((hh - ch) * 0.5).round();
    let header = R::new(0.0, 0.0, w, hh);
    let help = R::new(w - ch - tk.s(6.0), y, ch, ch);
    // Le tambour : 9 px, 16 px, 8 px.
    let x0 = tk.s(9.0) + tk.s(16.0) + tk.s(8.0);
    let right = help.x - tk.s(8.0);
    let pin_w = if d.track.is_some() || d.pinned {
        ch
    } else {
        0.0
    };
    let avail = (right - x0 - pin_w).max(0.0);
    let chev = tk.s(20.0);
    let sq = ch;
    let gap = tk.s(12.0);
    let lgap = tk.sp.x5;
    let pr = &d.presets;
    // Un nom de la barre : 6 px, (le point d'un preset modifie,) le nom, la
    // fleche juste apres, 6 px (la WorkStation).
    let field_w = |t: &str, dot: bool| {
        tk.s(6.0)
            + if dot { tk.s(6.0) + tk.sp.x5 } else { 0.0 }
            + tk.text_w(Role::Body, t)
            + tk.sp.x5
            + tk.icon.sm as f32
            + tk.s(6.0)
            + 2.0
    };
    let mut kf = field_w(field_text(pr.kit), pr.kit_modified)
        .clamp(tk.s(70.0), tk.s(180.0))
        .ceil();
    let mut pf = field_w(field_text(pr.pad), pr.pad_modified)
        .clamp(tk.s(70.0), tk.s(150.0))
        .ceil();
    let lab = |l: Level| tk.text_w(Role::CapsSm, word(l)).ceil() + 1.0;
    let mut labels = lab(Level::Kit) + lgap + lab(Level::Pad) + lgap;
    let groups = |kf: f32, pf: f32| 2.0 * (2.0 * chev + sq) + kf + pf + gap;
    let name_full = (tk.text_w(Role::Body, d.track.unwrap_or("No kit")) + 2.0)
        .ceil()
        .min(tk.s(160.0));
    let need = |name: f32, labels: f32, kf: f32, pf: f32| {
        (if name > 0.0 { name + gap } else { 0.0 }) + labels + groups(kf, pf)
    };
    let mut name_w = name_full;
    if need(name_w, labels, kf, pf) > avail {
        let room = avail - need(0.0, labels, kf, pf) - gap;
        name_w = if room >= tk.s(48.0) {
            room.floor()
        } else {
            0.0
        };
    }
    // Les champs se serrent ensemble, chacun jusqu'a `min`.
    let shrink = |kf: &mut f32, pf: &mut f32, over: f32, min: f32| {
        let give = (*kf - min).max(0.0) + (*pf - min).max(0.0);
        if over > 0.0 && give > 0.0 {
            let k = (over / give).min(1.0);
            *kf = (*kf - (*kf - min).max(0.0) * k).floor();
            *pf = (*pf - (*pf - min).max(0.0) * k).floor();
        }
    };
    let over = need(name_w, labels, kf, pf) - avail;
    shrink(&mut kf, &mut pf, over, tk.s(70.0));
    let show_labels = need(name_w, labels, kf, pf) <= avail;
    if !show_labels {
        labels = 0.0;
        let over = need(name_w, labels, kf, pf) - avail;
        shrink(&mut kf, &mut pf, over, tk.s(40.0));
    }
    let name = R::new(x0, 0.0, name_w, hh - 1.0);
    let track = R::new(
        0.0,
        0.0,
        if name_w > 0.0 {
            x0 + name_w
        } else {
            x0 - tk.s(4.0)
        },
        hh,
    );
    let pin = R::new(x0 + name_w, y, pin_w, ch);
    let mut x = pin.right() + if name_w > 0.0 { gap } else { 0.0 };
    let mut bars = [PresetBar::default(); 2];
    for (lv, f) in [(Level::Kit, kf), (Level::Pad, pf)] {
        let mut b = PresetBar::default();
        if show_labels {
            let lw = lab(lv);
            b.label = R::new(x, y, lw, ch);
            x += lw + lgap;
        }
        b.group = R::new(x, y, 2.0 * chev + f + sq, ch);
        b.prev = R::new(x, y, chev, ch);
        b.field = R::new(x + chev, y, f, ch);
        b.next = R::new(x + chev + f, y, chev, ch);
        b.save = R::new(x + 2.0 * chev + f, y, sq, ch);
        x += b.group.w + gap;
        bars[lv as usize] = b;
    }
    Head {
        header,
        help,
        track,
        name,
        pin,
        bars,
    }
}

impl View {
    /// La barre : le fond, le tambour, le nom, les deux groupes, le message
    /// bref, l'aide.
    pub(crate) fn draw_bar(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        d: &Data,
    ) {
        let l = &self.lay;
        let tk = Tokens::of(th);
        let c = tk.c;
        let r = l.header;
        cv.fill_rect(r.x, r.y, r.w, r.h, th.bar);
        cv.fill_rect(r.x, r.bottom() - 1.0, r.w, 1.0, th.seam);
        let isz = tk.s(16.0);
        let kit = d.track.is_some();
        // Le tambour : l'icone de l'outil dans CP Transport.
        icons.draw(
            cv,
            Icon::Drum,
            tk.s(9.0),
            ((r.h - isz) * 0.5).round(),
            isz as u16,
            if kit { th.text_dim } else { th.text_faint },
            false,
        );
        let body = tk.font(Role::Body);
        if l.name.w > 0.0 {
            let (name, col) = match d.track {
                Some(t) if self.hover == Hit::Track => (t, c.bright),
                Some(t) => (t, c.text),
                None => ("No kit", c.disabled),
            };
            text.draw_in_t(
                cv,
                body.font,
                l.name.x,
                l.name.y,
                l.name.w,
                l.name.h,
                name,
                col,
                Align::Left,
                body.track,
            );
        }
        let names = [
            (d.presets.kit, d.presets.kit_modified),
            (d.presets.pad, d.presets.pad_modified),
        ];
        if l.pin.w > 0.0 {
            let (r, on, hov) = (l.pin, d.pinned, self.hover == Hit::Pin);
            if on || hov {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.raised);
            }
            let sz = tk.icon.sm;
            let col = match (on, hov) {
                (true, _) => th.accent,
                (_, true) => c.bright,
                _ => c.dim,
            };
            let at = |o: f32, w: f32| (o + (w - sz as f32) / 2.0).round();
            icons.draw(cv, Icon::Pin, at(r.x, r.w), at(r.y, r.h), sz, col, on);
        }
        let mut end = l.pin.right().max(l.name.right());
        for lv in [Level::Kit, Level::Pad] {
            let b = &l.bars[lv as usize];
            let (name, modified) = names[lv as usize];
            self.draw_group(cv, text, icons, &tk, lv, b, name, modified);
            end = b.group.right();
        }
        // Le message bref : une pastille a droite, avant l'aide ; s'il n'a
        // pas la place apres les groupes, il passe par-dessus (2,5 s).
        let right = l.help.x - tk.s(8.0);
        if let Some(m) = d.msg.filter(|m| !m.is_empty()) {
            let f = th.font_small();
            let tw = text.measure(f, m).ceil();
            let room = (right - end - tk.s(12.0)).max(0.0);
            let natural = tw + tk.s(16.0);
            let bw = if natural <= room {
                natural
            } else {
                natural.min((r.w * 0.6).max(room)).min(right - tk.s(8.0))
            };
            if bw > tk.s(24.0) {
                let bh = tk.s(20.0);
                let (bx, by) = (right - bw, ((r.h - bh) * 0.5).round());
                rrect(cv, bx, by, bw, bh, tk.s(5.0), th.bar.mix(th.text, 0.12));
                text.draw_in(
                    cv,
                    f,
                    bx + tk.s(8.0),
                    by,
                    bw - tk.s(16.0),
                    bh,
                    m,
                    th.text,
                    Align::Left,
                );
            }
        }
        let hb = l.help;
        let hov = self.hover == Hit::Help;
        if hov {
            rrect(
                cv,
                hb.x,
                hb.y,
                hb.w,
                hb.h,
                tk.r.ctl,
                th.bar.mix(th.text, 0.10),
            );
        }
        let hs = tk.s(16.0);
        icons.draw(
            cv,
            Icon::Help,
            hb.x + ((hb.w - hs) * 0.5).round(),
            hb.y + ((hb.h - hs) * 0.5).round(),
            hs as u16,
            if hov { th.text } else { th.text_dim },
            false,
        );
    }

    /// Un groupe : le mot, le fond commun, ‹ › et enregistrer (des icones
    /// sans fond, un fond au survol), le champ (un creux, le point ambre,
    /// le nom, la fleche).
    #[allow(clippy::too_many_arguments)]
    fn draw_group(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        tk: &Tokens,
        lv: Level,
        b: &PresetBar,
        name: Option<&str>,
        modified: bool,
    ) {
        let c = tk.c;
        if b.label.w > 0.0 {
            let f = tk.font(Role::CapsSm);
            text.draw_in_t(
                cv,
                f.font,
                b.label.x,
                b.label.y,
                b.label.w + 2.0,
                b.label.h,
                word(lv),
                c.dim,
                Align::Left,
                f.track,
            );
        }
        let g = b.group;
        if g.w <= 0.0 {
            return;
        }
        rrect(cv, g.x, g.y, g.w, g.h, tk.r.ctl, c.panel);
        let hov = |p: Part| self.hover == Hit::Preset(lv, p);
        for (r, ic, p) in [
            (b.prev, Icon::ChevronLeft, Part::Prev),
            (b.next, Icon::ChevronRight, Part::Next),
            (b.save, Icon::Save, Part::Save),
        ] {
            if hov(p) {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.raised);
            }
            let sz = tk.icon.lg;
            icons.draw(
                cv,
                ic,
                (r.x + (r.w - sz as f32) / 2.0).round(),
                (r.cy() - sz as f32 / 2.0).round(),
                sz,
                if hov(p) { c.bright } else { c.text },
                false,
            );
        }
        // Le champ : un creux carre qui remplit la hauteur du groupe (le
        // groupe porte l'arrondi).
        let r = b.field;
        let bg = if hov(Part::Field) {
            tk.hover(c.field)
        } else {
            c.field
        };
        cv.fill_rect(r.x, r.y, r.w, r.h, bg);
        let pad = tk.s(6.0);
        let mut x = r.x + pad;
        if modified && name.is_some() {
            let dd = tk.s(6.0);
            cv.fill_circle(x + dd / 2.0, r.cy(), dd / 2.0, c.warn);
            x += dd + tk.sp.x5;
        }
        let muted = name.is_none_or(str::is_empty);
        let isz = tk.icon.sm;
        let room = (r.right() - x - pad - isz as f32 - tk.sp.x5).max(0.0);
        let f = tk.font(Role::Body);
        let t = field_text(name);
        let tw = text.measure_t(f.font, t, f.track).min(room);
        text.draw_in_t(
            cv,
            f.font,
            x,
            r.y,
            room,
            r.h,
            t,
            if muted { c.dim } else { c.bright },
            Align::Left,
            f.track,
        );
        let ix = (x + tw + tk.sp.x5).min(r.right() - pad - isz as f32);
        icons.draw(
            cv,
            Icon::ChevronDown,
            ix.round(),
            (r.cy() - isz as f32 / 2.0).round(),
            isz,
            if muted { c.dim } else { c.bright },
            false,
        );
    }
}
