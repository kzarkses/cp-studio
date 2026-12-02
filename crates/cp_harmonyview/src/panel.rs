//! Le panneau de droite en mode Chords : l'accord joue (ses lectures, son
//! doigte), les huit suivants, les chemins.

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, rgb};
use cp_ui::paint::{rline, rrect};
use cp_ui::pop::R;
use cp_ui::{Icon, IconCache, Theme};

use crate::draw::{chord_box, chord_color, font, tw, tx_in};
use crate::{Data, T, View};

pub(crate) fn draw(
    v: &mut View,
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    th: &Theme,
    d: &Data,
    p: R,
) {
    let s = th.scale;
    let x0 = p.x + 14.0 * s;
    let iw = p.w - 28.0 * s;
    let mut y = p.y + 12.0 * s;
    // L'accord joue.
    let col = chord_color(d.home.tk, d.home.func.tension());
    let fbig = font(32.0 * s, 700);
    let name = d.cur.name();
    let nw = tw(text, fbig, &name).min(iw - 40.0 * s);
    let nr = R::new(x0, y, nw, 40.0 * s);
    tx_in(cv, text, fbig, nr.x, nr.y, nr.w, nr.h, &name, col, 0.0);
    v.put(nr, T::Center);
    v.icon_btn(
        cv,
        icons,
        th,
        R::new(
            p.right() - 14.0 * s - 30.0 * s,
            y + 4.0 * s,
            30.0 * s,
            30.0 * s,
        ),
        Icon::Play,
        T::Replay,
        false,
    );
    y += 42.0 * s;
    cv.fill_circle(
        x0 + 5.0 * s,
        y + 8.0 * s,
        4.5 * s,
        chord_color(d.home.key, 0.4),
    );
    let sub = if d.home.role.is_empty() {
        format!("in {}", d.home.key.name())
    } else {
        format!("{} in {}", d.home.role, d.home.key.name())
    };
    tx_in(
        cv,
        text,
        font(13.0 * s, 400),
        x0 + 16.0 * s,
        y,
        iw,
        16.0 * s,
        &sub,
        th.text_dim,
        0.0,
    );
    y += 24.0 * s;
    // Les lectures.
    let fb = font(12.5 * s, 600);
    let fr = font(12.5 * s, 400);
    let mut x = x0;
    for (i, r) in d.readings.iter().take(4).enumerate() {
        let a = r.role.name;
        let b = r.key.name();
        let w = tw(text, fb, a) + tw(text, fr, &b) + 24.0 * s;
        if x + w > x0 + iw {
            x = x0;
            y += 28.0 * s;
        }
        let pinned = d.pin.is_some_and(|h| h.key == r.key && h.role == a);
        let on = if d.pin.is_some() { pinned } else { i == 0 };
        let kc = chord_color(r.key, 0.45);
        let rr = R::new(x, y, w, 24.0 * s);
        let hov = v.hover == Some(T::Reading(i));
        if on {
            rrect(cv, rr.x, rr.y, rr.w, rr.h, rr.h * 0.5, kc.fade(0.22));
        }
        rline(
            cv,
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            rr.h * 0.5,
            if pinned { 2.0 } else { 1.0 },
            if on || hov {
                kc
            } else {
                th.bg.mix(th.text, 0.15)
            },
        );
        let aw = tw(text, fb, a);
        tx_in(
            cv,
            text,
            fb,
            rr.x + 10.0 * s,
            rr.y,
            aw,
            rr.h,
            a,
            th.text,
            0.0,
        );
        tx_in(
            cv,
            text,
            fr,
            rr.x + 14.0 * s + aw,
            rr.y,
            rr.w,
            rr.h,
            &b,
            th.text_dim,
            0.0,
        );
        v.put(rr, T::Reading(i));
        x += w + 6.0 * s;
    }
    y += 32.0 * s;
    // Le doigte.
    let br = R::new(x0, y, 128.0 * s, 150.0 * s);
    chord_box(cv, text, th, d.voicing, &d.cur, br, true, col);
    let (vi, vn) = d.vpos;
    let cxv = br.right() + 28.0 * s;
    v.icon_btn(
        cv,
        icons,
        th,
        R::new(cxv - 13.0 * s, br.y + 40.0 * s, 26.0 * s, 26.0 * s),
        Icon::ChevronUp,
        T::VPrev,
        false,
    );
    tx_in(
        cv,
        text,
        font(12.5 * s, 400),
        cxv - 20.0 * s,
        br.y + 66.0 * s,
        40.0 * s,
        18.0 * s,
        &format!("{}/{}", if vn > 0 { vi + 1 } else { 0 }, vn),
        th.text_dim,
        0.5,
    );
    v.icon_btn(
        cv,
        icons,
        th,
        R::new(cxv - 13.0 * s, br.y + 86.0 * s, 26.0 * s, 26.0 * s),
        Icon::ChevronDown,
        T::VNext,
        false,
    );
    if let Some(vc) = d.voicing {
        tx_in(
            cv,
            text,
            font(12.0 * s, 400),
            cxv + 20.0 * s,
            br.y + 66.0 * s,
            80.0 * s,
            18.0 * s,
            &vc.text(),
            th.text_faint,
            0.0,
        );
    }
    y = br.bottom() + 14.0 * s;
    // Les huit suivants.
    tx_in(
        cv,
        text,
        font(13.0 * s, 600),
        x0,
        y,
        iw,
        18.0 * s,
        "Next",
        th.text_dim,
        0.0,
    );
    y += 22.0 * s;
    let gap = 8.0 * s;
    let cw = ((iw - gap) * 0.5).floor();
    let ch = 62.0 * s;
    for (i, pr) in d.props.iter().take(8).enumerate() {
        let (cx, cy) = (
            x0 + (i % 2) as f32 * (cw + gap),
            y + (i / 2) as f32 * (ch + gap),
        );
        let r = R::new(cx, cy, cw, ch);
        let c = chord_color(pr.tk, pr.tension);
        let hov = v.hover == Some(T::Prop(i));
        rrect(cv, r.x, r.y, r.w, r.h, 9.0 * s, c.mix(th.bg, 0.88));
        rline(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            9.0 * s,
            1.0,
            if hov { c } else { th.bg.mix(th.text, 0.12) },
        );
        tx_in(
            cv,
            text,
            font(15.5 * s, 700),
            r.x + 10.0 * s,
            r.y + 10.0 * s,
            cw - 64.0 * s,
            20.0 * s,
            &pr.chord.name(),
            c,
            0.0,
        );
        tx_in(
            cv,
            text,
            font(11.5 * s, 400),
            r.x + 10.0 * s,
            r.y + 32.0 * s,
            cw - 62.0 * s,
            16.0 * s,
            &pr.label,
            th.text_dim,
            0.0,
        );
        let mv = d.prop_voicings.get(i).and_then(|x| x.as_ref());
        chord_box(
            cv,
            text,
            th,
            mv,
            &pr.chord,
            R::new(r.right() - 54.0 * s, r.y + 4.0 * s, 48.0 * s, ch - 8.0 * s),
            false,
            c,
        );
        tx_in(
            cv,
            text,
            font(10.5 * s, 400),
            r.right() - 16.0 * s,
            r.y + 1.0 * s,
            12.0 * s,
            12.0 * s,
            &(i + 1).to_string(),
            th.text_faint,
            1.0,
        );
        v.put(r, T::Prop(i));
    }
    y += d.props.len().min(8).div_ceil(2) as f32 * (ch + gap) + 6.0 * s;
    // Les chemins.
    if d.dest.is_none() && d.cycle.is_none() {
        return;
    }
    let title = match (d.dest, d.cycle) {
        (Some(k), _) => format!("To {}", k.name()),
        (None, Some(c)) => c.name().to_string(),
        _ => String::new(),
    };
    tx_in(
        cv,
        text,
        font(13.0 * s, 600),
        x0,
        y,
        iw,
        18.0 * s,
        &title,
        th.text_dim,
        0.0,
    );
    v.icon_btn(
        cv,
        icons,
        th,
        R::new(x0 + iw - 22.0 * s, y - 2.0 * s, 22.0 * s, 22.0 * s),
        Icon::ListX,
        T::PathClose,
        false,
    );
    y += 24.0 * s;
    if d.paths.is_empty() {
        if let Some(k) = d.dest {
            tx_in(
                cv,
                text,
                font(12.5 * s, 400),
                x0,
                y,
                iw,
                18.0 * s,
                &format!("You are in {}.", k.name()),
                th.text_faint,
                0.0,
            );
        }
        return;
    }
    let fc = font(12.5 * s, 600);
    for (pi, path) in d.paths.iter().enumerate() {
        let mut x = x0;
        v.icon_btn(
            cv,
            icons,
            th,
            R::new(x, y, 24.0 * s, 24.0 * s),
            Icon::Play,
            T::PathPlay(pi),
            false,
        );
        x += 28.0 * s;
        for (ci, c) in path.iter().enumerate() {
            let name = c.chord.name();
            let w = tw(text, fc, &name) + 16.0 * s;
            if x + w > x0 + iw {
                x = x0 + 28.0 * s;
                y += 28.0 * s;
            }
            let col = chord_color(c.tk, c.tension);
            let r = R::new(x, y, w, 24.0 * s);
            let hov = v.hover == Some(T::PathChord(pi, ci));
            rrect(
                cv,
                r.x,
                r.y,
                r.w,
                r.h,
                r.h * 0.5,
                col.mix(th.bg, if hov { 0.6 } else { 0.82 }),
            );
            rline(cv, r.x, r.y, r.w, r.h, r.h * 0.5, 1.0, col.fade(0.5));
            tx_in(cv, text, fc, r.x, r.y, r.w, r.h, &name, col, 0.5);
            v.put(r, T::PathChord(pi, ci));
            x += w + 4.0 * s;
            if ci + 1 < path.len() {
                tx_in(
                    cv,
                    text,
                    fc,
                    x - 2.0 * s,
                    y,
                    10.0 * s,
                    24.0 * s,
                    "›",
                    th.text_faint,
                    0.5,
                );
                x += 8.0 * s;
            }
        }
        y += 32.0 * s;
    }
    let _ = rgb(0, 0, 0);
}
