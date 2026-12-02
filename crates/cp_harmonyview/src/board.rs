//! Le bas de la fenetre : Played (tout ce qui est joue), Ideas (les suites
//! gardees, chaque accord avec sa duree), Song (des sections qui renvoient
//! a une idee) ; et le glisser-deposer entre eux.

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, rgb};
use cp_harmony::{MOODS, Step};
use cp_ui::paint::{rline, rrect};
use cp_ui::pop::R;
use cp_ui::{Icon, IconCache, Theme};

use crate::draw::{chord_color, font, tw, tx_in};
use crate::{Act, Data, Drop, From, Mode, Src, T, View, Zone, melody, step_of};

/// La largeur d'un accord d'idee de `beats` temps (a 96 DPI).
pub(crate) fn chip_w(beats: u8) -> f32 {
    (f32::from(beats) * 18.0 - 4.0).max(32.0)
}

pub(crate) fn draw(
    v: &mut View,
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    th: &Theme,
    d: &Data,
    r: R,
) {
    let s = th.scale;
    v.board_r = r;
    cv.fill_rect(r.x, r.y, r.w, r.h, th.bg.mix(th.text, 0.035));
    cv.fill_rect(r.x, r.y, r.w, 1.0, th.bg.mix(th.text, 0.12));
    let mut y = r.y + 6.0 * s;
    if d.mode == Mode::Chords {
        played(v, cv, text, th, d, R::new(r.x, y, r.w, 30.0 * s));
        y += 36.0 * s;
    } else {
        melody::draw_input(v, cv, text, icons, th, d, R::new(r.x, y, r.w, 88.0 * s));
        y += 94.0 * s;
    }
    let line = th.bg.mix(th.text, 0.08);
    cv.fill_rect(r.x + 10.0 * s, y - 3.0 * s, r.w - 20.0 * s, 1.0, line);
    ideas(v, cv, text, icons, th, d, R::new(r.x, y, r.w, 80.0 * s));
    y += 84.0 * s;
    cv.fill_rect(r.x + 10.0 * s, y - 3.0 * s, r.w - 20.0 * s, 1.0, line);
    let sr = R::new(r.x, y, r.w, (r.bottom() - y).max(40.0 * s));
    v.song_r = sr;
    song(v, cv, text, icons, th, d, sr);
}

fn label(cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, r: R, s: &str) {
    let sc = th.scale;
    tx_in(
        cv,
        text,
        font(12.0 * sc, 600),
        r.x + 12.0 * sc,
        r.y,
        52.0 * sc,
        r.h.min(30.0 * sc),
        s,
        th.text_faint,
        0.0,
    );
}

