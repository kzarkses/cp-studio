//! Le popover d'un bouton module, et la modulation d'une modulation (la
//! maquette validee `ModPopup.dc.html`).
//!
//! - Un clic sur un bouton que des sources menent (sans le tourner) ouvre sa
//!   fenetre, epinglee ; s'y arreter [`DWELL`] l'ouvre aussi, de passage :
//!   elle se ferme [`LINGER`] apres que la souris a quitte le bouton et la
//!   fenetre. Echap, un clic ailleurs, le bouton qui disparait la ferment.
//!   Un double-clic remet le bouton a son defaut et laisse la fenetre telle
//!   qu'elle etait avant lui.
//! - Dedans : une rangee par modulation (son point, son nom, son montant
//!   signe, UNI / BI, la retirer), sous elle une rangee par lien sur ce lien
//!   (le montant de la source qui module ce montant), puis RANGE : jusqu'ou
//!   toutes ensemble emmenent le bouton ; tirer une poignee met a l'echelle
//!   les montants qui poussent de ce cote. Chaque geste passe par les
//!   actions de toujours (`LinkDepth`, `LinkRemove`, `DmodDepth`,
//!   `DmodRemove`) et la polarite (`LinkPol`, `DmodPol`) : un pas
//!   d'annulation comme le reste.
//! - Une pastille portee sur un bouton module pose sous lui une puce par
//!   modulation (« Shape 1 · 35 % ») : lachee sur une puce, la source module
//!   CE montant (`Act::Drop(slot, Ctl::DmodDrop(..))`, une voie du Mod Mix) ;
//!   lachee sur le bouton, une modulation de plus, comme toujours.
//!
//! Les valeurs se disent dans les unites du parametre : CP Source par sa
//! propre loi ; un autre effet par le texte que le module demande a REAPER
//! ([`View::modpop_wants`]), un pourcentage en attendant.

use std::time::{Duration, Instant};

use cp_fxc::model::{PState, split_pkey};
use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};
use cp_ui::paint::{Corners, rline, rrect, rrect_c};
use cp_ui::{Icon, Tokens};

use crate::build::{B, Chip, F, Item, Look, Shade, Tone, label_of, link_center, span_reach};
use crate::{Act, Ctl, Data, Drag, R, View};

/// S'arreter sur un bouton module ouvre sa fenetre au bout de ce temps.
pub const DWELL: Duration = Duration::from_millis(450);
/// Une fenetre ouverte au survol se ferme ce temps apres que la souris l'a
/// quittee (la maquette : 280 ms).
pub const LINGER: Duration = Duration::from_millis(280);

/// La fenetre d'un bouton module.
#[derive(Clone, Debug, PartialEq)]
pub struct ModPop {
    /// Le bouton : la fenetre se pose contre lui.
    pub ctl: Ctl,
    /// Le parametre qu'il tient (cle du modele), relu a chaque image.
    pub key: String,
    /// Epinglee (un clic, un geste dedans) ; sinon ouverte au survol.
    pub pinned: bool,
    close_at: Option<Instant>,
    /// La carte posee a la derniere image.
    pub card: R,
    /// Base, valeur jouee, bas et haut de RANGE (normalises de REAPER) a la
    /// derniere image : ce que le module met en texte.
    vals: [f64; 4],
    /// Leurs textes, du module : (cle, valeurs, textes).
    texts: Option<(String, [f64; 4], [String; 4])>,
}

impl ModPop {
    fn new(ctl: Ctl, pinned: bool) -> ModPop {
        ModPop {
            ctl,
            key: String::new(),
            pinned,
            close_at: None,
            card: R::default(),
            vals: [0.0; 4],
            texts: None,
        }
    }
}

/// RANGE : la base, chaque modulation (profondeur jouee, neutre, couleur),
/// la portee la plus large quand des montants sont modules.
#[derive(Clone, Debug, PartialEq)]
pub struct RangeLook {
    pub base: f64,
    pub mods: Vec<(f64, f64, Color)>,
    pub ghost: Option<(f64, f64, Color)>,
}

impl RangeLook {
    /// Le bas et le haut de la portee de toutes les modulations.
    pub fn ends(&self) -> (f64, f64) {
        range_ends(self.base, self.mods.iter().map(|m| (m.0, m.1)))
    }
}

/// Ce qu'une modulation (profondeur signee, neutre de sa source) ajoute de
/// chaque cote de la base : (bas <= 0, haut >= 0).
pub fn reach(span: f64, ctr: f64) -> (f64, f64) {
    let (a, b) = (-ctr * span, (1.0 - ctr) * span);
    (a.min(b), a.max(b))
}

/// Le bas et le haut ou toutes les modulations emmenent la base, bornes.
pub fn range_ends(base: f64, mods: impl Iterator<Item = (f64, f64)>) -> (f64, f64) {
    let (mut n, mut p) = (0.0, 0.0);
    for (s, c) in mods {
        let (a, b) = reach(s, c);
        n += a;
        p += b;
    }
    ((base + n).clamp(0.0, 1.0), (base + p).clamp(0.0, 1.0))
}

/// Une poignee de RANGE tiree en `f` (0..1) : les montants qui poussent de
/// ce cote suivent, tous dans la meme proportion, pour que le bout tombe
/// sous la souris. Rend (rang, nouvelle profondeur), au centieme ; rien si
/// aucune modulation ne pousse de ce cote.
pub fn range_drag(base: f64, mods: &[(f64, f64)], hi: bool, f: f64) -> Vec<(usize, f64)> {
    let (mut n, mut p) = (0.0, 0.0);
    for &(s, c) in mods {
        let (a, b) = reach(s, c);
        n -= a;
        p += b;
    }
    let side = if hi { p } else { n };
    if side < 0.002 {
        return Vec::new();
    }
    let fac = if hi { f - base } else { base - f }.max(0.0) / side;
    mods.iter()
        .enumerate()
        .filter_map(|(i, &(s, c))| {
            let (a, b) = reach(s, c);
            let hit = if hi { b > 1e-9 } else { a < -1e-9 };
            hit.then(|| (i, ((s * fac).clamp(-1.0, 1.0) * 100.0).round() / 100.0))
        })
        .collect()
}

