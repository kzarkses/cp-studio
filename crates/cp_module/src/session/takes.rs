//! Les prises, du cote de REAPER : les menus In et Rec, le clic du decompte,
//! et ce que l'editeur montre d'une prise sans longueur.
//!
//! LE CLIC sort sur un port a lui, jamais mis dans une piste : il va a la
//! sortie 1/2 de la carte et a rien d'autre. Ni une piste, ni le master, ni
//! une prise (elle ecoute l'entree) ne peut l'attraper. Ses deux sons sont
//! deux petits WAV fabriques une fois, dans les ressources de REAPER.

use cp_harmony::pluck::wav16;
use cp_session::Engine as _;
use cp_sys::ui::MenuItem;
use cp_sys::win::Hwnd;

use super::{Eng, item};
use crate::App;

/// La plus longue prise audio que le moteur garde en memoire
/// (`cp_engine::MAX_CLIP_FRAMES`) : 128 s a 48 kHz, 64 s a 96 kHz. Au-dela,
/// il la refusait a la fin, et la prise etait perdue.
pub(super) const TAKE_MAX: i64 = 64 * 96_000;

const SR: u32 = 48_000;
/// Les longueurs du menu Rec (0 : Free).
const REC: [u32; 7] = [1, 2, 4, 8, 16, 32, 0];
const IN: [u32; 4] = [0, 1, 2, 4];

/// Un clic : une note breve, plus haute et plus forte sur le premier temps.
/// Il part de zero et y revient : aucun choc.
fn tone(accent: bool) -> Vec<f32> {
    let (hz, gain) = if accent {
        (1760.0, 0.5)
    } else {
        (1175.0, 0.32)
    };
    let sr = f64::from(SR);
    let n = (0.045 * sr) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / sr;
            let rise = (t / 0.0006).min(1.0);
            let fall = (-t / 0.008).exp() * (1.0 - i as f64 / n as f64);
            let w = 2.0 * std::f64::consts::PI * hz * t;
            ((w.sin() + 0.25 * (2.0 * w).sin()) * 0.8 * rise * fall * gain) as f32
        })
        .collect()
}

impl Eng<'_> {
    /// Les deux sons du clic, sur le disque (fabriques s'il le faut).
    fn click_files(&mut self) -> Option<[String; 2]> {
        if self.cache.click.is_none() {
            let dir = self
                .r
                .resource_path()?
                .join("Data")
                .join("CP_Studio")
                .join("click");
            std::fs::create_dir_all(&dir).ok()?;
            let make = |name: &str, accent: bool| -> Option<String> {
                let p = dir.join(name);
                let b = wav16(&tone(accent), 1, SR, 1.0);
                if std::fs::read(&p).ok().as_deref() != Some(&b[..]) {
                    std::fs::write(&p, &b).ok()?;
                }
                Some(p.to_string_lossy().into_owned())
            };
            self.cache.click = Some([make("beat.wav", false)?, make("bar.wav", true)?]);
        }
        self.cache.click.clone()
    }

    /// Les sons charges et le port ouvert, avant le premier decompte.
    pub(super) fn click_ready(&mut self) {
        let first = self.cache.click.is_none();
        let Some(files) = self.click_files() else {
            return;
        };
        for f in &files {
            let _ = self.audio_src(f);
        }
        if first {
            let port = self.click_port();
            self.host.audio_route(port, None);
        }
    }

    /// Le dernier port (la Session ne le donne a aucune piste).
    fn click_port(&self) -> u32 {
        self.ports().saturating_sub(1)
    }

    pub(super) fn click_at(&mut self, at: i64, accent: bool) -> Option<u32> {
        let files = self.click_files()?;
        let src = self.audio_src(&files[usize::from(accent)])?.ok()?;
        let port = self.click_port();
        self.voice_play(port, &src, 0, src.frames, false, 1.0, 1.0, at)
    }
}

impl App {
    /// Le decompte est regle : ses sons se chargent d'avance (le premier clic
    /// part 20 ms apres le geste).
    pub(super) fn ses_click_warm(&mut self) {
        let s = &self.ses.ses;
        if s.in_bars > 0 && s.click {
            let mut e = Eng {
                host: self.host,
                r: self.r,
                cache: &mut self.ses.cache,
            };
            e.click_ready();
        }
    }

