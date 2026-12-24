//! LA BARRE DU HAUT de la WorkStation. Ses mesures et ses cases viennent de
//! [`cp_ui::topbar`], que la Session lit aussi : les deux se ressemblent
//! parce que c'est la meme.
//!
//! La piste s'y lit d'un coup d'oeil (sa couleur, son numero, son nom en
//! grand) et s'y change : les fleches, la molette, un clic (la liste des
//! pistes), Alt + fleches. Quand REAPER est sur une autre (la vue est
//! verrouillee, ou la maitre est choisie et on ne la suit pas), la case se
//! cerne d'ambre et une puce mene a l'autre piste.
//!
//! La case de la piste ne change pas de largeur avec son nom : la fleche
//! qu'on clique plusieurs fois reste sous la souris.

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};
use cp_ui::paint::{rline, rrect};
use cp_ui::topbar::TopBar;
use cp_ui::{Icon, IconCache, Tokens};

use crate::build::{B, F, Look, Shade, Tone};
use crate::{Ctl, Data, R, View};

/// Une piste, telle que la barre la montre.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tag {
    /// Son numero (0 : la maitre).
    pub num: u32,
    pub name: String,
    pub color: Option<Color>,
}

impl Tag {
    /// Le numero a montrer devant le nom : pas pour la maitre, ni pour une
    /// piste sans nom (« Track 3 » le dit deja).
    pub fn number(&self) -> String {
        if self.num == 0 || self.name == format!("Track {}", self.num) {
            String::new()
        } else {
            self.num.to_string()
        }
    }

    /// « 5 Bass », « Track 3 ».
    pub fn full(&self) -> String {
        match self.number() {
            n if n.is_empty() => self.name.clone(),
            n => format!("{n} {}", self.name),
        }
    }
}

/// La case de la piste.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackLook {
    /// Aucune : rien n'est choisi.
    pub tag: Option<Tag>,
    pub master: bool,
    /// REAPER est sur une autre.
    pub away: bool,
    /// La fleche de la liste, si la place le permet.
    pub chevron: bool,
}

/// Les rangees de la barre a cette largeur.
pub(crate) fn rows(scale: f32, w: f32) -> usize {
    if w < (820.0 * scale).round() { 2 } else { 1 }
}

/// Partage `room` : chaque part part de son minimum et monte par paliers,
/// dans l'ordre ; un palier « d'un bloc » passe entier ou pas du tout.
fn share(mut room: f32, out: &mut [f32], steps: &[(usize, f32, bool)]) {
    for &(i, to, whole) in steps {
        let more = (to - out[i]).max(0.0);
        if whole && more > room {
            continue;
        }
        let more = more.min(room.max(0.0));
        out[i] += more;
        room -= more;
    }
}

/// L'aide et les reglages, au bout de la barre ; rend le bord gauche des
/// reglages.
fn tools(b: &mut B, m: &TopBar, w: f32, y: f32) -> f32 {
    let help = w - m.edge - m.cell;
    b.icon_btn(
        R::new(help, y, m.cell, m.cell),
        Ctl::Help,
        Icon::Help,
        false,
        "Help",
    );
    let x = help - m.cell - m.step;
    b.icon_btn(
        R::new(x, y, m.cell, m.cell),
        Ctl::Settings,
        Icon::Settings,
        false,
        "Settings",
    );
    x
}

