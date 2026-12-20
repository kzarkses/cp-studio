//! Le selecteur de couleur : la touche C de Cedric (l'ancien
//! `CP_ColorPicker.lua`, efface le 20 novembre). Une grille de pastilles a
//! la souris, posee sur l'ecran par CP Transport (qui tient la souris le
//! temps du choix). Elle colore les pistes choisies, sinon les items
//! choisis (comme l'ancien : la piste passe avant l'item). Un clic sur une
//! pastille colore et ferme ; « Default » rend la couleur du theme ;
//! Echap ou un clic dehors ferment sans rien changer. Un pas d'annulation.

use cp_sys::ui;

use crate::App;

/// La palette de l'ancien selecteur : huit teintes sur trois clartes.
pub(crate) const PALETTE: [(u8, u8, u8); 24] = [
    (0x7A, 0x7A, 0x7A),
    (0x9E, 0x4B, 0x4B),
    (0xA6, 0x68, 0x3C),
    (0x9E, 0x8E, 0x3C),
    (0x4E, 0x8E, 0x4E),
    (0x3C, 0x8E, 0x8E),
    (0x3C, 0x5E, 0x9E),
    (0x6E, 0x4B, 0x9E),
    (0xB0, 0xB0, 0xB0),
    (0xC2, 0x4B, 0x4B),
    (0xD0, 0x7A, 0x2E),
    (0xC9, 0xB2, 0x3A),
    (0x4F, 0xB0, 0x4F),
    (0x3F, 0xB0, 0xB0),
    (0x3F, 0x6E, 0xC9),
    (0x8A, 0x4B, 0xC2),
    (0xDA, 0xDA, 0xDA),
    (0xE8, 0x8A, 0x8A),
    (0xF0, 0xB3, 0x6B),
    (0xED, 0xD8, 0x7A),
    (0x8F, 0xD9, 0x8F),
    (0x7E, 0xD9, 0xD9),
    (0x7E, 0x9D, 0xE8),
    (0xB7, 0x8A, 0xE8),
];

/// `I_CUSTOMCOLOR` d'une couleur : la couleur native de Windows (rouge en
/// bas) et le drapeau « couleur choisie ».
pub(crate) fn custom_color(c: (u8, u8, u8)) -> f64 {
    let native = c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16;
    (native | 0x0100_0000) as f64
}

/// La pastille d'une valeur `I_CUSTOMCOLOR`, si elle en est une.
pub(crate) fn swatch_of(v: f64) -> Option<usize> {
    let v = v as i64 as u32;
    if v & 0x0100_0000 == 0 {
        return None;
    }
    let c = (
        (v & 0xFF) as u8,
        (v >> 8 & 0xFF) as u8,
        (v >> 16 & 0xFF) as u8,
    );
    PALETTE.iter().position(|&p| p == c)
}

impl App {
    /// Ouvre le selecteur a la souris (CP Transport le pose et rejoue le
    /// geste avec le choix).
    pub(crate) fn color_open(&mut self) {
        if self.tp.view.is_none() {
            return;
        }
        let (sx, sy) = ui::cursor_pos();
        self.transport_act(cp_transport::Act::ColorPicker { sx, sy });
    }

    /// Le geste du selecteur : ouvrir la grille, puis, rejoue avec le choix,
    /// colorer.
    pub(crate) fn color_pick(&mut self, sx: i32, sy: i32) {
        let Some(h) = self.tp.view.as_ref().map(|v| v.hwnd) else {
            return;
        };
        let r = self.r;
        let tracks = r.selected_track_guids();
        let items = if tracks.is_empty() {
            r.selected_item_guids()
        } else {
            Vec::new()
        };
        let (title, cur) = if let Some(g) = tracks.first() {
            let t = if tracks.len() == 1 {
                "Track color".to_string()
            } else {
                format!("Color of {} tracks", tracks.len())
            };
            (t, r.track_value(g, "I_CUSTOMCOLOR").and_then(swatch_of))
        } else if let Some(g) = items.first() {
            let t = if items.len() == 1 {
                "Item color".to_string()
            } else {
                format!("Color of {} items", items.len())
            };
            (t, r.item_value(g, "I_CUSTOMCOLOR").and_then(swatch_of))
        } else {
            return;
        };
        let id = self.tp.sp.swatches(h, sx, sy, &title, &PALETTE, 8, cur);
        if id == 0 {
            return;
        }
        let v = if id == cp_ui::pop::SWATCH_DEFAULT {
            0.0
        } else {
            match PALETTE.get(id as usize - 1) {
                Some(&c) => custom_color(c),
                None => return,
            }
        };
        r.undo_begin();
        for g in &tracks {
            r.set_track_value(g, "I_CUSTOMCOLOR", v);
        }
        for g in &items {
            r.set_item_value(g, "I_CUSTOMCOLOR", v);
        }
        r.undo_end(
            if tracks.is_empty() {
                "CP Studio: item color"
            } else {
                "CP Studio: track color"
            },
            if tracks.is_empty() { 4 } else { 1 },
        );
        r.update_arrange();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_couleur_et_sa_pastille() {
        for (i, &c) in PALETTE.iter().enumerate() {
            assert_eq!(swatch_of(custom_color(c)), Some(i));
        }
        // La couleur du theme, une couleur hors de la palette : aucune.
        assert_eq!(swatch_of(0.0), None);
        assert_eq!(swatch_of(custom_color((1, 2, 3))), None);
        // Le rouge est en bas (COLORREF de Windows).
        assert_eq!(custom_color((0x10, 0x20, 0x30)) as u32, 0x0130_2010);
    }
}