fn played(v: &mut View, cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, d: &Data, r: R) {
    let s = th.scale;
    label(cv, text, th, r, "Played");
    let f = font(12.5 * s, 600);
    let kw = 64.0 * s;
    let x0 = r.x + 64.0 * s;
    let avail = r.right() - kw - 16.0 * s - x0;
    // Les plus recents qui tiennent.
    let ws: Vec<f32> = d
        .board
        .played
        .iter()
        .map(|p| tw(text, f, &p.chord.name()) + 18.0 * s)
        .collect();
    let mut first = ws.len();
    let mut used = 0.0;
    while first > 0 && used + ws[first - 1] + 4.0 * s <= avail {
        first -= 1;
        used += ws[first] + 4.0 * s;
    }
    let mut x = x0;
    let n = d.board.played.len();
    for (k, p) in d.board.played.iter().enumerate().skip(first) {
        let w = ws[k];
        let c = chord_color(p.tk, p.func.tension());
        let rr = R::new(x, r.y + 2.0 * s, w, 26.0 * s);
        let sel = v.zone == Some(Zone::Played) && v.sel.contains(&p.id);
        let hov = v.hover == Some(T::Played(p.id));
        rrect(
            cv,
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            6.0 * s,
            c.mix(
                th.bg,
                if sel {
                    0.45
                } else if hov {
                    0.72
                } else {
                    0.84
                },
            ),
        );
        if k + 1 == n {
            rline(cv, rr.x, rr.y, rr.w, rr.h, 6.0 * s, 1.0, c);
        }
        if d.playing.played == Some(p.id) {
            rline(
                cv,
                rr.x - 1.0,
                rr.y - 1.0,
                rr.w + 2.0,
                rr.h + 2.0,
                7.0 * s,
                2.0,
                rgb(255, 255, 255),
            );
        }
        tx_in(
            cv,
            text,
            f,
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            &p.chord.name(),
            if sel { rgb(255, 255, 255) } else { c },
            0.5,
        );
        v.put(rr, T::Played(p.id));
        x += w + 4.0 * s;
    }
    let kr = R::new(r.right() - kw - 10.0 * s, r.y + 2.0 * s, kw, 26.0 * s);
    let hov = v.hover == Some(T::Keep);
    rline(
        cv,
        kr.x,
        kr.y,
        kr.w,
        kr.h,
        7.0 * s,
        1.0,
        th.bg.mix(th.text, if hov { 0.4 } else { 0.15 }),
    );
    tx_in(
        cv,
        text,
        font(13.0 * s, 400),
        kr.x,
        kr.y,
        kr.w,
        kr.h,
        "Keep",
        if hov { th.text } else { th.text_dim },
        0.5,
    );
    v.put(kr, T::Keep);
}

