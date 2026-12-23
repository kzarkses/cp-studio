//! LA MODULATION INTERNE DE CP SOURCE dans REAPER (21 decembre) : le plan
//! (`cp_fxc::links::plan`) dit quelles sources d'un reglage de CP Source
//! courent dans CP Source (les formes, a l'echantillon) ; ici, la table qu'il
//! en fait (`cp_fxc::srcmod`) est ecrite dans le plugin.
//!
//! - La table : le plugin dit son numero et l'empreinte de ce qu'il joue
//!   (`cp_source::modlive`) ; si ce n'est pas la bonne, le texte se poste a
//!   ce numero dans la MEMOIRE PARTAGEE du processus (`cp_sys::shm`), et le
//!   plugin le prend en repondant. AUCUN REGLAGE ECRIT, donc aucun pas
//!   d'annulation : REAPER en faisait un par table (« Edit FX parameter »,
//!   au milieu d'un geste, a chaque piste montree). Apres un Ctrl+Z,
//!   l'empreinte dit d'elle-meme si la table est a reposter. La piste garde
//!   le texte (`P_EXT:CPS_SRCMOD`), hors des gestes (une fois relachee).
//!   Un plugin sans numero (d'avant, ou sans memoire partagee), une table
//!   trop longue : un fichier `mod_<n>.txt`, puis `n` dans « Mod Table ».
//! - PENDANT UN GESTE (le grand editeur, une table par battement au plus) :
//!   ni la piste ni les profondeurs (un point tire ne les change pas) ;
//!   seulement le texte.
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
    pub(crate) fn srcmod_shape(&self, n: usize) -> Option<Shape> {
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
        self.srcmod_sync(false);
    }

    /// [`App::fxc_srcmod`] ; `end` : la fin d'un geste, dans son pas
    /// d'annulation (la souris est encore la, mais tout s'ecrit : le pas
    /// garde CP Source avec sa table).
    pub(crate) fn srcmod_sync(&mut self, end: bool) {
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
        let gesture = !end && self.fxc.view.dragging();
        self.srcmod_write(t, sfx, &text);
        // La piste garde le texte, hors des gestes.
        if !gesture {
            let key = (self.fxc.guid.clone(), text);
            if self.fxc.srcmod_text.as_ref() != Some(&key) {
                if r.xc_track_ext(t, TRACK_KEY).as_deref() != Some(key.1.as_str()) {
                    r.xc_set_track_ext(t, TRACK_KEY, &key.1);
                }
                self.fxc.srcmod_text = Some(key);
            }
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

    /// LE CP SOURCE `sfx` DE LA PISTE `t` JOUE LA TABLE `text` : rien s'il la
    /// joue deja (son empreinte) ; sinon elle se poste a son numero, et il la
    /// prend en repondant. A defaut, le fichier et le reglage « Mod Table ».
    fn srcmod_write(&mut self, t: Tk, sfx: usize, text: &str) {
        let r = self.r;
        let says = || modlive::parse(&r.xc_format(t, sfx, modu::MAILBOX));
        let want = modlive::hash(text);
        if let Some((id, plays)) = says() {
            if plays == want {
                return;
            }
            let posted = self
                .srcmod_shm()
                .is_some_and(|m| modlive::post(m.words(), id, text));
            if posted && says() == Some((id, want)) {
                self.fxc_count("srcmod_shared");
                return;
            }
        }
        // Le repli ne dit pas ce que le plugin joue : une fois par texte.
        let key = (r.xc_guid(t).unwrap_or_default(), want);
        let cur = mailbox::slot_of(r.xc_get(t, sfx, modu::MAILBOX));
        if cur != 0 && self.fxc.srcmod_file_text.as_ref() == Some(&key) {
            return;
        }
        let n = loop {
            let n = mailbox::next(self.fxc.srcmod_box);
            self.fxc.srcmod_box = n;
            if n != cur {
                break n;
            }
        };
        let _ = std::fs::create_dir_all(mailbox::dir());
        if std::fs::write(modu::path(n), text).is_err() {
            self.host
                .error("CP Source : boite aux lettres de la modulation non ecrite");
            return;
        }
        r.xc_set(t, sfx, modu::MAILBOX, mailbox::value_of(n));
        // La derniere boite ecrite ne sert plus.
        if let Some(old) = self.fxc.srcmod_file.replace(n).filter(|&o| o != n) {
            let _ = std::fs::remove_file(modu::path(old));
        }
        self.fxc.srcmod_file_text = Some(key);
        self.fxc_count("srcmod_write");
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
        self.srcmod_write(t, sfx, &text);
        r.xc_set_track_ext(t, TRACK_KEY, &text);
    }
}
