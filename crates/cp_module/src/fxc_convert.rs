//! Une piste du Sound Gen devient une piste de CP Source : la conversion
//! (`cp_fxc::convert`, pure) appliquee dans REAPER, en un pas d'annulation.
//!
//! Quand la WorkStation arrive sur une piste qui porte un Sound Gen et pas CP
//! Source (`fxc_arrive`, apres l'adoption ; REAPER a l'arret, sinon au
//! battement suivant), ou quand un preset rend un Sound Gen (dans le pas
//! d'annulation du preset) :
//! 1. les reglages bruts du Sound Gen (sans leur forme) donnent ceux de CP
//!    Source et des enveloppes ENV 1-4 du JSFX Notes ;
//! 2. CP Source se pose a la place du Sound Gen, allumee comme lui ;
//! 3. le JSFX Notes se pose si une enveloppe est menee (sinon ses reglages
//!    vont dans son rangement, `notes::PARK`) ;
//! 4. le MODELE suit avant que rien ne l'elague : chaque reglage mene du
//!    Sound Gen part sur sa cible, ses profondeurs a l'echelle ;
//! 5. les liens se refont (ENV vers le JSFX Notes), ceux du Sound Gen se
//!    relachent ; le Sound Gen se range (`CP_FXC_SG_PARK`, marque
//!    « converted ») et quitte la chaine -- une automation le garde,
//!    contourne ;
//! 6. le son du sample (le chemin est dans ses donnees `@serialize`) passe a
//!    CP Source par sa boite aux lettres.
//!
//! Ctrl+Z rend le Sound Gen, ses reglages et ses liens. La piste n'est pas
//! reconvertie tant que la WorkStation ne la quitte pas.

use std::collections::BTreeMap;

use cp_fxc::convert::{Target, remap_sg_model, sg_sample_path, sg_to_source, sgi};
use cp_fxc::model::{Src, Track};
use cp_fxc::slots::{Band, FxKind, band_of, notes};
use cp_sys::fxc::Tk;

use crate::App;

/// La cle de piste du reglage range du Sound Gen (normalise, `p=v;...`).
pub(crate) const SG_PARK: &str = "CP_FXC_SG_PARK";
/// La marque d'un rangement fait par la conversion.
pub(crate) const SG_CONVERTED: &str = "converted=1";
/// Les sorties du Sound Gen (ses enveloppes, sa lecture), a zero avant qu'il
/// parte : rien ne reste fige sur une valeur.
const SG_OUTS: [usize; 5] = [31, 52, 63, 68, 73];

/// Une enveloppe ENV 1-4 mene-t-elle quelque chose (un lien, un lien sur un
/// lien, un axe du pad) ?
fn env_led(t: &Track) -> bool {
    fn walk(s: &Src) -> bool {
        matches!(band_of(s.slot), Some(Band::Env(_))) || s.dmods.iter().any(walk)
    }
    [t.pad.src_x, t.pad.src_y]
        .iter()
        .any(|&s| matches!(band_of(s), Some(Band::Env(_))))
        || t.params
            .values()
            .filter(|p| p.sel)
            .any(|p| p.srcs.iter().any(walk))
}

