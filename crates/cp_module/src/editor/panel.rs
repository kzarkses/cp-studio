//! Le panneau de l'editeur, cote module : la case ouverte s'ecrit d'un bloc
//! dans la Session ([`App::ed_cell_put`]), la vue la relit telle qu'elle y
//! est, et les demandes de la vue (un nom, une couleur, une liste...) ouvrent
//! nos popovers.
//!
//! Une seule regle : ce que la vue tient d'une case est ecrit en entier, et
//! seul ce qui differe de ce qu'elle MONTRAIT change le clip. Un geste qui ne
//! bouge rien n'est jamais un pas.

use super::*;
use cp_editview::{CellInfo, Choice, Pick};
use cp_session::{PALETTE, TempoMode, TempoWhy, color_id};
use cp_sessionview::Paint;

/// Comment le fichier d'une case audio s'etale dans la vue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span {
    /// Les noires d'une seconde du fichier (a la vitesse de la case), et
    /// d'une seconde entendue.
    pub file: f64,
    pub heard: f64,
    /// La longueur du fichier (s).
    pub total: f64,
}

/// Le fichier d'une case audio ouverte, dans le moteur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CellSrc {
    pub clip: u32,
    pub srate: f64,
    pub span: Span,
}

/// Le nom qu'une case montre.
pub(super) fn cell_name(clip: &SClip, scene: usize) -> String {
    if clip.name.is_empty() {
        format!("Clip {}", scene + 1)
    } else {
        clip.name.clone()
    }
}

/// Une case MIDI telle que la vue la montre.
pub(super) fn midi_of(clip: &SClip, key: String, name: String, qpb: f64) -> Midi {
    let mut roll = Roll::from_notes(clip.notes().iter().map(|n| {
        (
            n.start,
            n.len.max(1e-3),
            n.pitch as i32,
            n.chan as i32,
            n.vel as i32,
            false,
            n.mute,
        )
    }));
    roll.scale = clip.scale;
    // Les numeros de la vue suivent l'ordre lu (1, 2, ...) : la probabilite
    // de chaque note y est rangee.
    let probs = clip
        .notes()
        .iter()
        .enumerate()
        .filter(|(_, n)| n.prob < 100)
        .map(|(i, n)| (i as u64 + 1, n.prob))
        .collect();
    let expr = Expr::new(&roll.notes, &[]);
    Midi {
        roll,
        name,
        item: key,
        qn0: 0.0,
        qn1: clip.len_beats(qpb),
        expr,
        cell: true,
        probs,
        loop_a: clip.loop_a,
        loop_b: clip.loop_b,
        feel: clip.feel,
    }
}

/// Une case audio telle que la vue la montre (sans ses cretes). `bpm` : le
/// tempo de sa source, declare ou trouve.
fn audio_shown(clip: &SClip, key: &str, name: String, s: Span, bpm: Option<f64>) -> Audio {
    let Kind::Audio(a) = &clip.kind else {
        return Audio::default();
    };
    let end = if a.len > 0.0 {
        (a.offs + a.len).min(s.total)
    } else {
        s.total
    };
    Audio {
        name,
        item: key.to_string(),
        qn0: a.offs * s.file,
        qn1: end * s.file,
        gain_db: db_of(a.gain),
        fade_in: a.fade_in * s.heard,
        fade_out: a.fade_out * s.heard,
        pitch: a.pitch,
        rate: 1.0,
        reverse: a.reverse,
        pan: a.pan,
        xfade: a.xfade * s.file,
        env: a.env,
        peaks: Vec::new(),
        pk: (0.0, 0.0, 0),
        cell: Some(Cell {
            src_qn: s.total * s.file,
            looped: a.looped,
            tempo: match a.tempo {
                TempoMode::Repitch => 0,
                TempoMode::Stretch => 1,
                TempoMode::None => 2,
            },
            src_bpm: bpm,
            bpm_set: a.src_bpm.is_some(),
        }),
    }
}

