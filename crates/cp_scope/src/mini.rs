//! Les petites vues, posees dans une autre fenetre (le transport, la tranche
//! Master de Session) et derriere la courbe d'EQ 3.

use cp_gfx::{Canvas, Color, IRect, rgb};
use cp_ui::Tokens;
use cp_ui::pop::R;

use crate::Source;
use crate::ana::{Ana, Need};
use crate::fft::Fft;
use crate::px::{Trace, solid};
use crate::tone::{NB, hue_of, hz_at};
use crate::vis::{Ink, fade_of};

/// Le cote de la trace du goniometre (px) : elle s'etire a sa place.
const SIDE: i32 = 64;

/// L'etat d'une petite vue d'une image a l'autre (les barres qui retombent,
/// la trace du goniometre).
#[derive(Default)]
pub struct Mini {
    ana: Ana,
    fft: Fft,
    /// La lumiere du goniometre, en blanc : la couleur vient a la pose.
    t: Trace,
}

impl std::fmt::Debug for Mini {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mini").finish_non_exhaustive()
    }
}

impl Mini {
    /// Avance de `dt` secondes ; vrai s'il y a quelque chose a redessiner.
    /// Une analyse de 4096 points et sept cents points de lumiere : une
    /// trentaine de microsecondes, et presque rien au silence.
    pub fn advance(&mut self, src: &Source, dt: f32) -> bool {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let need = Need {
            short: true,
            ..Need::default()
        };
        let first = self.t.w == 0;
        self.t.resize(SIDE, SIDE);
        self.ana.step(0, src, &mut self.fft, need, dt);
        let lit = !self.t.dark();
        if lit {
            self.t.fade(fade_of(dt * 9.0));
        }
        if !self.ana.mute() {
            let n = (self.ana.new as usize).min(src.scaled(1400));
            self.t.tiny(src, n, Color::WHITE, SIDE as f32 * 0.46, 1.0);
        }
        // Le son a repris entre deux images : il en faut une autre.
        let wake = dt <= 0.0 && self.ana.new > 0 && !src.at_rest();
        first || lit || self.ana.moved || wake || !self.t.dark()
    }

    /// Le spectre en barres (une couleur par note, ou `one`).
    pub fn bars(&self, cv: &mut Canvas<'_>, tk: &Tokens, r: R, one: Option<Color>) {
        let hair = tk.scale.floor().max(1.0);
        // Une barre et son ecart font 4 px a 100 %.
        let n = ((r.w / (4.0 * tk.scale)).round() as usize).clamp(8, 96);
        let step = r.w / n as f32;
        let mut p = cv.pixels();
        let (y0, y1) = (r.y.round() as i32, r.bottom().round() as i32);
        for i in 0..n {
            let (a, b) = (i * NB / n, ((i + 1) * NB / n).max(i * NB / n + 1));
            let m = self.ana.bands.b[a..b.min(NB)]
                .iter()
                .copied()
                .fold(-140.0, f32::max);
            let v = ((m + 50.0) / 50.0).clamp(0.03, 1.0) * r.h;
            let c = one.unwrap_or_else(|| hue_of(hz_at((i as f32 + 0.5) / n as f32)));
            let x0 = (r.x + i as f32 * step).round() as i32;
            let x1 = (r.x + (i + 1) as f32 * step - hair).round() as i32;
            let y = ((r.bottom() - v).round() as i32).clamp(y0, y1 - hair as i32);
            let bar = IRect::new(x0, y, (x1 - x0).max(1), y1 - y);
            crate::px::fill(&mut p, bar, solid(c));
        }
    }

    /// Le goniometre.
    pub fn gonio(&self, cv: &mut Canvas<'_>, tk: &Tokens, r: R, c: Color) {
        let ink = Ink::of(tk);
        let z = r.w.min(r.h).round();
        let x = (r.x + (r.w - z) * 0.5).round() as i32;
        let y = (r.y + (r.h - z) * 0.5).round() as i32;
        let at = IRect::new(x, y, z as i32, z as i32);
        if z >= 48.0 * tk.scale {
            // Assez grand pour ses deux axes.
            let h = tk.scale.floor().max(1.0) as i32;
            let mut p = cv.pixels();
            let m = at.w / 2;
            crate::px::fill(&mut p, IRect::new(at.x + m, at.y, h, at.h), solid(ink.grid));
            crate::px::fill(&mut p, IRect::new(at.x, at.y + m, at.w, h), solid(ink.grid));
        }
        // Un peu plus clair que la couleur : quelques points a peine.
        self.t
            .tint(&mut cv.pixels(), at, c.mix(rgb(255, 255, 255), 0.12));
    }