pub(crate) fn command_bar(b: &mut B, v: &View, d: &Data, w: f32) {
    let tk = b.tk;
    let m = TopBar::at(v.scale);
    let n = rows(v.scale, w);
    let two = n == 2;
    // Une piste sans WorkStation : la barre garde ce qui n'est pas un reglage
    // de la piste (la vue, la piste, le verrou, charger un preset, les
    // reglages, l'aide).
    let live = d.blank.is_none();
    b.panel(R::new(0.0, 0.0, w, m.height(n)), Shade::Bar);
    let sq = m.cell;
    let y = m.y(0);
    let mut x = m.edge;
    // Tres etroite : des icones et des fleches plus fines, rien ne s'en va.
    let tight = w < b.s(480.0);
    if w >= b.s(1100.0) {
        let t = "WorkStation";
        let tw = m.title_w(t);
        b.push(
            R::new(x, y, tw, sq),
            Ctl::None,
            Look::BarTitle(t.to_string()),
            "",
        );
        x += tw;
    }
    // PANELS | PATCH (la maquette : juste apres le titre ; 10 / 700, 10 px de
    // chaque cote, les deux parts collees).
    let parts = if tight {
        [(Some(Icon::Grid), ""), (Some(Icon::Spline), "")]
    } else {
        [(None, "PANELS"), (None, "PATCH")]
    };
    let ws = if tight {
        vec![sq, sq]
    } else {
        b.seg_widths(&["PANELS", "PATCH"], F::Seg, 10.0)
    };
    x = b.seg_at(
        x,
        y,
        sq,
        &parts,
        &ws,
        v.patch.on as usize,
        |i| Ctl::ViewMode(i as u8),
        &[
            "PANELS: the same track, the same objects, in panels",
            "PATCH: the whole track as nodes and cables",
        ],
        F::Seg,
    ) + m.wide;

    // Les largeurs : ce qui est fixe, puis le partage du reste entre la
    // piste, le preset, l'instantane et la puce de l'autre piste.
    let chev = if tight { b.s(14.0) } else { m.chev };
    let field_w = |t: &str, dot: bool, max: f32| {
        (2.0 * m.pad
            + if dot { tk.s(6.0) + tk.sp.x5 } else { 0.0 }
            + tk.text_w(F::Body, t)
            + tk.sp.x5
            + tk.icon.sm as f32
            + 2.0)
            .clamp(tk.s(70.0), max)
            .ceil()
    };
    let ptxt = if d.preset.is_empty() {
        "No preset".to_string()
    } else {
        d.preset.to_string()
    };
    let big = w >= b.s(1100.0);
    let pfull = field_w(&ptxt, d.modified, b.s(if big { 220.0 } else { 130.0 }));
    let sfull = field_w(
        &d.snapshot_label,
        false,
        b.s(if big { 160.0 } else { 100.0 }),
    );
    let cap = if d.capture > 0 {
        d.capture.to_string()
    } else {
        String::new()
    };
    let cap_w = if d.capture > 0 {
        (tk.s(5.0) + tk.icon.lg as f32 + tk.sp.x5 + tk.text_w(F::Label, &cap) + tk.s(5.0) + 2.0)
            .ceil()
            .max(sq)
    } else {
        sq
    };
    let tools_w = if live {
        4.0 * (sq + m.step) + cap_w
    } else {
        2.0 * sq + m.step
    };
    let morph_w = d.morph.filter(|_| live).map_or(0.0, |_| b.s(24.0) + m.gap);
    let preset_fix = 2.0 * chev + if live { sq } else { 0.0 };
    let snap_fix = 2.0 * m.chev + sq;
    let away = d.away;
    let away_full = away.map_or(0.0, |t| {
        (2.0 * m.pad
            + tk.icon.lg as f32
            + tk.sp.x6
            + tk.s(8.0)
            + tk.sp.x5
            + tk.text_w(F::Body, &t.full())
            + 2.0)
            .min(b.s(170.0))
            .ceil()
    });
    const TRACK: usize = 0;
    const PRESET: usize = 1;
    const SNAP: usize = 2;
    const AWAY: usize = 3;
    let mut wd = [
        b.s(92.0),
        b.s(40.0),
        if two || !live { 0.0 } else { b.s(40.0) },
        if away.is_some() { sq } else { 0.0 },
    ];
    let mut fixed = x + 2.0 * chev + m.gap + sq + m.wide + preset_fix + m.edge;
    if away.is_some() {
        fixed += m.step;
    }
    if !two {
        fixed += m.wide + tools_w;
        if live {
            fixed += m.gap + snap_fix + morph_w;
        }
    }
    let want = if two {
        (w * 0.34).clamp(b.s(120.0), b.s(220.0))
    } else {
        (w * 0.17).clamp(b.s(150.0), b.s(240.0))
    }
    .round();
    let snap_to = |v: f32| if two || !live { 0.0 } else { v };
    share(
        (w - fixed - wd.iter().sum::<f32>()).max(0.0),
        &mut wd,
        &[
            (TRACK, b.s(104.0), false),
            (PRESET, b.s(70.0).min(pfull), false),
            (TRACK, b.s(120.0), false),
            (SNAP, snap_to(b.s(60.0).min(sfull)), false),
            (AWAY, away_full, true),
            (TRACK, want, false),
            (PRESET, pfull, false),
            (SNAP, snap_to(sfull), false),
        ],
    );
    let wd = wd.map(f32::floor);

    x = track_group(b, d, &m, x, y, chev, wd[TRACK]) + m.gap;
    let lock_tip = match (d.locked, away) {
        (true, Some(t)) => format!("Locked here, REAPER is on {}\nClick: unlock", t.full()),
        (true, None) => "Locked on this track\nClick: follow the track REAPER selects".into(),
        _ => "Lock: stay on this track whatever REAPER selects".into(),
    };
    b.push(
        R::new(x, y, sq, sq),
        Ctl::Lock,
        if d.locked && away.is_some() {
            Look::BarAlert(Icon::Lock)
        } else {
            Look::Button {
                label: String::new(),
                icon: Some(if d.locked { Icon::Lock } else { Icon::LockOpen }),
                on: d.locked,
                enabled: true,
                tone: Tone::Normal,
            }
        },
        &lock_tip,
    );
    x += sq;
    if let Some(t) = away {
        x += m.step;
        b.push(
            R::new(x, y, wd[AWAY], sq),
            Ctl::TrackAway,
            Look::Away {
                tag: t.clone(),
                full: wd[AWAY] > sq,
            },
            &format!(
                "REAPER is on {}\nClick: go there{}",
                t.full(),
                if d.locked {
                    ", the lock comes along"
                } else {
                    ""
                }
            ),
        );
        x += wd[AWAY];
    }
    x += m.wide;

    // Le preset : ‹ son nom › enregistrer, sur un fond commun.
    let pw = wd[PRESET];
    let gw = preset_fix + pw;
    b.panel(R::new(x, y, gw, sq), Shade::Group);
    b.icon_btn(
        R::new(x, y, chev, sq),
        Ctl::PresetPrev,
        Icon::ChevronLeft,
        false,
        "Previous preset",
    );
    b.push(
        R::new(x + chev, y, pw, sq),
        Ctl::PresetField,
        Look::Field {
            text: ptxt,
            modified: d.modified,
            muted: d.preset.is_empty(),
        },
        &if !live {
            "Load a preset".to_string()
        } else if d.preset.is_empty() {
            "Preset: none\nClick: save, load, init, rename…".to_string()
        } else {
            format!(
                "Preset: {}{}\nClick: save, load, init, rename…",
                d.preset,
                if d.modified { " (modified)" } else { "" }
            )
        },
    );
    b.icon_btn(
        R::new(x + chev + pw, y, chev, sq),
        Ctl::PresetNext,
        Icon::ChevronRight,
        false,
        "Next preset",
    );
    let y2 = m.y(n - 1);
    if !live {
        tools(b, &m, w, y2);
        return;
    }
    b.icon_btn(
        R::new(x + 2.0 * chev + pw, y, sq, sq),
        Ctl::PresetSave,
        Icon::Save,
        false,
        "Save the preset",
    );
    x += gw + m.gap;

    // Les instantanes du preset : ‹ son nom › capturer. Sur deux rangees, ils
    // ouvrent la seconde.
    let (mut x, y, sw) = if two {
        let room = w - 2.0 * m.edge - snap_fix - m.gap - tools_w - morph_w;
        (m.edge, y2, sfull.min(room.floor()).max(b.s(40.0)))
    } else {
        (x, y, wd[SNAP])
    };
    let chev = m.chev;
    let gw = snap_fix + sw;
    b.panel(R::new(x, y, gw, sq), Shade::Group);
    b.icon_btn(
        R::new(x, y, chev, sq),
        Ctl::SnapPrev,
        Icon::ChevronLeft,
        false,
        "Previous snapshot",
    );
    b.push(
        R::new(x + chev, y, sw, sq),
        Ctl::SnapField,
        Look::Field {
            text: d.snapshot_label.clone(),
            modified: false,
            muted: !d.has_preset,
        },
        "Snapshots: the mapping and the pad, inside the preset",
    );
    b.icon_btn(
        R::new(x + chev + sw, y, chev, sq),
        Ctl::SnapNext,
        Icon::ChevronRight,
        false,
        "Next snapshot",
    );
    b.button_ex(
        R::new(x + 2.0 * chev + sw, y, sq, sq),
        Ctl::SnapAdd,
        "",
        Some(Icon::Camera),
        false,
        d.has_preset,
        Tone::Normal,
        "Capture a new snapshot",
    );
    x += gw + m.gap;
    if let Some(f) = d.morph {
        let right = w - m.edge - tools_w - m.gap;
        let mw = (right - x).clamp(b.s(24.0), b.s(100.0));
        b.push(
            R::new(x, y + b.s(8.0), mw, sq - b.s(16.0)),
            Ctl::Morph,
            Look::Fader {
                v: f,
                label: String::new(),
                enabled: true,
                bi: None,
            },
            "Morph between the A and B captures",
        );
    }

    // A droite (la maquette) : les gestes sur le fond des groupes, 4 px
    // entre eux ; les reglages et l'aide sans fond.
    let mut rx = tools(b, &m, w, y2);
    rx -= sq + m.step;
    b.button_ex(
        R::new(rx, y2, sq, sq),
        Ctl::ReleaseLinks,
        "",
        Some(Icon::Unlink),
        false,
        true,
        Tone::Bar,
        "Release every FX Constellation link of this track (values stay)",
    );
    rx -= sq + m.step;
    b.button_ex(
        R::new(rx, y2, sq, sq),
        Ctl::StopEngines,
        "",
        Some(Icon::Stop),
        d.engine_runs,
        true,
        Tone::Bar,
        "Stop Walk and Figures on every track (links stay)",
    );
    rx -= cap_w + m.step;
    b.button_ex(
        R::new(rx, y2, cap_w, sq),
        Ctl::Capture,
        &cap,
        Some(Icon::Circle),
        d.capture > 0,
        true,
        Tone::Bar,
        "Capture to envelopes: the armed pad axes and macros are written while REAPER plays",
    );
}

