//! Les neuf vues. Chacune garde ce qu'il lui faut d'une image a l'autre,
//! avance avec le son (`advance` : vrai si son image change) et se dessine
//! en entier dans son rectangle, directement dans la surface.
//!
//! Les lois, les constantes et les couleurs sont celles de la maquette
//! approuvee ; une longueur y est en px a 100 %, multipliee ici par
//! l'echelle.

mod bloom;
mod field;
mod gonio;
mod gram;
mod loud;
mod notes;
mod spectrum;
mod terrain;
mod wave;

use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, IRect, rgb};
use cp_ui::Tokens;
use cp_ui::tokens::{luma, shift};

use crate::ana::{Ana, Need};
use crate::fft::Fft;
use crate::px::{fill, solid};
use crate::{Kind, Source};

/// Ce que garde une trace (sur 256) quand elle s'efface de `f` : jamais plus
/// des six dixiemes d'un coup.
pub(crate) fn fade_of(f: f32) -> u32 {
    256 - (f.clamp(0.0, 0.6) * 256.0) as u32
}

/// Les couleurs des dessins, tirees du fond du theme. Entre crochets, sur le
/// fond #323232. Un theme clair garde des panneaux sombres : les lumieres
/// s'y ajoutent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ink {
    /// Le fond d'un panneau [#242424], du plein ecran [#1b1b1b].
    pub bg: Color,
    pub deep: Color,
    /// Le quadrillage [#333333], la spirale [#363636], un repere [#4a4a4a].
    pub grid: Color,
    pub spiral: Color,
    pub tick: Color,
    /// Une legende [#8f8f8f], une lettre eteinte [#9a9a9a].
    pub dim: Color,
    pub faint: Color,
    /// Un chiffre [#dcdcdc], le plus clair [#f0f0f0].
    pub text: Color,
    pub hi: Color,
    pub warn: Color,
    pub neg: Color,
    pub accent: Color,
    /// La barre du plein ecran [#323232].
    pub show: Color,
}

impl Ink {
    pub fn of(tk: &Tokens) -> Ink {
        let base = if luma(tk.c.bg) < 0.42 {
            tk.c.bg
        } else {
            rgb(0x32, 0x32, 0x32)
        };
        let ink = |k: f32| base.mix(rgb(255, 255, 255), k);
        Ink {
            bg: shift(base, -14),
            deep: shift(base, -23),
            grid: shift(base, 1),
            spiral: shift(base, 4),
            tick: shift(base, 24),
            dim: ink(0.4537),
            faint: ink(0.507),
            text: ink(0.829),
            hi: ink(0.927),
            warn: rgb(0xe8, 0x96, 0x3c),
            neg: rgb(0xe0, 0x70, 0x5a),
            accent: tk.c.accent,
            show: base,
        }
    }

    /// La couleur d'une piste, assez claire pour se lire sur ces fonds.
    pub fn track(&self, id: u32, c: Option<Color>) -> Color {
        let c = match c {
            Some(c) => c.with_alpha(255),
            None if id == 0 => self.accent,
            None => self.faint,
        };
        let l = luma(c);
        if l < 0.34 {
            c.mix(rgb(255, 255, 255), (0.34 - l) / (1.0 - l))
        } else {
            c
        }
    }
}

/// Une source que les vues montrent.
#[derive(Clone, Copy)]
pub(crate) struct In<'a> {
    pub src: &'a Source,
    pub ana: &'a Ana,
    pub c: Color,
}

/// Ce que les vues lisent a cette image.
pub(crate) struct Env<'a> {
    /// Une ou deux sources (ou aucune) ; la premiere commande.
    pub on: &'a [In<'a>],
    /// Une couleur par note (sinon celle de la piste).
    pub note: bool,
    /// Le temps ecoule (s).
    pub dt: f32,
    /// La cible de sonie (LUFS).
    pub target: f32,
    /// Le plein ecran.
    pub show: bool,
    /// L'echelle des reperes : celle de l'ecran, un peu plus en grand.
    pub s: f32,
    /// L'echelle de l'ecran (l'epaisseur des traits, le pas du temps).
    pub u: f32,
    /// La vue vient d'apparaitre, ou regarde autre chose : elle repart.
    pub fresh: bool,
    /// L'image est figee : une vue neuve se remplit d'un coup.
    pub still: bool,
}

/// De quoi dessiner une vue.
pub(crate) struct Pen<'a, 'b> {
    pub cv: &'a mut Canvas<'b>,
    pub tx: &'a mut TextCache,
    pub k: Ink,
    pub s: f32,
    pub u: f32,
}

/// Combien les reperes grandissent dans `w` x `h` px : pas dans un panneau,
/// de moitie en plein ecran, ou l'on regarde de plus loin.
fn zoom(w: i32, h: i32, u: f32) -> f32 {
    let (w, h) = (w as f32 / u, h as f32 / u);
    (w / 720.0).min(h / 480.0).clamp(1.0, 1.5)
}

/// La police des signes ♯ et ♭ (Segoe UI n'en a pas).
const SYMBOL: u16 = 3;

fn sign(c: char) -> bool {
    matches!(c, '♯' | '♭')
}

impl Pen<'_, '_> {
    /// Une police de `px` (a 100 %).
    pub fn font(&self, px: f32, weight: u16) -> Font {
        Font::new(0, (px * self.s).round().max(1.0) as u16, weight)
    }

    /// Les morceaux de `t`, les signes a part.
    fn parts(t: &str) -> impl Iterator<Item = (&str, bool)> {
        let mut rest = t;
        std::iter::from_fn(move || {
            let c = rest.chars().next()?;
            let s = sign(c);
            let n = rest.find(|c| sign(c) != s).unwrap_or(rest.len());
            let (a, b) = rest.split_at(n);
            rest = b;
            Some((a, s))
        })
    }

