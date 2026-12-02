//! Les trois cartes des accords : Orbit, Circle, Tonnetz.

use cp_gfx::path::Path;
use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, rgb};
use cp_harmony::brain::{Home, uniq_readings};
use cp_harmony::theory::{Chord, Fam, Key, cdist, fifths_rel, root_name, root_pos};
use cp_ui::Theme;
use cp_ui::pop::R;

use crate::draw::{INK, chord_color, font, pill, pos_color, tw, tx_in};
use crate::{Anim, Data, MapKind, T, View};

pub(crate) fn draw(
    v: &mut View,
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    d: &Data,
    r: R,
) {
    v.circle_geo = None;
    v.tris.clear();
    v.ph_geo = None;
    if r.w < 40.0 || r.h < 40.0 {
        return;
    }
    // Toujours dessinee, meme hors de la zone a refaire : ses cibles se
    // posent en dessinant (une image partielle les effacait).
    cv.push_clip(r.x, r.y, r.w, r.h);
    match d.map {
        MapKind::Orbit => orbit(v, cv, text, th, d, r),
        MapKind::Circle => circle(v, cv, text, th, d, r),
        MapKind::Tonnetz => tonnetz(v, cv, text, th, d, r),
    }
    cv.pop_clip();
}

/// La couleur de l'accord joue.
fn here_color(h: &Home) -> cp_gfx::Color {
    chord_color(h.tk, h.func.tension())
}

/// Le nom de l'accord joue, au plus grand qui tient dans `w`.
fn center_name(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    c: &Chord,
    x: f32,
    y: f32,
    w: f32,
    max: f32,
) {
    let name = c.name();
    let f0 = font(max * th.scale, 700);
    let k = (w / tw(text, f0, &name).max(1.0)).min(1.0);
    let f = font(max * th.scale * k, 700);
    let h = f.px as f32 * 1.4;
    tx_in(cv, text, f, x - w, y - h * 0.5, 2.0 * w, h, &name, INK, 0.5);
}

// ---------------------------------------------------------------------------
// Orbit
// ---------------------------------------------------------------------------

struct Node {
    i: usize,
    key: (u8, Fam),
    x: f32,
    y: f32,
    w: f32,
    bh: f32,
    h: f32,
    fs: f32,
}

