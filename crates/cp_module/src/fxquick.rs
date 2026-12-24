//! Le menu rapide d'ajout d'effet (la maquette `FxPopup.dc.html`) : ce que
//! le catalogue du navigateur d'effets lui donne, et ce qu'il rend. Le meme
//! partout ou l'on ajoute un effet : la WorkStation (ROLL, DETACHED, PATCH),
//! la Session, Guitar Tab.
//!
//! - Nos effets d'abord (famille par famille, la table partagee
//!   `cp_fxlist::house`), puis TOUS les tiers du catalogue, par sorte (sa
//!   premiere categorie de REAPER) ou par editeur. Aucun bouton vers le
//!   navigateur : tout est la.
//! - Les recents et les favoris sont ceux du navigateur d'effets (un ajout
//!   passe par `fxb_add_to`, qui tient les recents) ; « Ours first », le
//!   rangement des tiers et la taille se gardent avec ses reglages.
//! - Le numero d'une ligne : le rang de l'effet dans le catalogue + 1.
//! - LES TROIS MARQUES de chaque ligne : les caracteres de ROLL qui peuvent
//!   tirer cet effet. La table mesuree (`cp_fxc::rollfx`) pour les notres,
//!   Sound design et Apocalypse pour un tiers ; une marque posee a la main
//!   passe avant, et se garde avec les favoris.

use std::collections::{HashMap, HashSet};

use cp_fxc::rollfx;
use cp_fxc::rollkind::RollKind;
use cp_fxcview::rollui;
use cp_fxlist::{Catalog, Kind, Plugin, Store, house};
use cp_sys::ui::MenuEntry;
use cp_ui::pop::{Glyph, QUICK_RECENT, QuickData, QuickGroup, QuickItem, QuickOut};

use crate::App;

const INSTRUMENTS: &str = "Instruments";
const CHAINS: &str = "FX chains";
const OTHER: &str = "Other";

/// La sorte d'un tiers : instrument, chaine, sa premiere categorie, ou
/// « Other ».
fn type_of(p: &cp_fxlist::Plugin) -> &str {
    if p.kind == Kind::Chain {
        CHAINS
    } else if p.instrument {
        INSTRUMENTS
    } else {
        p.cats.first().map_or(OTHER, String::as_str)
    }
}

/// L'editeur d'un tiers (« Other » s'il n'en a pas).
fn vendor_of(p: &cp_fxlist::Plugin) -> &str {
    if p.kind == Kind::Chain {
        CHAINS
    } else if p.dev.is_empty() {
        OTHER
    } else {
        p.dev.as_str()
    }
}

/// Les groupes, dans l'ordre : `first` en tete s'il sert, les autres par
/// nom, puis `last` (« FX chains », « Other »).
fn groups(names: Vec<&str>, first: &[&str], last: &[&str]) -> Vec<String> {
    // Chaque nom une fois, puis par nom sans casse (une cle par nom : des
    // milliers d'effets, quelques centaines de groupes).
    let mut seen = HashSet::new();
    let mut mid: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| !first.contains(n) && !last.contains(n) && seen.insert(*n))
        .collect();
    mid.sort_by_cached_key(|n| n.to_lowercase());
    first
        .iter()
        .filter(|f| names.contains(f))
        .copied()
        .chain(mid)
        .chain(last.iter().filter(|l| names.contains(l)).copied())
        .map(str::to_string)
        .collect()
}

/// Le nom sous lequel les marques d'un effet se gardent : le fichier d'un
/// des notres (REAPER lui donne plusieurs noms), le nom d'un tiers.
fn mark_name(p: &Plugin) -> &str {
    let ours = p.house.and_then(|k| house::HOUSE.get(k as usize));
    ours.map_or(p.name.as_str(), |h| h.file)
}

/// Un des notres, tel que `cp_fxc` le connait.
fn house_kind(p: &Plugin) -> Option<cp_fxc::house::Kind> {
    let h = p.house.and_then(|k| house::HOUSE.get(k as usize))?;
    cp_fxc::house::Kind::of_name(h.name)
}