fn ideas(
    v: &mut View,
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    th: &Theme,
    d: &Data,
    r: R,
) {
    let s = th.scale;
    label(cv, text, th, r, "Ideas");
    v.put(R::new(r.x + 60.0 * s, r.y, r.w - 60.0 * s, r.h), T::Shelf);
    let drop = v.dnd().and_then(|x| x.1);
    let fname = font(13.0 * s, 600);
    let fsmall = font(11.5 * s, 400);
    let fchip = font(12.0 * s, 600);
    let mut x = r.x + 64.0 * s;
    let (cy, ch) = (r.y + 2.0 * s, 74.0 * s);
    let mut heads: Vec<f32> = Vec::new();
    for (ii, idea) in d.board.ideas.iter().enumerate() {
        let beats: u32 = idea
            .steps
            .iter()
            .map(|st| u32::from(v.live_beats(idea.id, st.id).unwrap_or(st.beats)))
            .sum();
        let bars = beats as f32 / 4.0;
        let bars_t = if bars.fract() == 0.0 {
            format!("{}", bars as u32)
        } else {
            format!("{bars:.1}")
        } + if bars == 1.0 { " bar" } else { " bars" };
        let nw = tw(text, fname, &idea.name);
        let head_w = 20.0 * s
            + 6.0 * s
            + nw
            + if idea.melody.is_empty() {
                0.0
            } else {
                16.0 * s
            }
            + tw(text, fsmall, &bars_t)
            + 12.0 * s
            + 3.0 * 24.0 * s;
        let lane_w: f32 = if idea.steps.is_empty() {
            120.0 * s
        } else {
            idea.steps
                .iter()
                .map(|st| chip_w(v.live_beats(idea.id, st.id).unwrap_or(st.beats)) * s + 3.0 * s)
                .sum::<f32>()
                - 3.0 * s
        };
        let w = head_w.max(lane_w) + 16.0 * s;
        let card = R::new(x, cy, w, ch);
        heads.push(card.x + card.w * 0.5);
        rrect(
            cv,
            card.x,
            card.y,
            card.w,
            card.h,
            10.0 * s,
            th.bg.mix(th.text, 0.06),
        );
        rline(
            cv,
            card.x,
            card.y,
            card.w,
            card.h,
            10.0 * s,
            1.0,
            th.bg.mix(th.text, 0.12),
        );
        // L'en-tete : lettre, nom, melodie, longueur, boutons.
        let hy = card.y + 6.0 * s;
        let first = idea
            .steps
            .first()
            .map_or(th.text_faint, |st| chord_color(st.tk, st.func.tension()));
        v.put(
            R::new(card.x, card.y, card.w, 28.0 * s),
            T::IdeaHead(idea.id),
        );
        rrect(cv, card.x + 8.0 * s, hy, 20.0 * s, 20.0 * s, 6.0 * s, first);
        tx_in(
            cv,
            text,
            font(12.0 * s, 700),
            card.x + 8.0 * s,
            hy,
            20.0 * s,
            20.0 * s,
            &idea.letter.to_string(),
            crate::draw::INK,
            0.5,
        );
        let nr = R::new(card.x + 34.0 * s, hy, nw, 20.0 * s);
        tx_in(
            cv, text, fname, nr.x, nr.y, nr.w, nr.h, &idea.name, th.text, 0.0,
        );
        v.put(nr, T::IdeaName(idea.id));
        let mut hx = nr.right() + 6.0 * s;
        if !idea.melody.is_empty() {
            tx_in(
                cv,
                text,
                font(12.0 * s, 400),
                hx,
                hy,
                12.0 * s,
                20.0 * s,
                "♪",
                th.text_dim,
                0.0,
            );
            hx += 16.0 * s;
        }
        let _ = hx;
        let bx = card.right() - 8.0 * s - 4.0 * 24.0 * s;
        let bw = tw(text, fsmall, &bars_t);
        tx_in(
            cv,
            text,
            fsmall,
            bx - bw - 6.0 * s,
            hy,
            bw,
            20.0 * s,
            &bars_t,
            th.text_faint,
            0.0,
        );
        let ib = |k: f32| R::new(bx + k * 24.0 * s, hy - 1.0 * s, 22.0 * s, 22.0 * s);
        v.icon_btn(
            cv,
            icons,
            th,
            ib(0.0),
            Icon::Play,
            T::IdeaPlay(idea.id),
            false,
        );
        v.icon_btn(
            cv,
            icons,
            th,
            ib(1.0),
            Icon::Guitar,
            T::IdeaSend(idea.id),
            false,
        );
        v.icon_btn(
            cv,
            icons,
            th,
            ib(2.0),
            Icon::SquarePlus,
            T::IdeaDup(idea.id),
            false,
        );
        v.icon_btn(
            cv,
            icons,
            th,
            ib(3.0),
            Icon::Trash,
            T::IdeaDel(idea.id),
            false,
        );
        // Les accords.
        let ly = card.y + 36.0 * s;
        let lane = R::new(card.x + 8.0 * s, ly, card.w - 16.0 * s, 30.0 * s);
        v.put(lane, T::IdeaLane(idea.id));
        if idea.steps.is_empty() {
            cv.dash_rect(
                lane.x,
                lane.y,
                120.0 * s,
                lane.h,
                4.0 * s,
                3.0 * s,
                th.bg.mix(th.text, 0.25),
            );
            tx_in(
                cv,
                text,
                fsmall,
                lane.x,
                lane.y,
                120.0 * s,
                lane.h,
                "Drop chords here",
                th.text_faint,
                0.5,
            );
        }
        let mut sx = lane.x;
        let mut xs: Vec<f32> = Vec::new();
        for st in &idea.steps {
            let b = v.live_beats(idea.id, st.id).unwrap_or(st.beats);
            let w = chip_w(b) * s;
            let rr = R::new(sx, ly, w, 30.0 * s);
            xs.push(sx);
            let c = chord_color(st.tk, st.func.tension());
            let sel = v.zone == Some(Zone::Idea(idea.id)) && v.sel.contains(&st.id);
            let hov = v.hover == Some(T::Step(idea.id, st.id));
            rrect(
                cv,
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                6.0 * s,
                c.mix(
                    th.bg,
                    if sel {
                        0.45
                    } else if hov {
                        0.68
                    } else {
                        0.8
                    },
                ),
            );
            rline(cv, rr.x, rr.y, rr.w, rr.h, 6.0 * s, 1.0, c.fade(0.45));
            if d.playing.step == Some(st.id)
                || drop
                    == Some(Drop::Replace {
                        idea: idea.id,
                        step: st.id,
                    })
            {
                rline(
                    cv,
                    rr.x - 1.0,
                    rr.y - 1.0,
                    rr.w + 2.0,
                    rr.h + 2.0,
                    7.0 * s,
                    2.0,
                    rgb(255, 255, 255),
                );
            }
            let name = st.chord.name();
            let tc = if sel { rgb(255, 255, 255) } else { c };
            if cv.push_clip(rr.x, rr.y, rr.w - 6.0 * s, rr.h) {
                tx_in(
                    cv,
                    text,
                    fchip,
                    rr.x + 7.0 * s,
                    rr.y,
                    rr.w,
                    rr.h,
                    &name,
                    tc,
                    0.0,
                );
            }
            cv.pop_clip();
            // La poignee de la duree.
            let er = R::new(rr.right() - 7.0 * s, rr.y, 8.0 * s, rr.h);
            cv.fill_rect(
                rr.right() - 4.0 * s,
                rr.y + 9.0 * s,
                2.0 * s,
                rr.h - 18.0 * s,
                c.fade(if hov { 0.9 } else { 0.35 }),
            );
            v.put(rr, T::Step(idea.id, st.id));
            v.put(er, T::StepEdge(idea.id, st.id));
            sx += w + 3.0 * s;
        }
        if let Some(Drop::Insert { idea: di, idx }) = drop {
            if di == idea.id {
                let mx = if idx < xs.len() {
                    xs[idx] - 2.0 * s
                } else {
                    sx - 1.0 * s
                };
                cv.fill_rect(mx, ly - 2.0 * s, 3.0 * s, 34.0 * s, rgb(255, 255, 255));
            }
        }
        if let Some(Drop::Shelf(k)) = drop {
            if k == ii {
                cv.fill_rect(card.x - 5.0 * s, cy, 3.0 * s, ch, rgb(255, 255, 255));
            }
        }
        x += w + 8.0 * s;
    }
    if let Some(Drop::Shelf(k)) = drop {
        if k >= d.board.ideas.len() {
            cv.fill_rect(x - 5.0 * s, cy, 3.0 * s, ch, rgb(255, 255, 255));
        }
    }
    let empty = d.board.ideas.is_empty();
    let hint = "Select chords and press K, or drag them here";
    let nw = if empty {
        tw(text, fsmall, hint) + 28.0 * s
    } else {
        56.0 * s
    };
    let nr = R::new(x, cy, nw, ch);
    let hot = drop == Some(Drop::New);
    if hot {
        rrect(
            cv,
            nr.x,
            nr.y,
            nr.w,
            nr.h,
            10.0 * s,
            th.bg.mix(th.text, 0.08),
        );
    }
    cv.dash_rect(
        nr.x,
        nr.y,
        nr.w,
        nr.h,
        5.0 * s,
        4.0 * s,
        th.bg.mix(th.text, if hot { 0.8 } else { 0.25 }),
    );
    tx_in(
        cv,
        text,
        if empty { fsmall } else { font(18.0 * s, 400) },
        nr.x,
        nr.y,
        nr.w,
        nr.h,
        if empty { hint } else { "+" },
        th.text_faint,
        0.5,
    );
    v.put(nr, T::NewIdea);
    let _ = heads;
}

