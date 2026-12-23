//! Une piste du Sound Gen devient une piste de CP Source : la conversion
//! (`cp_fxc::convert`, pure) appliquee dans REAPER, en un pas d'annulation.
//!
//! Quand la WorkStation arrive sur une piste qui porte un Sound Gen et pas CP
//! Source (`fxc_arrive`, apres l'adoption ; REAPER a l'arret, sinon au
//! battement suivant), ou quand un preset rend un Sound Gen (dans le pas
//! d'annulation du preset) :
//! 1. les reglages bruts du Sound Gen (sans leur forme) donnent ceux de CP
//!    Source et la loi de ses enveloppes ENV 2-4 ;
//! 2. CP Source se pose a la place du Sound Gen, allumee comme lui ;
//! 3. le MODELE suit avant que rien ne l'elague : chaque reglage mene du
//!    Sound Gen part sur sa cible, ses profondeurs a l'echelle (un temps
//!    d'enveloppe mene se perd, dit : la forme le dessine) ;
//! 4. LES ENVELOPPES DEVIENNENT DES FORMES (le JSFX Shapes, pose) : ENV 2-4
//!    lues par un lien (ou un snapshot du preset) ou reglees loin de leur
//!    defaut, une forme SUSTAIN chacune, la loi exacte ; ENV 1 lue par un
//!    lien, la forme qui suit l'ampli ; leurs liens (profondeur, polarite,
//!    liens sur liens) passent sur la sortie de leur forme (201..204 vers
//!    301..316, la table de la piste `mods::CODES_KEY`) ;
//! 5. le JSFX Notes ne se pose que pour ses sources de note (NOTE, VEL,
//!    RAND, OCT) : les enveloppes n'y vivent plus ;
//! 6. les liens se refont, ceux du Sound Gen se relachent ; le Sound Gen se
//!    range (`CP_FXC_SG_PARK`, marque « converted ») et quitte la chaine --
//!    une automation le garde, contourne ;
//! 7. le son du sample (le chemin est dans ses donnees `@serialize`) passe a
//!    CP Source par sa boite aux lettres.
//!
//! Ctrl+Z rend le Sound Gen, ses reglages et ses liens. La piste n'est pas
//! reconvertie tant que la WorkStation ne la quitte pas ; une conversion
//! refaite (un preset v1 rappele deux fois) reecrit les formes qu'elle a
//! deja faites, a leur place.

use std::collections::BTreeMap;

use cp_fxc::convert::{
    Target, remap_sg_model, sg_env_shapes, sg_envs, sg_sample_path, sg_to_source, sgi,
};
use cp_fxc::migrate::CodeMap;
use cp_fxc::mods::{self, OldEnv};
use cp_fxc::mods_old;
use cp_fxc::slots::{Band, FxKind, band_of};
use cp_sys::fxc::Tk;

use crate::App;

/// La cle de piste du reglage range du Sound Gen (normalise, `p=v;...`).
pub(crate) const SG_PARK: &str = "CP_FXC_SG_PARK";
/// La marque d'un rangement fait par la conversion.
pub(crate) const SG_CONVERTED: &str = "converted=1";
/// Les sorties du Sound Gen (ses enveloppes, sa lecture), a zero avant qu'il
/// parte : rien ne reste fige sur une valeur.
const SG_OUTS: [usize; 5] = [31, 52, 63, 68, 73];

/// Une source de note (NOTE, VEL, RAND, OCT) parmi des sources lues : elle
/// seule demande le JSFX Notes.
fn reads_notes(used: &[i32]) -> bool {
    used.iter()
        .any(|&c| matches!(band_of(c), Some(Band::Note(_))))
}

