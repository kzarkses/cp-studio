//! Les presets du Sampler dans REAPER : les fichiers, les listes, les menus
//! de la barre ; charger (un seul pas d'annulation), enregistrer, renommer,
//! supprimer ; le point d'un preset modifie.
//!
//! - Un preset de kit : `Data/CP_Studio/sampler/kits/<nom>.txt` ; un preset
//!   de pad : `Data/CP_Studio/sampler/pads/<nom>.txt`. Puis ceux d'usine
//!   (les kits de `cp_drums`, les pads de `cp_sampler::preset::factory`),
//!   qu'un preset du meme nom cache.
//! - Les sons des kits d'usine se font au premier besoin, sous
//!   `Data/CP_Studio/sampler/factory/` ([`App::smp_make_factory`]) ; leurs
//!   chemins restent relatifs : un projet ouvert ailleurs les retrouve.
//! - La piste garde le nom du preset du kit et de chaque pad (`CPS_SAMPLER`) :
//!   une annulation de REAPER le ramene avec le reste.
//! - Le format, la comparaison et l'ordre d'un chargement sont dans
//!   `cp_sampler::preset` (testes hors de REAPER) ; ici, le lien.

use std::path::{Path, PathBuf};

use cp_drums::Kit as Kits;
use cp_sampler::preset::{self as spre, KitPreset, PadPreset};
use cp_sampler::{EXT_KEY, Kit, PADS};
use cp_samplerview::{Act, Level, Presets};
use cp_sys::fxc::Tk;
use cp_sys::reaper::Reaper;
use cp_sys::ui::MenuEntry;
use cp_ui::pop::{BankAct, BankData, BankItem, BankOut, Pop};

use super::natural_cmp;
use crate::App;
use crate::ask::Ask;

/// Les listes de presets : celle des kits, puis celle des pads.
const POP_BANK: u32 = 1;

/// Ce que la barre montre (les noms vivent ici, la vue les emprunte).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Info {
    pub kit: Option<String>,
    pub kit_mod: bool,
    pub pad: Option<String>,
    pub pad_mod: bool,
}

impl Info {
    pub fn view(&self) -> Presets<'_> {
        Presets {
            kit: self.kit.as_deref(),
            kit_modified: self.kit_mod,
            pad: self.pad.as_deref(),
            pad_modified: self.pad_mod,
        }
    }
}

/// Le fichier d'un son, s'il est sur le disque. Un chemin relatif se cherche
/// comme l'effet le cherche : dans le dossier de l'effet, puis dans `Data/`.
pub(super) fn sample_file(r: &Reaper, p: &str) -> Option<PathBuf> {
    let path = Path::new(p);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    let res = r.resource_path()?;
    [res.join("Effects").join("CP_Studio"), res.join("Data")]
        .into_iter()
        .map(|d| d.join(p))
        .find(|f| f.is_file())
}

pub(super) fn sample_exists(r: &Reaper, p: &str) -> bool {
    sample_file(r, p).is_some()
}

/// Un son d'un kit d'usine se note par son chemin relatif a `Data`, d'ou
/// qu'il vienne (les fleches, l'explorateur) ; un autre garde le sien.
pub(super) fn sample_path(r: &Reaper, f: String) -> String {
    let rel = r.resource_path().and_then(|res| {
        let rel = Path::new(&f).strip_prefix(res.join("Data")).ok()?;
        let rel = rel.to_string_lossy().replace('\\', "/");
        cp_drums::files::of_path(&rel).map(|(k, i)| cp_drums::files::path(k, i))
    });
    rel.unwrap_or(f)
}

fn is_factory(lv: Level, name: &str) -> bool {
    match lv {
        Level::Kit => cp_drums::Kit::find(name).is_some(),
        Level::Pad => spre::factory_preset(name).is_some(),
    }
}

fn word(lv: Level) -> &'static str {
    match lv {
        Level::Kit => "kit",
        Level::Pad => "pad",
    }
}