fn song(
    v: &mut View,
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    th: &Theme,
    d: &Data,
    r: R,
) {
    let s = th.scale;
    label(
        cv,
        text,
        th,
        R::new(r.x, r.y + 6.0 * s, r.w, 30.0 * s),
        "Song",
    );
    let right = 94.0 * s;
    let lane = R::new(
        r.x + 64.0 * s,
        r.y + 2.0 * s,
        r.w - 64.0 * s - right,
        42.0 * s,
    );
    v.put(lane, T::Lane);
    let drop = v.dnd().and_then(|x| x.1);
    let mut x = lane.x;
    let mut xs: Vec<f32> = Vec::new();
    if d.board.song.is_empty() {
        tx_in(
            cv,
            text,
            font(12.0 * s, 400),
            lane.x,
            lane.y,
            lane.w,
            lane.h,
            "Drag an idea here by its title to build the song.",
            th.text_faint,
            0.0,
        );
    }
    for (i, sec) in d.board.song.iter().enumerate() {
        let Some(idea) = d.board.idea(sec.idea) else {
            continue;
        };
        let beats: u32 = idea.beats();
        let w = (beats as f32 * 3.4 * s).clamp(72.0 * s, 260.0 * s);
        let rr = R::new(x, lane.y, w, lane.h);
        xs.push(x);
        let c = idea
            .steps
            .first()
            .map_or(th.text_faint, |st| chord_color(st.tk, st.func.tension()));
        let hov = v.hover == Some(T::Section(i));
        rrect(
            cv,
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            8.0 * s,
            c.mix(th.bg, if hov { 0.76 } else { 0.86 }),
        );
        rline(
            cv,
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            8.0 * s,
            1.0,
            c.fade(if hov { 0.9 } else { 0.4 }),
        );
        if d.playing.section == Some(i) {
            rline(
                cv,
                rr.x - 1.0,
                rr.y - 1.0,
                rr.w + 2.0,
                rr.h + 2.0,
                9.0 * s,
                2.0,
                rgb(255, 255, 255),
            );
        }
        tx_in(
            cv,
            text,
            font(14.0 * s, 700),
            rr.x + 8.0 * s,
            rr.y + 3.0 * s,
            14.0 * s,
            20.0 * s,
            &idea.letter.to_string(),
            c,
            0.0,
        );
        if cv.push_clip(rr.x, rr.y, rr.w - 6.0 * s, rr.h) {
            tx_in(
                cv,
                text,
                font(12.0 * s, 400),
                rr.x + 26.0 * s,
                rr.y + 3.0 * s,
                rr.w,
                20.0 * s,
                &idea.name,
                th.text_dim,
                0.0,
            );
        }
        cv.pop_clip();
        // La bande des accords.
        let (sy, sh) = (rr.bottom() - 12.0 * s, 6.0 * s);
        let mut bx = rr.x + 7.0 * s;
        let bw = rr.w - 14.0 * s;
        for st in &idea.steps {
            let ww = bw * f32::from(st.beats) / beats.max(1) as f32;
            rrect(
                cv,
                bx,
                sy,
                (ww - 1.0).max(1.0),
                sh,
                2.0 * s,
                chord_color(st.tk, st.func.tension()),
            );
            bx += ww;
        }
        v.put(rr, T::Section(i));
        x += w + 4.0 * s;
    }
    let mark = match drop {
        Some(Drop::Sec(k) | Drop::SecMove(k) | Drop::SongNew(k)) => Some(k),
        _ => None,
    };
    if let Some(k) = mark {
        let mx = if k < xs.len() {
            xs[k] - 3.0 * s
        } else {
            x - 2.0 * s
        };
        cv.fill_rect(
            mx,
            lane.y - 2.0 * s,
            3.0 * s,
            lane.h + 4.0 * s,
            rgb(255, 255, 255),
        );
    }
    let b = 28.0 * s;
    v.icon_btn(
        cv,
        icons,
        th,
        R::new(r.right() - right + 4.0 * s, lane.y + 7.0 * s, b, b),
        Icon::Play,
        T::PlaySong,
        false,
    );
    v.icon_btn(
        cv,
        icons,
        th,
        R::new(
            r.right() - right + 4.0 * s + b + 2.0 * s,
            lane.y + 7.0 * s,
            b,
            b,
        ),
        Icon::Guitar,
        T::SendSong,
        false,
    );
    v.icon_btn(
        cv,
        icons,
        th,
        R::new(
            r.right() - right + 4.0 * s + 2.0 * (b + 2.0 * s),
            lane.y + 7.0 * s,
            b,
            b,
        ),
        Icon::Trash,
        T::ClearAll,
        false,
    );
}