/// Le parametre (cle du modele) que tient un bouton.
pub(crate) fn key_of(v: &View, d: &Data, c: &Ctl) -> Option<String> {
    match c {
        Ctl::Knob(k) => Some(k.clone()),
        _ => {
            let first = crate::First::of(crate::shapes::shape_of(d, v.sel_slot));
            crate::internal_key(c, &d.guids, v.sel_slot, first)
        }
    }
}

/// Le parametre, s'il est mene par des sources.
fn led<'a>(d: &'a Data, key: &str) -> Option<&'a PState> {
    d.t.params.get(key).filter(|p| p.sel && !p.srcs.is_empty())
}

/// Le bouton pose dans l'image et visible (son centre dans sa zone qui
/// defile).
fn anchor(items: &[Item], c: &Ctl) -> Option<R> {
    let it = items
        .iter()
        .rev()
        .find(|i| &i.ctl == c && matches!(i.look, Look::Knob { .. }))?;
    if let Some(z) = it.clip {
        let zone = items.iter().find(|i| i.look == Look::Clip(z))?.r;
        if !zone.has(it.r.cx(), it.r.cy()) {
            return None;
        }
    }
    Some(it.r)
}

/// Le nom d'un parametre et celui de son effet ; sans rangee qui le nomme,
/// le nom de son bouton et celui de son panneau.
fn names(d: &Data, items: &[Item], c: &Ctl, key: &str) -> (String, String) {
    if let Some(n) = d.named_rows().find_map(|f| {
        f.params
            .iter()
            .find(|p| p.key == key)
            .map(|p| (p.name.clone(), f.name.clone()))
    }) {
        return n;
    }
    let label = items.iter().rev().find_map(|i| match &i.look {
        Look::Knob { label, .. } if &i.ctl == c && !label.is_empty() => Some(label.clone()),
        _ => None,
    });
    let group = match c {
        Ctl::Js(crate::panels::SRC, _) => "Source",
        Ctl::Js(crate::panels::SEQ, _) => "Sequencer",
        Ctl::Macro(_) => "Macros",
        Ctl::ShapeKnob(_) => "Shape",
        _ => "",
    };
    (
        label.unwrap_or_else(|| "Parameter".into()),
        group.to_string(),
    )
}

/// La valeur jouee (normalisee) : celle que le module a lue pour un effet ;
/// sinon la base et ce que chaque source y ajoute a l'instant (son montant
/// module compris).
fn live_of(d: &Data, ctl: &Ctl, key: &str, ps: &PState) -> f64 {
    if let Ctl::Knob(_) = ctl {
        if let Some(p) =
            d.fx.iter()
                .flat_map(|f| f.params.iter())
                .find(|p| p.key == key)
        {
            return p.live;
        }
    }
    let mut sum = 0.0;
    for (i, s) in ps.srcs.iter().enumerate() {
        if s.off {
            continue;
        }
        if let Some(sv) = d.src.get(&s.slot) {
            let (_, _, now) = span_reach(d, ps, i);
            sum += now * (sv - link_center(d, s.slot, s.pol));
        }
    }
    (ps.base + sum).clamp(0.0, 1.0)
}

/// RANGE d'un parametre.
fn range_of(d: &Data, th: &cp_ui::Theme, ps: &PState) -> RangeLook {
    let g = d.t.pad.gesture_range;
    let mods: Vec<(f64, f64, Color)> = ps
        .srcs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            (
                ps.span_eff(i, g),
                link_center(d, s.slot, s.pol),
                crate::build::src_color(th, s.slot),
            )
        })
        .collect();
    // La portee la plus large : chaque montant module a son bout le plus
    // loin de chaque cote.
    let ghost = ps
        .srcs
        .iter()
        .flat_map(|s| s.dmods.iter())
        .find(|m| !m.off)
        .map(|m| {
            let (mut n, mut p) = (0.0, 0.0);
            for (i, s) in ps.srcs.iter().enumerate() {
                let c = mods[i].1;
                let (a, b) = if s.off {
                    (0.0, 0.0)
                } else if s.dmods.iter().any(|m| !m.off) {
                    let (lo, hi, _) = span_reach(d, ps, i);
                    let (p0, q0) = reach(lo, c);
                    let (p1, q1) = reach(hi, c);
                    (p0.min(p1), q0.max(q1))
                } else {
                    reach(mods[i].0, c)
                };
                n += a;
                p += b;
            }
            (
                (ps.base + n).clamp(0.0, 1.0),
                (ps.base + p).clamp(0.0, 1.0),
                crate::build::src_color(th, m.slot),
            )
        });
    RangeLook {
        base: ps.base,
        mods,
        ghost,
    }
}

/// « +35 % ».
fn signed_pct(a: f64) -> String {
    let p = (a * 100.0).round() as i64;
    if p > 0 {
        format!("+{p} %")
    } else {
        format!("{p} %")
    }
}

/// UNI / BI : la polarite que le lien joue.
fn pol_label(d: &Data, slot: i32, pol: Option<cp_fxc::slots::Pol>) -> &'static str {
    if link_center(d, slot, pol) < 0.25 {
        "UNI"
    } else {
        "BI"
    }
}

fn pol_tip(uni: bool) -> &'static str {
    if uni {
        "UNI: on one side of the base · click: BI"
    } else {
        "BI: on both sides of the base · click: UNI"
    }
}

impl View {
    /// La fenetre du bouton module ouverte.
    pub fn mod_pop(&self) -> Option<&ModPop> {
        self.modpop.as_ref()
    }

    /// Ferme la fenetre (la piste a change).
    pub fn close_mod_pop(&mut self) {
        if self.modpop.take().is_some() {
            self.mark();
        }
    }

    /// Ce bouton porte-t-il des anneaux de modulation (allume) ?
    pub(crate) fn ringed(&self, c: &Ctl) -> bool {
        *c != Ctl::None && self.items().iter().rev().any(|i| {
            &i.ctl == c
                && matches!(&i.look, Look::Knob { rings, enabled: true, .. } if !rings.is_empty())
        })
    }

    /// Un bouton presse (avant tout geste) : la fenetre garde ce qu'elle
    /// etait (pour le double-clic) ; un appui dans sa carte l'epingle, un
    /// appui ailleurs que sur son bouton la ferme (l'appui continue son
    /// chemin).
    pub(crate) fn modpop_press(&mut self, c: &Ctl, x: f32, y: f32, dbl: bool) {
        self.dwell = None;
        if !dbl {
            self.pop_undo = Some((c.clone(), self.modpop.clone()));
        }
        let Some(mp) = self.modpop.as_mut() else {
            return;
        };
        if mp.card.has(x, y) {
            mp.pinned = true;
            mp.close_at = None;
        } else if *c != mp.ctl {
            self.modpop = None;
            self.mark();
        }
    }

