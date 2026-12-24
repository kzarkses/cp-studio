//! L'auto-test du panneau (la phase `EditPanel` de `reaper-test`) : une case
//! d'un ancien projet qui se relit pareil, FEEL sur une case qui joue, le
//! cadenas, un item audio et une case audio ecrite dans l'arrangement, relus
//! dans REAPER.

use super::*;

/// Une case telle qu'un projet d'avant FEEL l'ecrit : huit coups par mesure.
const OLD: &str = "CPC1|kind=midi|name=Bass|bars=1|notes=0,0.2,36,100;0.5,0.2,38,90;1,0.2,36,100;\
                   1.5,0.2,38,90;2,0.2,36,100;2.5,0.2,38,90;3,0.2,36,100;3.5,0.2,38,90|\
                   probs=100;100;100;100;100;100;100;90";
const SCENE: usize = 4;

impl App {
    /// `what` : « pas piste [item] ».
    pub(crate) fn ed_panel_selftest(&mut self, what: &str) -> String {
        let w: Vec<&str> = what.splitn(3, ' ').collect();
        let (Some(step), Some(g)) = (w.first(), w.get(1)) else {
            return "panel args=0".into();
        };
        self.ses_refresh_tracks();
        let Some(col) = self.ses.ses.col_of(g) else {
            return "panel col=0".into();
        };
        let bit = |b: bool| b as u8;
        match *step {
            "open" => {
                let id = self.ses.ses.fresh_id();
                let Some(c) = SClip::from_cpc1(OLD, &mut || id) else {
                    return "panel old=0".into();
                };
                self.ses.ses.put(col, SCENE, c.clone());
                self.ed_open_cell(g, SCENE, &c);
                // Un geste qui ne change rien : la case est la meme, sans pas.
                self.ed_act(vec![Act::CellCommit("Nothing")]);
                let now = self.ed_cell_clip(g, SCENE);
                let same = now.as_ref() == Some(&c);
                let still = self.ed.hist.undo().is_none();
                // Ce qui a change, pour le journal.
                if let Some(n) = now.filter(|_| !same) {
                    let (a, b) = (c.to_cpc1(), n.to_cpc1());
                    self.host
                        .info(&format!("Panneau : relue {a} ; reecrite {b}"));
                }
                let info = self.ed.ed.info.as_ref();
                let info = info.is_some_and(|i| i.named == "Bass" && i.bars == 1.0);
                // (Arrange Rec, juste avant, l'a mise sur le transport.)
                self.ses.ses.clock = cp_session::ClockMode::Free;
                self.ses.ses.q = cp_session::Quant::Off;
                self.ses_with(|s, e| s.launch(e, col, SCENE));
                format!(
                    "panel old={} still={} info={}",
                    bit(same),
                    bit(still),
                    bit(info)
                )
            }
            "count" => {
                let port = self.ses.ses.cols[col].port;
                let state = self.host.lane_query(port).map_or(-1, |l| l.state);
                format!("panel state={state} sent={}", self.host.midi_sent(port))
            }
            // La chance de tout le clip a zero : plus rien n'arrive.
            "feel" => {
                if let Some(m) = self.ed.ed.midi_mut() {
                    m.feel.chance = 0.0;
                }
                self.ed_act(vec![Act::CellLive]);
                self.ed_flush();
                self.ed_act(vec![Act::CellCommit("Chance")]);
                let c = self.ed_cell_clip(g, SCENE);
                format!("panel feel={}", c.map_or(-1.0, |c| c.feel.chance))
            }
            "undo" => {
                self.ed_act(vec![Act::Undo]);
                let c = self.ed_cell_clip(g, SCENE);
                let seen = self.ed.ed.midi().map_or(-1.0, |m| m.feel.chance);
                let kept = c.map_or(-1.0, |c| c.feel.chance);
                format!("panel feel={kept} seen={seen}")
            }
            "lock" => {
                let id = self.ses.ses.fresh_id();
                let c = SClip::midi(id, 1.0, Vec::new());
                self.ses.ses.put(col, SCENE + 1, c.clone());
                let was = self.ed.ed.item().map(str::to_string);
                self.ed.ed.lock = true;
                self.ed_act(vec![Act::Lock(true)]);
                self.ed_open_cell(g, SCENE + 1, &c);
                let kept = was.is_some() && self.ed.ed.item() == was.as_deref();
                self.ed.ed.lock = false;
                self.ed_act(vec![Act::Lock(false)]);
                self.ed_open_cell(g, SCENE + 1, &c);
                let freed = self.ed.ed.item() != was.as_deref();
                format!("panel locked={} freed={}", bit(kept), bit(freed))
            }
            "item" => self.ed_item_selftest(w.get(2).copied().unwrap_or_default()),
            "arr" => self.ed_arr_selftest(col, g, w.get(2).copied().unwrap_or_default()),
            _ => {
                self.ses_with(|s, e| s.panic(e));
                let g = g.to_string();
                self.ses.ses.cells.retain(|k, _| k.0 != g);
                self.ed_gone();
                self.queue(WinOp::EdClose);
                "panel closed".into()
            }
        }
    }

