//! Les jetons de dessin : UNE source pour les rayons, les hauteurs, les
//! ecarts, les polices et les couleurs (le design du 20 decembre, la maquette
//! `Main.dc.html`). Tout se tire du [`Theme`] (son fond, son accent, son
//! rouge) et de l'echelle de l'ecran : la WorkStation, les menus, les
//! infobulles, les reglages et les champs de saisie lisent les memes, ils ne
//! peuvent plus deriver les uns des autres.
//!
//! - Les longueurs passent par [`Theme::s`] (arrondies au pixel).
//! - L'espacement des lettres et les epaisseurs de trait ne s'arrondissent
//!   JAMAIS (0,55 px d'espacement n'est pas 1 px).
//! - Les surfaces sont le fond decale d'un nombre fixe de niveaux (l'echelle
//!   de la maquette sur un fond #323232) ; le texte va du fond vers le blanc
//!   (un theme sombre) ou vers le noir (un theme clair), et tombe sur les
//!   valeurs de la maquette pour #323232. Le texte du theme de REAPER
//!   (`genlist_fg`) n'assombrit donc plus la WorkStation.
//! - La famille de l'accent se tire de la teinte de l'accent.

use cp_gfx::text::Font;
use cp_gfx::{Color, rgb};

use crate::Theme;

/// Une police et son espacement des lettres (px, jamais arrondi).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub font: Font,
    pub track: f32,
}

/// Les roles de texte de la maquette (taille / graisse / espacement).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// 13 / 700 : le titre de la fenetre.
    Title,
    /// 12 / 700, .05em : le grand bouton ROLL.
    Hero,
    /// 12 / 700 : le nom d'un effet, le titre d'un slot.
    Strong,
    /// 12 / 400 : les champs (piste, preset, recherche), les menus.
    Body,
    /// 11 / 600, .05em : les onglets, les bandes de titre des panneaux.
    Caps,
    /// 11 / 400 : les puces, les menus, les noms des boutons, les valeurs.
    Label,
    /// 11 / 600 : Mods / Links.
    LabelSemi,
    /// 11 / 700 : ON, ROLL ALL, le nom d'une voie.
    LabelBold,
    /// 10 / 400 : les tuiles, les numeros de pattern, les valeurs d'une
    /// rangee, les sous-titres.
    Small,
    /// 10 / 600 : « Notes C-1 ».
    SmallSemi,
    /// 10 / 700 : les axes de ROLL, LOOP.
    SmallBold,
    /// 10 / 600, .05em : PATTERN, ROLL, DETACHED (les titres de groupe).
    CapsSm,
    /// 10 / 700, .06em : GEN, FILTER, AMP (les noms de bande).
    Band,
    /// 10 / 700, .04em : OSC, WAVE, SAMPLE, GRAIN (un choix en capitales).
    Seg,
    /// 9 / 600 : MUT DICE LO HI (les tetes de colonne).
    Micro,
    /// 9 / 400 : les numeros des pas.
    Tiny,
    /// Consolas 11 : les nombres alignes des reglages.
    Mono,
}

impl Role {
    /// (taille px a 100 %, graisse, espacement en em, famille).
    fn spec(self) -> (f32, u16, f32, u16) {
        match self {
            Role::Title => (13.0, 700, 0.0, 0),
            Role::Hero => (12.0, 700, 0.05, 0),
            Role::Strong => (12.0, 700, 0.0, 0),
            Role::Body => (12.0, 400, 0.0, 0),
            Role::Caps => (11.0, 600, 0.05, 0),
            Role::Label => (11.0, 400, 0.0, 0),
            Role::LabelSemi => (11.0, 600, 0.0, 0),
            Role::LabelBold => (11.0, 700, 0.0, 0),
            Role::Small => (10.0, 400, 0.0, 0),
            Role::SmallSemi => (10.0, 600, 0.0, 0),
            Role::SmallBold => (10.0, 700, 0.0, 0),
            Role::CapsSm => (10.0, 600, 0.05, 0),
            Role::Band => (10.0, 700, 0.06, 0),
            Role::Seg => (10.0, 700, 0.04, 0),
            Role::Micro => (9.0, 600, 0.0, 0),
            Role::Tiny => (9.0, 400, 0.0, 0),
            Role::Mono => (11.0, 400, 0.0, 1),
        }
    }
}