    /// Le double-clic sur un bouton : la fenetre redevient ce qu'elle etait
    /// avant son premier clic.
    pub(crate) fn modpop_reset(&mut self, c: &Ctl) {
        if let Some((u, prev)) = self.pop_undo.take() {
            if &u == c && self.modpop != prev {
                self.modpop = prev;
                self.mark();
            }
        }
    }

    /// Un clic (sans glisser) sur un bouton : sa fenetre s'ouvre epinglee, ou
    /// se ferme si elle l'etait. Un bouton sans modulation n'en a pas.
    pub(crate) fn modpop_click(&mut self, c: &Ctl) {
        if !self.ringed(c) {
            return;
        }
        let same = self.modpop.as_ref().is_some_and(|m| &m.ctl == c);
        if same && self.modpop.as_ref().is_some_and(|m| m.pinned) {
            self.modpop = None;
        } else if same {
            if let Some(m) = self.modpop.as_mut() {
                m.pinned = true;
                m.close_at = None;
            }
        } else {
            self.modpop = Some(ModPop::new(c.clone(), true));
        }
        self.mark();
    }

    /// La souris passe sur un autre controle (sans geste) : un bouton module
    /// commence a compter son arret.
    pub(crate) fn modpop_hover(&mut self) {
        self.dwell = self
            .ringed(&self.hover)
            .then(|| (self.hover.clone(), Instant::now()));
    }

    /// Le temps passe (le battement du module) : une fenetre de passage se
    /// ferme quand la souris l'a quittee depuis [`LINGER`] ; un arret de
    /// [`DWELL`] sur un bouton module ouvre la sienne. Rien pendant un geste,
    /// un menu, le grand editeur, le mode Map.
    pub fn tick(&mut self, now: Instant) {
        let busy =
            self.drag.is_some() || self.carry.is_some() || self.pop.is_some() || self.big.is_open();
        // Le mode Map lie d'un clic : rien ne s'ouvre au survol.
        let quiet = busy || self.map;
        let (mx, my) = self.mouse;
        if let Some(mp) = self.modpop.as_mut() {
            if !mp.pinned {
                let inside = self.hover == mp.ctl || mp.card.has(mx, my);
                if inside || busy {
                    mp.close_at = None;
                } else {
                    match mp.close_at {
                        None => mp.close_at = Some(now + LINGER),
                        Some(t) if now >= t => {
                            self.modpop = None;
                            self.mark();
                        }
                        _ => {}
                    }
                }
            }
        }
        if quiet {
            return;
        }
        let Some((c, t0)) = &self.dwell else {
            return;
        };
        if now.saturating_duration_since(*t0) < DWELL || self.hover != *c {
            return;
        }
        let open = match &self.modpop {
            None => true,
            Some(mp) => !mp.pinned && mp.ctl != *c,
        };
        if let Some((c, _)) = self.dwell.take() {
            if open {
                self.modpop = Some(ModPop::new(c, false));
                self.mark();
            }
        }
    }

    /// Avant de construire l'image : le parametre du bouton de la fenetre.
    pub(crate) fn modpop_prepare(&mut self, d: &Data) {
        let Some(c) = self.modpop.as_ref().map(|m| m.ctl.clone()) else {
            return;
        };
        let key = key_of(self, d, &c).unwrap_or_default();
        if let Some(mp) = self.modpop.as_mut() {
            if mp.key != key {
                mp.key = key;
                mp.texts = None;
            }
        }
    }

    /// Apres : la fenetre que l'image n'a pas posee (le bouton a disparu,
    /// ses modulations aussi) se ferme ; sa carte et ses valeurs se gardent.
    /// Ce que dit la pastille portee.
    pub(crate) fn modpop_after(&mut self, d: &Data, th: &cp_ui::Theme) {
        if self.carry.is_none() {
            self.tray = None;
            self.carry_hint.clear();
        } else {
            self.carry_hint = self.hint_of(d);
        }
        let Some(mp) = self.modpop.as_ref() else {
            return;
        };
        let card = self.items().iter().find_map(|i| match i.look {
            Look::ModCard { tray: false, .. } => Some(i.r),
            _ => None,
        });
        let vals = led(d, &mp.key).map(|ps| {
            let (lo, hi) = range_of(d, th, ps).ends();
            [ps.base, live_of(d, &mp.ctl, &mp.key, ps), lo, hi]
        });
        match (card, vals) {
            (Some(r), Some(v)) => {
                if let Some(mp) = self.modpop.as_mut() {
                    mp.card = r;
                    mp.vals = v;
                }
            }
            // Pendant qu'on porte une pastille, la fenetre attend.
            _ if self.carry.is_some() => {}
            _ => {
                self.modpop = None;
                self.mark();
            }
        }
    }

    /// Le parametre de la fenetre et ses valeurs a mettre en texte, s'il
    /// les faut (le module les demande a REAPER, dans les unites de
    /// l'effet).
    pub fn modpop_wants(&self) -> Option<(&str, [f64; 4])> {
        let mp = self.modpop.as_ref()?;
        if mp.key.is_empty() || mp.card.w <= 0.0 {
            return None;
        }
        let fresh = mp.texts.as_ref().is_some_and(|(k, v, _)| {
            *k == mp.key && v.iter().zip(&mp.vals).all(|(a, b)| (a - b).abs() < 1e-4)
        });
        (!fresh).then_some((mp.key.as_str(), mp.vals))
    }

    /// Les textes de ces valeurs (base, valeur jouee, bas, haut).
    pub fn set_modpop_texts(&mut self, key: &str, vals: [f64; 4], texts: [String; 4]) {
        if let Some(mp) = self.modpop.as_mut() {
            if mp.key == key {
                let changed = mp.texts.as_ref().is_none_or(|t| t.2 != texts);
                mp.texts = Some((key.to_string(), vals, texts));
                if changed {
                    self.mark();
                }
            }
        }
    }

    /// Pendant qu'on porte une pastille : le bouton module sous elle garde
    /// ses puces, tant que la souris est sur lui ou sur elles.
    pub(crate) fn tray_follow(&mut self) {
        self.tray = match &self.hover {
            Ctl::ModTray | Ctl::DmodDrop(..) => self.tray.take(),
            c if self.ringed(c) => Some(c.clone()),
            _ => None,
        };
    }