/// Ce qui se glisse, sous la souris.
/// L'etiquette de ce qui se glisse, a la souris ; rend son cadre.
pub(crate) fn draw_ghost(
    v: &View,
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
) -> Option<R> {
    let (src, drop) = v.dnd()?;
    let s = th.scale;
    let (mx, my) = (v.mouse.0 + 12.0 * s, v.mouse.1 + 12.0 * s);
    let f = font(12.5 * s, 600);
    let items: Vec<(String, cp_gfx::Color)> = match src {
        Src::Chords { steps, .. } => steps
            .iter()
            .take(6)
            .map(|st| (st.chord.name(), chord_color(st.tk, st.func.tension())))
            .collect(),
        Src::Idea(_) | Src::Section(_) => vec![("Section".into(), th.text)],
    };
    let ws: Vec<f32> = items
        .iter()
        .map(|it| tw(text, f, &it.0) + 16.0 * s)
        .collect();
    let total: f32 = ws.iter().sum::<f32>() + 3.0 * s * (ws.len() as f32 + 1.0);
    let out = matches!(drop, Some(Drop::Remove | Drop::SecRemove));
    let border = if out {
        th.error
    } else {
        th.bg.mix(th.text, 0.3)
    };
    rrect(
        cv,
        mx,
        my,
        total,
        32.0 * s,
        8.0 * s,
        rgb(13, 14, 16).fade(0.92),
    );
    rline(cv, mx, my, total, 32.0 * s, 8.0 * s, 1.0, border);
    let mut x = mx + 3.0 * s;
    for (it, w) in items.iter().zip(&ws) {
        rrect(
            cv,
            x,
            my + 3.0 * s,
            *w,
            26.0 * s,
            6.0 * s,
            it.1.mix(th.bg, 0.72).fade(if out { 0.5 } else { 1.0 }),
        );
        tx_in(cv, text, f, x, my + 3.0 * s, *w, 26.0 * s, &it.0, it.1, 0.5);
        x += w + 3.0 * s;
    }
    Some(R::new(
        mx - 2.0 * s,
        my - 2.0 * s,
        total + 4.0 * s,
        36.0 * s,
    ))
}