/// Les rayons (px a l'ecran).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    /// Un panneau, une carte, un popover, une infobulle : 6.
    pub panel: f32,
    /// Une bande, un onglet, une carte d'effet : 5.
    pub band: f32,
    /// Un controle (bouton, puce, menu, champ, affichage, pad) : 4.
    pub ctl: f32,
    /// Une petite puce serree (pattern, axe, X / Y, verbe d'effet, bulle) : 3.
    pub chip: f32,
    /// Une case de pas, une poignee : 2.
    pub cell: f32,
}

impl Radii {
    /// Une pilule : la moitie de sa hauteur.
    pub fn pill(h: f32) -> f32 {
        h * 0.5
    }
}

/// Les hauteurs (px a l'ecran).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heights {
    /// La barre du haut : 32.
    pub bar: f32,
    /// ROLL, une rangee de parametre : 30.
    pub xl: f32,
    /// La barre d'onglets (27 + le trait), une voie du sequenceur, la case
    /// d'un petit bouton : 28.
    pub row: f32,
    /// Un onglet : 27.
    pub tab: f32,
    /// L'en-tete d'une carte d'effet : 26.
    pub fx_head: f32,
    /// Le champ de recherche (24 + son bord) : 26.
    pub field: f32,
    /// Une bande de titre de panneau, sans son trait : 24.
    pub head: f32,
    /// Les cases de la barre du haut, ROLL ALL : 24.
    pub lg: f32,
    /// Les segments, les puces, les menus, les boutons d'icone : 22.
    pub md: f32,
    /// Les rangees serrees (slot, patterns, en-tete de groupe) : 20.
    pub sm: f32,
    /// X / Y : 18.
    pub xs: f32,
    /// La bulle d'une valeur (16 + 1 + 1) : 18.
    pub bubble: f32,
    /// Une tuile de modulateur : 36.
    pub tile: f32,
    /// Une rangee de menu : 24.
    pub menu: f32,
}

/// Les ecarts (px a l'ecran).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    pub x1: f32,
    pub x2: f32,
    pub x3: f32,
    pub x4: f32,
    pub x5: f32,
    pub x6: f32,
    pub x8: f32,
    pub x10: f32,
    pub x12: f32,
}

/// Les marges interieures (px a l'ecran).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Insets {
    /// Le corps d'un panneau : 6.
    pub panel: f32,
    /// Le corps large (sequenceur, effets) : 8 de chaque cote.
    pub panel_x: f32,
    /// Le titre d'une bande de titre : 8.
    pub head_x: f32,
    /// Le texte d'un onglet : 12.
    pub tab_x: f32,
    /// Un champ : 8.
    pub field_x: f32,
    /// Une puce de menu : 7.
    pub chip_x: f32,
    /// Un bouton nomme : 10.
    pub ctl_x: f32,
    /// Le tour d'un menu : 4.
    pub pop: f32,
    /// Le texte d'une rangee de menu : 8.
    pub pop_item_x: f32,
    /// Une infobulle : 8 sur les cotes, 5 en haut et en bas.
    pub tip_x: f32,
    pub tip_y: f32,
}

/// Les tailles d'icone (px a l'ecran).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Icons {
    /// La fleche d'une puce de menu : 8.
    pub xs: u16,
    /// Les chevrons : 10.
    pub sm: u16,
    /// Les petits boutons (20 px), la recherche, l'entonnoir : 11.
    pub md: u16,
    /// Toutes les autres : 12.
    pub lg: u16,
}

