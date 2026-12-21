//! Le texte d'une forme : compact, versionne, une cle par ligne. Il sert aux
//! presets, aux instantanes et a la boite aux lettres du JSFX (qui n'en lit
//! que `sus`, `phase` et les `p`).
//!
//! ```text
//! cpshape 1
//! mode sustain
//! sus 2
//! hz 1
//! ms 1000
//! sync off
//! pol uni
//! amt 1
//! smooth 0
//! rnd 0
//! seed 0
//! phase 0
//! p 0 0 0 -2
//! p 0.12 1 0 -3.5
//! p 0.4 0.6 0 -3.5
//! p 1 0 0 0
//! ```
//!
//! Un point : `p x y sorte reglage` (sorte 0 courbe et sa tension, 1
//! marche, 2 arc de sinus et son arc). Les nombres s'ecrivent sans exposant
//! (l'affichage de Rust, le plus court qui se relit au bit pres) : le
//! `match("%f")` du JSFX les relit tels quels. Une cle inconnue (une version
//! future) est ignoree ; une cle absente garde son defaut.

use crate::model::{Div, MAX_POINTS, Mode, Point, Seg, Shape};

/// La version ecrite.
pub const VERSION: u32 = 1;
/// Le mot de tete.
pub const HEADER: &str = "cpshape";

impl Shape {
    /// Le texte de la forme.
    pub fn to_text(&self) -> String {
        let mut s = String::with_capacity(64 + 24 * self.len());
        let sync = self.sync.map_or("off", Div::name);
        s.push_str(&format!("{HEADER} {VERSION}\n"));
        s.push_str(&format!("mode {}\n", self.mode.code()));
        s.push_str(&format!("sus {}\n", self.sus));
        s.push_str(&format!("hz {}\n", self.hz));
        s.push_str(&format!("ms {}\n", self.ms));
        s.push_str(&format!("sync {sync}\n"));
        s.push_str(&format!(
            "pol {}\n",
            if self.bipolar { "bi" } else { "uni" }
        ));
        s.push_str(&format!("amt {}\n", self.amount));
        s.push_str(&format!("smooth {}\n", self.smooth));
        s.push_str(&format!("rnd {}\n", self.random));
        s.push_str(&format!("seed {}\n", self.seed));
        s.push_str(&format!("phase {}\n", self.phase));
        for p in self.points() {
            s.push_str(&format!(
                "p {} {} {} {}\n",
                p.x,
                p.y,
                p.seg.kind(),
                p.seg.param()
            ));
        }
        s
    }

    /// Relu ; rien sans deux points. La forme rendue est validee.
    pub fn from_text(text: &str) -> Option<Shape> {
        let mut s = Shape::from_points(&[Point::line(0.0, 0.5), Point::line(1.0, 0.5)]);
        let mut pts: Vec<Point> = Vec::new();
        let num = |v: &str| v.trim().parse::<f64>().ok().filter(|x| x.is_finite());
        for line in text.lines() {
            let line = line.trim();
            let (key, val) = line.split_once(' ').unwrap_or((line, ""));
            let val = val.trim();
            match key {
                "mode" => {
                    if let Some(m) = Mode::from_code(val) {
                        s.mode = m;
                    }
                }
                "sus" => {
                    if let Ok(v) = val.parse::<usize>() {
                        s.sus = v;
                    }
                }
                "hz" => s.hz = num(val).unwrap_or(s.hz),
                "ms" => s.ms = num(val).unwrap_or(s.ms),
                "sync" => {
                    s.sync = if val.eq_ignore_ascii_case("off") {
                        None
                    } else {
                        Div::from_name(val).or(s.sync)
                    }
                }
                "pol" => s.bipolar = val != "uni",
                "amt" => s.amount = num(val).unwrap_or(s.amount),
                "smooth" => s.smooth = num(val).unwrap_or(s.smooth),
                "rnd" => s.random = num(val).unwrap_or(s.random),
                "seed" => {
                    if let Ok(v) = val.parse::<u32>() {
                        s.seed = v;
                    }
                }
                "phase" => s.phase = num(val).unwrap_or(s.phase),
                "p" => {
                    let f: Vec<f64> = val.split_whitespace().filter_map(num).collect();
                    if f.len() >= 4 && pts.len() < MAX_POINTS {
                        pts.push(Point::new(f[0], f[1], Seg::from_code(f[2], f[3])));
                    }
                }
                // La tete, et ce qu'une version future ajoute.
                _ => {}
            }
        }
        if pts.len() < 2 {
            return None;
        }
        s.set_points(&pts);
        Some(s)
    }
}