    /// Le rang de la modulation dont la puce est visee, sur ce bouton.
    pub(crate) fn tray_hot(&self, c: &Ctl) -> Option<usize> {
        if self.carry.is_none() || self.tray.as_ref() != Some(c) {
            return None;
        }
        match &self.hover {
            Ctl::DmodDrop(_, i) => Some(*i),
            _ => None,
        }
    }

    /// Ce qu'un lacher vise : une puce d'un bouton module, la poignee d'un
    /// cable de PATCH (la profondeur de ce lien), le plateau (rien).
    pub(crate) fn drop_ctl(&self, c: Ctl) -> Option<Ctl> {
        match c {
            Ctl::None | Ctl::ModTray | Ctl::ModPopBody => None,
            // Une case de la queue d'un device : son parametre.
            Ctl::FxSet(k, _) => Some(Ctl::Knob(k)),
            // L'affichage d'un oscillateur : son grand reglage.
            Ctl::OscArea(l) => self.osc_main(l as usize),
            Ctl::PatchHandle(id) => match self.patch.graph.cable(&id).map(|cb| &cb.kind) {
                Some(crate::patch::CKind::Mod { key, index, .. }) => {
                    Some(Ctl::DmodDrop(key.clone(), *index))
                }
                _ => Some(Ctl::PatchHandle(id)),
            },
            c => Some(c),
        }
    }

    /// La pastille portee se pose sur `c`. Prise dans le grand editeur et
    /// posee a cote de tout : il revient.
    pub(crate) fn drop_carried(&mut self, slot: i32, c: Ctl) -> Option<Act> {
        self.carry = None;
        self.tray = None;
        self.mark();
        let c = self.drop_ctl(c);
        let takes = c.as_ref().is_some_and(|c| match c {
            Ctl::Knob(_) | Ctl::Src(_) | Ctl::Sel(_) | Ctl::Pill(_) | Ctl::DmodDrop(..) => true,
            c => self.linkable(c) && !crate::self_source(c, slot, self.sel_slot),
        });
        if takes {
            self.big.away = 0;
        } else {
            self.big_back();
        }
        c.map(|c| Act::Drop(slot, c))
    }

    /// Ce que dit la pastille portee : la modulation dont elle module le
    /// montant (« Shape 1 amount »), le bouton qu'elle module (« + Cutoff »).
    fn hint_of(&self, d: &Data) -> String {
        match &self.hover {
            Ctl::DmodDrop(k, i) => {
                d.t.params
                    .get(k)
                    .and_then(|p| p.srcs.get(*i))
                    .map(|s| format!("{} amount", label_of(d, s.slot)))
                    .unwrap_or_default()
            }
            c if self.linkable(c) => match key_of(self, d, c) {
                Some(k) => format!("+ {}", names(d, self.items(), c, &k).0),
                None => String::new(),
            },
            _ => String::new(),
        }
    }

    /// Un appui sur un montant ou sur RANGE ; `None` : ce n'en est pas un.
    pub(crate) fn modpop_down(
        &mut self,
        c: &Ctl,
        r: R,
        x: f32,
        dbl: bool,
        shift: bool,
    ) -> Option<Option<Act>> {
        // L'element presse (sa place) : un meme controle peut etre pose deux
        // fois (le montant d'un lien, ici et dans le panneau de sa source).
        let look = self
            .items()
            .iter()
            .rev()
            .find(|i| &i.ctl == c && i.r == r)
            .map(|i| i.look.clone())?;
        match (&look, c) {
            (Look::Amount { v, enabled, .. }, _) => {
                if !*enabled {
                    return Some(None);
                }
                if dbl {
                    return Some(Some(Act::Reset(c.clone())));
                }
                let v0 = *v;
                self.drag = Some(Drag::Amount {
                    ctl: c.clone(),
                    r,
                    fine: shift.then_some((x, v0)),
                });
                if shift {
                    return Some(None);
                }
                Some(Some(Act::Value(c.clone(), amount_at(r, x))))
            }
            (Look::ModRange(rl), Ctl::ModRange(key)) => {
                let (lo, hi) = rl.ends();
                let f = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
                let spans = rl.mods.iter().map(|m| (m.0, m.1)).collect();
                self.drag = Some(Drag::ModRange {
                    key: key.clone(),
                    r,
                    hi: (f - hi).abs() <= (f - lo).abs(),
                    base: rl.base,
                    spans,
                    x0: x,
                    moved: false,
                });
                Some(None)
            }
            _ => None,
        }
    }

    /// Un montant ou une poignee de RANGE tire.
    pub(crate) fn modpop_drag(&mut self, x: f32, shift: bool) -> Option<Option<Act>> {
        match self.drag.clone()? {
            Drag::Amount { ctl, r, fine } => {
                let a = match (fine, shift) {
                    // Shift : dix fois plus fin, depuis la ou il etait.
                    (Some((x0, v0)), true) => {
                        let a = (v0 + ((x - x0) / r.w.max(1.0)) as f64 * 0.2).clamp(-1.0, 1.0);
                        (a + 1.0) / 2.0
                    }
                    (None, true) => {
                        let v = amount_at(r, x) * 2.0 - 1.0;
                        self.drag = Some(Drag::Amount {
                            ctl,
                            r,
                            fine: Some((x, v)),
                        });
                        return Some(None);
                    }
                    _ => {
                        if fine.is_some() {
                            self.drag = Some(Drag::Amount {
                                ctl: ctl.clone(),
                                r,
                                fine: None,
                            });
                        }
                        amount_at(r, x)
                    }
                };
                self.mark();
                Some(Some(Act::Value(ctl, a)))
            }
            Drag::ModRange {
                key,
                r,
                hi,
                base,
                spans,
                x0,
                moved,
            } => {
                if !moved && (x - x0).abs() < 2.0 {
                    return Some(None);
                }
                let f = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
                let out = range_drag(base, &spans, hi, f);
                self.drag = Some(Drag::ModRange {
                    key: key.clone(),
                    r,
                    hi,
                    base,
                    spans,
                    x0,
                    moved: true,
                });
                self.mark();
                let mut acts = out
                    .into_iter()
                    .map(|(i, s)| Act::Value(Ctl::LinkDepth(key.clone(), i), (s + 1.0) / 2.0));
                let first = acts.next();
                self.pending.extend(acts);
                Some(first)
            }
            _ => None,
        }
    }

