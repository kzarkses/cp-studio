//! La Session recoit ce qu'une autre vue porte (le glisser commun,
//! `crate::carry`) : un pattern du sequenceur de la WorkStation devient un
//! clip MIDI dans une case libre. Les notes sont celles qu'un tour du
//! pattern joue, a la loi du JSFX (`cp_fxc::seqclip`).
//!
//! La case : la colonne de la piste du pattern si elle en a une, sinon celle
//! sous la souris ; la scene sous la souris, ou la premiere libre en dessous
//! (`View::landing`). Le menu d'une puce de pattern (« Send to Session ▸ »)
//! passe par [`App::ses_free_slots`] et [`App::ses_put_pattern`].

use cp_fxc::seqclip::{self, Pattern, Take};
use cp_fxc::slots::{FxKind, fx_kind};
use cp_session::{Clip, Note};
use cp_sessionview::Incoming;
use cp_sys::fxc::Tk;

use crate::App;
use crate::carry::Payload;

/// Les curseurs du sequenceur lus ici (0-base) : le canal MIDI, le pattern
/// courant, le masque des patterns definis.
const P_CHAN: usize = 11;
const P_CUR: usize = 219;
const P_MASK: usize = 220;

impl App {
    /// La Session prend cette charge : un pattern, s'il y a une colonne.
    pub(crate) fn ses_takes(&self, p: &Payload) -> bool {
        match p {
            Payload::Pattern { .. } => self.ses.ses.cols.iter().any(|c| !c.held),
            Payload::Plugins(_) => false,
        }
    }

    /// La colonne de la piste d'un pattern, si elle en a une.
    fn ses_home(&self, track: &str) -> Option<usize> {
        self.ses
            .ses
            .col_of(track)
            .filter(|&c| self.ses.ses.cols.get(c).is_some_and(|k| !k.held))
    }

    /// Une charge au-dessus de la Session (point de sa fenetre) : la case ou
    /// elle arriverait s'eclaire, la pastille le dit.
    pub(crate) fn ses_carry_over(&mut self, p: &Payload, x: f32, y: f32) {
        let Payload::Pattern { track, ks, .. } = p else {
            return;
        };
        let what = seqclip::clip_name(ks);
        let th = self.ses_theme();
        let home = self.ses_home(track);
        let cell = self.ses.view.landing(&self.ses.ses, &th, x, y, home);
        let label = match cell {
            Some((c, s)) => {
                let name = self
                    .ses
                    .ses
                    .cols
                    .get(c)
                    .map_or("", |c| c.track.name.as_str());
                format!("{what} \u{2192} {name} \u{00b7} {}", s + 1)
            }
            None => what,
        };
        let inc = Incoming { x, y, label, cell };
        if self.ses.view.incoming.as_ref() != Some(&inc) {
            self.ses.view.incoming = Some(inc);
            self.ses.view.mark();
            self.ses_kick();
        }
    }

    pub(crate) fn ses_carry_leave(&mut self) {
        if self.ses.view.incoming.take().is_some() {
            self.ses.view.mark();
            self.ses_kick();
        }
    }

    /// Le lacher (point de la fenetre) : le pattern devient un clip dans la
    /// case montree. Vrai : la Session l'a pris (meme pour dire non).
    pub(crate) fn ses_carry_drop(&mut self, p: Payload, x: f32, y: f32) -> bool {
        let Payload::Pattern { track, ks, take } = p else {
            return false;
        };
        let th = self.ses_theme();
        let home = self.ses_home(&track);
        match self.ses.view.landing(&self.ses.ses, &th, x, y, home) {
            Some((col, scene)) => match self.ses_put_pattern(&track, &ks, take, col, scene) {
                Ok(m) | Err(m) => self.ses_say(m),
            },
            None => self.ses_say("Drop the pattern on a Session column"),
        }
        self.ses_kick();
        true
    }

    /// La colonne de la piste d'un pattern et ses scenes libres (le menu
    /// « Send to Session ») ; la grille se lit d'abord si la Session n'est
    /// pas ouverte. `None` : la piste n'est pas une colonne.
    pub(crate) fn ses_free_slots(&mut self, track: &str) -> Option<(usize, Vec<usize>)> {
        self.ses_project();
        self.ses_refresh_tracks();
        let col = self.ses_home(track)?;
        let n = self.ses.ses.scenes;
        let free = (0..n)
            .filter(|&s| self.ses.ses.clip(col, s).is_none())
            .collect();
        Some((col, free))
    }