    pub(super) fn ses_rec_menu(&mut self, x: f32, y: f32) {
        let cur = self.ses.ses.rec_bars;
        let labels: Vec<String> = REC
            .iter()
            .map(|b| match b {
                0 => "Free: until you click again".into(),
                n => cp_sessionview::bars(*n),
            })
            .collect();
        let mut items: Vec<Option<MenuItem<'_>>> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| Some(item(i as u32 + 1, l, cur == REC[i], true)))
            .collect();
        items.insert(REC.len() - 1, None);
        let k = self.ses_menu(x, y, &items);
        if let Some(n) = (k as usize).checked_sub(1).and_then(|i| REC.get(i)) {
            self.ses.ses.rec_bars = *n;
            self.ses.ses.dirty += 1;
        }
    }

    pub(super) fn ses_in_menu(&mut self, x: f32, y: f32) {
        const CLICK: u32 = 90;
        let (cur, click) = (self.ses.ses.in_bars, self.ses.ses.click);
        let labels: Vec<String> = IN
            .iter()
            .map(|b| match b {
                0 => "0: the next bar".into(),
                n => cp_sessionview::bars(*n),
            })
            .collect();
        let mut items: Vec<Option<MenuItem<'_>>> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| Some(item(i as u32 + 1, l, cur == IN[i], true)))
            .collect();
        items.push(None);
        items.push(Some(item(CLICK, "Click", click, true)));
        let k = self.ses_menu(x, y, &items);
        if k == CLICK {
            self.ses.ses.click = !click;
        } else if let Some(n) = (k as usize).checked_sub(1).and_then(|i| IN.get(i)) {
            self.ses.ses.in_bars = *n;
        } else {
            return;
        }
        self.ses.ses.dirty += 1;
        self.ses_click_warm();
    }

    /// Une prise MIDI sans longueur, ouverte dans l'editeur : sa case s'y
    /// allonge en doublant (4, 8, 16... mesures), pour que la tete ne sorte
    /// pas de la vue sans que la vue bouge a chaque mesure.
    pub(super) fn ses_live_len(&mut self) {
        let Some((g, scene)) = self.ses.editing.clone() else {
            return;
        };
        let now = self.host.audio_now();
        let s = &self.ses.ses;
        let Some(col) = s.col_of(&g) else { return };
        let open = |t: &cp_session::Take| t.midi && t.open && t.scene == scene;
        if !s.cols[col].run.rec.as_ref().is_some_and(open) {
            return;
        }
        let Some(l) = s.rec_live(col, now) else {
            return;
        };
        let qpb = s.qpb().max(1e-6);
        let bars = (l.len / qpb).round().max(4.0) as u64;
        let len = bars.next_power_of_two() as f64 * qpb;
        let grew = match self.ed.ed.midi_mut() {
            Some(m) if m.item == format!("cell:{g}:{scene}") && m.qn1 - m.qn0 < len => {
                m.qn1 = m.qn0 + len;
                true
            }
            _ => false,
        };
        if grew {
            self.ed.ed.fit();
            self.ed.ed.mark();
        }
    }

    // --- Space ([`crate::space`])

    pub(crate) fn ses_hwnd(&self) -> Option<Hwnd> {
        self.ses.win.as_ref().map(|w| w.hwnd)
    }

    /// Fenetre fermee, la Session ne bat plus : son projet, ses pistes et
    /// son horloge, relus avant de lancer quelque chose. Jamais ouverte :
    /// rien.
    pub(crate) fn ses_catch_up(&mut self) {
        if self.ses.proj.is_none() {
            return;
        }
        self.ses_project();
        if self.ses.win.is_none() {
            self.ses_refresh_tracks();
        }
        self.ses_clock();
    }

    /// Un geste venu d'ailleurs a change ce qui joue.
    pub(crate) fn ses_touched(&mut self) {
        self.ses.view.mark();
        if self.ses.win.is_some() {
            self.ses_kick();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_clic_part_de_zero_et_y_revient() {
        let (a, b) = (tone(true), tone(false));
        for x in [&a, &b] {
            assert!(x[0].abs() < 1e-3 && x.last().unwrap().abs() < 1e-3);
            let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!((0.1..0.8).contains(&peak), "{peak}");
        }
        let e = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        assert!(e(&a) > e(&b), "le premier temps ressort");
        // 45 ms : fini avant le temps suivant, meme a 300 BPM en croches.
        assert!(a.len() as f64 / f64::from(SR) < 0.1);
    }
}