    /// La fin d'un geste du popover.
    pub(crate) fn modpop_up(&mut self, d: &Drag) -> Option<Option<Act>> {
        match d {
            Drag::Amount { ctl, .. } => Some(Some(Act::End(ctl.clone()))),
            Drag::ModRange { key, moved, .. } => {
                Some(moved.then(|| Act::End(Ctl::ModRange(key.clone()))))
            }
            _ => None,
        }
    }
}

/// Le montant (0..1, le milieu : zero) sous l'abscisse, au centieme.
fn amount_at(r: R, x: f32) -> f64 {
    let a = (((x - r.x) / r.w.max(1.0)) as f64 * 2.0 - 1.0).clamp(-1.0, 1.0);
    ((a * 100.0).round() / 100.0 + 1.0) / 2.0
}

// ---------------------------------------------------------------------------
// L'image
// ---------------------------------------------------------------------------

/// Pose la fenetre du bouton module, ou les puces du bouton sous la
/// pastille portee : par-dessus tout (avant la bulle et le message).
pub(crate) fn overlay(b: &mut B, v: &View, d: &Data, w: f32, h: f32) {
    let (clip, dy) = (b.clip.take(), std::mem::take(&mut b.dy));
    if v.carry.is_some() {
        if let Some(c) = &v.tray {
            tray(b, v, d, c, w);
        }
    } else if let Some(mp) = &v.modpop {
        popover(b, v, d, mp, w, h);
    }
    b.clip = clip;
    b.dy = dy;
}

/// Le texte de la valeur `k` (0 base, 1 jouee, 2 bas, 3 haut) qui vaut `x`.
fn val_text(d: &Data, mp: &ModPop, k: usize, x: f64) -> String {
    // CP Source : sa propre loi, exacte.
    if let (Some((g, p)), Some(src)) = (split_pkey(&mp.key), d.guids.source.as_deref()) {
        if g == src {
            let def;
            let j = match d.source {
                Some(j) => j,
                None => {
                    def = crate::source::defaults();
                    &def
                }
            };
            return crate::source::val_at(j, p, x);
        }
    }
    if let Some((key, _, texts)) = &mp.texts {
        if *key == mp.key && !texts[k].is_empty() {
            return texts[k].clone();
        }
    }
    format!("{:.0} %", x * 100.0)
}

/// Les mesures du popover (la maquette, a l'echelle).
struct Geo {
    pw: f32,
    head: f32,
    rh: f32,
    rg: f32,
    name: f32,
    val: f32,
    chip: f32,
    x: f32,
    gap: f32,
}

impl Geo {
    fn of(tk: &Tokens) -> Geo {
        Geo {
            pw: tk.s(312.0),
            head: tk.s(30.0),
            rh: tk.s(26.0),
            rg: tk.s(2.0),
            name: tk.s(78.0),
            val: tk.s(40.0),
            chip: tk.s(36.0),
            x: tk.s(18.0),
            gap: tk.s(6.0),
        }
    }
}