/// Ce que la vue a change d'une case audio (`was` : ce qu'elle montrait),
/// ecrit dans le clip. Une region neuve : sa passe se recalcule.
fn audio_written(v: &Audio, was: &Audio, c: &mut SClip, s: Span) {
    let Kind::Audio(a) = &mut c.kind else { return };
    let ne = |x: f64, y: f64| (x - y).abs() > 1e-9;
    let (file, heard) = (s.file.max(1e-9), s.heard.max(1e-9));
    if ne(v.qn0, was.qn0) || ne(v.qn1, was.qn1) {
        a.offs = (v.qn0 / file).max(0.0);
        a.len = ((v.qn1 - v.qn0) / file).max(0.001);
        c.bars = 0.0;
    }
    if v.gain_db != was.gain_db {
        a.gain = vol_of(v.gain_db);
    }
    if ne(v.fade_in, was.fade_in) {
        a.fade_in = (v.fade_in / heard).max(0.0);
    }
    if ne(v.fade_out, was.fade_out) {
        a.fade_out = (v.fade_out / heard).max(0.0);
    }
    if ne(v.xfade, was.xfade) {
        a.xfade = (v.xfade / file).max(0.0);
    }
    if ne(v.pitch, was.pitch) {
        a.pitch = v.pitch;
    }
    if ne(v.pan, was.pan) {
        a.pan = v.pan.clamp(-1.0, 1.0);
    }
    a.reverse = v.reverse;
    a.env = v.env;
    if let Some(x) = &v.cell {
        a.looped = x.looped;
    }
}

/// Les notes que tient la vue, telles qu'une case les garde.
fn notes_of(m: &Midi) -> Vec<cp_session::Note> {
    m.roll
        .notes
        .iter()
        .map(|n| cp_session::Note {
            start: n.qn0.max(0.0),
            // (Pas « fin moins debut » : la duree y perdait un bit, et un
            // geste sans effet devenait un pas d'annulation.)
            len: n.len.max(1e-3),
            pitch: n.pitch.clamp(0, 127) as u8,
            vel: n.vel.clamp(1, 127) as u8,
            chan: n.chan.clamp(0, 15) as u8,
            // La probabilite lue ou reglee (une copie : celle de son
            // origine) ; une note neuve : toujours.
            prob: m.prob(n),
            mute: n.mute,
        })
        .collect()
}

/// Ce que la vue tient d'une case MIDI, ecrit dans le clip. `was` : le clip
/// au dernier pas (avant le geste) ; une accolade que la vue n'a pas touchee
/// et qui finissait avec le clip finit avec lui.
fn midi_written(m: &Midi, was: &SClip, c: &mut SClip, qpb: f64) {
    c.kind = Kind::Midi(notes_of(m));
    c.feel = m.feel;
    c.scale = m.roll.scale;
    let len = m.qn1 - m.qn0;
    let old = was.len_beats(qpb);
    if (len - c.len_beats(qpb)).abs() > 1e-9 {
        c.bars = (len / c.qpb(qpb)).max(1.0 / 16.0);
    }
    let len = c.len_beats(qpb);
    let (mut a, mut b) = (m.loop_a, m.loop_b);
    if (a, b) == (was.loop_a, was.loop_b) {
        if (len - old).abs() < 1e-9 {
            (c.loop_a, c.loop_b) = (a, b);
            return;
        }
        if b > a + 1e-9 && b >= old - 1e-9 {
            b = len;
        }
    }
    b = b.min(len);
    let whole = a <= 1e-9 && b >= len - 1e-9;
    if b <= a + 1e-9 || a >= len - 1e-9 || whole {
        (a, b) = (0.0, 0.0);
    }
    (c.loop_a, c.loop_b) = (a, b);
}

/// Les lignes d'une liste de la vue, pour nos popovers (rang + 1).
fn pick_rows(list: &[Choice]) -> Vec<ui::MenuEntry> {
    list.iter()
        .enumerate()
        .map(|(i, c)| match (c.head, c.text.is_empty()) {
            (true, true) => ui::MenuEntry::Sep,
            (true, false) => ui::MenuEntry::Head(c.text.clone()),
            _ => ui::MenuEntry::check(i as u32 + 1, c.text.clone(), c.on),
        })
        .collect()
}

const TAKING: &str = "Recording: the take will replace the clip";

impl App {
    /// La case ouverte : sa piste, sa scene.
    pub(super) fn ed_cell(&self) -> Option<(String, usize)> {
        self.ed.ed.item().and_then(parse_cell)
    }

    /// Le cadenas tient un clip ouvert.
    pub(super) fn ed_locked(&self) -> bool {
        self.ed.ed.lock && self.ed.ed.item().is_some()
    }

    /// Le cadenas refuse d'ouvrir cette case-ci (une autre est tenue).
    pub(super) fn ed_refuses(&self, guid: &str, scene: usize) -> bool {
        self.ed_locked() && self.ed.ed.item() != Some(cell_key(guid, scene).as_str())
    }

