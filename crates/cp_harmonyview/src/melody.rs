//! Le mode Melody : la carte des routes (les six humeurs sous la melodie),
//! son panneau (les humeurs, les doigtes de la route, la mesure choisie), et
//! la saisie (durees, silences, le clavier).

use cp_gfx::path::Path;
use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Color, Paint, rgb};
use cp_harmony::MOODS;
use cp_harmony::melody::note_class;
use cp_harmony::theory::{Chord, fifths_rel, interval_name, note_name, root_name, root_pos};
use cp_ui::paint::{rline, rrect};
use cp_ui::pop::R;
use cp_ui::{Icon, IconCache, Theme};

use crate::draw::{INK, chord_box, chord_color, font, pill, pos_color, tw, tx_in};
use crate::{Data, T, View};

/// Les durees a saisir (temps), et leur nom.
pub(crate) const DURS: [f64; 5] = [0.5, 1.0, 2.0, 3.0, 4.0];
pub(crate) const DUR_NAMES: [&str; 5] = ["Eighth", "Quarter", "Half", "Dotted half", "Whole"];

const BAD: Color = rgb(255, 143, 128);

/// Ce qu'une note est sur un accord : (classe 0 note de l'accord, 1
/// couleur, 2 frotte ; nom de l'intervalle).
fn class(c: &Chord, p: u8, tens: f64) -> (u8, &'static str) {
    let iv = ((i32::from(p) - i32::from(c.root)).rem_euclid(12)) as u8;
    let sc = note_class(c.q, iv, tens);
    (
        if sc >= 1.0 {
            0
        } else if sc > 0.0 {
            1
        } else {
            2
        },
        interval_name(c.q, iv),
    )
}

/// L'infobulle d'une note de la melodie.
pub(crate) fn note_tip(d: &Data, i: usize) -> Option<String> {
    let h = d.harmony?;
    let n = h.notes.get(i)?;
    let route = h.routes.get(d.mood)?;
    let si = ((n.s / d.rhythm).floor() as usize).min(route.chords.len().saturating_sub(1));
    let c = route.chords.get(si)?;
    let (k, iv) = class(&c.chord, n.p, MOODS[d.mood].tens);
    Some(format!(
        "{} over {}: {}{}",
        note_name(n.p, c.chord.sharp),
        c.chord.name(),
        iv,
        ["", " (colour)", " (rubs)"][k as usize]
    ))
}

