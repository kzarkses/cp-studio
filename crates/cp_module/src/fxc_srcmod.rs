//! LA MODULATION INTERNE DE CP SOURCE dans REAPER (21 decembre) : le plan
//! (`cp_fxc::links::plan`) dit quelles sources d'un reglage de CP Source
//! courent dans CP Source (les formes, a l'echantillon) ; ici, la table qu'il
//! en fait (`cp_fxc::srcmod`) est ecrite dans le plugin.
//!
//! - La table : son texte poste dans la MEMOIRE PARTAGEE du processus
//!   (`cp_source::modlive`, ouverte par `cp_sys::shm` : aucun fichier ; a
//!   defaut, ou trop longue, `mod_<n>.txt`), puis `n` dans le reglage « Mod
//!   Table » ; un `n` neuf a chaque ecriture, jamais celui que le plugin
//!   tient (meme apres un rechargement du module). Rien ne s'ecrit si le
//!   texte n'a pas change. La piste garde le texte ecrit
//!   (`P_EXT:CPS_SRCMOD`), hors des gestes (une fois relachee).
//! - PENDANT UN GESTE (le grand editeur, une table par battement au plus) :
//!   ni la piste ni les profondeurs (un point tire ne les change pas) ;
//!   seulement le texte et le numero.
//! - Les profondeurs : une par route, dans « Depth 1 » a « Depth 32 » (des
//!   parametres CLAP : REAPER les livre a l'echantillon, lisses par le
//!   plugin), seulement celles qui changent.
//! - Le lien de REAPER d'un reglage tout interne reste, a profondeur nulle
//!   (le plan l'ecrit comme les autres) : il porte la base, l'anneau du
//!   bouton et la poignee de profondeur passent par le meme modele ; retirer
//!   la source le relache (la valeur revient a sa base) et vide la table.
//! - Une forme recrite (le grand editeur, 25 fois par seconde ; un reglage
//!   tourne ; une forme qui suit l'ampli) : la table suit au battement. La
//!   copie d'un global changee pour une autre piste : la table de cette
//!   piste se recopie avec elle ([`App::srcmod_patch`]).
//! - L'ampli dessine de CP Source (`P_EXT:CPS_SRCAMP`, une forme) voyage
//!   dans la table ; ses reglages DLY, A, H, D, S, R y sont des raccourcis.
//!   La bande AMP le dessine (`fxc_srcamp.rs`) ; [`App::srcmod_set_amp`]
//!   est la porte.

use cp_fxc::slots::{FxKind, is_source, shapes};
use cp_fxc::srcmod::{self, AMP_KEY, TRACK_KEY};
use cp_shape::Shape;
use cp_source::{mailbox, modlive, modu};
use cp_sys::fxc::Tk;
use cp_sys::shm::Shared;

use crate::App;

impl App {
    /// La forme du slot `n` (1..16) de la piste montree telle qu'elle joue
    /// (aucune : le slot est eteint ou vide).
    fn srcmod_shape(&self, n: usize) -> Option<Shape> {
        let code = shapes::code(n);
        self.fxc
            .mods_rows
            .iter()
            .find(|m| m.slot == Some(code))
            .filter(|m| m.on)
            .and_then(|m| m.shape.clone())
    }