    pub(super) fn ed_say(&mut self, t: &str) {
        self.ed.ed.status = t.into();
        self.ed.ed.mark();
    }

    /// Ce qui etait ouvert n'existe plus : la vue se vide, le cadenas
    /// s'ouvre.
    pub(crate) fn ed_gone(&mut self) {
        if self.ed.ed.item().is_some_and(|k| parse_cell(k).is_some()) {
            self.ses.editing = None;
        }
        self.ed.ed.close();
        self.ed.ed.lock = false;
        self.ed.ed.info = None;
        self.ed.cell_src = None;
        self.ed.put = false;
    }

    /// Le clip ouvert n'est plus a sa place : deplace (ou ses scenes
    /// renumerotees), la vue le suit ; efface, elle se vide.
    pub(crate) fn ed_cell_lost(&mut self) {
        let id = self.ed.hist.id();
        let at = self
            .ses
            .ses
            .cells
            .iter()
            .find(|(_, c)| id != 0 && c.id == id)
            .map(|(k, _)| k.clone());
        let Some((g, scene)) = at else {
            self.ed_gone();
            return;
        };
        let key = cell_key(&g, scene);
        if let Some(m) = self.ed.ed.midi_mut() {
            m.item = key;
        } else if let Some(a) = self.ed.ed.audio_mut() {
            a.item = key;
        }
        self.ed_row_names(&g);
        self.ses.editing = Some((g, scene));
        self.ed.ed.mark();
    }

    // -----------------------------------------------------------------------
    // Ecrire
    // -----------------------------------------------------------------------

    /// Un reglage qu'on tire s'ecrit a l'image (la souris bouge jusqu'a mille
    /// fois par seconde).
    pub(super) fn ed_flush(&mut self) {
        if std::mem::take(&mut self.ed.put) {
            if self.ed_cell().is_some() {
                self.ed_cell_put();
            } else {
                self.ed_item_put();
            }
        }
    }

    /// Tout ce que la vue tient de la case ouverte, ecrit dans la Session :
    /// ce qui joue suit tout de suite. Faux si elle ne s'ecrit pas (sa prise
    /// court, son fichier se charge).
    pub(super) fn ed_cell_put(&mut self) -> bool {
        self.ed.put = false;
        let Some((g, scene)) = self.ed_cell() else {
            return false;
        };
        if self.ed_cell_taking(&g, scene) {
            self.ed_say(TAKING);
            return false;
        }
        let Some(now) = self.ed_cell_clip(&g, scene) else {
            return false;
        };
        let mut c = now.clone();
        match &self.ed.ed.clip {
            Clip::Midi(m) if now.is_midi() => {
                let mut was = now.clone();
                if let Some(s) = self.ed.hist.now(now.id) {
                    s.put(&mut was);
                }
                midi_written(m, &was, &mut c, self.ses.ses.qpb());
            }
            Clip::Audio(a) if !now.is_midi() => {
                let Some(cs) = self.ed.cell_src else {
                    return false;
                };
                let was = audio_shown(&now, &a.item, String::new(), cs.span, None);
                audio_written(a, &was, &mut c, cs.span);
            }
            _ => return false,
        }
        if let Some(i) = &self.ed.ed.info {
            (c.phase_lock, c.once) = (i.phase, i.once);
        }
        let state = CellState::of(&c);
        if state != CellState::of(&now) {
            self.ses_set_cell(&g, scene, &state);
        }
        true
    }

    /// La fin d'un geste : la case s'ecrit, en un pas.
    pub(super) fn ed_cell_commit(&mut self) {
        if self.ed_cell_put() {
            if let Some(key) = self.ed.ed.item().map(str::to_string) {
                self.ed_cell_step(&key);
            }
        }
    }

    /// Un reglage de la case qui ne vient pas d'un geste de la vue (son nom,
    /// sa couleur, sa signature...) : un pas, et la vue la relit.
    fn ed_cell_edit(&mut self, f: impl FnOnce(&mut SClip)) {
        self.ed_flush();
        let Some((g, scene)) = self.ed_cell() else {
            return;
        };
        if self.ed_cell_taking(&g, scene) {
            self.ed_say(TAKING);
            return;
        }
        let Some(mut c) = self.ed_cell_clip(&g, scene) else {
            return;
        };
        f(&mut c);
        self.ses_set_cell(&g, scene, &CellState::of(&c));
        self.ed_cell_step(&cell_key(&g, scene));
        self.ed_cell_reread(&g, scene);
    }