pub(crate) fn draw_map(
    v: &mut View,
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    d: &Data,
    r: R,
) {
    let s = th.scale;
    v.circle_geo = None;
    v.tris.clear();
    let Some(h) = d.harmony else {
        tx_in(
            cv,
            text,
            font(15.0 * s, 400),
            r.x,
            r.y,
            r.w,
            r.h,
            "Play a melody on your MIDI keyboard, or click the keys below",
            th.text_dim,
            0.5,
        );
        return;
    };
    let Some(route) = h.routes.get(d.mood) else {
        return;
    };
    let mood = &MOODS[d.mood];
    let (lm, rm, tm) = (48.0 * s, 112.0 * s, 14.0 * s);
    let total = h.total.max(1.0) as f32;
    let xb = (r.w - lm - rm) / total;
    let lane_h = (r.h * 0.27).clamp(96.0 * s, 170.0 * s);
    let map_t = r.y + tm + lane_h + 22.0 * s;
    let map_b = r.bottom() - 12.0 * s;
    let row_h = (map_b - map_t) / 12.0;
    let xat = |b: f32| r.x + lm + b * xb;
    let pmin = h.notes.iter().map(|n| n.p).min().unwrap_or(60) as f32 - 1.0;
    let pmax = h.notes.iter().map(|n| n.p).max().unwrap_or(72) as f32 + 1.0;
    let py = |p: u8| {
        r.y + tm + 14.0 * s + (pmax - f32::from(p)) / (pmax - pmin).max(1.0) * (lane_h - 40.0 * s)
    };
    let sharp = cp_harmony::Key::major(h.ref_t).sharp();
    // Les rangees : le cercle des quintes deroule, la tonalite au milieu.
    for k in 0..12 {
        let rel = 6 - k;
        let y = map_t + k as f32 * row_h;
        let root = ((i32::from(h.ref_t) + rel * 7).rem_euclid(12)) as u8;
        if k % 2 == 0 {
            cv.fill_rect(r.x + lm, y, r.w - lm - rm, row_h, th.text.fade(0.022));
        }
        tx_in(
            cv,
            text,
            font(12.0 * s, 600),
            r.x,
            y,
            lm - 12.0 * s,
            row_h,
            root_name(root, sharp),
            pos_color(root_pos(root), 0.3),
            1.0,
        );
    }
    let bar = th.bg.mix(th.text, 0.08);
    let mut b = 0.0f32;
    while b <= total + 0.01 {
        cv.fill_rect(xat(b).round(), r.y + tm, 1.0, map_b - r.y - tm, bar);
        if b < total {
            tx_in(
                cv,
                text,
                font(11.0 * s, 400),
                xat(b) + 5.0 * s,
                r.y + tm,
                30.0 * s,
                12.0 * s,
                &format!("{}", (b / 4.0) as u32 + 1),
                th.text_faint,
                0.0,
            );
        }
        b += 4.0;
    }
    if d.rhythm < 4.0 {
        let mut b = 2.0f32;
        while b < total {
            cv.dash_v(xat(b).round(), map_t, map_b, 2.0 * s, 4.0 * s, bar);
            b += 4.0;
        }
    }
    cv.fill_rect(
        r.x + lm,
        map_t - 11.0 * s,
        r.w - lm - rm,
        1.0,
        th.bg.mix(th.text, 0.12),
    );
    // La melodie, chaque note dans la couleur de ce qu'elle est.
    for (ni, n) in h.notes.iter().enumerate() {
        let si = ((n.s / d.rhythm).floor() as usize).min(route.chords.len().saturating_sub(1));
        let c = &route.chords[si];
        let (k, iv) = class(&c.chord, n.p, mood.tens);
        let x = xat(n.s as f32) + 1.5;
        let w = (n.d as f32 * xb - 3.0).max(6.0);
        let y = py(n.p);
        let nr = R::new(x, y - 6.0 * s, w, 12.0 * s);
        match k {
            0 => rrect(cv, nr.x, nr.y, nr.w, nr.h, 6.0 * s, rgb(233, 230, 225)),
            1 => rrect(
                cv,
                nr.x,
                nr.y,
                nr.w,
                nr.h,
                6.0 * s,
                chord_color(c.tk, c.tension()),
            ),
            _ => {
                rrect(cv, nr.x, nr.y, nr.w, nr.h, 6.0 * s, rgb(42, 28, 27));
                rline(cv, nr.x, nr.y, nr.w, nr.h, 6.0 * s, 1.5, BAD);
            }
        }
        let lc = match k {
            0 => th.text_dim,
            1 => th.text,
            _ => BAD,
        };
        tx_in(
            cv,
            text,
            font(11.5 * s, 700),
            x + 3.0 * s,
            y + 8.0 * s,
            40.0 * s,
            16.0 * s,
            iv,
            lc,
            0.0,
        );
        v.put(nr, T::Note(ni));
    }
    // Les accords de chaque case : ceux des six routes, puis les meilleurs
    // autres ; la rangee dit la fondamentale.
    let row_y = |root: u8| map_t + (6 - fifths_rel(root, h.ref_t)) as f32 * row_h + row_h * 0.5;
    let col_x = |i: usize| xat(((h.slots[i].s + h.slots[i].e) * 0.5) as f32);
    let mut pos: Vec<(usize, Chord, f32, f32, cp_harmony::melody::Cand)> = Vec::new();
    for i in 0..h.slots.len() {
        let mut m: Vec<cp_harmony::melody::Cand> = Vec::new();
        for rt in &h.routes {
            let c = rt.chords[i];
            if !m.iter().any(|x| x.chord.same(&c.chord)) {
                m.push(c);
            }
        }
        for a in &route.cands[i] {
            if m.len() >= 6 {
                break;
            }
            if !m.iter().any(|x| x.chord.same(&a.chord)) {
                m.push(*a);
            }
        }
        let sel = route.chords[i].chord;
        let mut rows: Vec<(i32, Vec<cp_harmony::melody::Cand>)> = Vec::new();
        for c in m {
            let rr = fifths_rel(c.chord.root, h.ref_t);
            match rows.iter_mut().find(|x| x.0 == rr) {
                Some(x) => x.1.push(c),
                None => rows.push((rr, vec![c])),
            }
        }
        for (_, mut cs) in rows {
            if let Some(k) = cs.iter().position(|c| c.chord.same(&sel)) {
                let c = cs.remove(k);
                cs.insert(0, c);
            }
            let two = cs.len() > 1;
            for (k, c) in cs.iter().take(2).enumerate() {
                let dy = if two {
                    (if k == 0 { -9.5 } else { 9.5 }) * s
                } else {
                    0.0
                };
                pos.push((i, c.chord, col_x(i), row_y(c.chord.root) + dy, *c));
            }
        }
    }
    let at = |i: usize, c: &Chord| {
        pos.iter()
            .find(|p| p.0 == i && p.1.same(c))
            .map(|p| (p.2, p.3))
    };
    let lbl_y = |k: usize| map_t + (k as f32 + 0.5) * (map_b - map_t) / MOODS.len() as f32;
    let order: Vec<usize> = (0..MOODS.len())
        .filter(|&m| m != d.mood)
        .chain([d.mood])
        .collect();
    for &mi in &order {
        let rt = &h.routes[mi];
        let pts: Vec<Option<(f32, f32)>> = rt
            .chords
            .iter()
            .enumerate()
            .map(|(i, c)| at(i, &c.chord))
            .collect();
        let sel = mi == d.mood;
        let mut path = Path::new();
        let mut started = false;
        for k in 0..pts.len() {
            let Some(p) = pts[k] else {
                started = false;
                continue;
            };
            match (started, k.checked_sub(1).and_then(|j| pts[j])) {
                (true, Some(q)) => {
                    let mx = (q.0 + p.0) * 0.5;
                    path.cubic_to(mx, q.1, mx, p.1, p.0, p.1);
                }
                _ => {
                    path.move_to(p.0, p.1);
                }
            }
            started = true;
        }
        if !sel {
            cv.stroke_path(&path, 2.0 * s, th.text.fade(0.14));
        } else {
            cv.stroke_path(&path, 11.0 * s, th.bg);
            for k in 1..pts.len() {
                let (Some(q), Some(p)) = (pts[k - 1], pts[k]) else {
                    continue;
                };
                let mx = (q.0 + p.0) * 0.5;
                let mut seg = Path::new();
                seg.move_to(q.0, q.1);
                seg.cubic_to(mx, q.1, mx, p.1, p.0, p.1);
                let c0 = chord_color(rt.chords[k - 1].tk, rt.chords[k - 1].tension());
                let c1 = chord_color(rt.chords[k].tk, rt.chords[k].tension());
                cv.stroke_path(
                    &seg,
                    5.0 * s,
                    Paint::Linear {
                        x0: q.0,
                        y0: q.1,
                        x1: p.0,
                        y1: p.1,
                        c0,
                        c1,
                    },
                );
            }
        }
        // Le fil vers le nom de l'humeur.
        let ly = lbl_y(mi);
        let lx = r.right() - rm;
        if let Some(Some(last)) = pts.last() {
            let mut p = Path::new();
            p.move_to(last.0, last.1);
            p.cubic_to(lx + 2.0 * s, last.1, lx - 2.0 * s, ly, lx + 12.0 * s, ly);
            let c = if sel {
                route
                    .chords
                    .last()
                    .map_or(th.text, |c| chord_color(c.tk, c.tension()))
            } else {
                th.text.fade(0.13)
            };
            cv.stroke_path(&p, if sel { 2.5 } else { 1.5 } * s, c);
        }
        let lr = R::new(lx + 16.0 * s, ly - 9.0 * s, rm - 20.0 * s, 18.0 * s);
        let hov = v.hover == Some(T::MoodLabel(mi));
        tx_in(
            cv,
            text,
            font(13.0 * s, if sel { 700 } else { 400 }),
            lr.x,
            lr.y,
            lr.w,
            lr.h,
            MOODS[mi].name,
            if sel || hov { th.text } else { th.text_dim },
            0.0,
        );
        v.put(lr, T::MoodLabel(mi));
    }
    // Les pastilles.
    let fp = font(12.0 * s, 600);
    let pins: Vec<(usize, Chord)> = d
        .pins
        .iter()
        .filter(|p| p.0 == d.mood)
        .map(|p| (p.1, p.2))
        .collect();
    for (i, c, x, y, cand) in &pos {
        let on = route.chords[*i].chord.same(c);
        let name = c.name();
        let w = tw(text, fp, &name) + 14.0 * s;
        let pr = R::new(x - w * 0.5, y - 8.5 * s, w, 17.0 * s);
        let t = T::Node(*i, *c);
        let hov = v.hover == Some(t);
        let a = if on || hov { 1.0 } else { 0.45 };
        pill(
            cv,
            text,
            pr,
            chord_color(cand.tk, cand.tension()).fade(a),
            &name,
            fp,
            INK.fade(a),
            on.then_some(rgb(255, 255, 255)),
        );
        if on && pins.iter().any(|p| p.0 == *i && p.1.same(c)) {
            cv.fill_circle(pr.right() - 1.0, pr.y + 1.0, 3.5 * s, rgb(255, 255, 255));
            cv.stroke_circle(pr.right() - 1.0, pr.y + 1.0, 3.5 * s, 1.0, INK);
        }
        v.put(pr, t);
    }
    if let Some(ph) = d.playhead {
        let x = xat(ph as f32);
        cv.fill_rect(
            x.round(),
            r.y + tm,
            1.5 * s,
            map_b - r.y - tm,
            rgb(255, 255, 255).fade(0.85),
        );
    }
}