impl View {
    /// Ce qu'un appui va glisser.
    pub(crate) fn src_of(&self, d: &Data, t: T) -> Option<Src> {
        match t {
            T::Prop(i) => d.props.get(i).map(|p| Src::Chords {
                steps: vec![step_of(p, 4)],
                from: From::Map,
            }),
            T::PathChord(i, j) => d.paths.get(i).and_then(|p| p.get(j)).map(|p| Src::Chords {
                steps: vec![step_of(p, 4)],
                from: From::Map,
            }),
            T::Neck(i) => {
                let h = d.harmony?;
                let r = h.routes.get(d.mood)?;
                let c = r.chords.get(i)?;
                Some(Src::Chords {
                    steps: vec![Step {
                        id: 0,
                        chord: c.chord,
                        beats: d.rhythm.round().clamp(1.0, 32.0) as u8,
                        tk: c.tk,
                        func: c.func,
                        label: MOODS.get(d.mood).map_or("", |m| m.name).to_string(),
                        after: Some(r.key),
                        hint: None,
                    }],
                    from: From::Map,
                })
            }
            T::Played(u) => {
                let pick = |id: u32| {
                    if self.zone == Some(Zone::Played) && self.sel.contains(&u) {
                        self.sel.contains(&id)
                    } else {
                        id == u
                    }
                };
                let ps: Vec<&cp_harmony::Played> =
                    d.board.played.iter().filter(|p| pick(p.id)).collect();
                Some(Src::Chords {
                    steps: ps.iter().map(|p| Step::of_played(p, 4)).collect(),
                    from: From::Played(ps.iter().map(|p| p.id).collect()),
                })
            }
            T::Step(i, u) => {
                let idea = d.board.idea(i)?;
                let pick = |id: u32| {
                    if self.zone == Some(Zone::Idea(i)) && self.sel.contains(&u) {
                        self.sel.contains(&id)
                    } else {
                        id == u
                    }
                };
                let steps: Vec<Step> = idea
                    .steps
                    .iter()
                    .filter(|st| pick(st.id))
                    .cloned()
                    .collect();
                let ids = steps.iter().map(|st| st.id).collect();
                Some(Src::Chords {
                    steps,
                    from: From::Steps { idea: i, ids },
                })
            }
            T::IdeaHead(i) => Some(Src::Idea(i)),
            T::Section(k) => Some(Src::Section(k)),
            _ => None,
        }
    }