/// Poser un preset dans REAPER : un pas d'annulation, le kit pose s'il
/// n'existait pas, chaque reglage ecrit sur l'effet, la piste et la boite
/// aux lettres a la fin (`cp_sampler::preset::Host`).
struct Load<'a> {
    app: &'a mut App,
    at: Option<(Tk, usize)>,
}

impl spre::Host for Load<'_> {
    fn begin(&mut self) -> Option<Kit> {
        self.app.r.undo_begin();
        self.at = self.app.smp_ensure_kit();
        self.at?;
        // Les valeurs du moment (l'automation a pu bouger depuis la
        // derniere lecture) : un preset de pad garde ce qu'il ne porte pas.
        self.app.smp_read(true);
        Some(self.app.smp.kit.clone())
    }

    fn set(&mut self, index: usize, v: f64) {
        if let Some((t, fx)) = self.at {
            self.app.r.xc_set_raw(t, fx, index, v);
        }
    }

    fn keep(&mut self, kit: &Kit, paths: bool) {
        self.app.smp.kit = kit.clone();
        if paths {
            // Un son pose : la boite aux lettres et le compteur de l'effet.
            self.app.smp.exists.clear();
            self.app.smp_publish();
        } else {
            self.app.smp_keep_ext();
        }
        self.app.smp.view.mark();
    }

    fn end(&mut self, what: &str) {
        self.app.r.undo_end(what, -1);
    }
}

impl App {
    // -----------------------------------------------------------------------
    // Les fichiers et les listes
    // -----------------------------------------------------------------------

    fn smp_preset_dir(&self, lv: Level) -> Option<PathBuf> {
        let sub = match lv {
            Level::Kit => spre::KITS_DIR,
            Level::Pad => spre::PADS_DIR,
        };
        self.r
            .resource_path()
            .map(|p| p.join("Data").join("CP_Studio").join("sampler").join(sub))
    }

    fn smp_preset_path(&self, lv: Level, name: &str) -> Option<PathBuf> {
        self.smp_preset_dir(lv)
            .map(|d| d.join(spre::file_name(name)))
    }