pub(crate) fn draw_panel(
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
    let head = |cv: &mut Canvas<'_>, text: &mut TextCache, y: f32, t: &str| {
        tx_in(
            cv,
            text,
            font(13.0 * s, 600),
            x0,
            y,
            iw,
            18.0 * s,
            t,
            th.text_dim,
            0.0,
        );
    };
    let Some(h) = d.harmony else {
        head(cv, text, y, "Moods");
        tx_in(
            cv,
            text,
            font(12.5 * s, 400),
            x0,
            y + 24.0 * s,
            iw,
            18.0 * s,
            "Six moods will appear here.",
            th.text_faint,
            0.0,
        );
        return;
    };
    head(cv, text, y, &format!("Moods · melody in {}", h.det.name()));
    y += 24.0 * s;
    for (m, md) in MOODS.iter().enumerate() {
        let r = R::new(x0, y, iw, 30.0 * s);
        let on = m == d.mood;
        let hov = v.hover == Some(T::Mood(m));
        rrect(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            8.0 * s,
            th.bg.mix(th.text, if hov { 0.09 } else { 0.06 }),
        );
        rline(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            8.0 * s,
            1.0,
            if on {
                th.text
            } else {
                th.bg.mix(th.text, 0.12)
            },
        );
        tx_in(
            cv,
            text,
            font(13.0 * s, 600),
            r.x + 10.0 * s,
            r.y,
            88.0 * s,
            r.h,
            md.name,
            th.text,
            0.0,
        );
        let sx = r.x + 100.0 * s;
        let sw = r.w - 100.0 * s - 30.0 * s;
        let chords = &h.routes[m].chords;
        let n = chords.len().max(1) as f32;
        for (k, c) in chords.iter().enumerate() {
            let cw = sw / n;
            rrect(
                cv,
                sx + k as f32 * cw,
                r.y + 8.0 * s,
                (cw - 2.0 * s).max(2.0),
                14.0 * s,
                2.0 * s,
                chord_color(c.tk, c.tension()),
            );
        }
        icons.draw(
            cv,
            Icon::Play,
            r.right() - 24.0 * s,
            r.y + 8.0 * s,
            (14.0 * s) as u16,
            th.text_dim,
            false,
        );
        v.put(r, T::Mood(m));
        y += 34.0 * s;
    }
    y += 6.0 * s;
    let route = &h.routes[d.mood];
    head(cv, text, y, &format!("{} on the neck", MOODS[d.mood].name));
    v.icon_btn(
        cv,
        icons,
        th,
        R::new(x0 + iw - 24.0 * s, y - 3.0 * s, 24.0 * s, 24.0 * s),
        Icon::Download,
        T::KeepRoute,
        false,
    );
    y += 24.0 * s;
    let (cw, ch) = (54.0 * s, 74.0 * s);
    let per = ((iw + 4.0 * s) / (cw + 4.0 * s)).floor().max(1.0) as usize;
    for (i, c) in route.chords.iter().enumerate() {
        let (cx, cy) = (
            x0 + (i % per) as f32 * (cw + 4.0 * s),
            y + (i / per) as f32 * (ch + 4.0 * s),
        );
        let r = R::new(cx, cy, cw, ch);
        let col = chord_color(c.tk, c.tension());
        if i == d.slot {
            rrect(cv, r.x, r.y, r.w, r.h, 7.0 * s, th.bg.mix(th.text, 0.08));
            rline(
                cv,
                r.x,
                r.y,
                r.w,
                r.h,
                7.0 * s,
                1.0,
                th.bg.mix(th.text, 0.2),
            );
        }
        tx_in(
            cv,
            text,
            font(12.0 * s, 700),
            r.x,
            r.y + 2.0 * s,
            r.w,
            16.0 * s,
            &c.chord.name(),
            col,
            0.5,
        );
        let vc = d.route_voicings.get(i).and_then(|x| x.as_ref());
        chord_box(
            cv,
            text,
            th,
            vc,
            &c.chord,
            R::new(r.x + 3.0 * s, r.y + 18.0 * s, r.w - 6.0 * s, r.h - 20.0 * s),
            false,
            col,
        );
        v.put(r, T::Neck(i));
    }
    y += route.chords.len().div_ceil(per) as f32 * (ch + 4.0 * s) + 10.0 * s;
    // La mesure choisie : ce que chaque note y devient, et les autres
    // accords possibles.
    let i = d.slot.min(route.chords.len().saturating_sub(1));
    let Some(c) = route.chords.get(i) else { return };
    let sl = &h.slots[i];
    let bar = (sl.s / 4.0).floor() as u32 + 1;
    let half = if d.rhythm < 4.0 {
        if sl.s % 4.0 > 0.0 {
            ", second half"
        } else {
            ", first half"
        }
    } else {
        ""
    };
    head(cv, text, y, &format!("Bar {bar}{half}"));
    y += 22.0 * s;
    let col = chord_color(c.tk, c.tension());
    let fbig = font(22.0 * s, 700);
    let nw = tw(text, fbig, &c.chord.name());
    tx_in(
        cv,
        text,
        fbig,
        x0,
        y,
        nw,
        28.0 * s,
        &c.chord.name(),
        col,
        0.0,
    );
    let mut x = x0 + nw + 10.0 * s;
    let fi = font(12.5 * s, 400);
    let fb = font(12.5 * s, 700);
    for n in h.notes.iter().filter(|n| n.s < sl.e && n.s + n.d > sl.s) {
        let (k, iv) = class(&c.chord, n.p, MOODS[d.mood].tens);
        let nm = root_name(n.p % 12, c.chord.sharp);
        let w = tw(text, fi, nm) + tw(text, fb, iv) + 20.0 * s;
        if x + w > x0 + iw {
            x = x0;
            y += 28.0 * s;
        }
        let r = R::new(x, y + 2.0 * s, w, 24.0 * s);
        let (bc, ic) = match k {
            0 => (th.bg.mix(th.text, 0.15), th.text),
            1 => (col, col),
            _ => (BAD.fade(0.4), BAD),
        };
        rline(cv, r.x, r.y, r.w, r.h, r.h * 0.5, 1.0, bc);
        let aw = tw(text, fi, nm);
        tx_in(
            cv,
            text,
            fi,
            r.x + 8.0 * s,
            r.y,
            aw,
            r.h,
            nm,
            th.text_dim,
            0.0,
        );
        tx_in(
            cv,
            text,
            fb,
            r.x + 12.0 * s + aw,
            r.y,
            r.w,
            r.h,
            iv,
            ic,
            0.0,
        );
        x += w + 4.0 * s;
    }
    y += 36.0 * s;
    let mut x = x0;
    let fa = font(12.5 * s, 600);
    for a in route.cands[i].iter().take(8) {
        let name = a.chord.name();
        let w = tw(text, fa, &name) + 20.0 * s;
        if x + w > x0 + iw {
            x = x0;
            y += 32.0 * s;
        }
        let r = R::new(x, y, w, 26.0 * s);
        let ac = chord_color(a.tk, a.tension());
        let on = a.chord.same(&c.chord);
        let t = T::Alt(i, a.chord);
        let hov = v.hover == Some(t);
        rrect(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            7.0 * s,
            th.bg.mix(th.text, if hov { 0.1 } else { 0.06 }),
        );
        rline(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            7.0 * s,
            1.0,
            if on { ac } else { th.bg.mix(th.text, 0.12) },
        );
        tx_in(cv, text, fa, r.x, r.y - 1.0 * s, r.w, r.h, &name, ac, 0.5);
        let fit = a.fit.clamp(0.0, 1.0) as f32;
        cv.fill_rect(
            r.x + 2.0 * s,
            r.bottom() - 3.0 * s,
            (r.w - 4.0 * s) * fit,
            2.0 * s,
            ac.fade(0.75),
        );
        v.put(r, t);
        x += w + 6.0 * s;
    }
}