fn orbit(v: &mut View, cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, d: &Data, r: R) {
    let s = th.scale;
    let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let big = (r.w.min(r.h) * 0.5 - 34.0 * s).max(120.0 * s);
    let ring = th.bg.mix(th.text, 0.07);
    for f in [0.36, 0.62, 0.88] {
        cv.stroke_circle(cx, cy, big * f, 1.0, ring);
    }
    let sharp = d.home.key.sharp();
    let fl = font(13.0 * s, 600);
    for k in -5..=6i32 {
        let a = ((k * 30 - 90) as f32).to_radians();
        let root = ((i32::from(d.cur.root) + k * 7).rem_euclid(12)) as u8;
        cv.line(
            cx + a.cos() * big * 0.24,
            cy + a.sin() * big * 0.24,
            cx + a.cos() * big * 0.9,
            cy + a.sin() * big * 0.9,
            1.0,
            th.bg.mix(th.text, 0.05),
        );
        let (lx, ly) = (cx + a.cos() * big * 0.97, cy + a.sin() * big * 0.97);
        tx_in(
            cv,
            text,
            fl,
            lx - 20.0 * s,
            ly - 9.0 * s,
            40.0 * s,
            18.0 * s,
            root_name(root, sharp),
            pos_color(root_pos(root), 0.2).fade(0.8),
            0.5,
        );
    }
    // Les places voulues, puis ecartees les unes des autres.
    let mut ns: Vec<Node> = d
        .props
        .iter()
        .take(14)
        .enumerate()
        .map(|(i, p)| {
            let rel = fifths_rel(p.chord.root, d.cur.root);
            let a = ((rel * 30 - 90) as f32).to_radians();
            let rr = big * (0.27 + 0.6 * p.effort as f32);
            let fs = if p.n > 0.6 {
                16.0
            } else if p.n > 0.3 {
                14.5
            } else {
                13.0
            } * s;
            let w = tw(text, font(fs, 600), &p.chord.name()) + 22.0 * s;
            let bh = fs + 13.0 * s;
            Node {
                i,
                key: (p.chord.root, p.chord.fam().base()),
                x: cx + a.cos() * rr,
                y: cy + a.sin() * rr,
                w,
                bh,
                h: bh + 18.0 * s,
                fs,
            }
        })
        .collect();
    for _ in 0..80 {
        for i in 0..ns.len() {
            for j in i + 1..ns.len() {
                let (dx, dy) = (ns[j].x - ns[i].x, ns[j].y - ns[i].y);
                let ox = (ns[i].w + ns[j].w) * 0.5 + 6.0 * s - dx.abs();
                let oy = (ns[i].h + ns[j].h) * 0.5 + 2.0 * s - dy.abs();
                if ox > 0.0 && oy > 0.0 {
                    if ox < oy {
                        let m = if dx >= 0.0 { 1.0 } else { -1.0 } * ox * 0.5;
                        ns[i].x -= m;
                        ns[j].x += m;
                    } else {
                        let m = if dy >= 0.0 { 1.0 } else { -1.0 } * oy * 0.5;
                        ns[i].y -= m;
                        ns[j].y += m;
                    }
                }
            }
        }
        for n in &mut ns {
            let (dx, dy) = (n.x - cx, n.y - cy);
            let dd = dx.hypot(dy).max(1.0);
            let mn = 74.0 * s + n.w * 0.5;
            if dd < mn {
                n.x = cx + dx / dd * mn;
                n.y = cy + dy / dd * mn;
            }
            n.x =
                n.x.clamp(r.x + n.w * 0.5 + 6.0 * s, r.right() - n.w * 0.5 - 6.0 * s);
            n.y = n.y.clamp(
                r.y + n.bh * 0.5 + 6.0 * s,
                r.bottom() - n.h + n.bh * 0.5 - 4.0 * s,
            );
        }
    }
    // Les animations : une place neuve part du centre ; ce qui s'en va
    // s'efface.
    for a in v.orbit.values_mut() {
        a.ta = 0.0;
    }
    for n in &ns {
        let a = v.orbit.entry(n.key).or_insert(Anim::at(cx, cy, 0.0));
        a.tx = n.x;
        a.ty = n.y;
        a.ta = 1.0;
    }
    if v.last_cur.is_none_or(|c| !c.same(&d.cur)) {
        let (fx, fy) = v.center_from.take().unwrap_or((cx, cy));
        v.center = Anim::at(fx, fy, if v.last_cur.is_some() { 0.45 } else { 1.0 });
        v.last_cur = Some(d.cur);
    }
    v.center.tx = cx;
    v.center.ty = cy;
    v.center.ta = 1.0;
    // Les rayons, puis les pastilles.
    for n in &ns {
        let p = &d.props[n.i];
        let Some(a) = v.orbit.get(&n.key).copied() else {
            continue;
        };
        let c = chord_color(p.tk, p.tension).fade(((0.12 + 0.38 * p.n) as f32) * a.a);
        cv.line(v.center.x, v.center.y, a.x, a.y, 1.0 + 2.2 * p.n as f32, c);
    }
    let fr = font(12.0 * s, 400);
    for n in &ns {
        let p = &d.props[n.i];
        let Some(a) = v.orbit.get(&n.key).copied() else {
            continue;
        };
        let pr = R::new(a.x - n.w * 0.5, a.y - n.bh * 0.5, n.w, n.bh);
        let hov = v.hover == Some(T::Prop(n.i));
        pill(
            cv,
            text,
            pr,
            chord_color(p.tk, p.tension).fade(a.a),
            &p.chord.name(),
            font(n.fs, 600),
            INK.fade(a.a),
            hov.then_some(rgb(255, 255, 255)),
        );
        tx_in(
            cv,
            text,
            fr,
            pr.x - 30.0 * s,
            pr.bottom() + 2.0 * s,
            pr.w + 60.0 * s,
            16.0 * s,
            &p.label,
            th.text_dim.fade(a.a),
            0.5,
        );
        if a.a > 0.5 {
            v.put(pr, T::Prop(n.i));
        }
    }
    // Ce qui s'en va, sans cible.
    let gone: Vec<Anim> = v
        .orbit
        .iter()
        .filter(|(k, a)| a.ta == 0.0 && a.a > 0.02 && !ns.iter().any(|n| n.key == **k))
        .map(|(_, a)| *a)
        .collect();
    for a in gone {
        cv.fill_circle(a.x, a.y, 6.0 * s, th.text_faint.fade(a.a * 0.5));
    }
    // Le centre.
    let col = here_color(&d.home);
    let k = 0.55 + 0.45 * v.center.a;
    let rad = 62.0 * s * k;
    cv.fill_circle(v.center.x, v.center.y, rad + 12.0 * s, col.fade(0.18));
    cv.fill_circle(v.center.x, v.center.y, rad, col);
    center_name(
        cv,
        text,
        th,
        &d.cur,
        v.center.x,
        v.center.y - 6.0 * s * k,
        rad * 0.88,
        28.0 * k,
    );
    let sub = format!("{} · {}", d.home.role, d.home.key.name());
    tx_in(
        cv,
        text,
        font(12.5 * s, 400),
        v.center.x - rad,
        v.center.y + 12.0 * s * k,
        rad * 2.0,
        18.0 * s,
        &sub,
        INK.fade(0.7),
        0.5,
    );
    v.put(
        R::new(cx - 62.0 * s, cy - 62.0 * s, 124.0 * s, 124.0 * s),
        T::Center,
    );
}

