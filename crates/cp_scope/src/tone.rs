//! L'axe des frequences, les notes, leurs couleurs, les accords : les lois
//! communes a toutes les vues (celles de la maquette approuvee).

use std::fmt::Write;

use cp_gfx::{Color, rgb};

/// L'axe : de 24 Hz a 19 kHz, logarithmique.
pub(crate) const F0: f32 = 24.0;
pub(crate) const F1: f32 = 19_000.0;
/// Les bandes du spectre.
pub(crate) const NB: usize = 260;
/// La pente d'affichage (dB par octave) : un mixage equilibre est plat.
pub(crate) const SLOPE: f32 = 3.6;
/// Ce que les bandes ajoutent, a 1 kHz : la courbe se lit au milieu.
pub(crate) const LIFT: f32 = 4.0;
/// Le bas du spectre (dB affiches).
pub(crate) const FLOOR: f32 = -66.0;

/// Les reperes de l'axe ; ceux qui ont un nom l'ecrivent.
pub(crate) const TICKS: [(f32, &str); 8] = [
    (50.0, ""),
    (100.0, "100"),
    (200.0, ""),
    (500.0, ""),
    (1000.0, "1k"),
    (2000.0, ""),
    (5000.0, ""),
    (10_000.0, "10k"),
];

/// La place (0..1) d'une frequence sur l'axe.
pub(crate) fn x_of(f: f32) -> f32 {
    (f / F0).ln() / (F1 / F0).ln()
}

/// La frequence a la place `x`.
pub(crate) fn hz_at(x: f32) -> f32 {
    F0 * (F1 / F0).powf(x)
}

/// La pente d'affichage a la frequence `f`.
pub(crate) fn tilt(f: f32) -> f32 {
    SLOPE * (f / 1000.0).log2()
}

pub(crate) fn db(a: f32) -> f32 {
    20.0 * (a + 1e-7).log10()
}

pub(crate) const NOTES: [&str; 12] = [
    "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B",
];

/// (teinte en degres, saturation, luminosite) vers les composantes.
pub(crate) fn hsl(h: f32, s: f32, l: f32) -> Color {
    let f = |n: f32| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        let a = s * l.min(1.0 - l);
        let v = l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    rgb(f(0.0), f(8.0), f(4.0))
}

/// La couleur d'une note (0 : do) : une chacune, voisines par quintes.
pub(crate) fn note_color(pc: usize) -> Color {
    hsl(((165 + (pc % 12) * 7 % 12 * 30) % 360) as f32, 0.62, 0.62)
}

/// La hauteur MIDI d'une frequence, avec ses centiemes.
pub(crate) fn midi(f: f32) -> f32 {
    69.0 + 12.0 * (f / 440.0).log2()
}

pub(crate) fn hz_of(m: f32) -> f32 {
    440.0 * ((m - 69.0) / 12.0).exp2()
}

/// La couleur d'une frequence : celle de sa note, fondue vers la suivante.
pub(crate) fn hue_of(f: f32) -> Color {
    let m = midi(f);
    let a = m.floor();
    let t = m - a;
    let pc = (a as i32).rem_euclid(12) as usize;
    note_color(pc).mix(note_color(pc + 1), t * t * (3.0 - 2.0 * t))
}

/// Un texte court sur la pile : ce qui s'ecrit a chaque image n'alloue rien.
#[derive(Clone, Copy)]
pub(crate) struct Txt {
    b: [u8; 64],
    n: usize,
}

impl Write for Txt {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        for c in s.chars() {
            let l = c.len_utf8();
            if self.n + l > self.b.len() {
                return Ok(());
            }
            c.encode_utf8(&mut self.b[self.n..self.n + l]);
            self.n += l;
        }
        Ok(())
    }
}

impl Txt {
    pub fn new() -> Txt {
        Txt { b: [0; 64], n: 0 }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }

    pub fn add(mut self, s: &str) -> Txt {
        let _ = self.write_str(s);
        self
    }

    /// Une valeur en dB, avec son signe : « −inf », « −13.6 », « +0.4 ».
    pub fn db(mut self, v: f32, floor: f32) -> Txt {
        if v <= floor {
            return self.add("−inf");
        }
        let v = (v * 10.0).round() / 10.0;
        let s = if v > 0.0 {
            "+"
        } else if v < 0.0 {
            "−"
        } else {
            ""
        };
        let _ = write!(self, "{s}{:.1}", v.abs());
        self
    }

    pub fn hz(mut self, f: f32) -> Txt {
        let _ = if f >= 10_000.0 {
            write!(self, "{:.1} kHz", f / 1000.0)
        } else if f >= 1000.0 {
            write!(self, "{:.2} kHz", f / 1000.0)
        } else {
            write!(self, "{:.0} Hz", f)
        };
        self
    }

