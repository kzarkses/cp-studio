//! Les couleurs de la Session, et ses deux menus de vue (« ... », le master).
//!
//! UNE palette pour tout (`cp_session::PALETTE`), a meme les menus : une
//! piste, un clip, une scene se colorent en un clic, sans sous-menu ni nom de
//! couleur. La ligne en haut d'une colonne et la touche C l'ouvrent aussi.
//! Plusieurs pistes ou plusieurs cases choisies : toutes la prennent.

use cp_session::{PALETTE, color_chip, color_id};
use cp_sessionview::{Act, Paint, Tool};
use cp_sys::ui::MenuEntry;

use crate::App;
use crate::color::{custom_color, swatch_of};

/// Les choix d'un menu qui sont des couleurs.
const CHIP: u32 = 200;
const NONE: u32 = 299;

/// « ... » (ses numeros a lui : le menu porte aussi celui de la fenetre).
const M_TOOL: u32 = 400;
const M_MASTER: u32 = 450;
const M_AUTO: u32 = 451;
const M_HELP: u32 = 452;

/// L'ordre des couleurs donnees seules : les teintes franches, puis les
/// claires, puis les sourdes (les gris restent a la main).
fn auto_order() -> impl Iterator<Item = usize> {
    (9..16).chain(17..24).chain(1..8)
}

/// Une couleur par piste sans couleur : la premiere que personne ne porte ;
/// toutes prises, on recommence.
fn auto_colors(used: &[Option<usize>], n: usize) -> Vec<usize> {
    let free: Vec<usize> = auto_order().filter(|i| !used.contains(&Some(*i))).collect();
    let all: Vec<usize> = auto_order().collect();
    free.iter()
        .chain(all.iter().cycle())
        .take(n)
        .copied()
        .collect()
}

/// Le choix `id` des rangees de couleurs : une pastille, ou aucune couleur ;
/// `None` : ce n'est pas une couleur.
pub(crate) fn chip_of(id: u32) -> Option<Option<usize>> {
    match id {
        NONE => Some(None),
        k if (CHIP..CHIP + PALETTE.len() as u32).contains(&k) => Some(Some((k - CHIP) as usize)),
        _ => None,
    }
}

impl App {
    /// La pastille de `what`, et si elle n'a aucune couleur.
    fn ses_color_of(&self, what: Paint) -> (Option<usize>, bool) {
        let kept = |c: Option<u8>| (c.and_then(color_chip), c.is_none());
        match what {
            Paint::Track(col) => {
                let v = self
                    .ses_guid(col)
                    .and_then(|g| self.r.track_value(&g, "I_CUSTOMCOLOR"))
                    .unwrap_or(0.0);
                (swatch_of(v), v as i64 & 0x0100_0000 == 0)
            }
            Paint::Cell { col, scene } => kept(self.ses.ses.clip(col, scene).and_then(|c| c.color)),
            Paint::Scene(s) => kept(self.ses.ses.scene_color(s)),
        }
    }

    /// Les rangees d'un menu qui colorent `what`.
    pub(crate) fn ses_color_rows(&self, what: Paint) -> [MenuEntry; 2] {
        let (on, none) = self.ses_color_of(what);
        let text = match what {
            Paint::Cell { .. } => "Track color",
            _ => "No color",
        };
        [
            MenuEntry::Colors {
                base: CHIP,
                colors: PALETTE.to_vec(),
                on,
            },
            MenuEntry::check(NONE, text, none),
        ]
    }

    /// La palette seule (la touche C, la ligne d'une colonne).
    pub(super) fn ses_color_menu(&mut self, what: Paint, x: f32, y: f32) {
        let e = self.ses_color_rows(what);
        let id = self.ses_tree(x, y, &e);
        self.ses_color_pick(what, id);
    }

    /// Le choix `id` d'un menu, si c'est une couleur.
    pub(super) fn ses_color_pick(&mut self, what: Paint, id: u32) {
        if let Some(chip) = chip_of(id) {
            self.ses_paint(what, chip);
        }
    }

    pub(super) fn ses_paint(&mut self, what: Paint, chip: Option<usize>) {
        match what {
            Paint::Track(col) => {
                let r = self.r;
                let Some(g) = self.ses_guid(col) else { return };
                // Elle est parmi les choisies : toutes.
                let mut to = r.selected_track_guids();
                if !to.contains(&g) {
                    to = vec![g];
                }
                let v = chip.map_or(0.0, |i| custom_color(PALETTE[i]));
                r.undo_begin();
                for g in &to {
                    r.set_track_value(g, "I_CUSTOMCOLOR", v);
                }
                r.undo_end("CP Session: track color", 1);
                r.update_arrange();
                self.ses_refresh_tracks();
            }
            Paint::Cell { col, scene } => {
                let mut to = self.ses.ses.sel_cells();
                if !to.contains(&(col, scene)) {
                    to = vec![(col, scene)];
                }
                for (c, s) in to {
                    if let Some(clip) = self.ses.ses.clip_mut(c, s) {
                        clip.color = chip.map(color_id);
                    }
                }
                self.ses.ses.dirty += 1;
            }
            Paint::Scene(s) => self.ses.ses.set_scene_color(s, chip.map(color_id)),
        }
        self.ses.view.mark();
    }