// ---------------------------------------------------------------------------
// Circle
// ---------------------------------------------------------------------------

fn arc_pts(p: &mut Path, cx: f32, cy: f32, rad: f32, a0: f32, a1: f32, first: bool) {
    let n = 10;
    for i in 0..=n {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        let (x, y) = (cx + a.cos() * rad, cy + a.sin() * rad);
        if first && i == 0 {
            p.move_to(x, y);
        } else {
            p.line_to(x, y);
        }
    }
}

fn kang(k: Key) -> f32 {
    ((f32::from(k.pos()) * 30.0) - 90.0).to_radians()
}

fn circle(v: &mut View, cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, d: &Data, r: R) {
    let s = th.scale;
    let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let big = (r.w.min(r.h) * 0.5 - 16.0 * s).max(140.0 * s);
    let (r2, r3) = (big * 0.79, big * 0.6);
    v.circle_geo = Some((cx, cy, big, r2, r3));
    let dk = d.home.key;
    let reads = uniq_readings(d.readings);
    let fk = font(14.0 * s, 600);
    let fm = font(12.5 * s, 600);
    let fr = font(12.0 * s, 700);
    for p in 0..12u8 {
        let a0 = (f32::from(p) * 30.0 - 105.0).to_radians() + 0.007;
        let a1 = (f32::from(p) * 30.0 - 75.0).to_radians() - 0.007;
        for (k, ro, ri) in [
            (Key::major((p * 7) % 12), big, r2),
            (Key::new((p * 7 + 9) % 12, true), r2 - 2.0, r3),
        ] {
            let rd = reads.iter().find(|x| x.key == k);
            let cur = k == dk;
            let alpha = if cur {
                0.95
            } else {
                rd.map_or(0.13, |x| 0.3 + 0.4 * x.n as f32)
            };
            let mut path = Path::new();
            arc_pts(&mut path, cx, cy, ro, a0, a1, true);
            arc_pts(&mut path, cx, cy, ri, a1, a0, false);
            path.close();
            let hov = v.hover == Some(T::KeySec(k));
            let col = chord_color(k, 0.35).fade(if hov { (alpha + 0.2).min(1.0) } else { alpha });
            cv.fill_path(&path, col);
            if d.dest == Some(k) {
                cv.stroke_path(&path, 2.5 * s, rgb(255, 255, 255));
            }
            let am = (a0 + a1) * 0.5;
            let rm = (ri + ro) * 0.5;
            let (x, y) = (cx + am.cos() * rm, cy + am.sin() * rm);
            let ink = if cur { INK } else { th.text };
            let f = if k.minor { fm } else { fk };
            let dy = if rd.is_some() { -8.0 * s } else { 0.0 };
            tx_in(
                cv,
                text,
                f,
                x - 30.0 * s,
                y - 9.0 * s + dy,
                60.0 * s,
                18.0 * s,
                &k.name(),
                ink,
                0.5,
            );
            if let Some(rd) = rd {
                tx_in(
                    cv,
                    text,
                    fr,
                    x - 30.0 * s,
                    y + 1.0 * s,
                    60.0 * s,
                    16.0 * s,
                    rd.role.name,
                    ink.fade(0.9),
                    0.5,
                );
            }
        }
    }
    // Le voyage : les tonalites traversees.
    let pt = |k: Key| {
        let a = kang(k);
        let rad = if k.minor {
            r3 + (r2 - r3) * 0.2
        } else {
            r2 + (big - r2) * 0.2
        };
        (cx + a.cos() * rad, cy + a.sin() * rad)
    };
    let mut pts: Vec<(f32, f32)> = Vec::new();
    let mut prev: Option<Key> = None;
    let n = d.board.played.len();
    for p in &d.board.played[n.saturating_sub(12)..] {
        if prev == Some(p.ctx) {
            continue;
        }
        pts.push(pt(p.ctx));
        prev = Some(p.ctx);
    }
    if pts.len() > 1 {
        let mut path = Path::new();
        path.move_to(pts[0].0, pts[0].1);
        for w in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let qx = cx + ((x0 + x1) * 0.5 - cx) * 0.35;
            let qy = cy + ((y0 + y1) * 0.5 - cy) * 0.35;
            path.quad_to(qx, qy, x1, y1);
        }
        cv.stroke_path(&path, 2.0 * s, rgb(255, 255, 255).fade(0.45));
    }
    for (i, p) in pts.iter().enumerate() {
        let last = i + 1 == pts.len();
        cv.fill_circle(
            p.0,
            p.1,
            if last { 5.5 } else { 3.0 } * s,
            rgb(255, 255, 255).fade(if last { 1.0 } else { 0.7 }),
        );
    }
    // Les huit suivants, chacun vers sa tonalite.
    let mut ps: Vec<(usize, f32)> = d
        .props
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, p)| (i, kang(p.tk)))
        .collect();
    ps.sort_by(|a, b| a.1.total_cmp(&b.1));
    let tau = std::f32::consts::TAU;
    for _ in 0..60 {
        let m = ps.len();
        for i in 0..m {
            let j = (i + 1) % m;
            let mut dd = ps[j].1 - ps[i].1;
            if i == m - 1 {
                dd += tau;
            }
            if m > 1 && dd < 0.5 {
                let k = (0.5 - dd) * 0.5;
                ps[i].1 -= k;
                ps[j].1 += k;
            }
        }
    }
    let rr = r3 * 0.66;
    let fp = font(13.0 * s, 600);
    for &(i, a) in &ps {
        let p = &d.props[i];
        let (x, y) = (cx + a.cos() * rr, cy + a.sin() * rr);
        let c = chord_color(p.tk, p.tension);
        if p.tk != dk {
            let ka = kang(p.tk);
            let rad = if p.tk.minor { r3 } else { r2 };
            let mut path = Path::new();
            path.move_to(x, y);
            path.quad_to(
                cx + ka.cos() * rr * 1.2,
                cy + ka.sin() * rr * 1.2,
                cx + ka.cos() * (rad + 2.0),
                cy + ka.sin() * (rad + 2.0),
            );
            cv.stroke_path(&path, 1.5 * s, c.fade(0.55));
        }
        let name = p.chord.name();
        let w = tw(text, fp, &name) + 16.0 * s;
        let pr = R::new(x - w * 0.5, y - 11.0 * s, w, 22.0 * s);
        let hov = v.hover == Some(T::Prop(i));
        pill(
            cv,
            text,
            pr,
            c,
            &name,
            fp,
            INK,
            hov.then_some(rgb(255, 255, 255)),
        );
        v.put(pr, T::Prop(i));
    }
    let col = here_color(&d.home);
    let cr = r3 * 0.36;
    cv.fill_circle(cx, cy, cr, col);
    center_name(cv, text, th, &d.cur, cx, cy, cr * 0.85, 30.0);
    v.put(R::new(cx - cr, cy - cr, cr * 2.0, cr * 2.0), T::Center);
}