    fn chips_of(&self, idea: u32) -> Vec<(R, u32)> {
        self.boxes
            .iter()
            .filter_map(|(r, t)| match t {
                T::Step(i, s) if *i == idea => Some((*r, *s)),
                _ => None,
            })
            .collect()
    }

    fn sections_idx(&self, x: f32) -> usize {
        self.boxes
            .iter()
            .filter(|(r, t)| matches!(t, T::Section(_)) && x > r.x + r.w * 0.5)
            .count()
    }

    fn ideas_idx(&self, x: f32) -> usize {
        self.boxes
            .iter()
            .filter(|(r, t)| matches!(t, T::IdeaHead(_)) && x > r.x + r.w * 0.5)
            .count()
    }

    /// Ou tomberait ce qui se glisse, au point (x, y).
    pub(crate) fn find_drop(&self, d: &Data, src: &Src, x: f32, y: f32) -> Option<Drop> {
        let t = self.target(x, y);
        match src {
            Src::Chords { steps, from } => {
                let moving: &[u32] = match from {
                    From::Steps { ids, .. } => ids,
                    _ => &[],
                };
                let lane_of = |idea: u32| {
                    let chips = self.chips_of(idea);
                    if steps.len() == 1 {
                        for (r, u) in &chips {
                            if r.has(x, y)
                                && x > r.x + r.w * 0.3
                                && x < r.right() - r.w * 0.3
                                && !moving.contains(u)
                            {
                                return Some(Drop::Replace { idea, step: *u });
                            }
                        }
                    }
                    let idx = chips.iter().filter(|(r, _)| x > r.x + r.w * 0.5).count();
                    Some(Drop::Insert { idea, idx })
                };
                match t {
                    Some(T::Step(i, _) | T::StepEdge(i, _) | T::IdeaLane(i)) => lane_of(i),
                    Some(
                        T::IdeaHead(i)
                        | T::IdeaName(i)
                        | T::IdeaPlay(i)
                        | T::IdeaDup(i)
                        | T::IdeaDel(i),
                    ) => Some(Drop::Insert {
                        idea: i,
                        idx: d.board.idea(i).map_or(0, |x| x.steps.len()),
                    }),
                    Some(T::NewIdea | T::Shelf) => Some(Drop::New),
                    Some(T::Section(_) | T::Lane) => Some(Drop::SongNew(self.sections_idx(x))),
                    _ => (matches!(from, From::Steps { .. }) && !self.board_r.has(x, y))
                        .then_some(Drop::Remove),
                }
            }
            Src::Idea(_) => match t {
                Some(T::Section(_) | T::Lane) => Some(Drop::Sec(self.sections_idx(x))),
                Some(
                    T::IdeaHead(_)
                    | T::IdeaName(_)
                    | T::IdeaLane(_)
                    | T::Step(..)
                    | T::StepEdge(..)
                    | T::Shelf
                    | T::NewIdea
                    | T::IdeaPlay(_)
                    | T::IdeaDup(_)
                    | T::IdeaDel(_),
                ) => Some(Drop::Shelf(self.ideas_idx(x))),
                _ => None,
            },
            Src::Section(_) => match t {
                Some(T::Section(_) | T::Lane) => Some(Drop::SecMove(self.sections_idx(x))),
                _ => (!self.song_r.has(x, y)).then_some(Drop::SecRemove),
            },
        }
    }