impl App {
    /// La conversion de la piste montree (son Sound Gen vers CP Source).
    /// `own_undo` : son propre pas d'annulation (sinon celui de l'appelant,
    /// un preset). Rend vrai si CP Source joue a la place du Sound Gen.
    pub(crate) fn fxc_convert_sg(&mut self, own_undo: bool) -> bool {
        let Some(t) = self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some()) else {
            return false;
        };
        let Some(sgfx) = self.fxc.chain.find(FxKind::SoundGen) else {
            return false;
        };
        self.fxc.sg_convert = false;
        let r = self.r;
        if own_undo {
            r.xc_undo_begin();
        }
        let done = self.fxc_convert_body(t, sgfx);
        if own_undo {
            r.xc_undo_end("WorkStation: Sound Gen → CP Source");
        }
        done
    }

    fn fxc_convert_body(&mut self, t: Tk, sgfx: usize) -> bool {
        let r = self.r;
        let sg_guid = self.fxc.chain.fx[sgfx].guid.clone();
        let sg_on = r.xc_fx_enabled(t, sgfx);
        // 1. Ses reglages : bruts (unites du JSFX) pour la conversion,
        //    normalises pour son rangement.
        let js = self.fxc_read_js(t, sgfx, true, true, None, &[]);
        let park: Vec<String> = js
            .norm
            .iter()
            .enumerate()
            .map(|(p, v)| format!("{p}={v:.9}"))
            .collect();
        let uses_sample = sgi::SMP
            .iter()
            .any(|&i| js.raw.get(i).is_some_and(|v| *v >= 0.5));
        let path = if uses_sample {
            self.fxc_sg_sample_path(t, &sg_guid)
        } else {
            None
        };
        let mut conv = sg_to_source(&js.raw);
        if uses_sample && path.is_none() {
            conv.lost.push("sample not recovered".into());
        }
        // 2. CP Source a la place du Sound Gen (ou celle de la piste, qu'un
        //    preset v1 a laissee), allumee comme lui.
        let src = match self.fxc_source_fx() {
            Some(fx) => fx,
            None => match self.fxc_source_insert(sgfx) {
                Some(fx) => fx,
                None => return false,
            },
        };
        for &(i, v) in &conv.source {
            r.xc_set(t, src, i, v);
        }
        r.xc_fx_set_enabled(t, src, sg_on);
        let src_guid = self.fxc.chain.fx[src].guid.clone();
        // 3. Le JSFX Notes : pose si une enveloppe est menee, ou si un reglage
        //    d'enveloppe du Sound Gen etait mene ; sinon ses reglages vont
        //    dans son rangement (sa prochaine pose les rend).
        let sg_env_led = self.fxc.t.params.iter().any(|(k, ps)| {
            cp_fxc::model::split_pkey(k).is_some_and(|(g, i)| {
                g == sg_guid
                    && matches!(cp_fxc::convert::sg_param_target(i), Target::Notes(_))
                    && ((ps.sel && !ps.srcs.is_empty()) || ps.pad_drives())
            })
        });
        let want_notes =
            self.fxc.chain.find(FxKind::Notes).is_some() || env_led(&self.fxc.t) || sg_env_led;
        let nfx = if want_notes {
            if self
                .fxc
                .chain
                .find(FxKind::Notes)
                .is_some_and(|i| r.xc_param_count(t, i) <= notes::ENV_OUT[3])
            {
                self.fxc_rebuild_notes();
            }
            self.fxc_ensure_notes()
        } else {
            None
        };
        match nfx {
            Some(n) => {
                for &(i, v) in &conv.notes {
                    r.xc_set_raw(t, n, i, v);
                }
            }
            None => {
                let have: Vec<Option<f64>> = r
                    .xc_track_ext(t, notes::PARK)
                    .unwrap_or_default()
                    .split(',')
                    .map(|v| v.trim().parse::<f64>().ok())
                    .collect();
                let list: Vec<String> = (0..notes::PARK_LEN)
                    .map(|k| {
                        let p = notes::parked(k).unwrap_or(0);
                        let v = conv
                            .notes
                            .iter()
                            .find(|(i, _)| *i == p)
                            .map(|e| e.1)
                            .or_else(|| have.get(k).copied().flatten())
                            .unwrap_or_else(|| match notes::env_of(p) {
                                Some((e, f)) => cp_fxcview::panels::env_default(e, f),
                                None => notes::NOTE_SET_DEFAULTS.get(k).copied().unwrap_or(0.0),
                            });
                        format!("{v:.6}")
                    })
                    .collect();
                r.xc_set_track_ext(t, notes::PARK, &list.join(","));
            }
        }
        let notes_guid = self
            .fxc
            .chain
            .find(FxKind::Notes)
            .map(|i| self.fxc.chain.fx[i].guid.clone());
        // 4. Le modele, avant que rien ne l'elague : chaque reglage mene part
        //    sur sa cible, sa base est la valeur convertie.
        let src_vals: BTreeMap<usize, f64> = conv.source.iter().copied().collect();
        let notes_vals: BTreeMap<usize, f64> = conv.notes.iter().copied().collect();
        let base = |tg: Target| match tg {
            Target::Source(j) => src_vals
                .get(&j)
                .copied()
                .unwrap_or_else(|| cp_source::PARAMS.get(j).map_or(0.5, |d| d.1)),
            Target::Notes(j) => notes::env_norm(j, notes_vals.get(&j).copied().unwrap_or(0.0)),
            Target::Drop => 0.5,
        };
        let moved = remap_sg_model(
            &mut self.fxc.t.params,
            &sg_guid,
            &src_guid,
            notes_guid.as_deref(),
            &base,
        );
        // 5. Les liens : les enveloppes lisent le JSFX Notes, les liens a nous
        //    sur le Sound Gen se relachent ; puis il part.
        self.fxc_calm_mailboxes();
        self.fxc_changed();
        self.fxc_apply();
        let mut kept = None;
        if let Some(sgfx) = self.fxc.chain.find(FxKind::SoundGen) {
            for p in 0..r.xc_param_count(t, sgfx) {
                let c = self.fxc_cur(t, sgfx, p);
                if self.fxc_owned(&c) {
                    self.fxc_release(t, sgfx, p, false);
                }
            }
            for p in SG_OUTS {
                r.xc_set(t, sgfx, p, 0.0);
            }
            match self.fxc_retire(sgfx) {
                Ok(()) => {
                    let mut park = park;
                    park.push(SG_CONVERTED.to_string());
                    r.xc_set_track_ext(t, SG_PARK, &park.join(";"));
                }
                Err(e) => {
                    // Une automation (ou un lien qui n'est pas a nous) le
                    // garde : contourne, il ne joue plus.
                    if let Some(i) = self.fxc.chain.find(FxKind::SoundGen) {
                        r.xc_fx_set_enabled(t, i, false);
                    }
                    kept = Some(e);
                }
            }
        }
        if self.fxc_restructure() {
            self.fxc_apply();
        }
        // 6. Le son du sample : la meme matiere pour chaque couche qui le
        //    jouait.
        if let Some(p) = &path {
            for l in (0..cp_source::LAYERS)
                .filter(|&l| js.raw.get(sgi::SMP[l]).is_some_and(|v| *v >= 0.5))
            {
                self.fxc_source_load_into(l, p);
            }
        }
        self.fxc_read_values(true);
        self.fxc_save_now();
        self.fxc_count("sg_convert");
        let mut log = format!(
            "FX Constellation : Sound Gen converti en CP Source ({} reglage(s) mene(s) portes, {} perdu(s))",
            moved.moved, moved.dropped
        );
        if moved.dropped > 0 {
            conv.lost
                .push(format!("{} modulated control(s) dropped", moved.dropped));
        }
        for l in &conv.lost {
            log.push_str(&format!("\n  - {l}"));
        }
        self.host.info(&log);
        match kept {
            Some(e) => self.fxc_say(format!("Sound Gen kept, bypassed: {e}")),
            None if conv.lost.is_empty() => self.fxc_say("Sound Gen → CP Source (Ctrl+Z undoes)"),
            None => self.fxc_say(format!(
                "Sound Gen → CP Source (Ctrl+Z undoes) · {} approximate, see the log",
                conv.lost.len()
            )),
        }
        true
    }

    /// Le chemin du sample d'un Sound Gen : dans ses donnees `@serialize`,
    /// rangees dans l'etat de la piste.
    fn fxc_sg_sample_path(&self, t: Tk, guid: &str) -> Option<String> {
        let chunk = self.r.xc_chunk(t)?;
        let inner = cp_fxc::chain::chain_lines(&chunk);
        let ser = cp_fxc::chain::js_ser(&inner, guid)?;
        sg_sample_path(&ser)
    }

    /// Le reglage d'un Sound Gen en unites du JSFX (sa forme `:log` /
    /// `:sqr` appliquee) : pour l'auto-test, qui pose un Sound Gen connu.
    pub(crate) fn fxc_sg_set(&self, t: Tk, fx: usize, p: usize, v: f64) {
        let w = crate::fxc_sync::reshape(crate::fxc_sync::sg_shape(p), v);
        self.r.xc_set_raw(t, fx, p, w);
    }
}

#[cfg(test)]
mod tests {
    use cp_fxc::model::{PState, Src, Track, pkey};

    #[test]
    fn an_envelope_that_leads_wants_the_notes_jsfx() {
        let mut t = Track::default();
        assert!(!super::env_led(&t));
        let mut ps = PState {
            sel: true,
            ..PState::default()
        };
        ps.srcs.push(Src::new(3, 0.5));
        t.params.insert(pkey("{A}", 1), ps.clone());
        assert!(!super::env_led(&t));
        // Une enveloppe sur la profondeur d'un lien.
        ps.srcs[0].dmods.push(Src::new(203, 0.2));
        t.params.insert(pkey("{A}", 1), ps.clone());
        assert!(super::env_led(&t));
        // Un parametre relache ne compte pas.
        t.params.get_mut(&pkey("{A}", 1)).unwrap().sel = false;
        assert!(!super::env_led(&t));
        // Un axe du pad mene par ENV 2.
        t.pad.src_x = 202;
        assert!(super::env_led(&t));
    }
}