/// La tonalite sous un point du cercle.
pub(crate) fn circle_hit(geo: (f32, f32, f32, f32, f32), x: f32, y: f32) -> Option<Key> {
    let (cx, cy, big, r2, r3) = geo;
    let (dx, dy) = (x - cx, y - cy);
    let rad = dx.hypot(dy);
    if rad < r3 || rad > big {
        return None;
    }
    let deg = (dy.atan2(dx).to_degrees() + 90.0 + 15.0).rem_euclid(360.0);
    let p = ((deg / 30.0).floor() as u8) % 12;
    Some(if rad >= r2 {
        Key::major((p * 7) % 12)
    } else {
        Key::new((p * 7 + 9) % 12, true)
    })
}

// ---------------------------------------------------------------------------
// Tonnetz
// ---------------------------------------------------------------------------

const H3: f32 = 0.866_025_4;

/// Un noeud du reseau en unites (cote = 1).
fn l2w(i: i32, j: i32) -> (f32, f32) {
    (i as f32 + j as f32 * 0.5, -(j as f32) * H3)
}

fn lpc(i: i32, j: i32) -> u8 {
    (7 * i + 4 * j).rem_euclid(12) as u8
}

fn corners(i: i32, j: i32, major: bool) -> [(i32, i32); 3] {
    if major {
        [(i, j), (i + 1, j), (i, j + 1)]
    } else {
        [(i + 1, j), (i, j + 1), (i + 1, j + 1)]
    }
}