    /// Un item audio : a l'envers, deux fois plus vite, a droite ; relus dans
    /// REAPER, puis annules.
    fn ed_item_selftest(&mut self, item: &str) -> String {
        let r = self.r;
        let sel = r.selected_item_guids();
        let Some(was) = r.item_info(item).filter(|_| self.ed_load(item, true)) else {
            return "panel item=0".into();
        };
        let set = |a: &mut App, f: fn(&mut Audio), acts: Vec<Act>| {
            if let Some(au) = a.ed.ed.audio_mut() {
                f(au);
            }
            a.ed_act(acts);
            a.r.item_info(item)
        };
        let rev = set(self, |a| a.reverse = !a.reverse, vec![Act::AudioReverse]);
        let rev = rev.is_some_and(|i| i.reverse)
            && self.ed.ed.audio().is_some_and(|a| a.reverse)
            && r.selected_item_guids() == sel;
        let live = |l| vec![Act::AudioLive, Act::AudioCommit(l)];
        let fast = set(self, |a| a.rate = 2.0, live("Rate"));
        let fast = fast.is_some_and(|i| (i.len * 2.0 - was.len).abs() < 1e-6 && i.rate == 2.0);
        let pan = set(self, |a| a.pan = 0.5, live("Pan"));
        let pan = pan.is_some_and(|i| i.pan == 0.5);
        for _ in 0..3 {
            self.ed_act(vec![Act::Undo]);
        }
        let back = r.item_info(item).as_ref() == Some(&was);
        format!(
            "panel reverse={} rate={} pan={} back={}",
            rev as u8, fast as u8, pan as u8, back as u8
        )
    }

    /// Une case audio a l'envers, regions et reglages, ecrite dans
    /// l'arrangement : ce que REAPER en garde.
    fn ed_arr_selftest(&mut self, col: usize, g: &str, wav: &str) -> String {
        let r = self.r;
        let id = self.ses.ses.fresh_id();
        let mut c = SClip::audio(id, wav);
        if let Kind::Audio(a) = &mut c.kind {
            // Le fichier fait une seconde : la region finit a 0,1 s du bout.
            (a.offs, a.len) = (0.3, 0.6);
            a.tempo = cp_session::TempoMode::None;
            (a.gain, a.pan, a.pitch, a.reverse) = (0.5, -0.5, 7.0, true);
            (a.fade_in, a.fade_out) = (0.05, 0.1);
        }
        let Kind::Audio(a) = c.kind.clone() else {
            return "panel arr=0".into();
        };
        self.ses.ses.put(col, SCENE + 2, c);
        let Some(p) = self.ses_with(|s, e| s.one_pass(e, col, SCENE + 2)) else {
            // Le fichier se charge : a redemander.
            return "panel arr=wait".into();
        };
        let was = r.state_count();
        let n = self.ses_put_audio(&p, &a, g, 400.0);
        let at = r.qn_to_time(400.0);
        let snap = r.snapshot_tracks(&[], &[], &|_| true);
        let info = snap
            .iter()
            .filter(|t| t.guid == g)
            .flat_map(|t| &t.items)
            .filter_map(|i| r.item_info(&i.guid))
            .find(|i| (i.pos - at).abs() < 1e-6);
        let near = |x: f64, y: f64| (x - y).abs() < 1e-3;
        let ok = info.as_ref().is_some_and(|i| {
            i.reverse
                && near(i.offs, 0.1)
                && near(i.vol, 0.5)
                && near(i.pan, -0.5)
                && near(i.pitch, 7.0)
                && near(i.fade_in, 0.05)
                && near(i.len, 0.6)
        });
        format!(
            "panel arr={} n={n} wrote={} | {info:?}",
            ok as u8,
            (r.state_count() != was) as u8
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::panel::midi_of;
    use super::*;

    /// L'ancien texte de l'auto-test se relit, se montre et se reecrit pareil.
    #[test]
    fn un_ancien_texte_se_relit_pareil() {
        let c = SClip::from_cpc1(OLD, &mut || 1).unwrap();
        assert_eq!((c.notes().len(), c.notes()[7].prob), (8, 90));
        assert_eq!(c.feel, cp_editview::cp_roll::feel::Feel::default());
        assert_eq!(SClip::from_cpc1(&c.to_cpc1(), &mut || 1).as_ref(), Some(&c));
        let m = midi_of(&c, "k".into(), "x".into(), 4.0);
        assert_eq!((m.roll.notes.len(), m.qn1), (8, 4.0));
    }
}