    /// Les presets de l'utilisateur, dans l'ordre des noms (les nombres
    /// comptes comme des nombres).
    fn smp_user_presets(&self, lv: Level) -> Vec<String> {
        let Some(dir) = self.smp_preset_dir(lv) else {
            return Vec::new();
        };
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .filter_map(|e| spre::name_of(&e.file_name().to_string_lossy()))
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| natural_cmp(a, b));
        v
    }

    /// Les presets a montrer : (nom, d'usine) -- ceux de l'utilisateur, puis
    /// ceux d'usine.
    fn smp_preset_names(&self, lv: Level) -> Vec<(String, bool)> {
        let user = self.smp_user_presets(lv);
        match lv {
            Level::Kit => spre::list(&user, self.smp_factory_kits().map(|k| k.name)),
            Level::Pad => spre::pad_list(&user),
        }
    }

    // -----------------------------------------------------------------------
    // Les kits d'usine
    // -----------------------------------------------------------------------

    fn smp_data_dir(&self) -> Option<PathBuf> {
        self.r.resource_path().map(|p| p.join("Data"))
    }

    /// Les kits d'usine qu'on peut poser ici (un kit enregistre vient avec
    /// l'installation).
    pub(super) fn smp_factory_kits(&self) -> impl Iterator<Item = &'static Kits> + use<> {
        let data = self.smp_data_dir();
        cp_drums::KITS.iter().filter(move |k| {
            data.as_deref()
                .is_some_and(|d| cp_drums::files::ready(d, k))
        })
    }

    /// Ce que la vue propose quand aucun pad n'a de son : les kits d'usine
    /// (sauf ceux qu'un preset de l'utilisateur cache). Relu quand la piste
    /// change, pas a chaque image.
    pub(super) fn smp_offer(&mut self) {
        let user = self.smp_user_presets(Level::Kit);
        self.smp.offer = self
            .smp_factory_kits()
            .filter(|k| !user.iter().any(|u| u.eq_ignore_ascii_case(k.name)))
            .map(|k| (k.name, k.about))
            .collect();
    }

    /// Fait les sons d'usine que ces chemins demandent, s'ils manquent (ou
    /// si leurs recettes ont change). Un kit entier : un quart de seconde,
    /// une seule fois.
    pub(super) fn smp_make_factory<'a>(&self, paths: impl Iterator<Item = &'a str>) {
        let Some(data) = self.smp_data_dir() else {
            return;
        };
        let mut want: Vec<(&'static Kits, Vec<usize>)> = Vec::new();
        for (kit, pad) in paths.filter_map(cp_drums::files::of_path) {
            match want.iter_mut().find(|(k, _)| k.name == kit.name) {
                Some((_, v)) => v.push(pad),
                None => want.push((kit, vec![pad])),
            }
        }
        for (kit, mut pads) in want {
            pads.sort_unstable();
            pads.dedup();
            let t = std::time::Instant::now();
            match cp_drums::files::ensure(&data, kit, &pads) {
                Ok(0) => {}
                Ok(n) => self.host.info(&format!(
                    "Sampler : kit {} fait ({n} sons, {} ms)",
                    kit.name,
                    t.elapsed().as_millis()
                )),
                Err(e) => self
                    .host
                    .error(&format!("Sampler : kit {} non fait ({e})", kit.name)),
            }
        }
    }

    /// Un projet ouvert dont les sons d'usine manquent (un autre PC, un
    /// dossier efface) : ils se refont, l'effet les redemande de lui-meme.
    pub(super) fn smp_factory_watch(&mut self) {
        let r = self.r;
        let id = r.project_id();
        if self.smp.project.as_ref() == Some(&id) {
            return;
        }
        self.smp.project = Some(id);
        let kits: Vec<Kit> = (0..r.xc_track_count())
            .filter_map(|i| r.xc_guid(r.xc_track_index(i)?))
            .filter_map(|g| Kit::from_ext(&r.track_ext(&g, EXT_KEY)?))
            .collect();
        self.smp_make_factory(
            kits.iter()
                .flat_map(|k| k.pads.iter().filter_map(|p| p.path.as_deref())),
        );
    }

    /// Un preset de l'utilisateur (un fichier a lui, qu'on peut ecraser,
    /// renommer, supprimer).
    fn smp_is_user(&self, lv: Level, name: &str) -> bool {
        self.smp_preset_path(lv, name).is_some_and(|p| p.is_file())
    }

    /// Les kits a proposer ailleurs que dans le Sampler : (nom, d'usine).
    pub(crate) fn smp_kit_names(&self) -> Vec<(String, bool)> {
        self.smp_preset_names(Level::Kit)
    }

    /// Une piste neuve avec ce kit, en un pas d'annulation ; le Sampler la
    /// montre. Rend son GUID.
    pub(crate) fn smp_new_kit_track(&mut self, name: &str) -> Option<String> {
        self.smp_blank();
        self.smp_preset_load(Level::Kit, name);
        self.smp_shown_kit()
    }

    /// Le fichier de l'utilisateur d'abord, puis le kit d'usine.
    fn smp_read_kit(&self, name: &str) -> Option<KitPreset> {
        self.smp_preset_path(Level::Kit, name)
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| spre::decode_kit(&String::from_utf8_lossy(&b)))
            .or_else(|| cp_drums::Kit::find(name).map(cp_drums::preset))
    }

    /// Le nom a proposer pour enregistrer : celui du preset pose, jamais un
    /// nom d'usine (le sien cacherait celui d'usine).
    fn smp_hint(&self, lv: Level) -> String {
        self.smp_current(lv)
            .filter(|n| self.smp_is_user(lv, n) || !is_factory(lv, n))
            .unwrap_or_default()
    }

    /// Le fichier de l'utilisateur d'abord, puis celui d'usine.
    fn smp_read_pad(&self, name: &str) -> Option<PadPreset> {
        self.smp_preset_path(Level::Pad, name)
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| spre::decode_pad(&String::from_utf8_lossy(&b)))
            .or_else(|| spre::factory_preset(name))
    }

    /// Le preset pose sur le niveau : celui du kit, ou du pad choisi.
    fn smp_current(&self, lv: Level) -> Option<String> {
        match lv {
            Level::Kit => self.smp.kit.preset.clone(),
            Level::Pad => self.smp.kit.pads.get(self.smp.sel)?.preset.clone(),
        }
    }

    // -----------------------------------------------------------------------
    // Le point d'un preset modifie
    // -----------------------------------------------------------------------

    /// Ce que la barre montre : les noms et leur point. Les fichiers ne se
    /// relisent que quand le nom change (et apres un enregistrement).
    pub(super) fn smp_preset_info(&mut self) -> Info {
        if self.smp.fx.is_none() {
            return Info::default();
        }
        let mut info = Info::default();
        if let Some(n) = self.smp.kit.preset.clone() {
            if self.smp.kit_pre.as_ref().is_none_or(|(k, _)| *k != n) {
                let pr = self.smp_read_kit(&n);
                self.smp.kit_pre = Some((n.clone(), pr));
            }
            info.kit_mod = self
                .smp
                .kit_pre
                .as_ref()
                .and_then(|(_, p)| p.as_ref())
                .is_some_and(|p| p.differs(&self.smp.kit));
            info.kit = Some(n);
        }
        let sel = self.smp.sel.min(PADS - 1);
        if let Some(n) = self.smp.kit.pads[sel].preset.clone() {
            if !self.smp.pad_pre.contains_key(&n) {
                let pr = self.smp_read_pad(&n);
                self.smp.pad_pre.insert(n.clone(), pr);
            }
            info.pad_mod = self
                .smp
                .pad_pre
                .get(&n)
                .and_then(Option::as_ref)
                .is_some_and(|p| p.differs(&self.smp.kit.pads[sel]));
            info.pad = Some(n);
        }
        info
    }

    /// Les presets ont change sur le disque : on les relira.
    fn smp_preset_forget(&mut self) {
        self.smp.kit_pre = None;
        self.smp.pad_pre.clear();
    }

    /// La piste garde le kit (ses sons, les noms de ses presets), sans
    /// toucher a la boite aux lettres.
    pub(super) fn smp_keep_ext(&self) {
        if self.smp.fx.is_none() {
            return;
        }
        if let Some(g) = &self.smp.track {
            self.r.set_track_ext(g, EXT_KEY, &self.smp.kit.to_ext());
        }
    }

    // -----------------------------------------------------------------------
    // Les gestes de la barre
    // -----------------------------------------------------------------------

    pub(super) fn smp_preset_act(&mut self, a: Act) {
        match a {
            Act::PresetStep(lv, dir) => self.smp_preset_step(lv, dir),
            Act::PresetSave(lv) => self.smp_preset_save(lv),
            Act::PresetMenu { level, x, y } => self.smp_preset_menu(level, x, y),
            Act::PresetContext { level, x, y } => self.smp_preset_context(level, x, y),
            _ => {}
        }
    }

    /// ‹ › : le preset d'avant ou d'apres, pose tout de suite.
    fn smp_preset_step(&mut self, lv: Level, dir: i32) {
        let names: Vec<String> = self
            .smp_preset_names(lv)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        let cur = self.smp_current(lv);
        match spre::step(&names, cur.as_deref(), dir) {
            Some(i) => {
                let n = names[i].clone();
                self.smp_preset_load(lv, &n);
            }
            None => self.smp_say(format!("No {} preset yet", word(lv))),
        }
    }

    /// Pose un preset : le kit entier, ou le pad choisi.
    pub(super) fn smp_preset_load(&mut self, lv: Level, name: &str) {
        let r = self.r;
        match lv {
            Level::Kit => {
                let Some(pr) = self.smp_read_kit(name) else {
                    self.smp_say(format!("Kit preset '{name}' not found"));
                    return;
                };
                let done = spre::load_kit(
                    &pr,
                    name,
                    &mut Load {
                        app: self,
                        at: None,
                    },
                );
                if done.is_none() {
                    self.smp_say("The kit could not be created");
                    return;
                }
                let miss = pr.missing(|p| sample_exists(&r, p)).len();
                self.smp.kit_pre = Some((name.to_string(), Some(pr)));
                if miss > 0 {
                    self.smp_say(format!(
                        "Kit '{name}' · {miss} missing sample{}",
                        if miss == 1 { "" } else { "s" }
                    ));
                }
            }
            Level::Pad => {
                let pad = self.smp.sel.min(PADS - 1);
                let Some(pr) = self.smp_read_pad(name) else {
                    self.smp_say(format!("Pad preset '{name}' not found"));
                    return;
                };
                let done = spre::load_pad(
                    pad,
                    &pr,
                    name,
                    &mut Load {
                        app: self,
                        at: None,
                    },
                );
                if done.is_none() {
                    self.smp_say("The kit could not be created");
                    return;
                }
                if pr.path.as_deref().is_some_and(|p| !sample_exists(&r, p)) {
                    self.smp_say(format!("Pad preset '{name}' · missing sample"));
                }
                self.smp.pad_pre.insert(name.to_string(), Some(pr));
            }
        }
        self.smp.view.mark();
    }

    /// L'icone d'enregistrement : par-dessus le preset pose s'il est a
    /// l'utilisateur, sinon sous un nom demande.
    fn smp_preset_save(&mut self, lv: Level) {
        if self.smp.fx.is_none() {
            self.smp_say("No kit yet: drop a sound on a pad");
            return;
        }
        let cur = self.smp_current(lv).filter(|n| self.smp_is_user(lv, n));
        match cur {
            Some(n) => {
                // Un preset de pad garde son son s'il en avait un.
                let with =
                    lv == Level::Pad && self.smp_read_pad(&n).is_some_and(|p| p.path.is_some());
                self.smp_preset_write(lv, &n, with);
            }
            None => {
                let hint = self.smp_hint(lv);
                if let Some(n) = self.smp_ask(&format!("Save the {} preset", word(lv)), &hint) {
                    self.smp_preset_write(lv, &n, false);
                }
            }
        }
    }

    /// Ecrit le preset `name` d'apres le kit (ou le pad choisi) tel qu'il
    /// est ; il devient le preset pose.
    fn smp_preset_write(&mut self, lv: Level, name: &str, with_sample: bool) {
        let name = spre::clean_name(name);
        if name.is_empty() {
            self.smp_say("A preset needs a name");
            return;
        }
        let Some(path) = self.smp_preset_path(lv, &name) else {
            return;
        };
        self.smp_read(true);
        let sel = self.smp.sel.min(PADS - 1);
        let (text, kp, pp) = match lv {
            Level::Kit => {
                let p = KitPreset::capture(&self.smp.kit);
                (spre::encode_kit(&p), Some(p), None)
            }
            Level::Pad => {
                let p = PadPreset::capture(&self.smp.kit.pads[sel], with_sample);
                (spre::encode_pad(&p), None, Some(p))
            }
        };
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = std::fs::write(&path, text) {
            self.smp_say(format!("Preset not saved: {e}"));
            return;
        }
        match lv {
            Level::Kit => {
                self.smp.kit.preset = Some(name.clone());
                self.smp.kit_pre = Some((name.clone(), kp));
            }
            Level::Pad => {
                self.smp.kit.pads[sel].preset = Some(name.clone());
                self.smp.pad_pre.insert(name.clone(), pp);
            }
        }
        self.smp_keep_ext();
        self.smp_say(format!("{} preset '{name}' saved", cap(word(lv))));
    }

    /// Le champ : enregistrer, la liste, renommer, supprimer (comme la
    /// WorkStation).
    fn smp_preset_menu(&mut self, lv: Level, x: f32, y: f32) {
        let names = self.smp_preset_names(lv);
        let cur = self.smp_current(lv);
        let own = cur.clone().filter(|n| self.smp_is_user(lv, n));
        let sel = self.smp.sel.min(PADS - 1);
        let has_sound = self.smp.kit.pads[sel].path.is_some();
        // La meme liste que celle des sons de la WorkStation : par categories,
        // et elle reste ouverte pour essayer un kit apres l'autre.
        let mut acts = vec![
            (2, "Save", true, true),
            (3, "Save as…", true, true),
            (4, "Rename…", own.is_some(), false),
            (5, "Delete…", own.is_some(), false),
        ];
        if lv == Level::Pad {
            acts.insert(2, (6, "With the sample…", has_sound, false));
        }
        let cats: &[&str] = match lv {
            Level::Kit => &["Mine", "Electronic", "Acoustic"],
            Level::Pad => &["Mine", "Factory"],
        };
        let d = BankData {
            cats: cats.iter().map(|c| c.to_string()).collect(),
            items: names
                .iter()
                .map(|(n, fac)| BankItem {
                    name: n.clone(),
                    cat: match (fac, lv) {
                        (false, _) => 0,
                        // Un kit enregistre n'a pas de recette.
                        (true, Level::Kit) => {
                            1 + Kits::find(n).is_some_and(|k| k.make.is_none()) as usize
                        }
                        (true, Level::Pad) => 1,
                    },
                })
                .collect(),
            cur: names.iter().position(|(n, _)| cur.as_deref() == Some(n)),
            acts: acts
                .into_iter()
                .map(|(id, text, on, head)| BankAct {
                    id,
                    text: text.into(),
                    on,
                    head,
                })
                .collect(),
            cat: self.smp.bank_cat[lv as usize],
        };
        let entries: Vec<MenuEntry> = d
            .acts
            .iter()
            .map(|a| MenuEntry::item(a.id, a.text.clone()))
            .collect();
        let id = match self.smp.ask.pick(&entries) {
            Ask::Ready(id) => id,
            Ask::Open => {
                let ctx = POP_BANK + lv as u32;
                self.smp.view.open_pop(Pop::bank(ctx, d, x, y));
                self.smp_kick();
                0
            }
            Ask::Skip => 0,
        };
        match id {
            2 => self.smp_preset_save(lv),
            3 | 6 => {
                let t = format!(
                    "Save the {} preset as{}",
                    word(lv),
                    if id == 6 { " (with the sample)" } else { "" }
                );
                if let Some(n) = self.smp_ask(&t, &self.smp_hint(lv)) {
                    self.smp_preset_write(lv, &n, id == 6);
                }
            }
            4 => self.smp_preset_rename(lv),
            5 => self.smp_preset_delete(lv),
            _ => {}
        }
    }

    /// La liste rend un nom ou une categorie : elle reste ouverte.
    pub(super) fn smp_bank_out(&mut self, ctx: u32, out: BankOut) {
        let lv = match ctx.checked_sub(POP_BANK) {
            Some(1) => Level::Pad,
            _ => Level::Kit,
        };
        match out {
            BankOut::Cat(c) => self.smp.bank_cat[lv as usize] = c,
            BankOut::Load { name, close } => {
                self.smp_preset_load(lv, &name);
                if close {
                    self.smp.ask.cancel();
                } else if let Some(p) = &mut self.smp.view.pop {
                    p.set_bank_cur(&name);
                }
            }
        }
    }

    /// Clic droit sur un groupe : renommer, supprimer (et enregistrer sous).
    fn smp_preset_context(&mut self, lv: Level, x: f32, y: f32) {
        let cur = self.smp_current(lv);
        let own = cur.clone().filter(|n| self.smp_is_user(lv, n));
        let head = match &cur {
            Some(n) if own.is_none() && is_factory(lv, n) => format!("{n} (factory)"),
            Some(n) => n.clone(),
            None => format!("No {} preset", word(lv)),
        };
        let e = vec![
            MenuEntry::off(head),
            MenuEntry::Item {
                id: 4,
                text: "Rename…".into(),
                checked: false,
                enabled: own.is_some(),
            },
            MenuEntry::Item {
                id: 5,
                text: "Delete…".into(),
                checked: false,
                enabled: own.is_some(),
            },
            MenuEntry::Sep,
            MenuEntry::item(3, "Save as…"),
        ];
        match self.smp_tree(x, y, &e) {
            4 => self.smp_preset_rename(lv),
            5 => self.smp_preset_delete(lv),
            3 => {
                if let Some(n) = self.smp_ask(
                    &format!("Save the {} preset as", word(lv)),
                    &self.smp_hint(lv),
                ) {
                    self.smp_preset_write(lv, &n, false);
                }
            }
            _ => {}
        }
    }

    fn smp_preset_rename(&mut self, lv: Level) {
        let Some(cur) = self.smp_current(lv).filter(|n| self.smp_is_user(lv, n)) else {
            self.smp_say("Only your own presets can be renamed");
            return;
        };
        let Some(n) = self.smp_ask(&format!("Rename the {} preset", word(lv)), &cur) else {
            return;
        };
        let n = spre::clean_name(&n);
        if n.is_empty() || n == cur {
            return;
        }
        let (Some(a), Some(b)) = (self.smp_preset_path(lv, &cur), self.smp_preset_path(lv, &n))
        else {
            return;
        };
        // Windows ne distingue pas la casse : « kick » -> « Kick » est le
        // meme fichier.
        if b.exists() && !n.eq_ignore_ascii_case(&cur) {
            self.smp_say(format!("A {} preset '{n}' already exists", word(lv)));
            return;
        }
        if let Err(e) = std::fs::rename(&a, &b) {
            self.smp_say(format!("Not renamed: {e}"));
            return;
        }
        match lv {
            Level::Kit => self.smp.kit.preset = Some(n.clone()),
            Level::Pad => {
                for p in &mut self.smp.kit.pads {
                    if p.preset.as_deref() == Some(cur.as_str()) {
                        p.preset = Some(n.clone());
                    }
                }
            }
        }
        self.smp_preset_forget();
        self.smp_keep_ext();
        self.smp.view.mark();
    }

    fn smp_preset_delete(&mut self, lv: Level) {
        let Some(cur) = self.smp_current(lv).filter(|n| self.smp_is_user(lv, n)) else {
            self.smp_say("Only your own presets can be deleted");
            return;
        };
        if !self.smp_confirm(
            &format!("Delete the {} preset '{cur}'?", word(lv)),
            "Delete",
        ) {
            return;
        }
        if let Some(a) = self.smp_preset_path(lv, &cur) {
            if let Err(e) = std::fs::remove_file(a) {
                self.smp_say(format!("Not deleted: {e}"));
                return;
            }
        }
        match lv {
            Level::Kit => self.smp.kit.preset = None,
            Level::Pad => {
                for p in &mut self.smp.kit.pads {
                    if p.preset.as_deref() == Some(cur.as_str()) {
                        p.preset = None;
                    }
                }
            }
        }
        self.smp_preset_forget();
        self.smp_keep_ext();
        self.smp_say(format!("{} preset '{cur}' deleted", cap(word(lv))));
    }

    // -----------------------------------------------------------------------
    // Les questions (en popover, le geste se rejoue avec la reponse)
    // -----------------------------------------------------------------------

    /// Un nom : celui du rejeu, ou ouvrir la saisie (pres de la souris).
    fn smp_ask(&mut self, title: &str, cur: &str) -> Option<String> {
        match self.smp.ask.text() {
            Ask::Ready(t) => Some(t.trim().to_string()).filter(|s| !s.is_empty()),
            Ask::Open => {
                let (x, y) = self.smp.view.mouse;
                self.smp.view.open_pop(Pop::ask(0, title, cur, "OK", x, y));
                self.smp_kick();
                None
            }
            Ask::Skip => None,
        }
    }

    /// Une confirmation (un geste qui detruit) : vrai une fois confirmee.
    fn smp_confirm(&mut self, question: &str, ok: &str) -> bool {
        match self.smp.ask.yes() {
            Ask::Ready(()) => true,
            Ask::Open => {
                let (x, y) = self.smp.view.mouse;
                self.smp
                    .view
                    .open_pop(Pop::confirm(0, question, ok, true, x, y));
                self.smp_kick();
                false
            }
            Ask::Skip => false,
        }
    }
}