    /// Ce qu'un depot fait.
    pub(crate) fn drop_acts(
        &mut self,
        d: &Data,
        src: Src,
        drop: Option<Drop>,
        copy: bool,
    ) -> Vec<Act> {
        let Some(drop) = drop else {
            return Vec::new();
        };
        match src {
            Src::Chords { steps, from } => {
                let mv = match &from {
                    From::Steps { idea, ids } if !copy => Some((*idea, ids.clone())),
                    _ => None,
                };
                match (drop, mv) {
                    (Drop::Remove, Some((idea, ids))) => vec![Act::RemoveSteps { idea, ids }],
                    (Drop::Remove, None) => Vec::new(),
                    (Drop::Insert { idea, idx }, Some((from, ids))) => vec![Act::MoveSteps {
                        from,
                        ids,
                        to: idea,
                        idx,
                    }],
                    (Drop::Insert { idea, idx }, None) => vec![Act::Insert { idea, idx, steps }],
                    (Drop::Replace { idea, step }, Some((from, ids))) => {
                        if from == idea && ids.len() == 1 {
                            vec![Act::Swap {
                                idea,
                                a: ids[0],
                                b: step,
                            }]
                        } else {
                            let with = Box::new(
                                steps
                                    .into_iter()
                                    .next()
                                    .unwrap_or_else(|| unreachable_step(d)),
                            );
                            vec![
                                Act::Replace { idea, step, with },
                                Act::RemoveSteps { idea: from, ids },
                            ]
                        }
                    }
                    (Drop::Replace { idea, step }, None) => match steps.into_iter().next() {
                        Some(w) => vec![Act::Replace {
                            idea,
                            step,
                            with: Box::new(w),
                        }],
                        None => Vec::new(),
                    },
                    (Drop::New, mv) => vec![Act::NewIdea {
                        steps,
                        from: mv,
                        song_at: None,
                    }],
                    (Drop::SongNew(k), mv) => vec![Act::NewIdea {
                        steps,
                        from: mv,
                        song_at: Some(k),
                    }],
                    _ => Vec::new(),
                }
            }
            Src::Idea(i) => match drop {
                Drop::Sec(k) => vec![Act::AddSection { idea: i, idx: k }],
                Drop::Shelf(k) => match d.board.ideas.iter().position(|x| x.id == i) {
                    Some(from) if from != k && from + 1 != k => vec![Act::MoveIdea { from, to: k }],
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            },
            Src::Section(i) => match drop {
                Drop::SecMove(k) => {
                    if !copy && (k == i || k == i + 1) {
                        Vec::new()
                    } else {
                        vec![Act::MoveSection {
                            from: i,
                            to: k,
                            copy,
                        }]
                    }
                }
                Drop::SecRemove => vec![Act::RemoveSection(i)],
                _ => Vec::new(),
            },
        }
    }
}

/// Un accord vide (jamais rendu : un glisser porte toujours un accord).
fn unreachable_step(d: &Data) -> Step {
    Step {
        id: 0,
        chord: d.cur,
        beats: 4,
        tk: d.home.tk,
        func: d.home.func,
        label: String::new(),
        after: None,
        hint: None,
    }
}
