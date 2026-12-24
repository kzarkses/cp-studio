//! La WorkStation : LA PISTE, et de quoi en changer sans sortir de la vue.
//!
//! Changer de piste CHOISIT la piste dans REAPER, elle seule, comme un clic
//! sur sa tranche : aucun pas d'annulation, rien qui sonne autrement. La vue
//! y va tout de suite ([`App::fxc_go`]) : verrouillee, son verrou la suit.
//!
//! Ce que la barre montre (numero, nom, couleur, et la piste de REAPER quand
//! c'est une autre) se relit au battement, jamais a chaque image.

use cp_fxc::slots::fx_kind;
use cp_fxcview::{Ctl, Tag};
use cp_gfx::{Color, rgb};
use cp_sys::fxb::MASTER;
use cp_ui::pop::{NEW_TRACK, Out, Pop, TrackRow};

use crate::App;
use crate::fxc_settings::POP_TRACKS;

/// Ce que la barre sait des pistes.
#[derive(Debug, Default)]
pub(crate) struct Nav {
    /// La piste montree.
    pub(crate) shown: Option<Tag>,
    /// Celle de REAPER, quand c'est une autre.
    pub(crate) away: Option<Tag>,
    /// Le GUID de chaque ligne de la liste ouverte.
    ids: Vec<String>,
    /// La piste qu'on renomme (la vue peut en changer pendant qu'on tape).
    naming: String,
}

/// Une piste qu'on peut choisir.
struct Row {
    guid: String,
    row: TrackRow,
}

fn color_of(c: (u8, u8, u8)) -> Color {
    rgb(c.0, c.1, c.2)
}

/// La ou mene un pas de `by` depuis `at` (aucune : on entre par un bout)
/// dans une liste de `n` ; `None` : on y est deja.
fn step_to(at: Option<usize>, n: usize, by: i32, wrap: bool) -> Option<usize> {
    if n == 0 || by == 0 {
        return None;
    }
    let (n, by) = (n as i64, by as i64);
    let to = match at {
        None if by > 0 => 0,
        None => n - 1,
        Some(i) if wrap => (i as i64 + by).rem_euclid(n),
        Some(i) => (i as i64 + by).clamp(0, n - 1),
    };
    (Some(to as usize) != at).then_some(to as usize)
}

/// Les retraits d'une suite de pistes, depuis leur `I_FOLDERDEPTH` : combien
/// de dossiers contiennent chacune, et si elle en ouvre un.
fn depths(marks: impl Iterator<Item = i32>) -> Vec<(u8, bool)> {
    let mut d = 0i32;
    marks
        .map(|m| {
            let at = (d.clamp(0, 255) as u8, m > 0);
            d = (d + m).max(0);
            at
        })
        .collect()
}

impl App {
    /// Les pistes du projet qu'on peut choisir, dans l'ordre : celles qui ne
    /// se voient ni dans l'arrangement ni dans la console restent cachees
    /// (sauf la presente). `marks` : lire aussi lesquelles ont une
    /// WorkStation.
    fn fxc_tracks(&self, marks: bool) -> Vec<Row> {
        let r = self.r;
        let all = r.session_tracks(false);
        let inset = depths(all.iter().map(|t| t.depth));
        all.into_iter()
            .zip(inset)
            .filter_map(|(t, (depth, folder))| {
                // Par son rang : la chercher par son GUID relirait tout le
                // projet pour chaque piste, a chaque cran de molette.
                let tk = r.xc_track_index(t.index as usize)?;
                let seen = t.show || r.xc_track_value(tk, "B_SHOWINTCP") != 0.0;
                if !seen && t.guid != self.fxc.guid {
                    return None;
                }
                let num = t.index as u32 + 1;
                Some(Row {
                    row: TrackRow {
                        id: 0,
                        num,
                        name: if t.name.is_empty() {
                            format!("Track {num}")
                        } else {
                            t.name
                        },
                        color: t.color.map(color_of),
                        depth,
                        folder,
                        ws: marks && self.fxc_has_ws(tk, &t.guid),
                        armed: t.armed,
                        muted: t.mute,
                        solo: t.solo,
                    },
                    guid: t.guid,
                })
            })
            .collect()
    }

    /// Cette piste a une WorkStation : une de ses cles, ou un de ses effets.
    fn fxc_has_ws(&self, t: cp_sys::fxc::Tk, guid: &str) -> bool {
        self.fxc_stored_at(t, guid).is_some()
            || cp_fxc::init::work_keys()
                .any(|k| self.r.xc_track_ext(t, k).is_some_and(|v| !v.is_empty()))
            || (0..self.r.xc_fx_count(t)).any(|i| fx_kind(&self.r.xc_fx_name(t, i)).ours())
    }

    fn fxc_tag(&self, guid: &str) -> Option<Tag> {
        let t = self.r.xc_track(guid)?;
        let (name, color) = self.r.xc_track_name(t);
        Some(Tag {
            num: self.r.xc_track_number(t).max(0) as u32,
            name,
            color: color.map(color_of),
        })
    }

    /// Relit ce que la barre dit : la piste montree (son nom, sa couleur, son
    /// rang changent dans REAPER), et celle de REAPER si c'est une autre.
    pub(crate) fn fxc_track_watch(&mut self) {
        let shown = self.fxc.tk.and_then(|_| self.fxc_tag(&self.fxc.guid));
        let away = (self.r.fx_selected_track())
            .filter(|g| *g != self.fxc.guid && shown.is_some())
            .and_then(|g| self.fxc_tag(&g));
        let nav = &mut self.fxc.nav;
        if nav.shown != shown || nav.away != away {
            (nav.shown, nav.away) = (shown, away);
            self.fxc.view.mark();
        }
    }

