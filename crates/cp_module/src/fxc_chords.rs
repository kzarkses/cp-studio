//! CHORDS dans le module (`cp_fxcview::chordpad`, la maquette `ChordsMod`).
//!
//! Le sequenceur de la piste porte les accords et les joue, a l'echantillon ;
//! ici, ce que la fenetre lui dit et ce qu'elle en lit :
//! - LES PADS, dans la case de gmem qu'il tient (`slots::seq::ZONE`) : une
//!   file de huit appuis. gmem ne laisse pas de pas d'annulation, un curseur
//!   si ;
//! - CE QUI SONNE, au meme endroit : l'accord tenu (un pad, une touche), ses
//!   notes, et l'histoire des appuis que REC ecrit dans la suite ;
//! - GLOBAL : une piste du projet partage sa suite, sa tonique et sa gamme.
//!   Une piste qui la suit les MONTRE et les EDITE comme si elles etaient a
//!   elle ([`App::fxc_seq_shared`]) ; tout le reste (sa boucle, comment elle
//!   joue les accords) lui appartient ;
//! - LE RYTHME EN COUPS du pattern courant, au meme endroit : il n'a pas de
//!   curseur (les 256 sont pris). Une demande et son jeton ; un curseur
//!   porte le dernier, pour l'annulation (`slots::seq::RHYTHM`) ;
//! - L'EXPORT : un ou plusieurs patterns deviennent un clip, dans la Session
//!   ou dans l'arrangement, a la loi du JSFX (`cp_fxc::seqclip`).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use cp_fxc::chords::{Chord, Key, Prog, Rhythm};
use cp_fxc::seqclip::{self, Pattern, Rendered, Take, at};
use cp_fxc::slots::{FxKind, seq};
use cp_fxcview::chordpad::{ChordsData, GRIDS, Hear, P};
use cp_fxcview::panels::SEQ;
use cp_fxcview::{Js, chordui};
use cp_sys::fxc::Tk;

use crate::App;

/// Combien de temps on entend un accord de la ligne qu'on choisit, et sa
/// force.
const CELL: Duration = Duration::from_millis(600);
const CELL_FORCE: f64 = 0.8;

/// Les voix qu'il faut a un accord et sa basse ; celles qu'on donne.
const VOICES: usize = 5;
const POLY: usize = 8;

/// Les curseurs que la piste Global partage : la tonique, la gamme, le nombre
/// d'accords et les accords.
const ROOT: usize = 6;
const SCALE: usize = 7;
fn shared() -> impl Iterator<Item = usize> {
    let n = 1 + cp_fxc::chords::MAX;
    [ROOT, SCALE]
        .into_iter()
        .chain((0..n).map(|i| Pattern::param_of(at::CHORDS + 2 + i)))
}

/// La piste Global du projet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Global {
    pub guid: String,
    pub name: String,
}

/// L'etat de CHORDS.
#[derive(Default)]
pub(crate) struct Chords {
    pub global: Option<Global>,
    /// Les pistes qui suivent la piste montree.
    pub followers: Vec<String>,
    /// L'accord tenu, et ce qu'il fait sonner.
    pub held: Option<Chord>,
    pub notes: Vec<u8>,
    /// L'histoire des appuis deja lue : la case, son compte.
    seen: Option<(usize, f64)>,
    /// La case ou un appui de la fenetre sonne encore ; un accord de la ligne
    /// s'y tait seul a cette date.
    down: Option<usize>,
    off_at: Option<Instant>,
    /// Les pistes dont la Source est deja passee en Poly.
    poly: BTreeSet<String>,
    /// Le rythme en coups du pattern courant (aucun : ses seize pas), la
    /// version lue (de quelle case), et le jeton demande tant que le
    /// sequenceur ne l'a pas pris.
    pub rhythm: Option<Rhythm>,
    read: Option<(usize, f64)>,
    pub(crate) asked: Option<(usize, u32, Instant)>,
    /// Le dernier jeton.
    token: u32,
}