fn popover(b: &mut B, v: &View, d: &Data, mp: &ModPop, w: f32, h: f32) {
    let Some(kr) = anchor(&b.items, &mp.ctl) else {
        return;
    };
    let Some(ps) = led(d, &mp.key) else {
        return;
    };
    let th = b.th;
    let tk = b.tk;
    let c = tk.c;
    let ge = Geo::of(&tk);
    let g = d.t.pad.gesture_range;
    let n: usize = ps.srcs.iter().map(|s| 1 + s.dmods.len()).sum();
    let body = tk.s(12.0) + ge.rh * n as f32 + ge.rg * n.saturating_sub(1) as f32;
    let foot = 1.0 + tk.s(6.0) + tk.s(24.0) + tk.s(2.0) + tk.s(14.0) + tk.s(8.0);
    let ph = (2.0 + ge.head + body + foot).round();
    // Sous le bouton, son bec vers lui ; sans la place, au-dessus.
    let (gap, m) = (tk.s(8.0), tk.s(4.0));
    let below = kr.bottom() + gap;
    let up = !(below + ph > h - m && kr.y - gap - ph >= m);
    let top = if up { below } else { kr.y - gap - ph };
    let left = (kr.cx() - tk.s(48.0)).clamp(m, (w - ge.pw - m).max(m));
    let card = R::new(left.round(), top.round(), ge.pw, ph);
    let caret = (kr.cx() - card.x).clamp(tk.s(14.0), ge.pw - tk.s(14.0));
    let sh = tk.s(12.0);
    b.push(
        R::new(
            card.x - sh,
            card.y - sh,
            card.w + 2.0 * sh,
            card.h + 2.0 * sh,
        ),
        Ctl::None,
        Look::PopShadow { card },
        "",
    );
    b.push(
        card,
        Ctl::ModPopBody,
        Look::ModCard {
            head: ge.head,
            caret,
            up,
            tray: false,
        },
        "",
    );
    // La tete : le nom, son effet ; BASE, LIVE ; fermer.
    let (name, group) = names(d, &b.items, &mp.ctl, &mp.key);
    let rl = range_of(d, th, ps);
    let (lo, hi) = rl.ends();
    let live = live_of(d, &mp.ctl, &mp.key, ps);
    let hy = card.y + 1.0;
    let cb = tk.s(20.0);
    let cr = R::new(
        card.right() - 1.0 - tk.s(4.0) - cb,
        hy + ((ge.head - cb) / 2.0).round(),
        cb,
        cb,
    );
    b.button_ex(
        cr,
        Ctl::ModPopClose,
        "",
        Some(Icon::X),
        false,
        true,
        Tone::Quiet,
        "Close (Esc)",
    );
    let mut x = cr.x - ge.gap;
    let mut right = |b: &mut B, s: &str, f: F, col: Color, tip: &str, after: f32| {
        let tw = (tk.text_w(f, s) + 2.0).ceil();
        x -= tw;
        b.push(
            R::new(x, hy, tw, ge.head - 1.0),
            Ctl::None,
            Look::Text {
                s: s.to_string(),
                font: f,
                color: col,
                align: Align::Left,
            },
            tip,
        );
        x -= after;
    };
    right(b, &val_text(d, mp, 1, live), F::Label, c.value, "", ge.gap);
    right(b, "LIVE", F::CapsSm, c.dim, "", ge.gap + tk.s(4.0));
    right(
        b,
        &val_text(d, mp, 0, ps.base),
        F::Label,
        c.bright,
        "",
        ge.gap,
    );
    right(b, "BASE", F::CapsSm, c.dim, "", ge.gap);
    let x0 = card.x + tk.s(10.0);
    let room = (x - x0).max(0.0);
    let up_name = name.to_uppercase();
    let nw = (tk.text_w(F::Caps, &up_name) + 2.0).ceil().min(room);
    b.text(
        R::new(x0, hy, nw, ge.head - 1.0),
        &up_name,
        F::Caps,
        c.bright,
        Align::Left,
    );
    let gx = x0 + nw + ge.gap;
    if x - gx > tk.s(16.0) && !group.is_empty() {
        b.text(
            R::new(gx, hy, x - gx, ge.head - 1.0),
            &group,
            F::Label,
            c.dim,
            Align::Left,
        );
    }
    // Les modulations, et sous chacune ce qui module son montant.
    let ix = card.x + 1.0 + tk.s(8.0);
    let iw = ge.pw - 2.0 - tk.s(16.0);
    let sw = (iw - ge.name - ge.val - ge.chip - ge.x - 4.0 * ge.gap).max(tk.s(20.0));
    let sx = ix + ge.name + ge.gap;
    let vx = sx + sw + ge.gap;
    let chx = vx + ge.val + ge.gap;
    let xx = chx + ge.chip + ge.gap;
    let ds = tk.s(7.0);
    let mut y = hy + ge.head + tk.s(6.0);
    let tail = |b: &mut B, y: f32, txt: &str, pol: (Ctl, &str, &str), rm: (Ctl, &str)| {
        b.text(
            R::new(vx, y, ge.val, ge.rh),
            txt,
            F::Label,
            c.dim,
            Align::Right,
        );
        let chh = tk.h.md;
        b.chip_k(
            R::new(chx, y + ((ge.rh - chh) / 2.0).round(), ge.chip, chh),
            pol.0,
            pol.1,
            false,
            true,
            Chip::Caps,
            pol.2,
        );
        let xs = tk.h.xs;
        b.button_ex(
            R::new(xx, y + ((ge.rh - xs) / 2.0).round(), xs, xs),
            rm.0,
            "",
            Some(Icon::X),
            false,
            true,
            Tone::Quiet,
            rm.1,
        );
    };
    let slider_h = tk.s(16.0);
    for (i, s) in ps.srcs.iter().enumerate() {
        let col = crate::build::src_color(th, s.slot);
        let src = label_of(d, s.slot);
        b.push(
            R::new(ix, y + ((ge.rh - ds) / 2.0).round(), ds, ds),
            Ctl::None,
            Look::Dot {
                color: col,
                hollow: s.off,
            },
            "",
        );
        let nx = ix + ds + ge.gap;
        b.text(
            R::new(nx, y, ge.name - ds - ge.gap, ge.rh),
            &src,
            F::Label,
            c.bright,
            Align::Left,
        );
        let span = ps.span(i, g);
        b.push(
            R::new(sx, y + ((ge.rh - slider_h) / 2.0).round(), sw, slider_h),
            Ctl::LinkDepth(mp.key.clone(), i),
            Look::Amount {
                v: span,
                color: col,
                enabled: !s.off,
            },
            "Amount: click or drag (zero in the middle) · Shift: fine · double-click: zero",
        );
        let pl = pol_label(d, s.slot, s.pol);
        tail(
            b,
            y,
            &signed_pct(span),
            (Ctl::LinkPol(mp.key.clone(), i), pl, pol_tip(pl == "UNI")),
            (Ctl::LinkRemove(mp.key.clone(), i), "Remove this modulation"),
        );
        y += ge.rh + ge.rg;
        for (j, dm) in s.dmods.iter().enumerate() {
            let dc = crate::build::src_color(th, dm.slot);
            let dn = label_of(d, dm.slot);
            let ew = tk.s(10.0);
            b.push(
                R::new(ix, y + ((ge.rh - tk.s(14.0)) / 2.0).round(), ew, tk.s(14.0)),
                Ctl::None,
                Look::Elbow { arrow: false },
                "",
            );
            let dx = ix + ew + tk.s(5.0);
            b.push(
                R::new(dx, y + ((ge.rh - ds) / 2.0).round(), ds, ds),
                Ctl::None,
                Look::Dot {
                    color: dc,
                    hollow: dm.off,
                },
                "",
            );
            let nx = dx + ds + tk.s(5.0);
            b.text(
                R::new(nx, y, (ix + ge.name - nx).max(0.0), ge.rh),
                &dn,
                F::Label,
                c.bright,
                Align::Left,
            );
            // « → amount », puis son curseur.
            let aw = tk.s(9.0);
            b.push(
                R::new(sx, y + ((ge.rh - aw) / 2.0).round(), aw, aw),
                Ctl::None,
                Look::Elbow { arrow: true },
                "",
            );
            let tx = sx + aw + tk.s(4.0);
            let tw = (tk.text_w(F::Small, "amount") + 2.0).ceil();
            b.push(
                R::new(tx, y, tw, ge.rh),
                Ctl::None,
                Look::Text {
                    s: "amount".into(),
                    font: F::Small,
                    color: c.dim,
                    align: Align::Left,
                },
                "",
            );
            let kx = tx + tw + tk.s(4.0);
            b.push(
                R::new(
                    kx,
                    y + ((ge.rh - slider_h) / 2.0).round(),
                    (sx + sw - kx).max(tk.s(12.0)),
                    slider_h,
                ),
                Ctl::DmodDepth(mp.key.clone(), i, j),
                Look::Amount {
                    v: dm.depth,
                    color: dc,
                    enabled: !dm.off && !s.off,
                },
                &format!("How much {dn} moves the amount of {src}: drag · double-click: zero"),
            );
            let pl = pol_label(d, dm.slot, dm.pol);
            tail(
                b,
                y,
                &signed_pct(dm.depth),
                (Ctl::DmodPol(mp.key.clone(), i, j), pl, pol_tip(pl == "UNI")),
                (
                    Ctl::DmodRemove(mp.key.clone(), i, j),
                    "Remove: the amount is fixed again",
                ),
            );
            y += ge.rh + ge.rg;
        }
    }
    // RANGE.
    y += tk.s(6.0) - ge.rg;
    b.panel(R::new(card.x + 1.0, y, ge.pw - 2.0, 1.0), Shade::Rule);
    y += 1.0 + tk.s(6.0);
    let bh = tk.s(24.0);
    b.push(
        R::new(ix, y, tk.s(44.0), bh),
        Ctl::None,
        Look::Text {
            s: "RANGE".into(),
            font: F::Band,
            color: c.dim,
            align: Align::Left,
        },
        "RANGE: how far the modulations take the knob; drag a handle to set the amounts on that side",
    );
    let bx = ix + tk.s(50.0);
    let bw = ix + iw - bx;
    b.push(
        R::new(bx, y, bw, bh),
        Ctl::ModRange(mp.key.clone()),
        Look::ModRange(Box::new(rl)),
        "Drag a handle: the amounts on that side follow, in proportion",
    );
    y += bh + tk.s(2.0);
    let lw = tk.s(80.0);
    for (k, at) in [(2usize, lo), (3, hi)] {
        let cx = bx + bw * at.clamp(0.1, 0.9) as f32;
        b.text(
            R::new(cx - lw / 2.0, y, lw, tk.s(14.0)),
            &val_text(d, mp, k, at),
            F::Label,
            c.text,
            Align::Center,
        );
    }
    let _ = v;
}