/// Les caracteres d'un effet dont rien n'a ete dit a la main.
fn born_kinds(p: &Plugin) -> u8 {
    house_kind(p).map_or(rollfx::THIRD, rollfx::mask)
}

/// Les caracteres de ROLL qui peuvent tirer cet effet (un masque).
pub(crate) fn kinds_of(st: &Store, p: &Plugin) -> u8 {
    let marked = st.kinds.get(mark_name(p)).copied();
    marked.unwrap_or_else(|| born_kinds(p))
}

/// Les marques posees a la main sur un des notres (aucune : la table).
pub(crate) fn marks_of(st: &Store, k: cp_fxc::house::Kind) -> Option<u8> {
    let h = house::HOUSE.iter().find(|h| h.name == k.spec().title)?;
    st.kinds.get(h.file).copied()
}

/// Ce que montre le menu rapide : le catalogue, les recents, les favoris et
/// les reglages du navigateur d'effets.
pub(crate) fn quick_data(cat: &Catalog, st: &Store) -> QuickData {
    let n = cat.plugins.len();
    let mut items: Vec<QuickItem> = Vec::with_capacity(n);
    // Le rang dans `items` de chaque effet du catalogue.
    let mut item_of = vec![usize::MAX; n];
    // Les notres : un exemplaire de chacun, dans l'ordre de la table.
    let mut house_at = [None; house::HOUSE.len()];
    for (i, p) in cat.plugins.iter().enumerate() {
        if let Some(k) = p.house {
            house_at[k as usize].get_or_insert(i);
        }
    }
    for (k, h) in house::HOUSE.iter().enumerate() {
        let Some(i) = house_at[k] else { continue };
        let p = &cat.plugins[i];
        item_of[i] = items.len();
        items.push(QuickItem {
            id: i as u32 + 1,
            name: h.name.to_string(),
            tag: h.family.label().to_string(),
            fmt: String::new(),
            glyph: Glyph::FAMILIES[h.family.index()],
            ours: true,
            group: h.family.index() as u16,
            vendor: 0,
            fav: st.is_fav(cat, i),
            rolls: true,
            kinds: kinds_of(st, p),
            hears: cp_fxc::house::Kind::of_name(h.name).is_some_and(cp_fxc::key::hears),
            hay: p.haystack().to_string(),
        });
    }
    // Les tiers : tout le reste (le catalogue ne garde aucun effet du
    // systeme), par nom.
    let mut third: Vec<usize> = (0..n).filter(|&i| cat.plugins[i].house.is_none()).collect();
    third.sort_by_cached_key(|&i| cat.plugins[i].label.to_lowercase());
    let types = groups(
        third.iter().map(|&i| type_of(&cat.plugins[i])).collect(),
        &[INSTRUMENTS],
        &[CHAINS, OTHER],
    );
    let vendors = groups(
        third.iter().map(|&i| vendor_of(&cat.plugins[i])).collect(),
        &[],
        &[CHAINS, OTHER],
    );
    let type_ix: HashMap<&str, u16> = types
        .iter()
        .enumerate()
        .map(|(k, t)| (t.as_str(), k as u16))
        .collect();
    let vend_ix: HashMap<&str, u16> = vendors
        .iter()
        .enumerate()
        .map(|(k, t)| (t.as_str(), k as u16))
        .collect();
    for &i in &third {
        let p = &cat.plugins[i];
        let tag = if p.kind != Kind::Chain && !p.dev.is_empty() {
            p.dev.clone()
        } else {
            p.cats.first().cloned().unwrap_or_default()
        };
        item_of[i] = items.len();
        items.push(QuickItem {
            id: i as u32 + 1,
            name: p.label.clone(),
            tag,
            fmt: p.type_tag(),
            glyph: if p.instrument && p.kind != Kind::Chain {
                Glyph::Instrument
            } else {
                Glyph::Plug
            },
            ours: false,
            group: type_ix.get(type_of(p)).copied().unwrap_or(0),
            vendor: vend_ix.get(vendor_of(p)).copied().unwrap_or(0),
            fav: st.is_fav(cat, i),
            rolls: p.kind != Kind::Chain && !p.instrument,
            kinds: kinds_of(st, p),
            hears: false,
            hay: p.haystack().to_string(),
        });
    }
    let mut recent: Vec<usize> = Vec::new();
    for name in &st.recent {
        let Some(k) = cat.find(name).map(|i| item_of[i]) else {
            continue;
        };
        if k != usize::MAX && !recent.contains(&k) {
            recent.push(k);
        }
        if recent.len() >= QUICK_RECENT {
            break;
        }
    }
    let s = &st.set;
    QuickData {
        items,
        ours: house::Family::ALL
            .iter()
            .map(|f| QuickGroup {
                label: f.label().to_string(),
                glyph: Glyph::FAMILIES[f.index()],
            })
            .collect(),
        types: types
            .iter()
            .map(|t| QuickGroup {
                glyph: if t == CHAINS {
                    Glyph::Plug
                } else {
                    Glyph::of_category(t)
                },
                label: t.clone(),
            })
            .collect(),
        vendors: vendors
            .into_iter()
            .map(|v| QuickGroup {
                label: v,
                glyph: Glyph::Plug,
            })
            .collect(),
        recent,
        ours_first: s.quick_ours_first,
        by_vendor: s.quick_by_vendor,
        size: (s.quick_w > 0.0 && s.quick_h > 0.0).then_some((s.quick_w, s.quick_h)),
        batch: None,
    }
}