    /// Une couleur a chaque piste qui n'en a pas. Un pas d'annulation.
    fn ses_color_tracks(&mut self) {
        let r = self.r;
        let cols = &self.ses.ses.cols;
        let bare: Vec<String> = (cols.iter())
            .filter(|c| !c.held && c.track.color.is_none())
            .map(|c| c.track.guid.clone())
            .collect();
        if bare.is_empty() {
            self.ses_say("Every track has a color");
            return;
        }
        let used: Vec<Option<usize>> = (cols.iter())
            .filter_map(|c| c.track.color)
            .map(|c| swatch_of(custom_color(c)))
            .collect();
        r.undo_begin();
        for (g, i) in bare.iter().zip(auto_colors(&used, bare.len())) {
            r.set_track_value(g, "I_CUSTOMCOLOR", custom_color(PALETTE[i]));
        }
        r.undo_end("CP Session: color the tracks", 1);
        r.update_arrange();
        self.ses_refresh_tracks();
    }

    /// Le master se montre, ou se cache (garde).
    pub(super) fn ses_master_show(&mut self, on: bool) {
        self.ses.master = on;
        self.ses_keep("ses_master", if on { "1" } else { "0" });
        self.ses_strips(true);
        self.ses.view.mark();
    }

    pub(super) fn ses_master_menu(&mut self, x: f32, y: f32) {
        let e = [
            MenuEntry::item(1, "FX chain"),
            MenuEntry::check(3, "Scope", self.ses.view.scope.is_some()),
            MenuEntry::Sep,
            MenuEntry::item(2, "Hide the Master"),
        ];
        match self.ses_tree(x, y, &e) {
            1 => self.ses_act(Act::OpenChain(self.ses.ses.cols.len())),
            2 => self.ses_master_show(false),
            3 => self.mini_session_show(self.ses.view.scope.is_none()),
            _ => {}
        }
    }

    /// « ... » : ce que la barre n'a pas pu montrer, puis la vue.
    pub(super) fn ses_more_menu(&mut self, x: f32, y: f32) {
        let th = self.ses_theme();
        let off = self.ses.view.tools_off(&self.ses.ses, &th);
        let q = format!("Launch: {}", self.ses.ses.q.label());
        let count = match self.ses.ses.in_bars {
            0 => "In: the next bar".to_string(),
            n => format!("In: {}", cp_sessionview::bars(n)),
        };
        let rec = match self.ses.ses.rec_bars {
            0 => "Rec: until you click again".to_string(),
            n => format!("Rec: {}", cp_sessionview::bars(n)),
        };
        let mut e: Vec<MenuEntry> = off
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let id = M_TOOL + i as u32;
                match t {
                    Tool::StopAll => MenuEntry::item(id, "Stop every clip"),
                    Tool::ArrangeRec => {
                        MenuEntry::check(id, "Record into the arrangement", self.ses.ses.arr_rec)
                    }
                    Tool::Overdub => MenuEntry::item(id, "Overdub"),
                    Tool::Capture => MenuEntry::item(id, "Capture as a scene"),
                    Tool::Panic => MenuEntry::item(id, "Panic"),
                    Tool::Quant => MenuEntry::item(id, q.clone()),
                    Tool::In => MenuEntry::item(id, count.clone()),
                    Tool::Rec => MenuEntry::item(id, rec.clone()),
                    Tool::Clock => MenuEntry::check(
                        id,
                        "Follow the transport",
                        self.ses.ses.clock == cp_session::ClockMode::Follow,
                    ),
                    _ => MenuEntry::Sep,
                }
            })
            .collect();
        if !e.is_empty() {
            e.push(MenuEntry::Sep);
        }
        e.extend([
            MenuEntry::check(M_MASTER, "Master", self.ses.master),
            MenuEntry::item(M_AUTO, "Color the tracks"),
            MenuEntry::Sep,
            MenuEntry::item(M_HELP, "Keys and gestures"),
            MenuEntry::Sub("Window".into(), self.ses_place_entries()),
        ]);
        match self.ses_tree(x, y, &e) {
            0 => {}
            M_MASTER => self.ses_master_show(!self.ses.master),
            M_AUTO => self.ses_color_tracks(),
            M_HELP => self.ses_help(x, y),
            k if (M_TOOL..M_MASTER).contains(&k) => {
                let sel = self.ses.ses.sel.0;
                let a = match off.get((k - M_TOOL) as usize) {
                    Some(Tool::StopAll) => Act::StopAll,
                    Some(Tool::ArrangeRec) => Act::ArrangeRec,
                    Some(Tool::Overdub) => Act::Overdub(sel),
                    Some(Tool::Capture) => Act::Capture,
                    Some(Tool::Panic) => Act::Panic,
                    Some(Tool::Quant) => Act::QuantMenu { x, y },
                    Some(Tool::In) => Act::InMenu { x, y },
                    Some(Tool::Rec) => Act::RecMenu { x, y },
                    Some(Tool::Clock) => Act::ToggleClock,
                    _ => return,
                };
                self.ses_act(a);
            }
            k => self.ses_place_pick(k),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_get_colors_nobody_wears() {
        // Rouge et bleu pris : ni l'un ni l'autre, et tous differents.
        let v = auto_colors(&[Some(9), Some(14), None], 19);
        assert!(!v.contains(&9) && !v.contains(&14));
        let mut u = v.clone();
        u.sort_unstable();
        u.dedup();
        assert_eq!(u.len(), 19);
        // Jamais un gris.
        assert!(v.iter().all(|i| i % 8 != 0));
        // Plus de pistes que de couleurs : on recommence.
        assert_eq!(auto_colors(&[], 40).len(), 40);
    }
}