/// Les puces du bouton module sous la pastille portee, posees sous lui.
fn tray(b: &mut B, v: &View, d: &Data, knob: &Ctl, w: f32) {
    let Some(kr) = anchor(&b.items, knob) else {
        return;
    };
    let Some(key) = key_of(v, d, knob) else {
        return;
    };
    let Some(ps) = led(d, &key) else {
        return;
    };
    let tk = b.tk;
    let g = d.t.pad.gesture_range;
    let n = ps.srcs.len();
    let (cw, chh, gap, pad) = (tk.s(104.0), tk.h.md, tk.s(4.0), tk.s(4.0));
    let tw = 2.0 + 2.0 * pad + cw * n as f32 + gap * n.saturating_sub(1) as f32;
    let th_ = 2.0 + 2.0 * pad + chh;
    let m = tk.s(4.0);
    let top = (kr.bottom() + tk.s(8.0)).round();
    let left = (kr.cx() - tw / 2.0).clamp(m, (w - tw - m).max(m)).round();
    let card = R::new(left, top, tw, th_);
    // Le pont : du bas du bouton a la carte (la souris y passe sans perdre
    // les puces).
    b.push(
        R::new(kr.x, kr.bottom() - 1.0, kr.w, top - kr.bottom() + 2.0),
        Ctl::ModTray,
        Look::Panel(Shade::Nothing),
        "",
    );
    let sh = tk.s(10.0);
    b.push(
        R::new(
            card.x - sh,
            card.y - sh,
            card.w + 2.0 * sh,
            card.h + 2.0 * sh,
        ),
        Ctl::None,
        Look::PopShadow { card },
        "",
    );
    b.push(
        card,
        Ctl::ModTray,
        Look::ModCard {
            head: 0.0,
            caret: (kr.cx() - card.x).clamp(tk.s(12.0), tw - tk.s(12.0)),
            up: true,
            tray: true,
        },
        "",
    );
    let slot = v.carry.map_or(0, |c| c.0);
    let who = label_of(d, slot);
    for (i, s) in ps.srcs.iter().enumerate() {
        let name = label_of(d, s.slot);
        b.push(
            R::new(
                card.x + 1.0 + pad + (cw + gap) * i as f32,
                card.y + 1.0 + pad,
                cw,
                chh,
            ),
            Ctl::DmodDrop(key.clone(), i),
            Look::DropChip {
                label: format!("{name} · {:.0} %", ps.span(i, g).abs() * 100.0),
                color: crate::build::src_color(b.th, s.slot),
            },
            &format!("Drop here: {who} modulates the amount of {name}"),
        );
    }
}

// ---------------------------------------------------------------------------
// Le dessin
// ---------------------------------------------------------------------------

/// L'ombre d'un popover (celle des menus : des anneaux de plus en plus
/// pales).
pub(crate) fn draw_shadow(cv: &mut Canvas<'_>, tk: &Tokens, r: R) {
    let rad = tk.r.panel;
    for (k, a) in [(1.0, 60u8), (2.0, 36), (4.0, 20), (7.0, 10)] {
        let d = tk.s(k);
        rline(
            cv,
            r.x - d,
            r.y - d + tk.s(k * 0.6),
            r.w + 2.0 * d,
            r.h + 2.0 * d,
            rad + d,
            tk.s(1.0).max(1.0) + d * 0.5,
            Color {
                r: 0,
                g: 0,
                b: 0,
                a,
            },
        );
    }
}

/// La carte : le fond (un popover, ou le creux du plateau), son bord, la
/// bande de titre, le bec tourne vers le bouton.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_card(
    cv: &mut Canvas<'_>,
    tk: &Tokens,
    r: R,
    head: f32,
    caret: f32,
    up: bool,
    tray: bool,
) {
    let c = &tk.c;
    let rr = tk.r.panel;
    let bg = if tray { c.field } else { c.panel };
    rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
    if head > 0.0 {
        rrect_c(
            cv,
            r.x + 1.0,
            r.y + 1.0,
            r.w - 2.0,
            head,
            rr - 1.0,
            Corners::TOP,
            c.bar,
        );
        cv.fill_rect(r.x + 1.0, r.y + 1.0 + head - 1.0, r.w - 2.0, 1.0, c.seam);
    }
    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
    // Le bec : un triangle de 6 px sur le bord, ses deux cotes bordes.
    let k = tk.s(6.0);
    let cx = (r.x + caret).round() + 0.5;
    let (base, tip, fill) = if up {
        (
            r.y + 0.5,
            r.y + 0.5 - k,
            if head > 0.0 { c.bar } else { bg },
        )
    } else {
        (r.bottom() - 0.5, r.bottom() - 0.5 + k, bg)
    };
    let mut p = Path::new();
    p.move_to(cx - k - 0.5, base);
    p.line_to(cx, tip);
    p.line_to(cx + k + 0.5, base);
    p.close();
    cv.fill_path(&p, fill);
    cv.line(cx - k, base, cx, tip, 1.0, c.seam);
    cv.line(cx, tip, cx + k, base, 1.0, c.seam);
}

