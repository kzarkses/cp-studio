//! Faire entendre une note par sa piste : un clic sur un pad du Sampler, sur
//! une touche de l'editeur.
//!
//! La note part d'un apercu de PISTE, donc par ses effets et son instrument.
//! Sa source est a nous ([`NotePort`]) et non un petit fichier MIDI : arreter
//! l'apercu d'un fichier n'envoie AUCUN relacher (mesure dans REAPER 7.75), et
//! un synthe ou un sequenceur de la meme piste gardait la note a jamais.
//!
//! - Une note posee est toujours relachee, meme si une autre la remplace.
//! - Un clic plus court qu'un bloc sonne quand meme ([`MIN_S`]).
//! - L'apercu ne s'arrete qu'une fois le relacher parti ([`Audition::tick`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::audio::{Preview, device_srate};
use crate::pcm::{Block, PortRender, PortSource};
use crate::reaper::Reaper;

/// Une note dure au moins cela (s).
const MIN_S: f64 = 0.05;
/// Sans fil audio (la carte fermee), on n'attend pas le relacher plus.
const LATE: Duration = Duration::from_millis(500);

/// La touche est enfoncee.
const HELD: u32 = 1 << 31;
/// Le message : canal, note, velocite. Au-dessus, le numero du geste.
const MSG: u32 = (1 << 18) - 1;
const NOTE: u32 = !HELD;

/// Ce que le fil principal veut entendre, ce que le fil audio a envoye.
#[derive(Default)]
struct NotePort {
    want: AtomicU32,
    /// La note envoyee ([`HELD`] : pas encore relachee) et son age (frames).
    sent: AtomicU32,
    age: AtomicU32,
    srate: f64,
}

impl NotePort {
    fn press(&self, chan: i32, pitch: i32, vel: i32) {
        let n = (self.want.load(Relaxed) & NOTE) >> 18;
        // Jamais zero : zero dit « rien n'a ete demande ».
        let n = if n >= 0x1FFF { 1 } else { n + 1 };
        let m = (chan.clamp(0, 15) as u32) << 14
            | (pitch.clamp(0, 127) as u32) << 7
            | vel.clamp(1, 127) as u32;
        self.want.store(HELD | n << 18 | m, Relaxed);
    }

    fn release(&self) {
        self.want.fetch_and(!HELD, Relaxed);
    }

    /// Tout est relache, et l'effet l'a recu.
    fn quiet(&self) -> bool {
        let w = self.want.load(Relaxed);
        w & HELD == 0 && w == self.sent.load(Relaxed)
    }

    /// Un bloc de `frames` : ce qui part, au debut du bloc.
    fn step(&self, frames: usize, srate: f64, mut out: impl FnMut(&[u8])) {
        let want = self.want.load(Relaxed);
        let sent = self.sent.load(Relaxed);
        let bytes = |st: u8, n: u32, v: u32| {
            let n = n & MSG;
            [st | (n >> 14) as u8, (n >> 7 & 127) as u8, v as u8]
        };
        let age = self.age.load(Relaxed);
        let new = want & NOTE != sent & NOTE;
        let ripe = want & HELD == 0 && f64::from(age) >= MIN_S * srate;
        if sent & HELD != 0 && (new || ripe) {
            out(&bytes(0x80, sent, 0));
            self.sent.store(sent & NOTE, Relaxed);
        }
        if new {
            out(&bytes(0x90, want, want & 127));
            self.sent.store(want | HELD, Relaxed);
            self.age.store(frames as u32, Relaxed);
        } else {
            self.age.store(age.saturating_add(frames as u32), Relaxed);
        }
    }
}

struct Render(Arc<NotePort>);

impl PortRender for Render {
    fn render(&self, b: &mut Block<'_>) {
        b.out.fill(0.0);
        let srate = if b.srate > 1.0 { b.srate } else { self.0.srate };
        if let Some(m) = &mut b.midi {
            self.0.step(b.frames, srate, |msg| {
                m.add(0, msg);
            });
        }
    }

    fn sample_rate(&self) -> f64 {
        self.0.srate
    }
}

struct Voice {
    port: Arc<NotePort>,
    preview: Preview,
    /// Relachee depuis.
    off: Option<Instant>,
}