/// ‹ la piste › ; rend son bord droit.
fn track_group(b: &mut B, d: &Data, m: &TopBar, x: f32, y: f32, chev: f32, fw: f32) -> f32 {
    let sq = m.cell;
    let name = d.track.filter(|t| !t.is_empty());
    let master = name == Some("MASTER");
    let tag = name.map(|t| Tag {
        num: if master { 0 } else { d.track_num },
        name: t.to_string(),
        color: d.track_color,
    });
    let away = d.away.is_some();
    let gw = 2.0 * chev + fw;
    b.panel(R::new(x, y, gw, sq), Shade::Group);
    b.icon_btn(
        R::new(x, y, chev, sq),
        Ctl::TrackPrev,
        Icon::ChevronLeft,
        false,
        "Previous track (Alt+Left)",
    );
    let tip = match &tag {
        None => "Click: every track".to_string(),
        Some(t) => format!(
            "Track: {}\nClick: every track. Wheel: previous / next.{}",
            t.full(),
            if master { "" } else { " Double-click: rename." }
        ),
    };
    b.push(
        R::new(x + chev, y, fw, sq),
        Ctl::TrackField,
        Look::Track(Box::new(TrackLook {
            tag,
            master,
            away,
            chevron: fw >= b.s(118.0),
        })),
        &tip,
    );
    b.icon_btn(
        R::new(x + chev + fw, y, chev, sq),
        Ctl::TrackNext,
        Icon::ChevronRight,
        false,
        "Next track (Alt+Right)",
    );
    x + gw
}