/// Le signe d'un effet du catalogue : sa famille (les notres), sa sorte (les
/// tiers).
pub(crate) fn glyph_of(p: &cp_fxlist::Plugin) -> Glyph {
    match p.house.and_then(|k| house::HOUSE.get(k as usize)) {
        Some(h) => Glyph::FAMILIES[h.family.index()],
        None => Glyph::of_category(type_of(p)),
    }
}

/// Un effet du catalogue pour un lot (`cp_fxc::batch`) : sa famille, sa
/// place dans une chaine qui sonne (la couleur d'abord, l'espace a la fin),
/// et s'il fait la couleur de ce caractere (la table, ou marque pour lui
/// seul). Aucun : un instrument ou une chaine.
pub(crate) fn batch_pick(st: &Store, p: &Plugin, kind: RollKind) -> Option<cp_fxc::batch::Pick> {
    if p.instrument || p.kind == Kind::Chain {
        return None;
    }
    let (fam, rank) = match glyph_of(p) {
        Glyph::Distortion => (0, 1),
        Glyph::Pitch => (1, 2),
        Glyph::Filter | Glyph::Eq => (2, 3),
        Glyph::Texture => (3, 4),
        Glyph::Modulation => (4, 5),
        Glyph::Plug | Glyph::Instrument => (9, 5),
        Glyph::Rhythm => (5, 6),
        Glyph::Dynamics => (6, 7),
        Glyph::Stereo => (7, 8),
        Glyph::Delay => (8, 9),
    };
    Some(cp_fxc::batch::Pick {
        name: p.name.clone(),
        fam,
        rank,
        own: house_kind(p).and_then(rollfx::own) == Some(kind) || kinds_of(st, p) == kind.bit(),
    })
}

/// Les lignes du menu rapide, vues par le rejeu comme un menu (le meme
/// numero, le meme nom : le meme choix ; `crate::ask`).
pub(crate) fn quick_entries(d: &QuickData) -> Vec<MenuEntry> {
    d.items
        .iter()
        .map(|it| MenuEntry::item(it.id, it.name.clone()))
        .collect()
}

/// L'effet du catalogue qu'un numero de ligne designe.
pub(crate) fn quick_plugin(cat: &Catalog, id: u32) -> Option<usize> {
    let i = (id as usize).checked_sub(1)?;
    (i < cat.plugins.len()).then_some(i)
}