    /// Va sur cette piste : elle seule choisie dans REAPER, montree ici. Le
    /// verrou ferme vient avec.
    pub(crate) fn fxc_go(&mut self, guid: &str) {
        if self.fxc.view.dragging() {
            return;
        }
        let Some(t) = self.r.xc_track(guid) else {
            return;
        };
        self.r.select_only_track(guid);
        if self.fxc.guid != guid {
            self.fxc_arrive(Some(t), guid.to_string());
        }
        self.fxc_track_watch();
    }

    /// La piste d'a cote (la maitre n'en est pas : la liste y mene).
    pub(crate) fn fxc_track_step(&mut self, by: i32, wrap: bool) {
        let all = self.fxc_tracks(false);
        let at = all.iter().position(|t| t.guid == self.fxc.guid);
        if let Some(i) = step_to(at, all.len(), by, wrap) {
            let g = all[i].guid.clone();
            self.fxc_go(&g);
        }
    }

    /// La piste choisie dans REAPER.
    pub(crate) fn fxc_track_join(&mut self) {
        if let Some(g) = self.r.fx_selected_track() {
            self.fxc_go(&g);
        }
    }

    /// La liste des pistes, sous le nom.
    pub(crate) fn fxc_track_list(&mut self) {
        let mut all = vec![Row {
            guid: MASTER.into(),
            row: TrackRow {
                name: "Master".into(),
                ws: (self.r.xc_track(MASTER)).is_some_and(|t| self.fxc_has_ws(t, MASTER)),
                ..TrackRow::default()
            },
        }];
        all.extend(self.fxc_tracks(true));
        let mut cur = None;
        for (i, t) in all.iter_mut().enumerate() {
            t.row.id = i as u32;
            if t.guid == self.fxc.guid {
                cur = Some(i as u32);
            }
        }
        let (ids, rows): (Vec<_>, Vec<_>) = all.into_iter().map(|t| (t.guid, t.row)).unzip();
        self.fxc.nav.ids = ids;
        let view = &mut self.fxc.view;
        let (x, y) = (view.items().iter())
            .find(|i| i.ctl == Ctl::TrackField)
            .map_or(view.mouse, |i| (i.r.x, i.r.bottom() + 2.0));
        view.open_pop(Pop::tracks(POP_TRACKS, rows, cur, x, y));
        self.fxc_kick();
    }

    pub(crate) fn fxc_track_out(&mut self, out: &Out) {
        let ids = std::mem::take(&mut self.fxc.nav.ids);
        match out {
            Out::Pick(NEW_TRACK) => self.fxc_track_new(),
            Out::Pick(i) => {
                if let Some(g) = ids.get(*i as usize) {
                    self.fxc_go(g);
                }
            }
            _ => {}
        }
    }

    /// Une piste neuve, au bout du projet, montree tout de suite.
    pub(crate) fn fxc_track_new(&mut self) {
        let r = self.r;
        let n = r.session_tracks(false).len() as i32;
        r.undo_begin();
        let g = r.insert_track(n, "");
        if let Some(g) = &g {
            r.select_only_track(g);
        }
        r.undo_end("New track", -1);
        if let Some(g) = g {
            self.fxc_go(&g);
        }
    }

    /// Renomme la piste montree (une saisie maison).
    pub(crate) fn fxc_track_rename(&mut self) {
        let Some(tag) = self.fxc.nav.shown.clone().filter(|t| t.num > 0) else {
            return;
        };
        // Sans nom a elle : la saisie part vide.
        let cur = if tag.number().is_empty() {
            ""
        } else {
            &tag.name
        };
        let Some(name) = self.fxc_ask("Rename track", "Name", cur) else {
            self.fxc.nav.naming = self.fxc.guid.clone();
            return;
        };
        let g = std::mem::take(&mut self.fxc.nav.naming);
        let r = self.r;
        r.undo_begin();
        r.set_track_name(&g, &name);
        r.undo_end("Rename track", -1);
        self.fxc_track_watch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_wraps_or_stops() {
        // Une touche fait le tour, la molette s'arrete aux bouts.
        assert_eq!(step_to(Some(0), 3, 1, true), Some(1));
        assert_eq!(step_to(Some(2), 3, 1, true), Some(0));
        assert_eq!(step_to(Some(0), 3, -1, true), Some(2));
        assert_eq!(step_to(Some(2), 3, 1, false), None);
        assert_eq!(step_to(Some(0), 3, -4, false), None);
        assert_eq!(step_to(Some(0), 3, 9, false), Some(2));
        // D'ailleurs (rien, la maitre) : par un bout.
        assert_eq!(step_to(None, 3, 1, true), Some(0));
        assert_eq!(step_to(None, 3, -1, false), Some(2));
        // Seule au monde.
        assert_eq!(step_to(Some(0), 1, 1, true), None);
        assert_eq!(step_to(None, 0, 1, true), None);
    }

    #[test]
    fn folders_indent_what_they_hold() {
        // Un dossier, un dossier dedans dont la derniere piste ferme les
        // deux, une piste seule.
        let d = depths([1, 0, 1, -2, 0].into_iter());
        assert_eq!(
            d,
            [(0, true), (1, false), (1, true), (2, false), (0, false)]
        );
        // Un projet abime (il ferme plus qu'il n'ouvre) ne descend pas sous
        // zero.
        assert_eq!(depths([-3, 0].into_iter()), [(0, false), (0, false)]);
    }
}