    // -----------------------------------------------------------------------
    // Relire
    // -----------------------------------------------------------------------

    /// La vue montre la case telle que la Session la tient, sans bouger.
    pub(super) fn ed_cell_reread(&mut self, g: &str, scene: usize) {
        let Some(c) = self.ed_cell_clip(g, scene) else {
            return;
        };
        match (&c.kind, &self.ed.ed.clip) {
            (Kind::Midi(_), _) => self.ed_cell_view(g, scene, &c, false),
            (Kind::Audio(_), Clip::Audio(_)) => self.ed_cell_sync(),
            // (Une prise MIDI annulee rend l'audio qu'elle avait remplace.)
            (Kind::Audio(_), _) => self.ed_audio_view(g, scene, &c),
        }
        self.ed_info_sync();
    }

    /// La case MIDI ouverte tient deja ces notes : seul le reste (son nom, sa
    /// longueur, sa boucle, son jeu) se relit, la selection reste.
    pub(super) fn ed_cell_same_notes(&mut self, key: &str, clip: &SClip, scene: usize) -> bool {
        let len = clip.len_beats(self.ses.ses.qpb());
        let Some(m) = self.ed.ed.midi_mut().filter(|m| m.item == key) else {
            return false;
        };
        if notes_of(m) != clip.notes() {
            return false;
        }
        m.name = cell_name(clip, scene);
        m.qn1 = m.qn0 + len;
        (m.loop_a, m.loop_b) = (clip.loop_a, clip.loop_b);
        m.feel = clip.feel;
        m.roll.scale = clip.scale;
        self.ed.ed.mark();
        true
    }

    /// La case audio ouverte, relue dans la Session : son fichier (des qu'il
    /// est charge), sa vitesse, tout ce qui s'y regle. Jamais pendant un
    /// geste : il ecrit a l'echelle ou il a commence.
    pub(super) fn ed_cell_sync(&mut self) {
        let Some((g, scene)) = self.ed.ed.audio().and_then(|a| parse_cell(&a.item)) else {
            return;
        };
        if self.ed.cell_src.is_some() && (self.ed.ed.busy() || self.ed.put) {
            return;
        }
        let clip = self.ed_cell_clip(&g, scene);
        let moved = |c: &SClip| c.id != self.ed.hist.id() && self.ed_elsewhere();
        let Some(clip) = clip.filter(|c| !c.is_midi() && !moved(c)) else {
            // La case a ete videe, ou son clip est ailleurs.
            self.ed_cell_lost();
            return;
        };
        let Some(col) = self.ses.ses.col_of(&g) else {
            return;
        };
        // Reglee ailleurs (la Session) : un pas aussi.
        if !self.ed.hist.is_now(clip.id, &clip) {
            self.ed.hist.follow(clip.id, CellState::of(&clip));
        }
        let Some(view) = self.ses_with(|s, e| s.audio_view(e, col, scene)) else {
            return;
        };
        let srate = view.src.srate.max(1.0);
        let cs = CellSrc {
            clip: view.src.clip,
            srate,
            span: Span {
                file: view.qn_per_s,
                heard: self.ses.ses.bpm / 60.0,
                total: view.src.frames as f64 / srate,
            },
        };
        let was = self.ed.cell_src.replace(cs);
        let new_wave =
            was.is_none_or(|c| c.clip != cs.clip || (c.span.file - cs.span.file).abs() > 1e-9);
        let (bpm, why) = cp_session::session::source_tempo(
            &clip,
            &view.src,
            self.ses.ses.qpb(),
            self.ses.ses.bpm,
        );
        let bpm = bpm.filter(|_| why != TempoWhy::Unknown);
        let want = audio_shown(
            &clip,
            &cell_key(&g, scene),
            cell_name(&clip, scene),
            cs.span,
            bpm,
        );
        let Some(au) = self.ed.ed.audio_mut() else {
            return;
        };
        if !new_wave && audio_same(au, &want) {
            return;
        }
        let (peaks, pk) = (std::mem::take(&mut au.peaks), au.pk);
        *au = want;
        if !new_wave {
            (au.peaks, au.pk) = (peaks, pk);
        }
        if was.is_none() {
            self.ed.ed.fit();
        }
        self.ed.ed.mark();
    }

    /// Le clip ouvert est dans une autre case (glisse la-bas).
    pub(super) fn ed_elsewhere(&self) -> bool {
        let id = self.ed.hist.id();
        id != 0 && self.ses.ses.cells.values().any(|c| c.id == id)
    }