/// Garde ce que le menu rapide a rendu sans se fermer. Vrai : le magasin du
/// navigateur a change.
pub(crate) fn quick_keep(cat: &Catalog, st: &mut Store, q: &QuickOut) -> bool {
    match *q {
        QuickOut::Fav(id, on) => {
            let Some(i) = quick_plugin(cat, id) else {
                return false;
            };
            if st.is_fav(cat, i) == on {
                return false;
            }
            st.toggle_fav(cat, i);
        }
        QuickOut::Kinds(id, mask) => {
            let Some(i) = quick_plugin(cat, id) else {
                return false;
            };
            let p = &cat.plugins[i];
            if kinds_of(st, p) == mask {
                return false;
            }
            // Comme la table : plus rien a garder.
            match mask == born_kinds(p) {
                true => st.kinds.remove(mark_name(p)),
                false => st.kinds.insert(mark_name(p).to_string(), mask),
            };
        }
        QuickOut::OursFirst(v) => st.set.quick_ours_first = v,
        QuickOut::ByVendor(v) => st.set.quick_by_vendor = v,
        QuickOut::Size(w, h) => {
            st.set.quick_w = w;
            st.set.quick_h = h;
        }
    }
    true
}

impl App {
    /// Ce que montre le menu rapide (le catalogue se construit au premier
    /// appel).
    pub(crate) fn fx_quick_data(&mut self) -> QuickData {
        self.fxb_load();
        quick_data(&self.fxb.cat, &self.fxb.st)
    }

    /// Ce que montre le menu d'ajout de la Session : le meme catalogue, nos
    /// effets sous leur nom de tranche, l'oreille sur ceux qui savent ecouter
    /// une autre piste (les tiers : ceux qu'on a deja vus en avoir une).
    pub(crate) fn fx_shelf_data(&mut self) -> QuickData {
        let mut d = self.fx_quick_data();
        let ears = self.ses_ears();
        for it in &mut d.items {
            if it.ours {
                if let Some(k) = cp_fxc::house::Kind::of_name(&it.name) {
                    it.name = cp_sessionview::dev::nick(k).to_string();
                }
            } else if let Some(i) = quick_plugin(&self.fxb.cat, it.id) {
                it.hears = ears.contains(&self.fxb.cat.plugins[i].name);
            }
        }
        d
    }

    /// Le choix du menu rapide, pour la piste `guid` : l'effet pose au bout
    /// de sa chaine (les recents le notent).
    pub(crate) fn fx_quick_pick(&mut self, id: u32, guid: &str) {
        let Some(i) = quick_plugin(&self.fxb.cat, id) else {
            return;
        };
        self.fxb_add_to(&[i], None, Some(guid.to_string()), false, true);
    }