    pub fn width(&mut self, f: Font, t: &str) -> f32 {
        let mut w = 0.0;
        for (p, s) in Self::parts(t) {
            let f = if s {
                Font {
                    family: SYMBOL,
                    ..f
                }
            } else {
                f
            };
            w += self.tx.measure(f, p) + self.gap(s);
        }
        w
    }

    /// Un texte dont le milieu est a la hauteur `y` ; rend sa largeur.
    pub fn say(&mut self, f: Font, x: f32, y: f32, t: &str, c: Color, al: Align) -> f32 {
        let w = self.width(f, t);
        let mut x = match al {
            Align::Left => x,
            Align::Center => x - w * 0.5,
            Align::Right => x - w,
        };
        let m = self.tx.metrics(f);
        let base = y + (m.ascent - m.descent) * 0.5;
        for (p, s) in Self::parts(t) {
            let f = if s {
                Font {
                    family: SYMBOL,
                    ..f
                }
            } else {
                f
            };
            x += self.tx.draw(self.cv, f, x, base, p, c) + self.gap(s);
        }
        w
    }

    /// L'air apres un bemol ou un diese : sa police colle au chiffre.
    fn gap(&self, sign: bool) -> f32 {
        if sign { self.s.round().max(1.0) } else { 0.0 }
    }

    /// Une legende (10 / 400).
    pub fn small(&mut self, x: f32, y: f32, t: &str, c: Color, al: Align) {
        let f = self.font(10.0, 400);
        self.say(f, x, y, t, c, al);
    }

    /// Une lecture (11 / 600).
    pub fn read(&mut self, x: f32, y: f32, t: &str, c: Color, al: Align) {
        let f = self.font(11.0, 600);
        self.say(f, x, y, t, c, al);
    }

    /// Un rectangle plein, au pixel.
    pub fn block(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color) {
        fill(&mut self.cv.pixels(), IRect::new(x, y, w, h), solid(c));
    }

    /// Une plage voilee de `c` (qui a son alpha).
    pub fn veil(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color) {
        self.cv.fill_rect(x as f32, y as f32, w as f32, h as f32, c);
    }

    /// L'epaisseur d'un filet.
    pub fn hair(&self) -> i32 {
        self.u.floor().max(1.0) as i32
    }
}

/// Ce que chaque vue garde.
#[derive(Debug, Default)]
pub(crate) struct Vis {
    spectrum: spectrum::Spectrum,
    loud: loud::Loud,
    gonio: gonio::Gonio,
    wave: wave::WaveView,
    gram: gram::Gram,
    field: field::Field,
    pub(crate) notes: notes::NotesView,
    terrain: terrain::Terrain,
    bloom: bloom::Bloom,
}

/// Ce que `k` demande de l'analyse, pour la premiere source ou la seconde.
pub(crate) fn need(k: Kind, first: bool) -> Need {
    let mut n = Need::default();
    match k {
        Kind::Spectrum => n.short = true,
        Kind::Terrain | Kind::Bloom => n.short = first,
        Kind::Field => (n.short, n.pan) = (first, first),
        Kind::Notes => n.long = first,
        // Il lit ses colonnes lui-meme, chacune a son instant.
        Kind::Spectrogram | Kind::Loudness | Kind::Goniometer | Kind::Wave => {}
    }
    n
}

/// La vue montre-t-elle les deux sources ?
pub(crate) fn both(k: Kind) -> bool {
    matches!(k, Kind::Spectrum | Kind::Goniometer | Kind::Wave)
}

impl Vis {
    /// Avance la vue `k` (`w` x `h` px) ; vrai si son image change.
    pub fn advance(&mut self, k: Kind, e: &Env, f: &mut Fft, w: i32, h: i32) -> bool {
        if w < 8 || h < 8 {
            return false;
        }
        let e = &Env {
            s: e.u * zoom(w, h, e.u),
            ..*e
        };
        match k {
            Kind::Spectrum => self.spectrum.advance(e, w),
            Kind::Loudness => self.loud.advance(e),
            Kind::Goniometer => self.gonio.advance(e, w, h),
            Kind::Wave => self.wave.advance(e),
            Kind::Spectrogram => self.gram.advance(e, f, w, h),
            Kind::Field => self.field.advance(e, w, h),
            Kind::Notes => self.notes.advance(e),
            Kind::Terrain => self.terrain.advance(e, f),
            Kind::Bloom => self.bloom.advance(e, w, h),
        }
    }

    /// Dessine la vue dans `r` ; `cur` : la souris, depuis son coin.
    pub fn draw(&mut self, k: Kind, p: &mut Pen, r: IRect, e: &Env, cur: Option<(f32, f32)>) {
        if r.w < 8 || r.h < 8 {
            return;
        }
        p.s = p.u * zoom(r.w, r.h, p.u);
        match k {
            Kind::Spectrum => self.spectrum.draw(p, r, e, cur),
            Kind::Loudness => self.loud.draw(p, r, e, cur),
            Kind::Goniometer => self.gonio.draw(p, r, e, cur),
            Kind::Wave => self.wave.draw(p, r, e, cur),
            Kind::Spectrogram => self.gram.draw(p, r, e, cur),
            Kind::Field => self.field.draw(p, r, e, cur),
            Kind::Notes => self.notes.draw(p, r, e, cur),
            Kind::Terrain => self.terrain.draw(p, r, e, cur),
            Kind::Bloom => self.bloom.draw(p, r, e),
        }
    }
}