/// Un montant signe (la maquette) : la piste de 6 px, le remplissage depuis
/// le milieu, le trait du milieu, le pouce.
pub(crate) fn draw_amount(cv: &mut Canvas<'_>, tk: &Tokens, r: R, v: f64, col: Color, on: bool) {
    let c = &tk.c;
    let th = tk.s(6.0);
    let ty = (r.cy() - th / 2.0).round();
    rrect(cv, r.x, ty, r.w, th, tk.r.chip, c.field);
    let a = v.clamp(-1.0, 1.0) as f32;
    let mid = r.x + r.w * 0.5;
    let at = r.x + r.w * (0.5 + a * 0.5);
    let (x0, x1) = (mid.min(at), mid.max(at));
    if x1 - x0 >= 1.0 {
        rrect(
            cv,
            x0,
            ty,
            x1 - x0,
            th,
            tk.r.chip,
            if on { col } else { c.disabled },
        );
    }
    cv.fill_rect(mid.round(), r.cy() - tk.s(6.0), 1.0, tk.s(12.0), c.tick);
    let (pw, ph) = (tk.s(6.0), tk.s(14.0));
    rrect(
        cv,
        (at - pw / 2.0).round(),
        (r.cy() - ph / 2.0).round(),
        pw,
        ph,
        tk.r.cell,
        if on { c.text_hi } else { c.disabled },
    );
}

/// Le coude d'un lien sur un lien (un L), ou la fleche de son montant.
pub(crate) fn draw_elbow(cv: &mut Canvas<'_>, tk: &Tokens, r: R, arrow: bool) {
    let c = &tk.c;
    let w = tk.stroke(1.2).max(1.0);
    if arrow {
        let u = r.w / 12.0;
        let (x, y) = (r.x, r.y);
        cv.line(x + 1.5 * u, y + 6.0 * u, x + 9.5 * u, y + 6.0 * u, w, c.dim);
        cv.line(x + 7.0 * u, y + 3.5 * u, x + 9.5 * u, y + 6.0 * u, w, c.dim);
        cv.line(x + 7.0 * u, y + 8.5 * u, x + 9.5 * u, y + 6.0 * u, w, c.dim);
    } else {
        let x = r.x + tk.s(3.0);
        let yb = r.y + tk.s(8.0);
        cv.fill_rect(x.round(), r.y, 1.0, (yb - r.y).round() + 1.0, c.tick);
        cv.fill_rect(x.round(), yb.round(), (r.right() - x).round(), 1.0, c.tick);
    }
}

/// RANGE (la maquette) : la piste, la portee la plus large en tirets, la
/// portee de toutes les modulations (l'accent estompe), le trait de chacune
/// dessous dans sa couleur, la base, les deux poignees.
pub(crate) fn draw_range(cv: &mut Canvas<'_>, tk: &Tokens, r: R, rl: &RangeLook) {
    let c = &tk.c;
    let px = |v: f64| r.x + r.w * v.clamp(0.0, 1.0) as f32;
    let ty = r.y + tk.s(6.0);
    let th = tk.s(6.0);
    rrect(cv, r.x, ty, r.w, th, tk.r.chip, c.field);
    if let Some((a, b, col)) = rl.ghost {
        let (x0, x1) = (px(a), px(b));
        if x1 - x0 >= 2.0 {
            let gr = R::new(x0.round(), r.y + tk.s(3.0), (x1 - x0).round(), tk.s(12.0));
            crate::draw::dashed(cv, gr, tk.r.chip, tk.s(3.0), tk.s(2.0), col);
        }
    }
    let (lo, hi) = rl.ends();
    let (x0, x1) = (px(lo), px(hi));
    if x1 - x0 >= 1.0 {
        rrect(cv, x0, ty, x1 - x0, th, tk.r.chip, c.accent.fade(0.55));
    }
    // Le trait de chaque modulation, sous la piste.
    let n = rl.mods.len().max(1);
    let step = tk
        .s(3.0)
        .min((tk.s(22.0) - tk.s(15.0)) / (n as f32 - 1.0).max(1.0));
    for (j, (s, ctr, col)) in rl.mods.iter().enumerate() {
        let (a, b) = reach(*s, *ctr);
        let (x0, x1) = (px(rl.base + a), px(rl.base + b));
        if x1 - x0 >= 1.0 {
            let y = (r.y + tk.s(15.0) + step * j as f32).round();
            rrect(cv, x0, y, x1 - x0, tk.s(2.0), tk.s(1.0), *col);
        }
    }
    let bx = px(rl.base);
    cv.fill_rect(
        (bx - tk.s(1.0)).round(),
        r.y + tk.s(3.0),
        tk.s(2.0),
        tk.s(12.0),
        c.bright,
    );
    let (hw, hh) = (tk.s(8.0), tk.s(14.0));
    for x in [x0, x1] {
        let hx = (x - hw / 2.0).round();
        let hy = r.y + tk.s(2.0);
        rrect(
            cv,
            hx - 1.0,
            hy - 1.0,
            hw + 2.0,
            hh + 2.0,
            tk.r.cell + 1.0,
            c.seam,
        );
        rrect(cv, hx, hy, hw, hh, tk.r.cell, c.text_hi);
    }
}

/// Une puce ou lacher (la maquette : 22 px, un bord fin, le point de la
/// source, son nom ; visee : le bord et une lueur de la pastille portee).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_drop_chip(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    label: &str,
    col: Color,
    hot: Option<Color>,
) {
    let c = &tk.c;
    let rr = tk.r.ctl;
    if let Some(h) = hot {
        let g = tk.s(2.0);
        rrect(
            cv,
            r.x - g,
            r.y - g,
            r.w + 2.0 * g,
            r.h + 2.0 * g,
            rr + g,
            h.fade(0.35),
        );
    }
    rrect(
        cv,
        r.x,
        r.y,
        r.w,
        r.h,
        rr,
        if hot.is_some() { c.select } else { c.raised },
    );
    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, hot.unwrap_or(c.seam));
    let ds = tk.s(7.0);
    let dx = r.x + tk.s(8.0);
    cv.fill_circle(dx + ds / 2.0, r.cy(), ds / 2.0, col);
    let tx = dx + ds + tk.s(6.0);
    crate::draw::put(
        text,
        cv,
        tk.font(F::Label),
        tx,
        r.y,
        r.right() - tx - tk.s(4.0),
        r.h,
        label,
        c.bright,
        Align::Left,
    );
}
