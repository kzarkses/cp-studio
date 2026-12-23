//! UNE PISTE SANS WORKSTATION : a la place des panneaux (qui montreraient des
//! reglages au repos, comme si l'on y travaillait), son nom, sa couleur, et
//! par quoi commencer : « Synth » pose la Source, « Effects » montre sa
//! chaine. Le module decide si la piste en a une ([`crate::Data::blank`]) et
//! n'y ecrit rien tant qu'on n'a pas choisi ; un effet lache ici vaut choix.

use cp_gfx::Color;
use cp_gfx::text::Align;
use cp_ui::Icon;

use crate::build::{B, F, Look, Shade, Tone};
use crate::{Ctl, Data, R, View};

/// La piste montree n'a pas de WorkStation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blank {
    /// La couleur de la piste (aucune : celle du theme).
    pub color: Option<Color>,
}

/// L'etat vide dans `body` (tout ce qui est sous la barre du haut) : une
/// carte au centre ; une vue trop basse le met sur une ligne.
pub(crate) fn page(b: &mut B, v: &View, d: &Data, body: R, blank: &Blank) {
    let tk = b.tk;
    let c = tk.c;
    let drop = v.ext_drop.is_some_and(|(x, y)| body.has(x, y));
    let name = d.track.filter(|t| !t.is_empty()).unwrap_or("—");
    let color = blank.color.unwrap_or(c.tick);
    let (say, tone) = if drop {
        ("Drop: start with this effect", c.bright)
    } else {
        ("No WorkStation on this track", c.dim)
    };
    let (pad, bh, gap) = (tk.s(20.0), tk.s(32.0), tk.sp.x8);
    let strip = tk.s(4.0);
    let (cw, ch) = (
        tk.s(340.0),
        strip + tk.s(18.0 + 12.0 + 22.0 + 18.0 + 16.0) + bh + pad,
    );
    if body.h >= ch + pad {
        let cw = cw.min(body.w - 2.0 * gap);
        let card = R::new(
            (body.cx() - cw / 2.0).round(),
            (body.y + (body.h - ch) * 0.42).round(),
            cw,
            ch,
        );
        b.panel(card, if drop { Shade::Drop } else { Shade::Card });
        // La couleur de la piste, en trait dans le haut de la carte.
        let (x, w) = (card.x + pad, card.w - 2.0 * pad);
        let mut y = card.y + tk.s(18.0);
        b.panel(R::new(x, y, w, strip), Shade::Tint(color));
        y += strip + tk.s(12.0);
        b.text(
            R::new(x, y, w, tk.s(20.0)),
            name,
            F::Title,
            c.bright,
            Align::Center,
        );
        y += tk.s(22.0);
        b.text(
            R::new(x, y, w, tk.s(18.0)),
            say,
            F::Body,
            tone,
            Align::Center,
        );
        buttons(b, d, R::new(x, card.bottom() - pad - bh, w, bh));
        return;
    }
    // Une seule ligne : la couleur, le nom et la phrase, les deux boutons.
    let bw = tk.s(200.0).min(body.w * 0.6);
    let y = (body.cy() - bh / 2.0).round();
    let r = R::new(body.x + gap, y, body.w - 2.0 * gap, bh);
    if drop {
        b.panel(r, Shade::Drop);
    }
    b.panel(R::new(r.x, r.y, strip, r.h), Shade::Tint(color));
    let tx = r.x + strip + gap;
    b.text(
        R::new(tx, r.y, (r.right() - bw - gap - tx).max(0.0), r.h),
        &format!("{name}  ·  {say}"),
        F::Body,
        tone,
        Align::Left,
    );
    buttons(b, d, R::new(r.right() - bw, r.y, bw, r.h));
}

/// « Synth », et « Effects » avec le nombre d'effets deja la.
fn buttons(b: &mut B, d: &Data, r: R) {
    let gap = b.tk.sp.x8;
    let w = ((r.w - gap) / 2.0).floor();
    let n = d.fx.len();
    let fx = if n == 0 {
        "Effects".to_string()
    } else {
        format!("Effects · {n}")
    };
    let all = [
        (
            Ctl::StartSynth,
            "Synth".to_string(),
            Icon::Piano,
            "Put the Source on this track",
        ),
        (
            Ctl::StartFx,
            fx,
            Icon::Puzzle,
            "Start with this track's effects",
        ),
    ];
    for (i, (ctl, label, icon, tip)) in all.into_iter().enumerate() {
        b.push(
            R::new(r.x + i as f32 * (w + gap), r.y, w, r.h),
            ctl,
            Look::Button {
                label,
                icon: Some(icon),
                on: false,
                enabled: true,
                tone: Tone::Normal,
            },
            tip,
        );
    }
}