    /// Ce que la section Clip montre : le nom, la couleur a l'ecran, les
    /// mesures, la signature, l'entree, « une fois ». Relu a chaque
    /// battement : la Session les change aussi.
    pub(super) fn ed_info_sync(&mut self) {
        if self.ed.ed.busy() || self.ed.put {
            return;
        }
        let want = self
            .ed_cell()
            .map(|(g, scene)| self.ed_cell_info(&g, scene));
        if self.ed.ed.info == want {
            return;
        }
        let sig = |i: &Option<CellInfo>| i.as_ref().and_then(|i| i.sig);
        if want.is_some() && sig(&want) != sig(&self.ed.ed.info) {
            self.ed_cell_time(sig(&want));
        }
        self.ed.ed.info = want;
        self.ed.ed.mark();
    }

    /// La signature et le tempo d'une case : les siens, sinon ceux du projet
    /// au curseur.
    pub(super) fn ed_cell_time(&mut self, own: Option<(u32, u32)>) {
        let r = self.r;
        let (_, sig, bpm) = r.measure_at(r.cursor_position());
        self.ed.ed.sig = own.map_or(sig, |(n, d)| (n as i32, d as i32));
        self.ed.ed.bpm = bpm;
    }

    fn ed_cell_info(&mut self, g: &str, scene: usize) -> CellInfo {
        let ses = &self.ses.ses;
        let col = ses.col_of(g);
        let track = col.and_then(|c| ses.cols[c].track.color);
        let Some(clip) = col.and_then(|c| ses.clip(c, scene)) else {
            // Une prise vient dans une case vide.
            return CellInfo {
                color: track.unwrap_or(PALETTE[0]),
                bars: self.ed.ed.span().map_or(0.0, |(a, b)| b - a) / ses.qpb().max(1e-6),
                ..CellInfo::default()
            };
        };
        let mut i = CellInfo {
            named: clip.name.clone(),
            color: clip.rgb().or(track).unwrap_or(PALETTE[0]),
            bars: clip.bars,
            sig: clip.sig,
            phase: clip.phase_lock,
            once: clip.once,
        };
        // La passe d'une case audio jamais lancee n'est pas encore comptee.
        if i.bars <= 0.0 {
            i.bars = col
                .and_then(|c| self.ses_with(|s, e| s.one_pass(e, c, scene)))
                .map_or(0.0, |p| p.clip.bars);
        }
        i
    }

    // -----------------------------------------------------------------------
    // Les demandes de la vue
    // -----------------------------------------------------------------------

    /// Un menu en arbre : 0 tant que le choix n'est pas fait.
    pub(super) fn ed_tree(&mut self, x: f32, y: f32, e: &[ui::MenuEntry]) -> u32 {
        let id = self.ed.ph.menu(x, y, e);
        if self.ed.ph.pop.is_some() {
            self.ed.ed.mark();
            self.ed_kick();
        }
        id
    }

    /// Une demande du panneau. (Avant une question, rien ne change : le geste
    /// rejoue avec sa reponse, voir `crate::ask`.)
    pub(super) fn ed_panel_act(&mut self, a: Act) {
        match a {
            Act::Pick { what, x, y } => self.ed_pick(what, x, y),
            Act::CellName { x, y } => {
                let Some(c) = self.ed_cell().and_then(|(g, s)| self.ed_cell_clip(&g, s)) else {
                    return;
                };
                let v = self.ed.ph.text("Rename clip", &c.name, x, y);
                if self.ed.ph.pop.is_some() {
                    self.ed.ed.mark();
                    self.ed_kick();
                }
                if let Some(v) = v {
                    self.ed_cell_edit(|c| c.name = v.trim().to_string());
                }
            }
            Act::CellColor { x, y } => {
                let Some((g, scene)) = self.ed_cell() else {
                    return;
                };
                let Some(col) = self.ses.ses.col_of(&g) else {
                    return;
                };
                let e = self.ses_color_rows(Paint::Cell { col, scene });
                let id = self.ed_tree(x, y, &e);
                if let Some(chip) = crate::session::chip_of(id) {
                    self.ed_cell_edit(|c| c.color = chip.map(color_id));
                }
            }
            Act::CellSig { x, y } => {
                let Some(c) = self.ed_cell().and_then(|(g, s)| self.ed_cell_clip(&g, s)) else {
                    return;
                };
                let id = self.ed_tree(x, y, &crate::session::sig_rows(c.sig));
                if let Some(sig) = crate::session::sig_of(id) {
                    self.ed_cell_edit(|c| c.sig = sig);
                }
            }
            Act::CellTempo(t) => self.ed_cell_edit(|c| {
                if let Kind::Audio(a) = &mut c.kind {
                    a.tempo = match t {
                        0 => TempoMode::Repitch,
                        1 => TempoMode::Stretch,
                        _ => TempoMode::None,
                    };
                }
            }),
            Act::CellBpm(b) => self.ed_cell_edit(|c| {
                if let Kind::Audio(a) = &mut c.kind {
                    let b = b.map(|b| b.clamp(20.0, 400.0));
                    if a.src_bpm != b {
                        a.src_bpm = b;
                        // La passe se recalcule.
                        c.bars = 0.0;
                    }
                }
            }),
            Act::PanelKeep => {
                let t = self.ed.ed.panel_text();
                self.ed_keep("ed_panel", &t);
            }
            // (`Act::Lock` : la vue a deja pose `Ed::lock`, on ne fait que le
            // lire.)
            _ => {}
        }
    }