/// Les couleurs, tirees du theme. Entre crochets : le theme de Cedric (fond
/// #323232, accent #1abc98), qui tombe sur la maquette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    // Les surfaces, du plus sombre au plus clair.
    /// La bulle d'une valeur [#1a1a1a].
    pub badge: Color,
    /// Les touches noires [#1e1e1e].
    pub key_black: Color,
    /// TOUS les bords [#262626].
    pub seam: Color,
    /// Les creux : champs, affichages, pad, pistes, pas [#2a2a2a].
    pub field: Color,
    /// Le trait entre deux rangees de parametres [#303030].
    pub row_line: Color,
    /// Le fond de la fenetre, un onglet eteint [#323232].
    pub bg: Color,
    /// Les bandes de titre, les cartes d'effet, les tuiles, les bandes [#373737].
    pub bar: Color,
    /// Les panneaux, l'onglet choisi, les popovers [#3d3d3d].
    pub panel: Color,
    /// Un controle au repos [#454545].
    pub raised: Color,
    /// Le corps d'un bouton tourne, une tuile choisie [#4a4a4a].
    pub select: Color,
    /// Les traits estompes des dessins [#4d4d4d].
    pub dim_line: Color,
    // Le texte et les traits, du plus sombre au plus clair.
    /// Les tirets, le trait du centre d'une barre [#6a6a6a].
    pub tick: Color,
    /// Un controle eteint [#7c7c7c].
    pub disabled: Color,
    /// Les numeros des pas, l'anneau de l'ancre [#8a8a8a].
    pub faint: Color,
    /// Le texte secondaire, un onglet eteint, les chevrons [#a8a8a8].
    pub dim: Color,
    /// Les bandes de titre, les noms des boutons [#bdbdbd].
    pub label: Color,
    /// Les touches blanches [#c6c6c6].
    pub key_white: Color,
    /// Le texte [#dcdcdc].
    pub text: Color,
    /// Un nom de parametre, une puce de menu, les poignees [#e6e6e6].
    pub text_hi: Color,
    /// Les titres, les champs, l'onglet choisi, l'aiguille [#f0f0f0].
    pub bright: Color,
    // L'accent.
    pub accent: Color,
    /// L'accent survole.
    pub accent_hover: Color,
    /// Le texte et les icones poses sur l'accent [#0d2a23].
    pub on_accent: Color,
    /// Le premier pas d'un temps [#3fd6b0].
    pub accent_beat: Color,
    /// Une valeur vive (bulle, compte d'une carte) [#5fe0c0].
    pub value: Color,
    /// Les barres d'un son (SAMPLE) [#1f7f69].
    pub accent_dark: Color,
    /// Le halo du point du pad [accent a 22 %].
    pub halo: Color,
    /// L'ambre (un preset modifie, les reperes d'un son) [#e8a33d].
    pub warn: Color,
    /// Le rouge (enregistrer, arreter).
    pub danger: Color,
}

/// Tous les jetons, a l'echelle d'un theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub scale: f32,
    pub r: Radii,
    pub h: Heights,
    pub sp: Space,
    pub inset: Insets,
    pub icon: Icons,
    pub c: Colors,
}

/// La luminance percue (0..1).
pub fn luma(c: Color) -> f32 {
    (0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32) / 255.0
}

/// Un gris decale de `d` niveaux (chaque composante, bornee).
pub fn shift(c: Color, d: i32) -> Color {
    let f = |v: u8| (v as i32 + d).clamp(0, 255) as u8;
    rgb(f(c.r), f(c.g), f(c.b))
}