/// « kit » -> « Kit ».
fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------
// L'auto-test (phase Sampler de reaper-test)
// ---------------------------------------------------------------------------

impl App {
    /// `kits` : les kits d'usine d'ici ; `kit:<nom>` en pose un ; `undo` rend
    /// un pas, `undo_all` tous ceux des kits ; `kit_track` : une piste neuve
    /// avec un kit, puis annulee.
    pub(super) fn smp_selftest_kit(&mut self, step: &str) -> String {
        const STEP: &str = "CP Sampler: kit preset";
        let r = self.r;
        if step == "kits" {
            let v: Vec<&str> = self.smp_factory_kits().map(|k| k.name).collect();
            return format!(
                "kits n={} offer={} names={}",
                v.len(),
                self.smp.offer.len(),
                v.join(",")
            );
        }
        if let Some(name) = step.strip_prefix("kit:") {
            // Le kit d'usine lui-meme, meme si un preset du meme nom le cache.
            if self.smp_is_user(Level::Kit, name) {
                return "kit hidden=1".into();
            }
            let t = std::time::Instant::now();
            self.smp_preset_load(Level::Kit, name);
            let ms = t.elapsed().as_millis();
            let files = self.smp.kit.pads.iter().filter_map(|p| p.path.as_deref());
            let files = files
                .filter_map(|p| sample_file(&r, p))
                .filter(|f| f.metadata().is_ok_and(|m| m.len() > 1000))
                .count();
            return format!(
                "kit preset={} files={files} step={} ms={ms}",
                self.smp.kit.preset.as_deref().unwrap_or("-"),
                (r.xc_undo_label() == format!("{STEP} '{name}'")) as u8
            );
        }
        if step == "kit_track" {
            let shown = self.smp.track.clone();
            let n = r.xc_track_count();
            let g = self.smp_new_kit_track("Eight");
            let made = r.xc_track_count() == n + 1 && g.is_some();
            let preset = self.smp.kit.preset.clone();
            if r.xc_undo_label().starts_with(STEP) {
                r.main_on_command(40029);
            }
            let undone = r.xc_track_count() == n;
            if let Some(g) = g.filter(|_| made && !undone) {
                r.delete_track(&g);
            }
            self.smp.track = shown;
            self.smp_reload();
            return format!(
                "kit_track made={} preset={} undone={}",
                made as u8,
                preset.as_deref().unwrap_or("-"),
                undone as u8
            );
        }
        let most = if step == "undo_all" { 40 } else { 1 };
        let mut n = 0;
        while n < most && r.xc_undo_label().starts_with(STEP) {
            r.main_on_command(40029);
            n += 1;
        }
        self.smp_reload();
        format!(
            "undo n={n} preset={} sounds={}",
            self.smp.kit.preset.as_deref().unwrap_or("-"),
            self.smp
                .kit
                .pads
                .iter()
                .filter(|p| p.path.is_some())
                .count()
        )
    }
}