    fn ed_pick(&mut self, what: Pick, x: f32, y: f32) {
        let list = self.ed.ed.pick_list(what);
        let id = self.ed_tree(x, y, &pick_rows(&list));
        let Some(i) = (id as usize).checked_sub(1).filter(|&i| i < list.len()) else {
            return;
        };
        let acts = self.ed.ed.pick(what, i);
        self.ed.ed.mark();
        // Apres ce geste-ci : une question de plus le rejouerait en entier.
        self.ed.after.extend(acts);
        if list[i].stay {
            self.ed.after.push(Act::Pick { what, x, y });
        }
    }

    /// Le gain qui met la crete de la region a 0 dB (une case).
    pub(super) fn ed_cell_normalize(&mut self) {
        let (Some(cs), Some((q0, q1))) =
            (self.ed.cell_src, self.ed.ed.audio().map(|a| (a.qn0, a.qn1)))
        else {
            return;
        };
        const COLS: usize = 4096;
        let per_qn = cs.srate / cs.span.file.max(1e-9);
        let (start, frames) = (q0 * per_qn, (q1 - q0) * per_qn);
        let (mut lo, mut hi) = (vec![0f32; COLS], vec![0f32; COLS]);
        let fpp = (frames / COLS as f64).max(1.0);
        let n = self
            .host
            .audio_peaks(cs.clip, None, start, fpp, &mut lo, &mut hi)
            .min((frames / fpp).ceil() as usize)
            .min(COLS);
        let peak = lo[..n]
            .iter()
            .chain(&hi[..n])
            .fold(0f32, |m, v| m.max(v.abs()));
        if peak <= 1e-6 {
            self.ed_say(if n == 0 { "Still loading" } else { "Silent" });
            return;
        }
        if let Some(a) = self.ed.ed.audio_mut() {
            a.gain_db = (-20.0 * peak.log10()).clamp(-60.0, 24.0);
        }
        self.ed_cell_commit();
        self.ed.ed.mark();
    }
}