/// La case de la piste : un trait franc de sa couleur, son numero, son nom
/// en 13 / 700, sur un fond pose qui prend un peu de sa couleur.
pub(crate) fn draw_track(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    tk: &Tokens,
    r: R,
    l: &TrackLook,
    hov: bool,
) {
    let c = &tk.c;
    let color = l.tag.as_ref().and_then(|t| t.color);
    let mut bg = c.raised;
    if let Some(k) = color {
        bg = bg.mix(k, 0.18);
    }
    if hov {
        bg = tk.hover(bg);
    }
    cv.fill_rect(r.x, r.y, r.w, r.h, bg);
    let strip = tk.s(5.0);
    let ink = if l.master { c.warn } else { c.tick };
    if l.tag.is_some() {
        cv.fill_rect(r.x, r.y, strip, r.h, color.unwrap_or(ink));
    }
    let pad = tk.s(6.0);
    let mut x = r.x + strip + pad;
    let mut right = r.right() - pad;
    if l.chevron {
        let z = tk.icon.sm;
        right -= z as f32;
        icons.draw(
            cv,
            Icon::ChevronDown,
            right.round(),
            (r.cy() - z as f32 / 2.0).round(),
            z,
            if hov { c.bright } else { c.text },
            false,
        );
        right -= tk.sp.x5;
    }
    let Some(t) = &l.tag else {
        let f = tk.font(F::Body);
        let w = (right - x).max(0.0);
        crate::draw::put(text, cv, f, x, r.y, w, r.h, "No track", c.dim, Align::Left);
        return;
    };
    let num = t.number();
    if !num.is_empty() {
        let f = tk.font(F::LabelSemi);
        let nw = text.measure_t(f.font, &num, f.track).ceil();
        crate::draw::put(
            text,
            cv,
            f,
            x,
            r.y,
            nw + 1.0,
            r.h,
            &num,
            c.key_white,
            Align::Left,
        );
        x += nw + tk.sp.x6;
    }
    let f = tk.font(F::Title);
    crate::draw::put(
        text,
        cv,
        f,
        x,
        r.y,
        (right - x).max(0.0),
        r.h,
        &t.name,
        if l.master { c.warn } else { c.bright },
        Align::Left,
    );
    if l.away {
        rline(cv, r.x, r.y, r.w, r.h, 0.0, 1.0, c.warn);
    }
}