    /// Ce que le menu rapide rend sans se fermer (une etoile, l'ordre, le
    /// rangement, la taille) : garde avec le navigateur d'effets, qui montre
    /// aussitot les memes favoris.
    pub(crate) fn fx_quick_keep(&mut self, q: &QuickOut) {
        if quick_keep(&self.fxb.cat, &mut self.fxb.st, q) {
            if matches!(q, QuickOut::Fav(..)) {
                self.fxb.view.refresh(&self.fxb.cat, &self.fxb.st);
                self.fxb.view.mark();
            }
            // Musical peut tirer un effet de la chaine, ou ne le peut plus.
            if matches!(q, QuickOut::Kinds(..)) {
                for r in &mut self.fxc.rows {
                    r.marks = rollui::house_of(r).and_then(|k| marks_of(&self.fxb.st, k));
                }
                self.fxc.view.mark();
            }
            self.fxb_save_soon();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ask::{Ask, Asker};
    use cp_fxlist::IniTexts;
    use cp_ui::pop::{Out, Pop};

    fn catalog() -> Catalog {
        let inst: Vec<(String, String)> = [
            ("VST: ReaEQ (Cockos)", "reaeq.dll"),
            ("VSTi: ReaSynth (Cockos)", "reasynth.dll"),
            ("VST3: Pro-Q 3 (FabFilter)", ""),
            ("VST: ReaComp (Cockos)", "reacomp.dll"),
            ("JS: Amaranth", ""),
            (
                "JS: CP - Compressor (FX Constellation)",
                "CP FX Constellation/CP_FC_Compressor.jsfx",
            ),
            (
                "JS: CP - Trance Gate (FX Constellation)",
                "CP FX Constellation/CP_FC_TranceGate.jsfx",
            ),
            // Un effet du systeme : jamais montre.
            (
                "JS: FX Constellation - Sound Generator",
                "FX Constellation - Sound Generator.jsfx",
            ),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        let ini = IniTexts {
            tags: "[category]\nreaeq.dll=EQ\nreacomp.dll=Dynamics\n".into(),
            ..IniTexts::default()
        };
        let mut c = Catalog::build(&inst, &ini, &["Eleven/High.RfxChain".into()]);
        c.add_missing_house();
        c
    }

    fn names(d: &QuickData) -> Vec<&str> {
        d.items.iter().map(|i| i.name.as_str()).collect()
    }

    #[test]
    fn ours_first_every_one_then_every_third_party() {
        let c = catalog();
        let d = quick_data(&c, &Store::default());
        let n = names(&d);
        // Les notres, dans l'ordre de la table, sans « CP ».
        let ours: Vec<&str> = house::HOUSE.iter().map(|h| h.name).collect();
        let k = ours.len();
        assert_eq!(&n[..k], &ours[..]);
        assert!(d.items[..k].iter().all(|i| i.ours && i.fmt.is_empty()));
        assert!(
            n.iter()
                .all(|x| !x.contains("CP") && !x.contains("Constellation"))
        );
        // Puis les tiers, par nom ; jamais un effet du systeme.
        assert_eq!(
            &n[k..],
            [
                "Amaranth", "High", "Pro-Q 3", "ReaComp", "ReaEQ", "ReaSynth"
            ]
        );
        let ty: Vec<&str> = d.types.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(ty, ["Instruments", "Dynamics", "EQ", "FX chains", "Other"]);
        let ve: Vec<&str> = d.vendors.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(ve, ["Cockos", "FabFilter", "FX chains", "Other"]);
        let synth = &d.items[k + 5];
        assert_eq!(synth.name, "ReaSynth");
        assert_eq!(d.types[synth.group as usize].label, "Instruments");
        assert_eq!(synth.glyph, Glyph::Instrument);
        assert_eq!(synth.tag, "Cockos");
        assert_eq!(synth.fmt, "VSTi");
        // La famille d'un des notres : son groupe, sa pastille, son signe.
        let tg = d.items.iter().find(|i| i.name == "Trance Gate").unwrap();
        assert_eq!(tg.tag, "Rhythm & Glitch");
        assert_eq!(d.ours[tg.group as usize].label, "Rhythm & Glitch");
        assert!(tg.hay.contains("rhythm"));
    }

    #[test]
    fn recents_come_newest_first_and_favorites_are_the_browsers() {
        let c = catalog();
        let mut st = Store::default();
        for n in [
            "VST: ReaEQ (Cockos)",
            "JS: CP - Trance Gate (FX Constellation)",
            "VST3: Pro-Q 3 (FabFilter)",
            "JS: CP - Trance Gate (FX Constellation)",
            "Gone (Nobody)",
        ] {
            st.used(n);
        }
        st.toggle_fav(&c, c.find("VST: ReaComp (Cockos)").unwrap());
        let d = quick_data(&c, &st);
        let rec: Vec<&str> = d.recent.iter().map(|&k| d.items[k].name.as_str()).collect();
        assert_eq!(rec, ["Trance Gate", "Pro-Q 3", "ReaEQ"]);
        let favs: Vec<&str> = d
            .items
            .iter()
            .filter(|i| i.fav)
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(favs, ["ReaComp"]);
        // Plus de huit : les huit derniers.
        for h in house::HOUSE.iter().take(12) {
            st.used(&h.add_name());
        }
        let d = quick_data(&c, &st);
        assert_eq!(d.recent.len(), QUICK_RECENT);
        assert_eq!(d.items[d.recent[0]].name, house::HOUSE[11].name);
    }

    #[test]
    fn a_star_and_the_toggles_are_kept_with_the_browser() {
        let c = catalog();
        let mut st = Store::default();
        let eq = c.find("VST: ReaEQ (Cockos)").unwrap();
        let id = eq as u32 + 1;
        assert!(quick_keep(&c, &mut st, &QuickOut::Fav(id, true)));
        assert!(st.is_fav(&c, eq), "le navigateur le voit favori");
        assert!(!quick_keep(&c, &mut st, &QuickOut::Fav(id, true)));
        assert!(quick_keep(&c, &mut st, &QuickOut::Fav(id, false)));
        assert!(!st.is_fav(&c, eq));
        assert!(!quick_keep(&c, &mut st, &QuickOut::Fav(9999, true)));
        quick_keep(&c, &mut st, &QuickOut::OursFirst(false));
        quick_keep(&c, &mut st, &QuickOut::ByVendor(true));
        quick_keep(&c, &mut st, &QuickOut::Size(810.0, 500.0));
        let back = Store::decode(&st.encode()).unwrap();
        let d = quick_data(&c, &back);
        assert!(!d.ours_first);
        assert!(d.by_vendor);
        assert_eq!(d.size, Some((810.0, 500.0)));
        let mut p = Pop::quick(0, d, 10.0, 10.0);
        assert_eq!(p.quick_ours_first(), Some(false));
        assert_eq!(p.quick_sections(), ["THIRD-PARTY", "OURS"]);
    }

    /// Les trois marques : la table mesuree, puis ce qu'on y met a la main,
    /// garde avec les favoris ; remise comme la table, plus rien a garder.
    #[test]
    fn the_marks_of_an_effect_are_kept_with_the_favorites() {
        let c = catalog();
        let mut st = Store::default();
        let (m, d, a) = (
            RollKind::Musical,
            RollKind::Design.bit(),
            RollKind::Apocalypse.bit(),
        );
        // Chaque effet de la table partagee est connu de `cp_fxc`.
        for (k, h) in house::HOUSE.iter().enumerate() {
            let p = c.plugins.iter().find(|p| p.house == Some(k as u8));
            let kind = house_kind(p.expect("au catalogue"));
            assert_eq!(kind.expect(h.name).spec().title, h.name);
        }
        let at = |n: &str| {
            let mut all = c.plugins.iter();
            let i = all.position(|p| cp_fxlist::house::shown(&p.name) == n || p.label == n);
            i.unwrap_or_else(|| panic!("{n}"))
        };
        let (gate, eq) = (at("Trance Gate"), at("ReaEQ"));
        let mask = |st: &Store, i: usize| kinds_of(st, &c.plugins[i]);
        assert_eq!(mask(&st, eq), d | a, "un tiers : jamais Musical d'office");
        assert_ne!(mask(&st, gate) & m.bit(), 0);
        assert!(batch_pick(&st, &c.plugins[gate], m).unwrap().own);
        assert!(!batch_pick(&st, &c.plugins[eq], m).unwrap().own);
        let keep =
            |st: &mut Store, i: usize, v: u8| quick_keep(&c, st, &QuickOut::Kinds(i as u32 + 1, v));
        assert!(!keep(&mut st, eq, d | a), "deja la");
        assert!(keep(&mut st, eq, m.bit()) && keep(&mut st, gate, a));
        let back = Store::decode(&st.encode()).unwrap();
        assert_eq!((mask(&back, eq), mask(&back, gate)), (m.bit(), a));
        assert!(batch_pick(&back, &c.plugins[eq], m).unwrap().own);
        let kind = house_kind(&c.plugins[gate]).unwrap();
        assert_eq!(marks_of(&back, kind), Some(a));
        let q = quick_data(&c, &back);
        let it = q.items.iter().find(|x| x.name == "Trance Gate").unwrap();
        assert_eq!(it.kinds, a);
        // Comme la table : le fichier ne garde plus rien.
        assert!(keep(&mut st, eq, d | a));
        assert!(keep(&mut st, gate, rollfx::mask(kind)));
        assert!(st.kinds.is_empty() && marks_of(&st, kind).is_none());
    }

    /// Le geste qui ouvre le menu : il se rejoue avec le choix et pose
    /// l'effet de la ligne choisie.
    #[test]
    fn a_pick_replays_the_gesture_with_the_chosen_effect() {
        let c = catalog();
        let st = Store::default();
        let mut a: Asker<u8> = Asker::default();
        let run = |a: &mut Asker<u8>| -> Option<Option<usize>> {
            let top = a.begin(&1);
            let d = quick_data(&c, &st);
            let r = match a.pick(&quick_entries(&d)) {
                Ask::Ready(id) => Some(quick_plugin(&c, id)),
                Ask::Open => None,
                Ask::Skip => Some(None),
            };
            a.end(top);
            r
        };
        assert_eq!(run(&mut a), None, "le menu s'ouvre");
        // Le menu ouvert : on tape, Entree.
        let mut p = Pop::quick(0, quick_data(&c, &st), 100.0, 40.0);
        for ch in "pro-q".chars() {
            p.event(&cp_ui::Ev::Char(ch));
        }
        let out = p
            .event(&cp_ui::Ev::Key {
                vk: cp_ui::vk::RETURN,
                mods: cp_ui::Mods::default(),
                text: None,
            })
            .unwrap();
        // Une etoile entre-temps ne perd pas la question.
        assert_eq!(a.answer(&Out::Quick(QuickOut::OursFirst(false))), None);
        assert_eq!(a.answer(&out), Some(1));
        let i = run(&mut a).unwrap().unwrap();
        assert_eq!(c.plugins[i].name, "VST3: Pro-Q 3 (FabFilter)");
    }

    /// Des milliers d'effets : le menu se prepare en un instant (il se
    /// prepare deux fois par ajout : a l'ouverture et au rejeu).
    #[test]
    fn thousands_of_effects_are_ready_at_once() {
        let inst: Vec<(String, String)> = (0..3000)
            .map(|k| {
                (
                    format!("VST3: Plugin {k} (Vendor {})", k % 150),
                    String::new(),
                )
            })
            .collect();
        let mut c = Catalog::build(&inst, &IniTexts::default(), &[]);
        c.add_missing_house();
        let mut st = Store::default();
        for k in 0..40 {
            st.used(&format!("VST3: Plugin {k} (Vendor {})", k % 150));
        }
        let t0 = std::time::Instant::now();
        let d = quick_data(&c, &st);
        let e = quick_entries(&d);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let n = 3000 + cp_fxlist::house::HOUSE.len();
        assert_eq!(d.items.len(), n);
        assert_eq!(e.len(), n);
        assert_eq!(d.vendors.len(), 150);
        assert!(ms < 150.0, "{ms:.1} ms");
    }

    /// La table partagee et les fichiers du depot disent les memes.
    #[test]
    fn the_shared_table_names_every_house_jsfx() {
        let files: Vec<&str> = crate::house::HOUSE
            .iter()
            .filter_map(|(f, _)| f.strip_suffix(".jsfx"))
            .collect();
        assert_eq!(files.len(), house::HOUSE.len());
        for (f, src) in crate::house::HOUSE.iter() {
            let Some(stem) = f.strip_suffix(".jsfx") else {
                continue;
            };
            let h = house::HOUSE
                .iter()
                .find(|h| h.file == stem)
                .unwrap_or_else(|| panic!("{stem} sans famille"));
            let desc = src
                .lines()
                .find_map(|l| l.strip_prefix("desc:"))
                .map(str::trim)
                .unwrap();
            assert_eq!(desc, h.desc(), "{stem}");
        }
    }
}