    /// Le pattern `k` du sequenceur de la piste et le canal MIDI ou il
    /// joue : le pattern courant par ses curseurs (ce qui joue a l'instant),
    /// les autres par ses donnees `@serialize` (le bloc `<JS_SER` de la
    /// chaine : une extension ne lit pas la memoire d'un JSFX).
    pub(crate) fn ses_seq_pattern(&self, t: Tk, k: usize) -> Result<(Pattern, u8), String> {
        let r = self.r;
        let fx = (0..r.xc_fx_count(t))
            .find(|&i| fx_kind(&r.xc_fx_name(t, i)) == FxKind::Seq)
            .ok_or("No sequencer on this track")?;
        let raw = |p: usize| r.xc_get_raw(t, fx, p).0;
        let chan = ((raw(P_CHAN) + 0.5).floor() as i32 - 1).clamp(0, 15) as u8;
        let cur = (raw(P_CUR) + 0.5).floor().max(0.0) as usize;
        let bank = || {
            let inner = cp_fxc::chain::chain_lines(&r.xc_chunk(t)?);
            let ser = cp_fxc::chain::js_ser(&inner, &r.xc_fx_guid(t, fx)?)?;
            seqclip::bank_of_ser(&ser)
        };
        if k == cur {
            // Son rythme en coups n'a pas de curseur.
            let p = bank().and_then(|b| b.pats.into_iter().nth(k)?);
            let hits = p.and_then(|p| p.1);
            return Ok((Pattern::from_params(raw).hitting(hits), chan));
        }
        let empty = || format!("Pattern {} is empty", k + 1);
        let mask = raw(P_MASK).max(0.0) as u32;
        if mask & (1 << k) == 0 {
            return Err(empty());
        }
        let bank = bank().ok_or("The sequencer's patterns could not be read")?;
        bank.pats
            .get(k)
            .cloned()
            .flatten()
            .map(|p| (p, chan))
            .ok_or_else(empty)
    }

    /// Des patterns (0-base) du sequenceur de la piste `track` deviennent un
    /// clip MIDI dans la case libre (col, scene) : leurs notes et leur
    /// longueur (`chords_clip`), nomme « Pattern N ». Rend ce qu'il faut dire
    /// (pose ou non) : l'appelant le dit dans sa vue.
    pub(crate) fn ses_put_pattern(
        &mut self,
        track: &str,
        ks: &[u8],
        take: Take,
        col: usize,
        scene: usize,
    ) -> Result<String, String> {
        let r = self.r;
        let out = self.chords_clip(track, ks, take)?;
        if self.ses.ses.cols.get(col).is_none_or(|c| c.held)
            || self.ses.ses.clip(col, scene).is_some()
        {
            return Err("That slot is not free".into());
        }
        // La mesure du projet (la Session ne l'a peut-etre pas encore lue).
        let (_, (num, den), _) = r.measure_at(r.cursor_position());
        let qpb = num.max(1) as f64 * 4.0 / den.max(1) as f64;
        let notes: Vec<Note> = out
            .notes
            .iter()
            .map(|n| Note {
                start: n.start,
                len: n.len,
                pitch: n.pitch,
                vel: n.vel,
                chan: n.chan,
                prob: n.prob,
                mute: false,
            })
            .collect();
        let count = notes.len();
        let id = self.ses.ses.fresh_id();
        let mut c = Clip::midi(id, out.beats / qpb, notes);
        c.name = seqclip::clip_name(ks);
        self.ses.ses.put(col, scene, c);
        self.ses.ses.sel = (col, scene);
        let th = self.ses_theme();
        self.ses.view.reveal(&th, col, scene);
        let name = self
            .ses
            .ses
            .cols
            .get(col)
            .map_or(String::new(), |c| c.track.name.clone());
        // Fenetre fermee, la Session ne bat pas : elle s'enregistre ici.
        if self.ses.win.is_none() {
            self.ses_save_now();
        }
        self.ses.view.mark();
        let to = self.ses_guid(col).unwrap_or_default();
        let hush = if take.chords && self.chords_yield(track, &to) {
            " \u{00b7} CHORDS off here: the clip plays them"
        } else {
            ""
        };
        Ok(format!(
            "{} \u{2192} {name} \u{00b7} scene {} ({count} notes){hush}",
            seqclip::clip_name(ks),
            scene + 1
        ))
    }
}