fn tri_root(i: i32, j: i32, major: bool) -> u8 {
    if major {
        lpc(i, j)
    } else {
        (lpc(i, j) + 4) % 12
    }
}

fn centroid(c: [(i32, i32); 3]) -> (f32, f32) {
    let p: Vec<(f32, f32)> = c.iter().map(|&(i, j)| l2w(i, j)).collect();
    (
        (p[0].0 + p[1].0 + p[2].0) / 3.0,
        (p[0].1 + p[1].1 + p[2].1) / 3.0,
    )
}

/// La triade d'un accord (fondamentale, majeure).
pub(crate) fn triad_of(c: &Chord) -> Option<(u8, bool)> {
    match c.fam() {
        Fam::Maj | Fam::Dom => Some((c.root, true)),
        Fam::Min | Fam::MinT => Some((c.root, false)),
        Fam::Hdim => Some(((c.root + 3) % 12, false)),
        _ => None,
    }
}

/// L'instance d'une triade la plus proche d'un point : (i, j, centre).
fn find_tri(t: (u8, bool), near: (f32, f32)) -> Option<(i32, i32, (f32, f32))> {
    let j0 = (-near.1 / H3).round() as i32;
    let i0 = (near.0 - j0 as f32 * 0.5).round() as i32;
    let mut best: Option<(i32, i32, (f32, f32), f32)> = None;
    for i in i0 - 7..=i0 + 7 {
        for j in j0 - 5..=j0 + 5 {
            if tri_root(i, j, t.1) != t.0 {
                continue;
            }
            let g = centroid(corners(i, j, t.1));
            let dd = (g.0 - near.0).hypot(g.1 - near.1);
            if best.is_none_or(|b| dd < b.3) {
                best = Some((i, j, g, dd));
            }
        }
    }
    best.map(|b| (b.0, b.1, b.2))
}

/// La place de chaque accord joue sur le reseau, chacun pres du precedent.
fn tz_places(v: &mut View, d: &Data) {
    let ok = v.tz.len() <= d.board.played.len()
        && v.tz.iter().zip(&d.board.played).all(|(a, p)| a.0 == p.id);
    if !ok {
        v.tz.clear();
    }
    let mut prev = v.tz.last().map_or((0.0, 0.0), |a| a.1);
    for p in &d.board.played[v.tz.len()..] {
        if let Some(t) = triad_of(&p.chord) {
            if let Some((_, _, g)) = find_tri(t, prev) {
                prev = g;
            }
        }
        v.tz.push((p.id, prev));
    }
}