/// Deux etats d'une case audio se dessinent pareil (les cretes a part).
fn audio_same(a: &Audio, b: &Audio) -> bool {
    a.name == b.name
        && a.item == b.item
        && (a.qn0, a.qn1, a.gain_db) == (b.qn0, b.qn1, b.gain_db)
        && (a.fade_in, a.fade_out, a.xfade) == (b.fade_in, b.fade_out, b.xfade)
        && (a.pitch, a.pan, a.reverse) == (b.pitch, b.pan, b.reverse)
        && a.env == b.env
        && a.cell == b.cell
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_editview::cp_roll::feel::{Adsr, Feel};
    use cp_session::{Audio as Wave, Note};

    const SPAN: Span = Span {
        file: 2.0,
        heard: 2.0,
        total: 10.0,
    };

    fn note(start: f64, pitch: u8, prob: u8) -> Note {
        Note {
            start,
            len: 0.25,
            pitch,
            vel: 100,
            chan: 0,
            prob,
            mute: false,
        }
    }

    fn view(c: &SClip) -> Midi {
        midi_of(c, "cell:g:0".into(), "x".into(), 4.0)
    }

    /// Ce que la vue ecrit en partant de `was`.
    fn put(m: &Midi, was: &SClip) -> SClip {
        let mut c = was.clone();
        midi_written(m, was, &mut c, 4.0);
        c
    }

    fn wave(f: impl FnOnce(&mut Wave)) -> SClip {
        let mut c = SClip::audio(3, "C:/x/a.wav");
        if let Kind::Audio(a) = &mut c.kind {
            f(a);
        }
        c.bars = 2.0;
        c
    }

    fn waved(c: &SClip) -> &Wave {
        match &c.kind {
            Kind::Audio(a) => a,
            Kind::Midi(_) => panic!(),
        }
    }

    /// La vue de `was`, changee par `f`, ecrite.
    fn wput(was: &SClip, f: impl FnOnce(&mut Audio)) -> SClip {
        let shown = audio_shown(was, "k", String::new(), SPAN, Some(100.0));
        let mut v = shown.clone();
        f(&mut v);
        let mut c = was.clone();
        audio_written(&v, &shown, &mut c, SPAN);
        c
    }

    #[test]
    fn une_case_ouverte_et_reecrite_ne_change_pas() {
        let mut c = SClip::midi(1, 2.0, vec![note(0.0, 60, 40), note(1.0, 64, 0)]);
        c.scale = Some(Scale { root: 2, kind: 3 });
        c.feel.swing = 30.0;
        // Meme une accolade ecrite autrement qu'on ne l'ecrirait.
        for (a, b) in [(0.0, 0.0), (0.0, 8.0), (2.0, 6.0), (4.0, 0.0)] {
            (c.loop_a, c.loop_b) = (a, b);
            assert_eq!(put(&view(&c), &c), c);
        }
        let a = wave(|a| {
            (a.offs, a.gain, a.pan, a.pitch) = (1.1, 0.7, 0.3, -2.0);
            (a.fade_in, a.fade_out, a.xfade) = (0.013, 0.2, 0.01);
            a.env = Some(Adsr {
                a: 0.01,
                d: 0.2,
                s: 0.5,
                r: 0.3,
            });
        });
        assert_eq!(wput(&a, |_| {}), a);
    }

    /// La gamme d'une case se perdait a la relecture, et n'etait pas gardee.
    #[test]
    fn la_gamme_et_feel_reviennent_avec_la_case() {
        let c = SClip::midi(1, 1.0, vec![note(0.0, 61, 100)]);
        let mut m = view(&c);
        m.roll.scale = Some(Scale { root: 0, kind: 1 });
        m.feel.transpose = -3;
        let c = put(&m, &c);
        let kept = SClip::from_cpc1(&c.to_cpc1(), &mut || 1).unwrap();
        let back = view(&kept);
        assert_eq!(back.roll.scale, m.roll.scale);
        assert_eq!(back.feel, m.feel);
    }

    #[test]
    fn une_boucle_qui_finit_avec_le_clip_finit_avec_lui() {
        let mut c = SClip::midi(1, 2.0, vec![note(0.0, 60, 100)]);
        (c.loop_a, c.loop_b) = (4.0, 8.0);
        let mut m = view(&c);
        // Tiree : chaque image part du clip d'avant le geste.
        for (len, want) in [(12.0, (4.0, 12.0)), (3.0, (0.0, 0.0)), (16.0, (4.0, 16.0))] {
            m.qn1 = len;
            let n = put(&m, &c);
            assert_eq!((n.len_beats(4.0), (n.loop_a, n.loop_b)), (len, want));
        }
        // Une accolade au milieu ne bouge pas.
        (c.loop_a, c.loop_b) = (2.0, 6.0);
        let mut m = view(&c);
        m.qn1 = 16.0;
        assert_eq!(put(&m, &c).loop_b, 6.0);
        // Deplacee par la vue : la sienne ; tout le clip : aucune.
        (m.loop_a, m.loop_b) = (8.0, 40.0);
        assert_eq!((put(&m, &c).loop_a, put(&m, &c).loop_b), (8.0, 16.0));
        (m.loop_a, m.loop_b) = (0.0, 16.0);
        assert_eq!((put(&m, &c).loop_a, put(&m, &c).loop_b), (0.0, 0.0));
    }

    /// Un reglage ne reecrit que lui : la region « jusqu'au bout » reste
    /// jusqu'au bout, la passe choisie reste.
    #[test]
    fn un_reglage_audio_ne_touche_que_lui() {
        let was = wave(|a| (a.offs, a.gain) = (1.0, 0.7));
        let c = wput(&was, |v| {
            (v.pan, v.pitch, v.reverse) = (-0.5, 3.5, true);
            (v.fade_in, v.fade_out, v.xfade) = (1.0, 0.5, 0.25);
        });
        let (a, w) = (waved(&c), waved(&was));
        assert_eq!((a.pan, a.pitch, a.reverse), (-0.5, 3.5, true));
        // Deux noires par seconde.
        assert_eq!((a.fade_in, a.fade_out, a.xfade), (0.5, 0.25, 0.125));
        assert_eq!((a.offs, a.len, a.gain, c.bars), (w.offs, 0.0, w.gain, 2.0));
        // Une region neuve : sa passe se recalcule.
        let c = wput(&was, |v| v.qn1 = 10.0);
        assert_eq!((waved(&c).offs, waved(&c).len, c.bars), (1.0, 4.0, 0.0));
    }

    /// Signature, entree, « une fois », nom, couleur, FEEL, gamme : chaque
    /// geste a son pas, par le chemin de l'editeur.
    #[test]
    fn tout_ce_que_le_panneau_regle_s_annule() {
        let mut c = SClip::midi(9, 2.0, vec![note(0.0, 60, 100)]);
        let mut h = CellHist::default();
        h.open(9, CellState::of(&c));
        let mut seen = vec![c.clone()];
        let gestes: [fn(&mut Midi, &mut SClip); 7] = [
            |_, c| c.sig = Some((7, 8)),
            |_, c| c.phase_lock = true,
            |_, c| c.once = true,
            |_, c| c.name = "Bass".into(),
            |_, c| c.color = Some(12),
            |m, _| {
                m.feel = Feel {
                    swing: 40.0,
                    ..m.feel
                }
            },
            |m, _| m.roll.scale = Some(Scale { root: 5, kind: 2 }),
        ];
        for g in gestes {
            let mut m = view(&c);
            let mut n = c.clone();
            g(&mut m, &mut n);
            // (La signature change la longueur : la vue la relit.)
            m.qn1 = n.len_beats(4.0);
            let mut o = n.clone();
            midi_written(&m, &n, &mut o, 4.0);
            CellState::of(&o).put(&mut c);
            h.follow(9, CellState::of(&c));
            assert_ne!(seen.last(), Some(&c), "chaque geste est un pas");
            seen.push(c.clone());
        }
        for want in seen.iter().rev().skip(1) {
            h.undo().unwrap().put(&mut c);
            assert_eq!(c, *want);
        }
        assert!(h.undo().is_none());
    }

    #[test]
    fn une_case_relue_et_reecrite_est_la_meme_au_bit_pres() {
        let notes = (0..64).map(|k| Note {
            len: 0.2 + k as f64 * 0.013,
            ..note(k as f64 * 0.1, 36 + k as u8 % 12, 100)
        });
        let c = SClip::midi(7, 2.0, notes.collect());
        assert_eq!(put(&view(&c), &c), c);
    }

    #[test]
    fn les_listes_de_la_vue_deviennent_nos_menus() {
        let c = |text: &str, head| Choice {
            text: text.into(),
            head,
            ..Choice::default()
        };
        let v = pick_rows(&[c("Show", true), c("A", false), c("", true), c("B", false)]);
        assert_eq!(v[0], ui::MenuEntry::Head("Show".into()));
        assert_eq!(v[2], ui::MenuEntry::Sep);
        // Le rang rendu est celui de la liste, titres compris.
        assert_eq!(ui::MenuEntry::text_of(&v, 4).as_deref(), Some("B"));
        // Les signatures : aller et retour.
        for s in [None, Some((6, 8))] {
            let rows = crate::session::sig_rows(s);
            let on = rows.iter().find_map(|e| match e {
                ui::MenuEntry::Item { id, checked, .. } if *checked => Some(*id),
                _ => None,
            });
            assert_eq!(crate::session::sig_of(on.unwrap()), Some(s));
        }
        assert_eq!(crate::session::sig_of(0), None);
        assert_eq!(crate::session::chip_of(0), None);
    }

    /// Un item dont la vitesse change garde le meme morceau de sa source.
    #[test]
    fn un_item_etire_change_de_longueur() {
        let i = ItemInfo {
            pos: 3.0,
            len: 4.0,
            vol: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            name: String::new(),
            midi: false,
            pitch: 0.0,
            rate: 0.5,
            offs: 1.0,
            pan: 0.0,
            reverse: false,
            track: String::new(),
        };
        assert_eq!(stretched_len(&i, 1.0), 2.0);
        assert_eq!(stretched_len(&i, 0.25), 8.0);
        assert_eq!(stretched_len(&i, 0.5), 4.0);
    }
}