impl Voice {
    fn release(&mut self) {
        if self.off.is_none() {
            self.port.release();
            self.off = Some(Instant::now());
        }
    }

    fn done(&self) -> bool {
        self.off
            .is_some_and(|t| self.port.quiet() || t.elapsed() > LATE)
    }
}

/// L'ecoute d'une note a la fois.
#[derive(Default)]
pub struct Audition {
    voices: Vec<Voice>,
}

impl Audition {
    /// Fait sonner `pitch` sur la piste `track` (GUID), jusqu'a
    /// [`Audition::stop`]. Rend faux si REAPER refuse.
    pub fn start(&mut self, r: &Reaper, track: &str, pitch: i32, chan: i32, vel: i32) -> bool {
        self.tick();
        let mine = |v: &Voice| v.preview.routed() == Some(track) && v.preview.track_alive(r);
        for v in self.voices.iter_mut().filter(|v| !mine(v)) {
            v.release();
        }
        if let Some(v) = self.voices.iter_mut().find(|v| mine(v)) {
            v.port.press(chan, pitch, vel);
            v.off = None;
            return true;
        }
        let port = Arc::new(NotePort {
            srate: device_srate(r).unwrap_or(48000.0),
            ..NotePort::default()
        });
        port.press(chan, pitch, vel);
        let mut preview = Preview::new(r, PortSource::new(Box::new(Render(port.clone()))));
        if !preview.play_track(r, track) {
            return false;
        }
        self.voices.push(Voice {
            port,
            preview,
            off: None,
        });
        true
    }

    /// Relache la note.
    pub fn stop(&mut self) {
        for v in &mut self.voices {
            v.release();
        }
    }

    /// Au battement : les apercus dont le relacher est parti s'en vont.
    pub fn tick(&mut self) {
        self.voices.retain(|v| !v.done());
    }
}

impl Drop for Audition {
    /// Le module s'en va : le relacher part d'abord.
    fn drop(&mut self) {
        self.stop();
        let t = Instant::now();
        while !self.voices.is_empty() && t.elapsed() < LATE / 2 {
            std::thread::sleep(Duration::from_millis(2));
            self.tick();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Des blocs de 256 a 48 kHz : ce qui part a chacun.
    fn run(p: &NotePort, blocks: usize) -> Vec<(usize, [u8; 3])> {
        let mut out = Vec::new();
        for k in 0..blocks {
            p.step(256, 48000.0, |m| out.push((k, [m[0], m[1], m[2]])));
        }
        out
    }

    #[test]
    fn un_clic_plus_court_qu_un_bloc_sonne_et_se_relache() {
        let p = NotePort::default();
        assert!(run(&p, 4).is_empty() && p.quiet());
        p.press(0, 36, 110);
        p.release();
        assert!(!p.quiet());
        // Cinquante millisecondes : dix blocs de 256.
        assert_eq!(run(&p, 40), [(0, [0x90, 36, 110]), (10, [0x80, 36, 0])]);
        assert!(p.quiet());
        assert!(run(&p, 40).is_empty());
    }

    #[test]
    fn une_note_tenue_attend_son_relacher() {
        let p = NotePort::default();
        p.press(9, 40, 100);
        assert_eq!(run(&p, 100), [(0, [0x99, 40, 100])]);
        assert!(!p.quiet());
        p.release();
        assert_eq!(run(&p, 5), [(0, [0x89, 40, 0])]);
        assert!(p.quiet());
    }

    /// Des clics en rafale, sans un bloc entre eux ou presque : autant de
    /// relachers que de notes, et la meme note rejouee repart.
    #[test]
    fn une_rafale_ne_laisse_rien_tenu() {
        let p = NotePort::default();
        let mut on = 0i32;
        let mut notes = 0;
        for k in 0..20_000 {
            p.press(0, if k % 3 == 0 { 38 } else { 36 }, 110);
            if k % 5 != 0 {
                p.release();
            }
            for (_, m) in run(&p, k % 4) {
                let d = if m[0] == 0x90 { 1 } else { -1 };
                on += d;
                notes += (d > 0) as i32;
                assert!((0..=1).contains(&on));
            }
        }
        p.release();
        for (_, m) in run(&p, 40) {
            on += if m[0] == 0x90 { 1 } else { -1 };
        }
        assert!(on == 0 && notes > 10_000 && p.quiet());
    }
}