impl Chords {
    /// Ce que la vue en montre, pour la piste `guid`.
    pub fn data(&self, guid: &str) -> ChordsData<'_> {
        let other = self.global.as_ref().filter(|g| g.guid != guid);
        ChordsData {
            global: other.map(|g| g.name.as_str()),
            followers: &self.followers,
            held: self.held,
            notes: &self.notes,
            rhythm: self.rhythm.as_ref(),
        }
    }
}

/// Un sequenceur du projet, au recensement.
struct Seat {
    t: Tk,
    fx: usize,
    flags: u32,
    zone: usize,
}

fn flags_of(raw: f64) -> u32 {
    (raw + 0.5).floor().max(0.0) as u32
}

impl App {
    /// Le numero de la case de gmem du sequenceur de la piste montree.
    fn chords_slot(&self) -> Option<usize> {
        let (t, fx) = self.fxc_js(SEQ)?;
        let n = flags_of(self.r.xc_get_raw(t, fx, seq::ZONE).0) as usize;
        (1..1024).contains(&n).then_some(n)
    }

    /// Cette case.
    fn chords_zone(&self) -> Option<usize> {
        self.chords_slot().map(seq::zone)
    }

    /// Un appui dans la file du sequenceur (`f` nulle : on relache).
    fn chords_push(&self, z: usize, v: f64, f: f64) {
        let Some(g) = self.r.xc_gmem(seq::GMEM) else {
            return;
        };
        let c = g.read(z + seq::Z_PADS);
        let k = z + seq::Z_PADS + 2 + 2 * (c as usize & 7);
        g.write(k, v);
        g.write(k + 1, f);
        // Le compte en dernier : le fil audio lit une case finie.
        g.write(z + seq::Z_PADS, c + 1.0);
    }

    /// Ce que le panneau demande d'entendre.
    pub(crate) fn chords_hear(&mut self, h: Hear) {
        if let Some(z) = self.fxc.chords.down.take() {
            self.chords_push(z, seq::BY_PAD, 0.0);
        }
        self.fxc.chords.off_at = None;
        let (v, f) = match h {
            Hear::Off => return,
            Hear::Hold(c) => (c.pack(), 1.0),
            Hear::Cell(i) => {
                self.fxc.chords.off_at = Some(Instant::now() + CELL);
                (-1.0 - f64::from(i), CELL_FORCE)
            }
            Hear::Once(c) => {
                self.fxc.chords.off_at = Some(Instant::now() + CELL);
                (c.pack(), CELL_FORCE)
            }
        };
        let Some(z) = self.chords_zone() else { return };
        self.chords_ready();
        self.chords_push(z, v, f);
        self.fxc.chords.down = Some(z);
    }

    /// UNE PISTE QU'ON JOUE A LA SOURIS. En lecture, REAPER calcule les
    /// effets en avance : ce qu'un clic demande s'entendait 219 ms plus tard
    /// (mesure ; 31 sans l'avance), et REC le croyait au temps suivant. La
    /// piste passe en « Prevent anticipative FX », une fois pour toutes.
    pub(crate) fn fxc_play_live(&self, t: Tk) {
        const FLAGS: &str = "I_PERFFLAGS";
        const NO_AHEAD: i32 = 2;
        let f = self.r.xc_track_value(t, FLAGS) as i32;
        if f & NO_AHEAD == 0 {
            self.r.xc_set_track_value(t, FLAGS, f64::from(f | NO_AHEAD));
        }
    }