fn tonnetz(v: &mut View, cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, d: &Data, r: R) {
    let s = th.scale;
    let ts = 76.0 * s;
    tz_places(v, d);
    let last = v.tz.last().map_or((0.0, 0.0), |a| a.1);
    let focus = match triad_of(&d.cur) {
        Some(t) => find_tri(t, last).map_or(last, |f| f.2),
        None => last,
    };
    if (v.tz_view.tx, v.tz_view.ty) != focus {
        if v.tz_view.tx == 0.0 && v.tz_view.ty == 0.0 && v.tz_view.x == 0.0 && v.tz_view.y == 0.0 {
            v.tz_view = Anim::at(focus.0, focus.1, 1.0);
        }
        v.tz_view.tx = focus.0;
        v.tz_view.ty = focus.1;
    }
    let (vx, vy) = (v.tz_view.x, v.tz_view.y);
    let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let scr = |p: (f32, f32)| (cx + (p.0 - vx) * ts, cy + (p.1 - vy) * ts);
    // Les rangees visibles, et dans chacune les colonnes visibles (le reseau
    // penche d'une demi-maille par rangee).
    let (wy0, wy1) = (vy + (r.y - ts - cy) / ts, vy + (r.bottom() + ts - cy) / ts);
    let (jlo, jhi) = (
        (-wy1 / H3).floor() as i32 - 1,
        (-wy0 / H3).ceil() as i32 + 1,
    );
    let (wx0, wx1) = (vx + (r.x - ts - cx) / ts, vx + (r.right() + ts - cx) / ts);
    let cols = |j: i32| {
        let h = j as f32 * 0.5;
        ((wx0 - h).floor() as i32 - 1, (wx1 - h).ceil() as i32 + 1)
    };
    let clip = cv.clip();
    let (k0x, k0y, k1x, k1y) = (
        clip.x as f32 - 2.0,
        clip.y as f32 - 2.0,
        clip.right() as f32 + 2.0,
        clip.bottom() as f32 + 2.0,
    );
    // Les 24 couleurs de triade, une fois par image.
    let tints: Vec<cp_gfx::Color> = (0..24u8)
        .map(|n| chord_color(Key::new(n % 12, n >= 12), 0.35))
        .collect();
    // Le joint entre deux triangles : chacun recule de 0,75 px vers son
    // centre (le fond passe entre eux), au lieu d'un contour par triangle.
    let rin = ts * 0.288_675;
    let shrink = ((rin - 0.75 * s) / rin).max(0.0);
    // Les triades des propositions, chacune a sa place la plus proche.
    let mut pm: Vec<((i32, i32, bool), usize)> = Vec::new();
    for (k, p) in d.props.iter().take(10).enumerate() {
        if let Some(t) = triad_of(&p.chord) {
            if let Some((i, j, _)) = find_tri(t, focus) {
                if !pm.iter().any(|x| x.0 == (i, j, t.1)) {
                    pm.push(((i, j, t.1), k));
                }
            }
        }
    }
    let cur_tri = triad_of(&d.cur).and_then(|t| find_tri(t, focus).map(|f| (f.0, f.1, t.1)));
    let fl = font(12.0 * s, 600);
    let fv = font(11.0 * s, 400);
    let mut labels: Vec<(f32, f32, String, bool)> = Vec::new();
    let mut cur_path: Option<Path> = None;
    for j in jlo..=jhi {
        let (ilo, ihi) = cols(j);
        for i in ilo..=ihi {
            for major in [true, false] {
                let c = corners(i, j, major);
                let pts: [(f32, f32); 3] = [
                    scr(l2w(c[0].0, c[0].1)),
                    scr(l2w(c[1].0, c[1].1)),
                    scr(l2w(c[2].0, c[2].1)),
                ];
                let bx0 = pts[0].0.min(pts[1].0).min(pts[2].0);
                let bx1 = pts[0].0.max(pts[1].0).max(pts[2].0);
                let by0 = pts[0].1.min(pts[1].1).min(pts[2].1);
                let by1 = pts[0].1.max(pts[1].1).max(pts[2].1);
                if bx1 < r.x || bx0 > r.right() || by1 < r.y || by0 > r.bottom() {
                    continue;
                }
                let root = tri_root(i, j, major);
                let pk = pm.iter().find(|x| x.0 == (i, j, major)).map(|x| x.1);
                let is_cur = cur_tri == Some((i, j, major));
                let t = match pk {
                    Some(k) => T::Prop(k),
                    None => T::Tri(root, major),
                };
                let hov = v.hover == Some(t);
                let alpha = if is_cur {
                    0.95
                } else if let Some(k) = pk {
                    0.35 + 0.5 * d.props[k].n as f32
                } else {
                    0.15
                };
                v.tris.push((pts, t));
                let g = (
                    (pts[0].0 + pts[1].0 + pts[2].0) / 3.0,
                    (pts[0].1 + pts[1].1 + pts[2].1) / 3.0,
                );
                if is_cur {
                    let mut path = Path::new();
                    path.move_to(pts[0].0, pts[0].1);
                    path.line_to(pts[1].0, pts[1].1);
                    path.line_to(pts[2].0, pts[2].1);
                    path.close();
                    cur_path = Some(path);
                    labels.push((g.0, g.1, d.cur.name(), true));
                } else if let Some(k) = pk {
                    labels.push((g.0, g.1, d.props[k].chord.name(), false));
                }
                // Hors de la zone a refaire : la cible suffit.
                if bx1 < k0x || bx0 > k1x || by1 < k0y || by0 > k1y {
                    continue;
                }
                let inset =
                    |p: (f32, f32)| (g.0 + (p.0 - g.0) * shrink, g.1 + (p.1 - g.1) * shrink);
                let (a, b, e) = (inset(pts[0]), inset(pts[1]), inset(pts[2]));
                let tint = tints[usize::from(root) + if major { 0 } else { 12 }];
                // Sur le fond uni, la couleur translucide est connue d'avance :
                // opaque, le remplissage pose les pixels sans les melanger.
                let al: f32 = if hov {
                    (alpha + 0.25_f32).min(1.0)
                } else {
                    alpha
                };
                cv.fill_convex(
                    &[
                        cp_gfx::pt(a.0, a.1),
                        cp_gfx::pt(b.0, b.1),
                        cp_gfx::pt(e.0, e.1),
                    ],
                    th.bg.mix(tint, al),
                );
            }
        }
    }
    if let Some(p) = &cur_path {
        cv.stroke_path(p, 2.5 * s, rgb(255, 255, 255));
    }
    // Le chemin des derniers accords.
    let n = v.tz.len();
    let trail: Vec<(f32, f32)> = v.tz[n.saturating_sub(10)..]
        .iter()
        .map(|a| scr(a.1))
        .collect();
    if trail.len() > 1 {
        let mut path = Path::new();
        path.move_to(trail[0].0, trail[0].1);
        for p in &trail[1..] {
            path.line_to(p.0, p.1);
        }
        cv.stroke_path(&path, 2.0 * s, rgb(255, 255, 255).fade(0.5));
    }
    for (k, p) in trail.iter().enumerate() {
        cv.fill_circle(
            p.0,
            p.1,
            if k + 1 == trail.len() { 4.5 } else { 2.5 } * s,
            rgb(255, 255, 255).fade(0.85),
        );
    }
    // Les notes aux noeuds.
    for j in jlo..=jhi + 1 {
        let (ilo, ihi) = cols(j);
        for i in ilo..=ihi + 1 {
            let (x, y) = scr(l2w(i, j));
            let m = 12.0 * s;
            if x < r.x - m || x > r.right() + m || y < r.y - m || y > r.bottom() + m {
                continue;
            }
            if x < k0x - m || x > k1x + m || y < k0y - m || y > k1y + m {
                continue;
            }
            cv.fill_circle(x, y, 10.0 * s, th.bg.mix(th.text, 0.06));
            tx_in(
                cv,
                text,
                fv,
                x - 12.0 * s,
                y - 8.0 * s,
                24.0 * s,
                16.0 * s,
                root_name(lpc(i, j), false),
                th.text_faint,
                0.5,
            );
        }
    }
    for (x, y, name, cur) in labels {
        let f = if cur { font(13.0 * s, 700) } else { fl };
        let w = tw(text, f, &name) + 8.0 * s;
        if !cur {
            cp_ui::paint::rrect(
                cv,
                x - w * 0.5,
                y - 9.0 * s,
                w,
                18.0 * s,
                4.0 * s,
                th.bg.fade(0.55),
            );
        }
        tx_in(
            cv,
            text,
            f,
            x - w * 0.5,
            y - 9.0 * s,
            w,
            18.0 * s,
            &name,
            if cur { INK } else { th.text },
            0.5,
        );
    }
}

/// Le triangle sous un point.
pub(crate) fn tri_hit(tris: &[([(f32, f32); 3], T)], x: f32, y: f32) -> Option<T> {
    let sign = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
        (a.0 - c.0) * (b.1 - c.1) - (b.0 - c.0) * (a.1 - c.1)
    };
    tris.iter().rev().find_map(|(p, t)| {
        let pt = (x, y);
        let d1 = sign(pt, p[0], p[1]);
        let d2 = sign(pt, p[1], p[2]);
        let d3 = sign(pt, p[2], p[0]);
        let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        (!(neg && pos)).then_some(*t)
    })
}

/// La distance d'effort entre deux tonalites (pour les tests).
#[allow(dead_code)]
pub(crate) fn key_gap(a: Key, b: Key) -> u8 {
    cdist(a.pos(), b.pos())
}