/// Une petite note (la duree a saisir), dessinee au trait.
fn note_glyph(cv: &mut Canvas<'_>, x: f32, y: f32, s: f32, dur: f64, c: Color) {
    let hollow = dur >= 2.0;
    let mut head = Path::new();
    head.ellipse(x + 7.0 * s, y + 14.0 * s, 4.2 * s, 3.0 * s);
    if hollow {
        cv.stroke_path(&head, 1.4 * s, c);
    } else {
        cv.fill_path(&head, c);
    }
    if dur < 4.0 {
        cv.fill_rect(x + 10.4 * s, y + 3.0 * s, 1.3 * s, 11.0 * s, c);
    }
    if dur == 0.5 {
        let mut f = Path::new();
        f.move_to(x + 11.0 * s, y + 3.0 * s);
        f.quad_to(x + 15.0 * s, y + 6.0 * s, x + 14.0 * s, y + 10.0 * s);
        cv.stroke_path(&f, 1.3 * s, c);
    }
    if dur == 3.0 {
        cv.fill_circle(x + 15.0 * s, y + 14.0 * s, 1.4 * s, c);
    }
}

pub(crate) fn draw_input(
    v: &mut View,
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    th: &Theme,
    d: &Data,
    r: R,
) {
    let s = th.scale;
    let (y, h) = (r.y + 1.0 * s, 28.0 * s);
    let mut x = r.x + 12.0 * s;
    // Les durees.
    let bw = 30.0 * s;
    let total = bw * DURS.len() as f32 + 4.0 * s;
    rrect(cv, x, y, total, h, 7.0 * s, th.bg.mix(rgb(0, 0, 0), 0.25));
    for (i, dur) in DURS.iter().enumerate() {
        let br = R::new(x + 2.0 * s + i as f32 * bw, y + 2.0 * s, bw, h - 4.0 * s);
        let on = (d.dur - dur).abs() < 1e-6;
        let hov = v.hover == Some(T::Dur(i));
        if on || hov {
            rrect(
                cv,
                br.x,
                br.y,
                br.w,
                br.h,
                5.0 * s,
                th.bg.mix(th.text, if on { 0.14 } else { 0.06 }),
            );
        }
        note_glyph(
            cv,
            br.x + 6.0 * s,
            br.y + 1.0 * s,
            s,
            *dur,
            if on { th.text } else { th.text_dim },
        );
        v.put(br, T::Dur(i));
    }
    x += total + 8.0 * s;
    let ib = |x: f32| R::new(x, y, h, h);
    // Le silence : une petite pause dessinee.
    let rr = ib(x);
    let hov = v.hover == Some(T::Rest);
    if hov {
        rrect(
            cv,
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            6.0 * s,
            th.bg.mix(th.text, 0.08),
        );
    }
    let c = if hov { th.text } else { th.text_dim };
    cv.fill_rect(rr.x + 8.0 * s, rr.y + 11.0 * s, 12.0 * s, 4.0 * s, c);
    cv.fill_rect(rr.x + 6.0 * s, rr.y + 15.0 * s, 16.0 * s, 1.2 * s, c);
    v.put(rr, T::Rest);
    x += h + 2.0 * s;
    v.icon_btn(cv, icons, th, ib(x), Icon::ChevronLeft, T::Back, false);
    x += h + 2.0 * s;
    v.icon_btn(cv, icons, th, ib(x), Icon::Trash, T::ClearMel, false);
    x += h + 8.0 * s;
    let ew = tw(text, font(13.0 * s, 400), "Example") + 22.0 * s;
    let er = R::new(x, y, ew, h);
    let hov = v.hover == Some(T::Example);
    rline(
        cv,
        er.x,
        er.y,
        er.w,
        er.h,
        7.0 * s,
        1.0,
        th.bg.mix(th.text, if hov { 0.35 } else { 0.12 }),
    );
    tx_in(
        cv,
        text,
        font(13.0 * s, 400),
        er.x,
        er.y,
        er.w,
        er.h,
        "Example",
        if hov { th.text } else { th.text_dim },
        0.5,
    );
    v.put(er, T::Example);
    // A droite : une case d'accord par mesure ou par demi-mesure, Play.
    let pw = tw(text, font(13.0 * s, 400), "Play") + 40.0 * s;
    let pr = R::new(r.right() - 12.0 * s - pw, y, pw, h);
    let hov = v.hover == Some(T::PlayMel);
    rline(
        cv,
        pr.x,
        pr.y,
        pr.w,
        pr.h,
        7.0 * s,
        1.0,
        th.bg.mix(th.text, if hov { 0.4 } else { 0.2 }),
    );
    icons.draw(
        cv,
        Icon::Play,
        pr.x + 10.0 * s,
        pr.y + 7.0 * s,
        (14.0 * s) as u16,
        th.text,
        false,
    );
    tx_in(
        cv,
        text,
        font(13.0 * s, 400),
        pr.x + 28.0 * s,
        pr.y,
        pr.w,
        pr.h,
        "Play",
        th.text,
        0.0,
    );
    v.put(pr, T::PlayMel);
    let labels = ["1 bar", "½ bar"];
    let f = font(13.0 * s, 400);
    let ws: Vec<f32> = labels.iter().map(|l| tw(text, f, l) + 20.0 * s).collect();
    let sw: f32 = ws.iter().sum::<f32>() + 4.0 * s;
    let mut sx = pr.x - 10.0 * s - sw;
    rrect(cv, sx, y, sw, h, 7.0 * s, th.bg.mix(rgb(0, 0, 0), 0.25));
    sx += 2.0 * s;
    for (k, l) in labels.iter().enumerate() {
        let val = if k == 0 { 4u8 } else { 2u8 };
        let br = R::new(sx, y + 2.0 * s, ws[k], h - 4.0 * s);
        let on = (d.rhythm - f64::from(val)).abs() < 1e-6;
        if on {
            rrect(
                cv,
                br.x,
                br.y,
                br.w,
                br.h,
                5.0 * s,
                th.bg.mix(th.text, 0.14),
            );
        }
        tx_in(
            cv,
            text,
            f,
            br.x,
            br.y,
            br.w,
            br.h,
            l,
            if on { th.text } else { th.text_dim },
            0.5,
        );
        v.put(br, T::Rhythm(val));
        sx += ws[k];
    }
    // Le clavier : deux octaves, C4 a B5.
    let ky = y + h + 6.0 * s;
    let kh = r.bottom() - ky;
    let kx = r.x + 12.0 * s;
    let kw = r.w - 24.0 * s;
    let ww = kw / 14.0;
    let whites = [0u8, 2, 4, 5, 7, 9, 11];
    let mut blacks: Vec<(R, u8)> = Vec::new();
    for o in 0..2u8 {
        for (k, &n) in whites.iter().enumerate() {
            let m = 60 + o * 12 + n;
            let i = o as usize * 7 + k;
            let wr = R::new(kx + i as f32 * ww, ky, ww, kh);
            let hov = v.hover == Some(T::Piano(m));
            let c = if hov {
                rgb(255, 255, 255)
            } else if n == 0 {
                rgb(201, 195, 187)
            } else {
                rgb(216, 212, 206)
            };
            cv.fill_rect(wr.x + 0.5, wr.y, wr.w - 1.0, wr.h, c);
            if n == 0 {
                tx_in(
                    cv,
                    text,
                    font(10.0 * s, 400),
                    wr.x,
                    wr.bottom() - 15.0 * s,
                    wr.w,
                    14.0 * s,
                    &note_name(m, false),
                    rgb(90, 90, 90),
                    0.5,
                );
            }
            v.put(wr, T::Piano(m));
            if matches!(n, 0 | 2 | 5 | 7 | 9) {
                blacks.push((R::new(wr.x + ww * 0.66, ky, ww * 0.66, kh * 0.62), m + 1));
            }
        }
    }
    for (br, m) in blacks {
        let hov = v.hover == Some(T::Piano(m));
        rrect(
            cv,
            br.x,
            br.y,
            br.w,
            br.h,
            2.0 * s,
            if hov {
                rgb(70, 75, 83)
            } else {
                rgb(38, 41, 46)
            },
        );
        v.put(br, T::Piano(m));
    }
}