    /// La piste joue des accords a la main : ses effets se calculent en
    /// direct, et ceux des pistes qui la suivent.
    ///
    /// Un accord veut aussi plusieurs voix : une Source qui n'en a pas assez
    /// en recoit huit, une fois par piste (la remettre en Mono reste
    /// possible).
    fn chords_ready(&mut self) {
        use cp_source::{MAX_VOICES, p, poly_of};
        if let Some(t) = self.fxc_t() {
            self.fxc_play_live(t);
        }
        if !self.fxc.chords.followers.is_empty() {
            for s in self.chords_seats() {
                if s.flags & seq::PLAYER_FOLLOW != 0 {
                    self.fxc_play_live(s.t);
                }
            }
        }
        let guid = self.fxc.guid.clone();
        if !self.fxc.chords.poly.insert(guid) {
            return;
        }
        let (Some(t), Some(fx)) = (self.fxc_t(), self.fxc_source_fx()) else {
            return;
        };
        if poly_of(self.r.xc_get(t, fx, p::POLY)) < VOICES {
            let v = (POLY - 1) as f64 / (MAX_VOICES - 1) as f64;
            self.r.xc_set(t, fx, p::POLY, v);
            self.fxc_say(format!("Source set to {POLY} voices so it plays chords"));
        }
    }

    /// L'accord de la ligne qu'on ecoute se tait a son heure.
    pub(crate) fn chords_hush(&mut self) {
        let at = self.fxc.chords.off_at;
        if at.is_some_and(|at| Instant::now() >= at) {
            self.chords_hear(Hear::Off);
        }
    }