impl App {
    /// La conversion de la piste montree (son Sound Gen vers CP Source).
    /// `own_undo` : son propre pas d'annulation (sinon celui de l'appelant,
    /// un preset). `also` : des sources que la piste lira encore (son preset
    /// et ses snapshots, `cp_fxc::preset::preset_sources`) : leurs
    /// enveloppes deviennent des formes elles aussi. Rend, si CP Source joue
    /// a la place du Sound Gen, la table des enveloppes devenues formes
    /// (201..204 vers 301..316) : un modele pose apres (un preset v1) s'y
    /// recale.
    pub(crate) fn fxc_convert_sg(&mut self, own_undo: bool, also: &[i32]) -> Option<CodeMap> {
        let t = self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some())?;
        let sgfx = self.fxc.chain.find(FxKind::SoundGen)?;
        self.fxc.sg_convert = false;
        let r = self.r;
        if own_undo {
            r.xc_undo_begin();
        }
        let done = self.fxc_convert_body(t, sgfx, also);
        if own_undo {
            r.xc_undo_end("WorkStation: Sound Gen → Source");
        }
        done
    }

    /// Les sources que lisent le preset de la piste montree et ses
    /// snapshots.
    pub(crate) fn fxc_preset_sources(&self) -> Vec<i32> {
        self.fxc
            .preset
            .as_ref()
            .map(cp_fxc::preset::preset_sources)
            .unwrap_or_default()
    }

    fn fxc_convert_body(&mut self, t: Tk, sgfx: usize, also: &[i32]) -> Option<CodeMap> {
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
            None => self.fxc_source_insert(sgfx)?,
        };
        if !crate::fxc_source::source_knows(&r, t, src, cp_source::p::A_ON) {
            conv.without_a_on();
        }
        for &(i, v) in &conv.source {
            r.xc_set(t, src, i, v);
        }
        r.xc_fx_set_enabled(t, src, sg_on);
        let src_guid = self.fxc.chain.fx[src].guid.clone();
        // 3. Le modele, avant que rien ne l'elague : chaque reglage mene part
        //    sur sa cible, sa base est la valeur convertie.
        let src_vals: BTreeMap<usize, f64> = conv.source.iter().copied().collect();
        let base = |tg: Target| match tg {
            Target::Source(j) => src_vals
                .get(&j)
                .copied()
                .unwrap_or_else(|| cp_source::PARAMS.get(j).map_or(0.5, |d| d.1)),
            Target::Drop => 0.5,
        };
        let moved = remap_sg_model(&mut self.fxc.t.params, &sg_guid, &src_guid, &base);
        for (j, _) in moved.env_times.iter().enumerate().filter(|e| *e.1) {
            conv.lost.push(format!(
                "ENV {}: a modulated time is released (the shape draws it)",
                j + 2
            ));
        }
        // 4. Les enveloppes deviennent des formes ; leurs liens lisent la
        //    sortie de leur forme.
        let mut used = mods::used_sources(&self.fxc.t);
        used.extend_from_slice(also);
        let old_own = mods_old::TrackMods::from_text(
            &r.xc_track_ext(t, mods_old::TRACK_KEY).unwrap_or_default(),
        );
        let envs = sg_envs(&conv, &used, &|c| old_own.get(c).map(|m| m.name.clone()));
        let made = if envs.is_empty() {
            CodeMap::default()
        } else if self.fxc_ensure_shapes().is_some() {
            self.fxc_convert_envs(t, &envs, &mut conv.lost)
        } else {
            conv.lost
                .push("envelopes: the Shapes effect could not be added".into());
            CodeMap::default()
        };
        made.apply(&mut self.fxc.t);
        // 5. Le JSFX Notes, pour ses sources de note seulement.
        if self.fxc.chain.find(FxKind::Notes).is_none()
            && (reads_notes(&used) || self.fxc.own.wants_notes())
        {
            self.fxc_ensure_notes();
        }
        // 6. Les liens : les enveloppes lisent leurs formes, les liens a nous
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
        // 7. Le son du sample : la meme matiere pour chaque couche qui le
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
            "FX Constellation : Sound Gen converti en CP Source ({} reglage(s) mene(s) portes, {} perdu(s), {} enveloppe(s) en forme)",
            moved.moved,
            moved.dropped,
            made.pairs.len()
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
            None if conv.lost.is_empty() => self.fxc_say("Sound Gen → Source (Ctrl+Z undoes)"),
            None => self.fxc_say(format!(
                "Sound Gen → Source (Ctrl+Z undoes) · {} approximate, see the log",
                conv.lost.len()
            )),
        }
        Some(made)
    }

    /// Les formes des enveloppes (`envs`) dans le JSFX Shapes de la piste :
    /// ecrites (points par la boite aux lettres, reglages, allumees), tenues
    /// par la piste, la table des numeros mise a jour. Rend les numeros
    /// recales par cette conversion.
    fn fxc_convert_envs(&mut self, t: Tk, envs: &[OldEnv], lost: &mut Vec<String>) -> CodeMap {
        let r = self.r;
        let Some(fx) = self.fxc.chain.find(FxKind::Shapes) else {
            return CodeMap::default();
        };
        let (num, den, tempo) = r.time_sig_at(0.0);
        let bar = cp_shape::Clock::bar_of(num as f64, den as f64);
        let done = CodeMap::from_text(&r.xc_track_ext(t, mods::CODES_KEY).unwrap_or_default());
        self.own_load();
        let map = self.mods_map(t);
        let busy = self.shapes_lit(t, fx);
        let res = sg_env_shapes(envs, &done, &self.fxc.own, &map, &busy, bar, tempo);
        for (n, s, on) in &res.write {
            self.shape_put(t, fx, *n as usize, s, true, Some(*on));
        }
        self.fxc.own = res.own;
        self.own_save();
        let mut codes = done;
        for &(a, b) in &res.codes.pairs {
            codes.set(a, b);
        }
        r.xc_set_track_ext(t, mods::CODES_KEY, &codes.to_text());
        lost.extend(res.approx);
        self.mods_refresh_rows();
        res.codes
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
    #[test]
    fn only_a_note_source_wants_the_notes_jsfx() {
        assert!(!super::reads_notes(&[]));
        // Une forme, une macro, une enveloppe d'avant : non.
        assert!(!super::reads_notes(&[3, 202, 211, 301]));
        // NOTE, VEL, RAND, OCT : oui.
        for c in 231..=234 {
            assert!(super::reads_notes(&[301, c]), "{c}");
        }
    }
}