    /// L'ampli dessine d'une piste (celui que le geste en cours tire, sur
    /// la piste montree).
    pub(crate) fn srcmod_amp(&self, t: Tk) -> Option<Shape> {
        if self.fxc.tk == Some(t) {
            if let Some(a) = &self.fxc.amp_live {
                return Some(a.clone());
            }
        }
        self.r
            .xc_track_ext(t, AMP_KEY)
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| Shape::from_text(&s))
    }

    /// La memoire partagee ou les tables se postent (ouverte au premier
    /// besoin ; `None` si Windows la refuse).
    fn srcmod_shm(&mut self) -> Option<&Shared> {
        if self.fxc.srcmod_shm.is_none() {
            self.fxc.srcmod_shm =
                Shared::open(&modlive::name(cp_sys::shm::process_id()), modlive::WORDS);
        }
        self.fxc.srcmod_shm.as_ref()
    }

    /// Pose (ou retire) l'ampli dessine de la piste montree : il part dans la
    /// table au prochain battement ; la vue le montre tout de suite ; les
    /// formes qui suivent l'ampli le prennent.
    pub(crate) fn srcmod_set_amp(&mut self, s: Option<&Shape>) {
        let Some(t) = self.fxc.tk else { return };
        let text = s.map(Shape::to_text).unwrap_or_default();
        self.r.xc_set_track_ext(t, AMP_KEY, &text);
        self.fxc.amp_drawn = s.cloned();
        self.fxc.amp_text = text;
        self.fxc.view.mark();
        self.r.mark_dirty();
        self.fxc.srcmod_dirty = true;
        self.fxc_follow_amp(true);
    }

    /// LA TABLE DE LA PISTE MONTREE : faite du plan et des formes qui jouent,
    /// ecrite si elle a change ; les profondeurs aussi.
    pub(crate) fn fxc_srcmod(&mut self) {
        self.fxc.srcmod_dirty = false;
        let (Some(t), Some(sfx)) = (self.fxc.tk, self.fxc.chain.find(FxKind::Source)) else {
            return;
        };
        let r = self.r;
        if r.xc_param_count(t, sfx) < modu::END {
            return;
        }
        let amp = self.srcmod_amp(t);
        let built = srcmod::build(
            &self.fxc.plan.internal,
            sfx,
            &|n| self.srcmod_shape(n),
            amp.as_ref(),
        );
        if built.full && !self.fxc.srcmod_full_said {
            self.fxc.srcmod_full_said = true;
            self.fxc_say("More than 32 shape links into the Source: the rest wait");
        }
        let text = built.table.to_text();
        let guid = self.fxc.guid.clone();
        let cur = mailbox::slot_of(r.xc_get(t, sfx, modu::MAILBOX));
        let same = self.fxc.srcmod_text.as_ref() == Some(&(guid.clone(), text.clone())) && cur != 0;
        let gesture = self.fxc.view.dragging();
        if !same {
            self.srcmod_write(t, sfx, &text, cur, !gesture);
            self.fxc.srcmod_text = Some((guid, text));
        } else if !gesture && self.fxc.srcmod_ext_due {
            // Le geste fini : la piste garde le texte de la derniere table.
            r.xc_set_track_ext(t, TRACK_KEY, &text);
            self.fxc.srcmod_ext_due = false;
        }
        // Un point tire ne change aucune profondeur : elles attendent la fin
        // du geste (32 lectures de moins par table).
        if gesture {
            self.fxc.srcmod_dirty_after = true;
            return;
        }
        self.fxc.srcmod_dirty_after = false;
        for (k, &want) in built.depths.iter().enumerate() {
            let p = modu::DEPTH0 + k;
            if (r.xc_get(t, sfx, p) - want).abs() > 1e-9 {
                r.xc_set(t, sfx, p, want);
            }
        }
    }

    /// Ecrit une table dans le CP Source `sfx` de la piste `t` : son texte
    /// poste dans la memoire partagee (a defaut une boite neuve), son numero
    /// dans « Mod Table », son texte dans la piste (`keep` ; sinon a la fin
    /// du geste).
    fn srcmod_write(&mut self, t: Tk, sfx: usize, text: &str, cur: u32, keep: bool) {
        let r = self.r;
        let n = loop {
            let n = mailbox::next(self.fxc.srcmod_box);
            self.fxc.srcmod_box = n;
            if n != cur {
                break n;
            }
        };
        let (posted, reader) = self.srcmod_shm().map_or((false, false), |m| {
            (
                modlive::post(m.words(), n, text),
                modlive::has_reader(m.words()),
            )
        });
        // Un plugin d'avant (installe avant la memoire partagee) ne lit que
        // le fichier : tant qu'aucun lecteur ne s'est annonce, le fichier
        // aussi.
        if !posted || !reader {
            let _ = std::fs::create_dir_all(mailbox::dir());
            if std::fs::write(modu::path(n), text).is_err() {
                self.host
                    .error("CP Source : boite aux lettres de la modulation non ecrite");
                return;
            }
        }
        r.xc_set(t, sfx, modu::MAILBOX, mailbox::value_of(n));
        // La derniere boite ecrite en fichier ne sert plus.
        if let Some(old) = self.fxc.srcmod_file.take().filter(|&o| o != n) {
            let _ = std::fs::remove_file(modu::path(old));
        }
        if !posted || !reader {
            self.fxc.srcmod_file = Some(n);
        }
        if keep {
            r.xc_set_track_ext(t, TRACK_KEY, text);
            self.fxc.srcmod_ext_due = false;
        } else {
            self.fxc.srcmod_ext_due = true;
        }
        self.fxc_count(if posted && reader {
            "srcmod_shared"
        } else {
            "srcmod_write"
        });
    }

    /// LA COPIE D'UN GLOBAL a change sur la piste `t` (pas la montree) : sa
    /// table, si elle lit ce slot, se recopie avec la nouvelle forme.
    pub(crate) fn srcmod_patch(&mut self, t: Tk, n: usize, s: &Shape) {
        if self.fxc.tk == Some(t) {
            self.fxc.srcmod_dirty = true;
            return;
        }
        let r = self.r;
        let Some(old) = r.xc_track_ext(t, TRACK_KEY) else {
            return;
        };
        let Some(text) = srcmod::patch_shape(&old, n, s) else {
            return;
        };
        let Some(sfx) = (0..r.xc_fx_count(t)).find(|&i| is_source(&r.xc_fx_name(t, i))) else {
            return;
        };
        if r.xc_param_count(t, sfx) < modu::END {
            return;
        }
        let cur = mailbox::slot_of(r.xc_get(t, sfx, modu::MAILBOX));
        self.srcmod_write(t, sfx, &text, cur, true);
    }
}