    /// Une image : ce qui sonne se lit, ce qu'on joue s'ecrit si REC est
    /// allume.
    pub(crate) fn chords_frame(&mut self) {
        self.chords_hush();
        let (Some(z), Some(g)) = (self.chords_zone(), self.r.xc_gmem(seq::GMEM)) else {
            let c = &mut self.fxc.chords;
            (c.held, c.seen) = (None, None);
            c.notes.clear();
            if self.chords_slot().is_none() {
                let c = &mut self.fxc.chords;
                (c.rhythm, c.read, c.asked) = (None, None, None);
            }
            return;
        };
        self.chords_read_rhythm();
        let held = g.read(z + seq::Z_HELD);
        let held = (held > 0.5).then(|| Chord::unpack(held - 1.0));
        let n = if held.is_some() {
            g.read(z + seq::Z_NOTES + 1).clamp(0.0, 8.0) as usize
        } else {
            0
        };
        let notes: Vec<u8> = (0..n)
            .map(|i| g.read(z + seq::Z_NOTES + 2 + i).clamp(0.0, 127.0) as u8)
            .collect();
        let c = &mut self.fxc.chords;
        if c.held != held || c.notes != notes {
            (c.held, c.notes) = (held, notes);
            self.fxc.view.mark();
        }
        // L'histoire : les appuis depuis la derniere image, huit au plus.
        let count = g.read(z + seq::Z_HITS);
        let from = match self.fxc.chords.seen.replace((z, count)) {
            Some((y, n)) if y == z && n <= count => n.max(count - 8.0),
            _ => return,
        };
        if !self.fxc.view.play.rec {
            return;
        }
        for k in from as u64..count as u64 {
            let e = z + seq::Z_HITS + 4 + 4 * (k as usize & 7);
            let (v, at, by, f) = (g.read(e), g.read(e + 1), g.read(e + 2), g.read(e + 3));
            if f <= 0.0 || v < 0.0 || by == seq::BY_CELL {
                continue;
            }
            let at = (at >= 0.0).then_some(at);
            let a = self.fxc.view.play_record(Chord::unpack(v), at);
            let more = self.fxc.view.take_pending();
            for a in a.into_iter().chain(more) {
                self.fxc_act(a);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Le rythme en coups
    // -----------------------------------------------------------------------

    /// Ce que le sequenceur en montre, s'il l'a change. Tant qu'il n'a pas
    /// pris la derniere demande, il montre celui d'avant : on garde le notre
    /// (une seconde au plus, s'il ne tourne pas).
    fn chords_read_rhythm(&mut self) {
        let (Some(n), Some(g)) = (self.chords_slot(), self.r.xc_gmem(seq::GMEM)) else {
            return;
        };
        let z = seq::shown(n);
        let ver = g.read(z);
        let c = &mut self.fxc.chords;
        if c.read == Some((n, ver)) {
            return;
        }
        // Une autre piste : le sien d'abord.
        if c.read.is_none_or(|r| r.0 != n) && c.asked.is_none_or(|a| a.0 != n) {
            c.rhythm = None;
            self.fxc.view.mark();
        }
        if ver < 1.0 || ver as u64 % 2 == 1 {
            return;
        }
        let (token, now) = (
            g.read(z + 1) as u32,
            Rhythm::of_words(|i| g.read(z + 2 + i)),
        );
        if g.read(z) != ver {
            return;
        }
        let c = &mut self.fxc.chords;
        let waits = |a: &(usize, u32, Instant)| {
            a.0 == n && a.1 != token && a.2.elapsed() < Duration::from_secs(1)
        };
        if c.asked.as_ref().is_some_and(waits) {
            return;
        }
        c.asked = None;
        c.read = Some((n, ver));
        if c.rhythm != now {
            c.rhythm = now;
            self.fxc.view.mark();
        }
    }

    /// Le pattern courant du sequenceur `fx` prend ce rythme. `done` : le
    /// curseur le dit, et REAPER en fait un pas d'annulation ; sinon un geste
    /// en cours, par sa case.
    pub(crate) fn chords_write_rhythm(&mut self, t: Tk, fx: usize, h: &Rhythm, done: bool) {
        let r = self.r;
        let Some(g) = r.xc_gmem(seq::GMEM) else {
            return;
        };
        let was = flags_of(r.xc_get_raw(t, fx, seq::RHYTHM).0);
        let c = &mut self.fxc.chords;
        if c.token == 0 {
            // Un projet garde ses jetons : partir d'ailleurs qu'eux.
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            c.token = now.map_or(1, |d| d.as_millis() as u32);
        }
        let mut next = || {
            c.token = c.token % (seq::TOKENS - 1) + 1;
            c.token
        };
        let token = match next() {
            x if x == was => next(),
            x => x,
        };
        let k = seq::ask(token);
        // Une demande a moitie ecrite n'est a personne.
        g.write(k, 0.0);
        for (i, w) in h.words().into_iter().enumerate() {
            g.write(k + 1 + i, w);
        }
        g.write(k, f64::from(token));
        let n = flags_of(r.xc_get_raw(t, fx, seq::ZONE).0) as usize;
        let live = (1..1024).contains(&n).then(|| seq::zone(n) + seq::Z_RHYTHM);
        match live {
            Some(z) if !done => g.write(z, f64::from(token)),
            _ => {
                if let Some(z) = live {
                    g.write(z, 0.0);
                }
                r.xc_set_raw(t, fx, seq::RHYTHM, f64::from(token));
            }
        }
        self.fxc.chords.asked = Some((n, token, Instant::now()));
    }

    /// Le panneau change le rythme.
    pub(crate) fn chords_hits(&mut self, h: Rhythm, done: bool) {
        let Some((t, fx)) = self.fxc_js(SEQ) else {
            return;
        };
        self.chords_write_rhythm(t, fx, &h, done);
        self.fxc.chords.rhythm = Some(h);
        self.fxc.view.mark();
        if done {
            self.fxc_count("chords_hits");
        }
    }

    // -----------------------------------------------------------------------
    // Global
    // -----------------------------------------------------------------------

    /// Les sequenceurs du projet.
    fn chords_seats(&self) -> Vec<Seat> {
        let r = self.r;
        (0..r.xc_track_count())
            .filter_map(|i| {
                let t = r.xc_track_index(i)?;
                let fx = r.xc_fx_find(t, seq::ADD)?;
                Some(Seat {
                    t,
                    fx,
                    flags: flags_of(r.xc_get_raw(t, fx, seq::PLAYER).0),
                    zone: flags_of(r.xc_get_raw(t, fx, seq::ZONE).0) as usize,
                })
            })
            .collect()
    }

    /// LE RECENSEMENT (une fois par seconde, et apres chaque bouton) : la
    /// piste Global, celles qui suivent, et a chacune la case a ecouter. Deux
    /// Global (une piste copiee) : celle d'avant le reste.
    pub(crate) fn chords_scan(&mut self) {
        let r = self.r;
        let seats = self.chords_seats();
        let has = |s: &&Seat, f: u32| s.flags & f != 0;
        let was = self.fxc.chords.global.as_ref().map(|g| g.guid.clone());
        let lead = seats
            .iter()
            .filter(|s| has(s, seq::PLAYER_GLOBAL))
            .min_by_key(|s| r.xc_guid(s.t) != was);
        let global = lead.and_then(|s| {
            Some(Global {
                guid: r.xc_guid(s.t)?,
                name: r.xc_track_name(s.t).0,
            })
        });
        let zone = lead.map_or(-1.0, |s| s.zone as f64);
        let mut names = Vec::new();
        let gmem = r.xc_gmem(seq::GMEM);
        for s in &seats {
            if !has(&s, seq::PLAYER_FOLLOW) || has(&s, seq::PLAYER_GLOBAL) {
                continue;
            }
            if let Some(g) = gmem.filter(|_| (1..1024).contains(&s.zone)) {
                let k = seq::zone(s.zone) + seq::Z_FOLLOW;
                if g.read(k) != zone {
                    g.write(k, zone);
                }
            }
            names.push(r.xc_track_name(s.t).0);
        }
        if global.as_ref().is_none_or(|g| g.guid != self.fxc.guid) {
            names.clear();
        }
        let c = &mut self.fxc.chords;
        if c.global != global || c.followers != names {
            c.global = global;
            c.followers = names;
            if self.fxc.seq.is_some() {
                self.fxc_refresh_js(FxKind::Seq);
            }
            self.fxc.view.mark();
        }
    }

    /// Le sequenceur de la piste Global, quand celle-ci (ses marques) la
    /// suit.
    fn chords_lead(&self, guid: &str, flags: u32) -> Option<(Tk, usize)> {
        if flags & (seq::PLAYER_FOLLOW | seq::PLAYER_GLOBAL) != seq::PLAYER_FOLLOW {
            return None;
        }
        let g = self.fxc.chords.global.as_ref().filter(|g| g.guid != guid)?;
        let t = self.r.xc_track(&g.guid)?;
        Some((t, self.r.xc_fx_find(t, seq::ADD)?))
    }

    /// Une piste qui suit : son sequenceur, tel qu'il joue, porte la suite,
    /// la tonique et la gamme de la piste Global.
    pub(crate) fn fxc_seq_shared(&self, j: &mut Js) {
        if !j.has(seq::PLAYER) {
            return;
        }
        let Some((t, fx)) = self.chords_lead(&self.fxc.guid, flags_of(j.raw[seq::PLAYER])) else {
            return;
        };
        for p in shared() {
            if !j.has(p) {
                continue;
            }
            j.raw[p] = self.r.xc_get_raw(t, fx, p).0;
            j.norm[p] = self.r.xc_get(t, fx, p);
        }
    }

    /// Ou s'ecrit ce curseur du sequenceur : sur la piste Global s'il est
    /// partage et que la piste la suit.
    pub(crate) fn fxc_seq_home(&self, p: usize) -> Option<(Tk, usize)> {
        let (t, fx) = self.fxc_js(SEQ)?;
        if shared().any(|s| s == p) {
            let own = flags_of(self.r.xc_get_raw(t, fx, seq::PLAYER).0);
            if let Some(g) = self.chords_lead(&self.fxc.guid, own) {
                return Some(g);
            }
        }
        Some((t, fx))
    }

    /// Un bouton du panneau.
    pub(crate) fn chords_click(&mut self, c: P) {
        if c == P::Start {
            self.fxc_seq_add();
            if let Some((t, fx)) = self.fxc_js(SEQ) {
                // Sa boucle attend : on vient jouer des accords.
                self.r.xc_set_raw(t, fx, 0, 0.0);
                self.chords_flags(t, fx, |f| f | seq::PLAYER_ON);
                self.chords_ready();
            }
            self.fxc_read_values(true);
            self.chords_scan();
            return;
        }
        let Some((t, fx)) = self.fxc_js(SEQ) else {
            return;
        };
        let r = self.r;
        match c {
            P::On => {
                let on = self.chords_flags(t, fx, |f| f ^ seq::PLAYER_ON);
                if on & seq::PLAYER_ON != 0 {
                    self.chords_ready();
                }
            }
            P::Col(i) => {
                self.chords_flags(t, fx, |f| {
                    f & !(seq::PLAYER_COL << 3) | (u32::from(i) & seq::PLAYER_COL) << 3
                });
            }
            P::RollHits => {
                let len = self.fxc.view.rhythm_len();
                let grid = GRIDS[usize::from(self.fxc.view.play.grid.min(4))];
                let rng = &mut self.fxc.rng;
                let h = Rhythm::rolled(len, grid, || rng.f());
                self.chords_hits(h, true);
                return;
            }
            P::Global => {
                r.undo_begin();
                let on =
                    self.chords_flags(t, fx, |f| (f ^ seq::PLAYER_GLOBAL) & !seq::PLAYER_FOLLOW);
                if on & seq::PLAYER_GLOBAL != 0 {
                    // Une seule par projet.
                    for s in self.chords_seats().iter().filter(|s| s.t != t) {
                        if s.flags & seq::PLAYER_GLOBAL != 0 {
                            self.chords_flags(s.t, s.fx, |f| f & !seq::PLAYER_GLOBAL);
                        }
                    }
                    self.fxc_say("Other tracks can follow these chords");
                }
                r.undo_end("WorkStation: Global chords", -1);
            }
            P::From(global) => {
                r.undo_begin();
                self.chords_flags(t, fx, |f| {
                    f & !(seq::PLAYER_FOLLOW | seq::PLAYER_GLOBAL)
                        | if global { seq::PLAYER_FOLLOW } else { 0 }
                });
                // Suivre, c'est pour la boucle aussi : sa ligne s'allume.
                if global {
                    let p = Pattern::param_of(at::CHORDS);
                    let v = flags_of(r.xc_get_raw(t, fx, p).0);
                    r.xc_set_raw(t, fx, p, f64::from(v | 1));
                }
                r.undo_end("WorkStation: chords from", -1);
            }
            _ => return,
        }
        self.chords_scan();
        self.fxc_refresh_js(FxKind::Seq);
        self.fxc_count("chords_click");
    }

    /// Les marques d'une piste changent ; rend les neuves.
    fn chords_flags(&self, t: Tk, fx: usize, f: impl Fn(u32) -> u32) -> u32 {
        let was = flags_of(self.r.xc_get_raw(t, fx, seq::PLAYER).0);
        let now = f(was);
        if now != was {
            self.r.xc_set_raw(t, fx, seq::PLAYER, f64::from(now));
        }
        now
    }

    /// Un preset apporte ses accords, jamais son role dans le projet : Global
    /// et « suivre » restent ceux de la piste. Rend ses marques d'avant.
    pub(crate) fn chords_role(&self, t: Tk) -> u32 {
        let r = self.r;
        r.xc_fx_find(t, seq::ADD).map_or(0, |fx| {
            flags_of(r.xc_get_raw(t, fx, seq::PLAYER).0) & (seq::PLAYER_GLOBAL | seq::PLAYER_FOLLOW)
        })
    }

    pub(crate) fn chords_keep_role(&self, t: Tk, role: u32) {
        if let Some(fx) = self.r.xc_fx_find(t, seq::ADD) {
            self.chords_flags(t, fx, |f| {
                f & !(seq::PLAYER_GLOBAL | seq::PLAYER_FOLLOW) | role
            });
        }
    }

    // -----------------------------------------------------------------------
    // La suite
    // -----------------------------------------------------------------------

    /// La suite d'accords du pattern courant (la ligne CHORDS) : ce qui
    /// change s'ecrit, REAPER en fait un pas d'annulation.
    pub(crate) fn fxc_chords_put(&mut self, p: &Prog) {
        let Some(own) = self.fxc_js(SEQ) else { return };
        let list = self
            .fxc_seq_home(Pattern::param_of(at::CHORDS + 2))
            .unwrap_or(own);
        let r = self.r;
        let Some(j) = self.fxc.seq.as_mut().filter(|j| chordui::has_chords(j)) else {
            return;
        };
        for (i, v) in p.values().into_iter().enumerate() {
            let s = Pattern::param_of(at::CHORDS + i);
            // Allumee, sa loi, ses mains : a la piste.
            let (t, fx) = if i < 2 { own } else { list };
            if (j.raw[s] - v).abs() > 0.5 {
                r.xc_set_raw(t, fx, s, v);
                j.raw[s] = v;
            }
        }
        self.fxc.view.mark();
    }

    /// Le de de la ligne : d'autres accords de la gamme, leurs durees
    /// restent.
    pub(crate) fn fxc_chords_roll(&mut self) {
        let Some(j) = self.fxc.seq.as_ref() else {
            return;
        };
        let (key, mut p) = (chordui::key_of(j), chordui::prog_of(j));
        let rng = &mut self.fxc.rng;
        p.list = cp_fxc::chords::rolled(&key, &p.list, || rng.f());
        p.on = true;
        self.fxc_chords_put(&p);
        self.fxc_count("seq_chords_roll");
    }

    /// La tonique ou la gamme vient de changer : un accord altere garde son
    /// ecart a la tonique.
    pub(crate) fn fxc_chords_rekey(&mut self, was: &Key) {
        let Some(j) = self.fxc.seq.as_ref() else {
            return;
        };
        let (now, mut p) = (chordui::key_of(j), chordui::prog_of(j));
        if now != *was {
            p.list = cp_fxc::chords::rekey(&p.list, was, &now);
            self.fxc_chords_put(&p);
        }
    }

    /// La boucle, telle qu'elle est ecrite, dans CP Harmony.
    pub(crate) fn fxc_chords_open(&mut self) {
        if let Some(j) = self.fxc.seq.as_ref() {
            let mel = seqclip::melody(&chordui::pattern_of(j));
            self.hmy_take_melody(mel);
        }
    }

    // -----------------------------------------------------------------------
    // L'export
    // -----------------------------------------------------------------------

    /// LE CLIP de ces patterns (0-base), bout a bout, tel que la piste les
    /// joue : sous les accords de la piste Global si elle la suit.
    pub(crate) fn chords_clip(
        &self,
        track: &str,
        ks: &[u8],
        take: Take,
    ) -> Result<Rendered, String> {
        let r = self.r;
        let t = r
            .xc_track(track)
            .ok_or_else(|| "The pattern's track is gone".to_string())?;
        let lead = self
            .chords_role_of(t)
            .and_then(|f| self.chords_lead(track, f))
            .map(|(t, fx)| Pattern::from_params(|p| r.xc_get_raw(t, fx, p).0));
        let (_, _, bpm) = r.measure_at(r.cursor_position());
        let mut parts = Vec::new();
        for &k in ks {
            let (mut p, chan) = self.ses_seq_pattern(t, usize::from(k))?;
            if let Some(g) = &lead {
                p = p.under(g);
            }
            parts.push(seqclip::clip(&p, chan, take, bpm));
        }
        let out = seqclip::join(parts);
        if out.notes.is_empty() {
            let what = if take.looped { "notes" } else { "chords" };
            return Err(format!("{} has no {what}", seqclip::clip_name(ks)));
        }
        Ok(out)
    }

    fn chords_role_of(&self, t: Tk) -> Option<u32> {
        let fx = self.r.xc_fx_find(t, seq::ADD)?;
        Some(flags_of(self.r.xc_get_raw(t, fx, seq::PLAYER).0))
    }

    /// Un clip d'accords arrive sur la piste qui les joue : ses accords se
    /// taisent (ses notes en declencheraient d'autres). Vrai s'ils
    /// jouaient.
    pub(crate) fn chords_yield(&mut self, from: &str, to: &str) -> bool {
        if from != to {
            return false;
        }
        let r = self.r;
        let Some(t) = r.xc_track(to) else {
            return false;
        };
        let Some(fx) = r.xc_fx_find(t, seq::ADD) else {
            return false;
        };
        let was = flags_of(r.xc_get_raw(t, fx, seq::PLAYER).0);
        if was & seq::PLAYER_ON == 0 {
            return false;
        }
        self.chords_flags(t, fx, |f| f & !seq::PLAYER_ON);
        if to == self.fxc.guid {
            self.fxc_refresh_js(FxKind::Seq);
        }
        true
    }

    /// Un clip lache dans l'arrangement : un item MIDI sur la piste visee, a
    /// la mesure la plus proche (Maj : la ou l'on est). `None` : pas
    /// l'arrangement.
    pub(crate) fn chords_drop(&mut self, ks: &[u8], take: Take, free: bool) -> Option<()> {
        let r = self.r;
        let track = r.track_under_mouse()?;
        let pos = r
            .position_under_mouse()
            .unwrap_or_else(|| r.cursor_position());
        let q = r.time_to_qn(pos);
        let q = if free { q } else { self.nearest_bar(q) };
        self.chords_insert(ks, take, &track, q);
        Some(())
    }

    /// Le debut de mesure le plus proche (noires).
    fn nearest_bar(&self, q: f64) -> f64 {
        let r = self.r;
        let (a, (num, den), _) = r.measure_at(r.qn_to_time(q));
        let len = f64::from(num) * 4.0 / f64::from(den);
        if q - a > len / 2.0 { a + len } else { a }
    }

    /// Le clip devient un item MIDI de la piste `track`, a `q0` (noires).
    /// Rend l'item.
    pub(crate) fn chords_insert(
        &mut self,
        ks: &[u8],
        take: Take,
        track: &str,
        q0: f64,
    ) -> Option<String> {
        let from = self.fxc.guid.clone();
        let out = match self.chords_clip(&from, ks, take) {
            Ok(o) => o,
            Err(m) => {
                self.fxc_say(m);
                return None;
            }
        };
        let r = self.r;
        let name = seqclip::clip_name(ks);
        r.undo_begin();
        let (t0, t1) = (r.qn_to_time(q0), r.qn_to_time(q0 + out.beats));
        let item = r.create_midi_item_on(track, &name, t0, t1);
        let ok = item.as_ref().is_some_and(|item| {
            let ns: Vec<cp_sys::items::EdNote> = out
                .notes
                .iter()
                .filter(|n| n.start < out.beats && n.prob > 0)
                .map(|n| cp_sys::items::EdNote {
                    qn0: q0 + n.start,
                    qn1: q0 + (n.start + n.len).min(out.beats),
                    pitch: i32::from(n.pitch),
                    chan: i32::from(n.chan),
                    vel: i32::from(n.vel),
                    sel: false,
                    mute: false,
                })
                .collect();
            r.set_ed_notes(item, &ns, None, "")
        });
        let hush = ok && take.chords && self.chords_yield(&from, track);
        r.undo_end("WorkStation: pattern to the arrangement", -1);
        r.refresh_arrange();
        self.fxc_say(match (ok, hush) {
            (false, _) => "The clip could not be placed".to_string(),
            (_, true) => format!("{name} placed \u{00b7} CHORDS off here: the clip plays them"),
            _ => format!("{name} placed"),
        });
        self.fxc_count("chords_insert");
        item
    }
}