/// Le verrou ferme pendant que REAPER est ailleurs : plein ambre.
pub(crate) fn draw_alert(
    cv: &mut Canvas<'_>,
    icons: &mut IconCache,
    tk: &Tokens,
    r: R,
    ic: Icon,
    hov: bool,
) {
    let c = &tk.c;
    let bg = if hov { tk.hover(c.warn) } else { c.warn };
    rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
    let pr = cp_ui::pop::R::new(r.x, r.y, r.w, r.h);
    cp_ui::topbar::icon(cv, icons, tk, pr, ic, c.badge);
}

/// La piste ou REAPER se trouve : une fleche, sa couleur, son nom ; un clic y
/// mene.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_away(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    tk: &Tokens,
    r: R,
    t: &Tag,
    full: bool,
    hov: bool,
) {
    let c = &tk.c;
    let bg = c.bg.mix(c.warn, if hov { 0.28 } else { 0.16 });
    rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
    rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, c.warn.fade(0.7));
    let z = tk.icon.lg;
    let iy = (r.cy() - z as f32 / 2.0).round();
    if !full {
        let ix = (r.cx() - z as f32 / 2.0).round();
        icons.draw(cv, Icon::ArrowRightToLine, ix, iy, z, c.warn, false);
        return;
    }
    let mut x = r.x + tk.s(6.0);
    icons.draw(cv, Icon::ArrowRightToLine, x, iy, z, c.warn, false);
    x += z as f32 + tk.sp.x6;
    let q = tk.s(8.0);
    let qy = (r.cy() - q / 2.0).round();
    rrect(cv, x, qy, q, q, tk.r.cell, t.color.unwrap_or(c.tick));
    x += q + tk.sp.x5;
    crate::draw::put(
        text,
        cv,
        tk.font(F::Body),
        x,
        r.y,
        (r.right() - tk.s(5.0) - x).max(0.0),
        r.h,
        &t.full(),
        c.bright,
        Align::Left,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nameless_track_says_its_number_once() {
        let t = |num: u32, name: &str| Tag {
            num,
            name: name.into(),
            color: None,
        };
        assert_eq!(t(3, "Track 3").full(), "Track 3");
        assert_eq!(t(5, "Bass").full(), "5 Bass");
        // Une piste nommee « Track 3 » a un autre rang : les deux se disent.
        assert_eq!(t(4, "Track 3").full(), "4 Track 3");
        assert_eq!(t(0, "MASTER").full(), "MASTER");
    }

    #[test]
    fn a_share_never_gives_more_than_there_is() {
        let mut w = [50.0, 40.0, 24.0];
        share(
            60.0,
            &mut w,
            &[(0, 90.0, false), (2, 100.0, true), (1, 100.0, false)],
        );
        // La puce ne tenait pas entiere : elle reste une icone, la suite
        // prend le reste.
        assert_eq!(w, [90.0, 60.0, 24.0]);
    }
}
