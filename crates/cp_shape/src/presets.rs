//! Les presets : un seul modele, chaque forme connue n'est qu'un reglage
//! (la maquette validee, `ShapeEditor.dc.html`, PRESETS).
//!
//! LE SINUS EST EXACT : quatre arcs de sinus ([`Seg::Sine`]) aux points de
//! la maquette (0 ; 0,25 ; 0,5 ; 0,75 ; 1), la ou la maquette posait des
//! courbes exponentielles qui l'approchaient a quelques pour cent pres.
//! `0,5 + 0,5 sin(2 pi x)` au bit pres (a l'arrondi du cosinus).

use crate::model::{Div, Mode, Point, Seg, Shape};

/// Les formes usuelles, pretes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Sine,
    Triangle,
    Saw,
    Ramp,
    Square,
    ShSteps,
    RandomSmooth,
    Adsr,
    Ad,
    Pluck,
    Swell,
    TranceGate,
}

/// Des marches : n valeurs sur n cases egales, puis le dernier point a 1.
fn holds(vals: &[f64]) -> Vec<Point> {
    let n = vals.len();
    let mut pts: Vec<Point> = vals
        .iter()
        .enumerate()
        .map(|(i, &v)| Point::step(i as f64 / n as f64, v))
        .collect();
    pts.push(Point::line(1.0, vals[n - 1]));
    pts
}

impl Preset {
    pub const ALL: [Preset; 12] = [
        Preset::Sine,
        Preset::Triangle,
        Preset::Saw,
        Preset::Ramp,
        Preset::Square,
        Preset::ShSteps,
        Preset::RandomSmooth,
        Preset::Adsr,
        Preset::Ad,
        Preset::Pluck,
        Preset::Swell,
        Preset::TranceGate,
    ];

    /// Son nom dans le menu.
    pub fn name(self) -> &'static str {
        match self {
            Preset::Sine => "Sine",
            Preset::Triangle => "Triangle",
            Preset::Saw => "Saw",
            Preset::Ramp => "Ramp",
            Preset::Square => "Square",
            Preset::ShSteps => "S&H steps",
            Preset::RandomSmooth => "Random smooth",
            Preset::Adsr => "ADSR",
            Preset::Ad => "AD",
            Preset::Pluck => "Pluck",
            Preset::Swell => "Swell",
            Preset::TranceGate => "Trance gate",
        }
    }

    pub fn from_name(s: &str) -> Option<Preset> {
        Preset::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(s.trim()))
    }

    /// Son mode.
    pub fn mode(self) -> Mode {
        match self {
            Preset::Adsr => Mode::Sustain,
            Preset::Ad | Preset::Pluck | Preset::Swell => Mode::OneShot,
            _ => Mode::Loop,
        }
    }

    /// Ses points.
    pub fn points(self) -> Vec<Point> {
        match self {
            Preset::Sine => vec![
                Point::sine(0.0, 0.5, -1.0),
                Point::sine(0.25, 1.0, 1.0),
                Point::sine(0.5, 0.5, -1.0),
                Point::sine(0.75, 0.0, 1.0),
                Point::line(1.0, 0.5),
            ],
            Preset::Triangle => vec![
                Point::line(0.0, 0.5),
                Point::line(0.25, 1.0),
                Point::line(0.75, 0.0),
                Point::line(1.0, 0.5),
            ],
            Preset::Saw => vec![Point::line(0.0, 1.0), Point::line(1.0, 0.0)],
            Preset::Ramp => vec![Point::line(0.0, 0.0), Point::line(1.0, 1.0)],
            Preset::Square => holds(&[1.0, 0.0]),
            Preset::ShSteps => holds(&[0.62, 0.25, 0.88, 0.4, 0.7, 0.12, 0.55, 0.95]),
            // Une valeur tiree par cycle, rejointe par un S : la boucle est
            // fermee, le dernier point prend la valeur du cycle suivant.
            Preset::RandomSmooth => {
                vec![Point::new(0.0, 0.5, Seg::Sine(0.0)), Point::line(1.0, 0.5)]
            }
            Preset::Adsr => vec![
                Point::curve(0.0, 0.0, -2.0),
                Point::curve(0.12, 1.0, -3.5),
                Point::curve(0.4, 0.6, -3.5),
                Point::line(1.0, 0.0),
            ],
            Preset::Ad => vec![
                Point::curve(0.0, 0.0, -2.0),
                Point::curve(0.1, 1.0, -4.0),
                Point::line(1.0, 0.0),
            ],
            Preset::Pluck => vec![
                Point::line(0.0, 0.0),
                Point::curve(0.03, 1.0, -5.0),
                Point::line(1.0, 0.0),
            ],
            Preset::Swell => vec![
                Point::curve(0.0, 0.0, 3.0),
                Point::line(0.75, 1.0),
                Point::line(1.0, 1.0),
            ],
            Preset::TranceGate => holds(&[
                1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0,
            ]),
        }
    }

    /// Son point SUSTAIN (le palier de l'ADSR).
    pub fn sus(self) -> usize {
        match self {
            Preset::Adsr => 2,
            _ => 0,
        }
    }

    /// Combien il varie a chaque cycle : les formes au hasard le sont par
    /// lui.
    pub fn random(self) -> f64 {
        match self {
            Preset::RandomSmooth => 1.0,
            Preset::ShSteps => 0.5,
            _ => 0.0,
        }
    }

    /// Une forme neuve de ce preset : ses points, son mode, son hasard, et
    /// des reglages a son gout (une enveloppe unipolaire et sa duree, une
    /// boucle calee sur la mesure).
    pub fn shape(self) -> Shape {
        let mut s = Shape::from_points(&self.points());
        self.apply(&mut s);
        self.temper(&mut s);
        s
    }

    /// Ses reglages a lui : la polarite, la duree d'une enveloppe, la mesure
    /// d'une boucle.
    fn temper(self, s: &mut Shape) {
        match self {
            Preset::Adsr => s.ms = 1000.0,
            Preset::Ad => s.ms = 500.0,
            Preset::Pluck => s.ms = 400.0,
            Preset::Swell => s.ms = 2000.0,
            _ => {}
        }
        s.bipolar = self.mode().loops() && self != Preset::TranceGate;
        s.sync = self.mode().loops().then_some(Div::BAR);
    }

    /// Le preset pose sur une forme (le geste du menu) : les points, le
    /// mode, le point SUSTAIN, le hasard ; la vitesse, la polarite, amount,
    /// le lissage, la graine restent. D'une boucle a une enveloppe (ou
    /// l'inverse), il prend aussi sa polarite et sa duree ; UNE ENVELOPPE EST
    /// TOUJOURS UNIPOLAIRE : elle part du bouton et y revient (l'ADSR posee
    /// sur un sinus gardait BI : au repos elle tirait le reglage vers le bas,
    /// et n'en ouvrait que la moitie).
    pub fn apply(self, s: &mut Shape) {
        let env = !self.mode().loops();
        if env == s.mode.loops() {
            self.temper(s);
        }
        if env {
            s.bipolar = false;
        }
        s.mode = self.mode();
        s.sus = self.sus();
        s.random = self.random();
        s.phase = 0.0;
        s.set_points(&self.points());
    }
}