    /// Le nom d'une note et son octave.
    pub fn note(mut self, f: f32) -> Txt {
        let m = midi(f).round() as i32;
        let _ = write!(
            self,
            "{}{}",
            NOTES[m.rem_euclid(12) as usize],
            m.div_euclid(12) - 1
        );
        self
    }

    pub fn fmt(mut self, a: std::fmt::Arguments<'_>) -> Txt {
        let _ = self.write_fmt(a);
        self
    }
}

/// Les accords reconnus : leur nom, leurs notes.
const QUALS: [(&str, &[usize]); 5] = [
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("7", &[0, 4, 7, 10]),
    ("m7", &[0, 3, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
];

/// L'accord que disent douze notes : (sa fondamentale, son nom), le plus
/// proche ; `low`, la note la plus grave, pese un peu. `None` : trop peu de
/// son.
pub(crate) fn chord_of(c: &[f32; 12], low: usize) -> Option<(usize, &'static str)> {
    let n = c.iter().map(|v| v * v).sum::<f32>().sqrt();
    if n < 0.004 {
        return None;
    }
    let mut best = (f32::MIN, 0, "");
    for r in 0..12 {
        for (q, iv) in QUALS {
            let s: f32 = iv.iter().map(|i| c[(r + i) % 12]).sum();
            let s = s / (iv.len() as f32).sqrt() / n + if r == low { 0.12 } else { 0.0 };
            if s > best.0 {
                best = (s, r, q);
            }
        }
    }
    Some((best.1, best.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_axis_goes_both_ways() {
        for f in [24.0, 50.0, 440.0, 1000.0, 19_000.0] {
            assert!((hz_at(x_of(f)) - f).abs() < f * 1e-4);
        }
        assert_eq!((x_of(F0), x_of(F1)), (0.0, 1.0));
    }

    #[test]
    fn numbers_read_like_the_mockup() {
        let t = |x: Txt| x.as_str().to_string();
        assert_eq!(t(Txt::new().db(-13.64, -90.0)), "−13.6");
        assert_eq!(t(Txt::new().db(0.44, -90.0)), "+0.4");
        assert_eq!(t(Txt::new().db(-0.04, -90.0)), "0.0");
        assert_eq!(t(Txt::new().db(-120.0, -90.0)), "−inf");
        assert_eq!(t(Txt::new().hz(194.2)), "194 Hz");
        assert_eq!(t(Txt::new().hz(1234.0)), "1.23 kHz");
        assert_eq!(t(Txt::new().hz(12_340.0)), "12.3 kHz");
        assert_eq!(t(Txt::new().note(440.0)), "A4");
        assert_eq!(t(Txt::new().note(233.1)), "B♭3");
        assert_eq!(t(Txt::new().note(25.0)), "G0");
        // Trop long : coupe, jamais une faute.
        let mut x = Txt::new();
        for _ in 0..30 {
            x = x.add("♯é");
        }
        assert!(x.as_str().len() <= 64 && x.as_str().ends_with(['♯', 'é']));
    }

    #[test]
    fn notes_have_the_colours_of_the_mockup() {
        // hsl(165, .62, .62) et ses quintes.
        assert_eq!(note_color(0), hsl(165.0, 0.62, 0.62));
        assert_eq!(note_color(7), hsl(195.0, 0.62, 0.62));
        assert_eq!(note_color(2), hsl(225.0, 0.62, 0.62));
        assert_eq!(hsl(0.0, 1.0, 0.5), rgb(255, 0, 0));
        assert_eq!(hsl(120.0, 1.0, 0.5), rgb(0, 255, 0));
        assert_eq!(hsl(240.0, 1.0, 0.5), rgb(0, 0, 255));
        assert_eq!(hue_of(261.626), note_color(0));
    }

    #[test]
    fn chords_are_named_from_their_notes() {
        let pc = |v: &[usize]| {
            let mut c = [0.01f32; 12];
            for i in v {
                c[*i] = 0.3;
            }
            c
        };
        for (notes, low, want) in [
            (vec![2, 5, 9, 0], 2, "Dm7"),
            (vec![7, 10, 2, 5], 7, "Gm7"),
            (vec![0, 4, 7], 0, "C"),
            (vec![9, 0, 4], 9, "Am"),
            (vec![7, 11, 2, 5], 7, "G7"),
            (vec![8, 0, 3, 7], 8, "A♭maj7"),
        ] {
            let (r, q) = chord_of(&pc(&notes), low).unwrap();
            assert_eq!(format!("{}{q}", NOTES[r]), want);
        }
        assert_eq!(chord_of(&[0.0; 12], 0), None);
    }
}