    /// Le spectre pour une courbe d'egaliseur : `n` niveaux en dB, de `f0` a
    /// `f1` Hz sur un axe logarithmique (lisse, avec sa pente d'affichage).
    pub fn curve(&self, f0: f32, f1: f32, out: &mut [f32]) {
        self.ana.bands.curve(f0, f1, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::src::tests::{feed, sine};
    use cp_gfx::{Scratch, Surface};
    use cp_ui::Theme;

    fn lit(s: &Surface, r: R) -> usize {
        let (x0, y0) = (r.x as i32, r.y as i32);
        // Le plus fort des trois tons : une note rouge n'a pas de vert.
        let on = |x: i32, y: i32| (0..3).any(|k| (s.get(x, y) >> (8 * k)) & 255 > 90);
        (y0..y0 + r.h as i32)
            .flat_map(|y| (x0..x0 + r.w as i32).map(move |x| (x, y)))
            .filter(|&(x, y)| on(x, y))
            .count()
    }

    #[test]
    fn a_mini_moves_with_the_sound_then_rests() {
        let sr = 48_000.0;
        let (a, b) = (
            sine(sr, 300.0, 0.6, 0.0, 0.5),
            sine(sr, 700.0, 0.6, 0.0, 0.5),
        );
        let mut s = Source::new();
        let mut m = Mini::default();
        assert!(m.advance(&s, 0.016));
        assert!(!m.advance(&s, 0.016), "rien a montrer, rien a redessiner");
        feed(&mut s, sr, &a, &b);
        assert!(m.advance(&s, 0.0), "du son est arrive");
        // Les barres montent en quelques images.
        for i in 0..12 {
            let k = i * 768..(i + 1) * 768;
            feed(&mut s, sr, &a[k.clone()], &b[k]);
            assert!(m.advance(&s, 0.016));
        }

        let tk = Tokens::of(&Theme::dark(1.0));
        let (bars, gon) = (
            R::new(0.0, 0.0, 236.0, 28.0),
            R::new(240.0, 0.0, 28.0, 28.0),
        );
        let paint = |m: &Mini| {
            let mut s = Surface::new(270, 28);
            let mut k = Scratch::default();
            let mut cv = Canvas::new(&mut s, &mut k);
            m.bars(&mut cv, &tk, bars, None);
            m.gonio(&mut cv, &tk, gon, tk.c.accent);
            s
        };
        let p = paint(&m);
        // La moitie haute : seules les notes jouees y montent.
        let top = R::new(0.0, 0.0, 236.0, 14.0);
        assert!(lit(&p, top) > 40, "{}", lit(&p, top));
        assert!(lit(&p, gon) > 20, "{}", lit(&p, gon));
        // La courbe a ses deux bosses.
        let mut c = [0.0f32; 200];
        m.curve(20.0, 20_000.0, &mut c);
        let at = |hz: f32| c[((hz / 20.0).ln() / 1000f32.ln() * 199.0) as usize];
        assert!(at(300.0) > -20.0 && at(700.0) > -20.0 && at(5000.0) < -60.0);

        // Le silence arrive : tout retombe, puis plus une image.
        let z = vec![0.0f32; 800];
        let mut n = 0;
        loop {
            s.push(sr, &z, &z, crate::Beat::default());
            if !m.advance(&s, 800.0 / 48_000.0) {
                break;
            }
            n += 1;
            assert!(n < 1200, "ne s'arrete pas");
        }
        let p = paint(&m);
        assert_eq!(lit(&p, gon), 0);
        assert_eq!(lit(&p, top), 0);
        // Le son revient : une image a zero seconde suffit a le voir.
        feed(&mut s, sr, &a[..800], &b[..800]);
        assert!(m.advance(&s, 0.0));
    }
}