/// (teinte 0..1, saturation, luminosite).
fn hsl(c: Color) -> (f32, f32, f32) {
    let (r, g, b) = (c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let l = (mx + mn) * 0.5;
    let d = mx - mn;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s.min(1.0), l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let ch = |t: f32| {
        let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    };
    rgb(ch(h + 1.0 / 3.0), ch(h), ch(h - 1.0 / 3.0))
}

/// La teinte decalee de `dh` (en tours), la saturation multipliee par `ks`,
/// la luminosite par `kl` plus `dl`.
fn tone(c: Color, dh: f32, ks: f32, kl: f32, dl: f32) -> Color {
    let (h, s, l) = hsl(c);
    from_hsl(h + dh, s * ks, l * kl + dl)
}

/// Les largeurs des caracteres de Segoe UI (en em), pour estimer un texte
/// avant d'avoir les polices (la mise en page n'en a pas).
fn advance_em(c: char) -> f32 {
    match c {
        ' ' => 0.274,
        '0'..='9' => 0.559,
        'i' | 'j' | 'l' | '|' | '\'' | '.' | ',' | ':' | ';' | '!' | '·' => 0.243,
        'f' | 't' | 'r' | 'I' => 0.33,
        's' | 'z' | 'c' | 'J' => 0.45,
        'k' | 'v' | 'x' | 'y' | 'L' | 'F' | 'E' => 0.49,
        'm' => 0.86,
        'w' => 0.73,
        'a' | 'e' => 0.53,
        'b' | 'd' | 'g' | 'h' | 'n' | 'o' | 'p' | 'q' | 'u' => 0.58,
        'M' => 0.89,
        'W' => 0.97,
        'A' | 'C' | 'G' | 'U' | 'V' | 'X' => 0.66,
        'D' | 'H' | 'N' | 'O' | 'Q' => 0.74,
        'B' | 'K' | 'P' | 'R' | 'S' | 'T' | 'Y' | 'Z' => 0.57,
        '-' | '(' | ')' | '[' | ']' | '/' => 0.36,
        '+' | '=' | '<' | '>' | '~' | '±' | '#' => 0.68,
        '%' => 0.86,
        '…' => 0.80,
        '×' => 0.6,
        _ if c.is_uppercase() => 0.64,
        _ => 0.56,
    }
}

/// [`Tokens::text_w`] sans theme : l'echelle suffit.
pub fn text_w(scale: f32, role: Role, s: &str) -> f32 {
    let (px, w, em, fam) = role.spec();
    let size = (px * scale).round();
    // Prudente : un 600 se compte comme un gras (GDI rendait le demi-gras en
    // gras), et les avances d'un petit corps s'arrondissent vers le haut (le
    // crenage de GDI). Mieux vaut un pixel d'air qu'un nom coupe.
    let bold = if w >= 600 { 1.08 } else { 1.0 };
    let n = s.chars().count();
    let sum: f32 = if fam == 1 {
        n as f32 * (0.55 * size).round()
    } else {
        s.chars()
            .map(|c| (advance_em(c) * bold * size + 0.3).round())
            .sum()
    };
    sum + em * px * scale * n.saturating_sub(1) as f32
}

impl Tokens {
    /// Les jetons d'un theme (a son echelle).
    pub fn of(th: &Theme) -> Tokens {
        let s = |v: f32| th.s(v);
        let bg = th.bg;
        let dark = luma(bg) < 0.5;
        let white = rgb(255, 255, 255);
        let black = rgb(0, 0, 0);
        // Le texte : du fond vers le blanc (un theme sombre) ou le noir, en
        // tombant sur la maquette pour un fond #323232.
        let ink = |k: f32| bg.mix(if dark { white } else { black }, k);
        // Ce qui doit rester sombre sur un theme clair (la bulle, les touches
        // noires) : un decalage sur un theme sombre, un gris sombre sinon.
        let deep = |d: i32, k: f32| {
            if dark { shift(bg, d) } else { bg.mix(black, k) }
        };
        let accent = th.accent;
        let on_accent = if luma(accent) >= 0.35 {
            tone(accent, -0.003, 0.696, 0.257, 0.0)
        } else {
            accent.mix(white, 0.92)
        };
        Tokens {
            scale: th.scale,
            r: Radii {
                panel: s(6.0),
                band: s(5.0),
                ctl: s(4.0),
                chip: s(3.0),
                cell: s(2.0),
            },
            h: Heights {
                bar: s(32.0),
                xl: s(30.0),
                row: s(28.0),
                tab: s(27.0),
                fx_head: s(26.0),
                field: s(26.0),
                head: s(24.0),
                lg: s(24.0),
                md: s(22.0),
                sm: s(20.0),
                xs: s(18.0),
                bubble: s(18.0),
                tile: s(36.0),
                menu: s(24.0),
            },
            sp: Space {
                x1: s(1.0),
                x2: s(2.0),
                x3: s(3.0),
                x4: s(4.0),
                x5: s(5.0),
                x6: s(6.0),
                x8: s(8.0),
                x10: s(10.0),
                x12: s(12.0),
            },
            inset: Insets {
                panel: s(6.0),
                panel_x: s(8.0),
                head_x: s(8.0),
                tab_x: s(12.0),
                field_x: s(8.0),
                chip_x: s(7.0),
                ctl_x: s(10.0),
                pop: s(4.0),
                pop_item_x: s(8.0),
                tip_x: s(8.0),
                tip_y: s(5.0),
            },
            icon: Icons {
                xs: s(8.0) as u16,
                sm: s(10.0) as u16,
                md: s(11.0) as u16,
                lg: s(12.0) as u16,
            },
            c: Colors {
                badge: deep(-24, 0.8),
                key_black: deep(-20, 0.78),
                seam: shift(bg, -12),
                field: shift(bg, -8),
                row_line: shift(bg, -2),
                bg,
                bar: shift(bg, 5),
                panel: shift(bg, 11),
                raised: shift(bg, 19),
                select: shift(bg, 24),
                dim_line: shift(bg, 27),
                tick: ink(0.274),
                disabled: ink(0.361),
                faint: ink(0.43),
                dim: ink(0.576),
                label: ink(0.678),
                key_white: ink(0.722),
                text: ink(0.829),
                text_hi: ink(0.878),
                bright: ink(0.927),
                accent,
                accent_hover: accent.mix(white, 0.12),
                on_accent,
                accent_beat: tone(accent, -0.005, 0.856, 1.0, 0.123),
                value: tone(accent, -0.0045, 0.892, 1.0, 0.206),
                accent_dark: tone(accent, -0.001, 0.803, 1.0, -0.110),
                halo: accent.fade(0.22),
                warn: rgb(0xe8, 0xa3, 0x3d),
                danger: th.error,
            },
        }
    }

    /// Une longueur de la maquette a l'ecran (arrondie).
    pub fn s(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }

    /// La police et l'espacement d'un role.
    pub fn font(&self, role: Role) -> Type {
        let (px, w, em, fam) = role.spec();
        let size = (px * self.scale).round();
        Type {
            font: Font::new(fam, size.max(6.0) as u16, w),
            track: em * px * self.scale,
        }
    }

    /// Une estimation de la largeur d'un texte dans un role (la mise en page
    /// n'a pas les polices ; le dessin, lui, mesure).
    pub fn text_w(&self, role: Role, s: &str) -> f32 {
        text_w(self.scale, role, s)
    }

    /// Le fond d'une surface survolee (la maquette n'en dessine pas : un pas
    /// vers le texte).
    pub fn hover(&self, c: Color) -> Color {
        c.mix(self.c.text, 0.06)
    }

    /// Un trait (epaisseur de la maquette a l'ecran, jamais arrondie).
    pub fn stroke(&self, v: f32) -> f32 {
        v * self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_gfx::hex;

    /// Le theme de Cedric : son fond, son accent.
    fn his() -> Theme {
        let mut th = Theme::dark(1.0);
        th.bg = hex(0x323232);
        th.text = hex(0xc8c8c8);
        th.text_dim = hex(0xa0a0a0);
        th.text_faint = hex(0x7b7b7b);
        th.accent = hex(0x1abc98);
        th
    }

    fn close(a: Color, b: Color, tol: i32) -> bool {
        (a.r as i32 - b.r as i32).abs() <= tol
            && (a.g as i32 - b.g as i32).abs() <= tol
            && (a.b as i32 - b.b as i32).abs() <= tol
    }

    #[test]
    fn his_theme_lands_on_the_mockup() {
        let t = Tokens::of(&his());
        let c = t.c;
        // Les surfaces, exactes.
        for (got, want) in [
            (c.badge, 0x1a1a1a),
            (c.key_black, 0x1e1e1e),
            (c.seam, 0x262626),
            (c.field, 0x2a2a2a),
            (c.row_line, 0x303030),
            (c.bg, 0x323232),
            (c.bar, 0x373737),
            (c.panel, 0x3d3d3d),
            (c.raised, 0x454545),
            (c.select, 0x4a4a4a),
            (c.dim_line, 0x4d4d4d),
        ] {
            assert_eq!(got, hex(want), "{want:06x}");
        }
        // Le texte, exact : le genlist_fg de REAPER (#c8c8c8) n'y est pour
        // rien.
        for (got, want) in [
            (c.tick, 0x6a6a6a),
            (c.faint, 0x8a8a8a),
            (c.dim, 0xa8a8a8),
            (c.label, 0xbdbdbd),
            (c.text, 0xdcdcdc),
            (c.text_hi, 0xe6e6e6),
            (c.bright, 0xf0f0f0),
        ] {
            assert_eq!(got, hex(want), "{want:06x}");
        }
        // La famille de l'accent, a un niveau pres.
        for (got, want) in [
            (c.on_accent, 0x0d2a23),
            (c.accent_beat, 0x3fd6b0),
            (c.value, 0x5fe0c0),
            (c.accent_dark, 0x1f7f69),
        ] {
            assert!(close(got, hex(want), 1), "{got:?} pour {want:06x}");
        }
        assert_eq!(c.warn, hex(0xe8a33d));
    }

    #[test]
    fn fonts_keep_their_fractional_tracking() {
        let t = Tokens::of(&his());
        let caps = t.font(Role::Caps);
        assert_eq!((caps.font.px, caps.font.weight), (11, 600));
        assert!((caps.track - 0.55).abs() < 1e-6);
        assert!((t.font(Role::Seg).track - 0.4).abs() < 1e-6);
        assert!((t.font(Role::Band).track - 0.6).abs() < 1e-6);
        // A 125 % : 0,6875 px, pas 1.
        let mut th = his();
        th.scale = 1.25;
        let t = Tokens::of(&th);
        assert!((t.font(Role::Caps).track - 0.6875).abs() < 1e-6);
        assert_eq!(t.font(Role::Caps).font.px, 14);
        assert_eq!(t.r.panel, 8.0);
    }

    #[test]
    fn a_light_theme_keeps_its_contrast() {
        let mut th = his();
        th.bg = hex(0xd8d8d8);
        let c = Tokens::of(&th).c;
        assert!(luma(c.text) < 0.3 && luma(c.bright) < luma(c.text));
        assert!(luma(c.badge) < 0.3, "la bulle reste sombre");
        assert!(luma(c.seam) < luma(c.bg) && luma(c.panel) > luma(c.bg));
    }

    #[test]
    fn a_text_estimate_is_near_segoe_ui() {
        let t = Tokens::of(&his());
        // « SEQUENCER » en 11/600 .05em : 82 px environ sur la maquette
        // (MODULATORS), 71 pour SEQUENCER.
        let w = t.text_w(Role::Caps, "MODULATORS");
        assert!((76.0..=90.0).contains(&w), "{w}");
        let w = t.text_w(Role::Label, "Step 1/16");
        assert!((40.0..=52.0).contains(&w), "{w}");
    }
}
