//! Les liens voulus d'une piste : ce que le modele demande a REAPER, calcule
//! sans REAPER. Le module lit la chaine, appelle [`plan`], puis n'ecrit que
//! ce qui differe (et relache les liens a nous qui ne sont plus voulus).
//!
//! Un lien natif (`param.N.plink.*`) donne au parametre :
//! `valeur = clamp01(baseline + (source + offset) * scale)`.
//!
//! - Une source seule : `offset = -neutre`, `scale = profondeur`,
//!   `baseline = base`.
//! - Le pad seul : la source est la sortie du bridge (`x_out`, `y_out` ou
//!   `xy_mix` selon les pastilles), `offset = -ancre`, `scale = portee`.
//! - Plusieurs sources (ou le pad avec une source) : un bus du Mod Mix fait
//!   la somme ; le parametre lit sa sortie (`offset -0.5`, `scale 2`) ; chaque
//!   entree du bus copie une source (lien `offset 0`, `scale 1`) et le bus
//!   tient sa profondeur et son neutre.
//! - Un axe du pad mene par une source : le lien va sur `x_pos` / `y_pos`,
//!   inscrit dans la zone (`scale = largeur`, `baseline = bord bas`).
//!
//! LA MODULATION INTERNE DE CP SOURCE (21 decembre) : une source d'un reglage
//! de CP Source que la modulation interne sait mener (`cp_source::modu::Dst`)
//! est INTERNE quand c'est une forme (301..316) dont les reglages ne sont pas
//! menes par des liens, et que tout ce qui mene sa profondeur l'est aussi :
//! elle court dans CP Source, a l'echantillon ([`Plan::internal`], ecrit par
//! le module dans la table de CP Source, `crate::srcmod`). Les autres sources
//! du reglage restent a REAPER (un lien seul ou un bus, comme avant). Un
//! reglage dont toutes les sources sont internes garde UN LIEN DE PROFONDEUR
//! NULLE (`scale 0`) vers la sortie de sa premiere forme : REAPER n'y ajoute
//! rien (la modulation n'est jamais appliquee deux fois), mais le lien porte
//! toujours la base (`mod.baseline`), l'anneau du bouton et la poignee de
//! profondeur passent par le meme modele, et retirer la source le relache
//! comme avant (la valeur revient a sa base). Le pad qui roule sur un reglage
//! le garde entier a REAPER.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Track, split_pkey};
use crate::slots::{
    Band, FxKind, band_of, bank, bridge, mix, notes, seq, sg, shapes, source_center,
    source_modulable,
};

/// Un effet de la chaine, tel que le module l'a lu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChainFx {
    pub guid: String,
    pub name: String,
    pub kind: Option<FxKind>,
    pub nparams: usize,
}

/// La chaine d'une piste (l'indice = la place dans la chaine).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chain {
    pub fx: Vec<ChainFx>,
}

impl Chain {
    pub fn kind(&self, i: usize) -> FxKind {
        self.fx.get(i).and_then(|f| f.kind).unwrap_or(FxKind::User)
    }
    pub fn find(&self, k: FxKind) -> Option<usize> {
        (0..self.fx.len()).find(|&i| self.kind(i) == k)
    }
    /// La chaine porte un effet de la WorkStation ([`FxKind::ours`]).
    pub fn has_ours(&self) -> bool {
        (0..self.fx.len()).any(|i| self.kind(i).ours())
    }
    pub fn index_of(&self, guid: &str) -> Option<usize> {
        self.fx.iter().position(|f| f.guid == guid)
    }
    fn np(&self, i: usize) -> usize {
        self.fx.get(i).map_or(0, |f| f.nparams)
    }
}

/// Ce que le modele ne sait pas de lui-meme.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ctx {
    /// Les slots unipolaires de la banque locale (curseur `lfoI_uni`).
    pub uni: [bool; 8],
    /// Ceux de la banque globale (CP MOD).
    pub guni: [bool; 8],
    /// Les formes unipolaires (curseur « Polarity » a 0), slot 1..16.
    pub suni: [bool; shapes::SLOTS],
    /// Les bus deja tenus par un parametre (relu des liens : « le lien est
    /// la verite »).
    pub prev_bus: BTreeMap<String, usize>,
    /// La piste tient des sources de note (ses modulateurs,
    /// `mods::TrackMods::wants_notes`) : le JSFX Notes reste, et se pose
    /// s'il manque, meme sans lien.
    pub keep_notes: bool,
}

/// La source d'un lien.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LSrc {
    /// Un parametre d'un effet de la meme piste.
    Fx { fx: usize, param: usize },
    /// Un CC MIDI 14 bits (la banque globale).
    Midi { cc: u8 },
}

/// Un lien voulu sur (`fx`, `param`).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub fx: usize,
    pub param: usize,
    pub src: LSrc,
    pub offset: f64,
    pub scale: f64,
    pub baseline: f64,
}

/// Une route de la modulation interne de CP Source : la forme du slot
/// `slot` (1..16) vers le reglage `param` de CP Source (l'effet `fx`), ou
/// vers la profondeur de la route `parent` (son rang dans
/// [`Plan::internal`], toujours plus bas).
#[derive(Clone, Debug, PartialEq)]
pub struct IRoute {
    pub fx: usize,
    pub param: usize,
    pub slot: usize,
    /// La profondeur (la portee du modele ; bornee a -1..1 dans un bus, 0
    /// pour une source contournee).
    pub depth: f64,
    /// Le neutre (la polarite du lien, sinon celle de la forme).
    pub center: f64,
    pub parent: Option<usize>,
}

/// Une valeur brute a ecrire (les profondeurs et neutres du bus).
#[derive(Clone, Debug, PartialEq)]
pub struct Raw {
    pub fx: usize,
    pub param: usize,
    pub value: f64,
}

/// Le plan d'une piste.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub links: Vec<Link>,
    pub raws: Vec<Raw>,
    /// Le bus de chaque parametre qui en a un.
    pub bus_of: BTreeMap<String, usize>,
    /// Un bus est voulu et le Mod Mix manque (ou est trop court).
    pub mix_missing: bool,
    /// Le Mod Mix est la et rien ne le demande.
    pub mix_unused: bool,
    /// Plus de bus libre : des parametres jouent leur premiere source seule.
    pub mix_full: bool,
    pub notes_missing: bool,
    pub notes_unused: bool,
    /// Une enveloppe est voulue et le JSFX Notes de la piste est trop court
    /// (une instance d'avant le bloc ENV 1-4) : a refaire, comme le Mod Mix.
    pub notes_short: bool,
    /// Une source globale est voulue : la piste doit recevoir CP MOD.
    pub wants_global: bool,
    /// Un lien local est voulu et la banque manque.
    pub bank_missing: bool,
    /// Une forme est voulue et le JSFX Shapes manque.
    pub shapes_missing: bool,
    /// Les axes du pad menes par une source (le fait, pas l'intention).
    pub pad_link_x: bool,
    pub pad_link_y: bool,
    /// Les parametres dont l'axe du pad attend (pas de place sur un bus).
    pub standby: BTreeSet<String>,
    /// La modulation interne de CP Source : ses routes, dans l'ordre (une
    /// route menee avant celles qui la menent).
    pub internal: Vec<IRoute>,
    /// Les parametres de CP Source modules en interne (cle du modele).
    pub internal_keys: BTreeSet<String>,
}

/// Ou lire une source, et son neutre.
struct Resolved {
    src: LSrc,
    center: f64,
}

fn resolve(slot: i32, chain: &Chain, ctx: &Ctx, plan: &mut Plan) -> Option<Resolved> {
    let b = band_of(slot)?;
    let center = |uni: bool| source_center(slot, uni);
    match b {
        Band::Lfo(n) => match chain.find(FxKind::Bank) {
            Some(fx) => Some(Resolved {
                src: LSrc::Fx {
                    fx,
                    param: bank::out(n as usize),
                },
                center: center(ctx.uni[(n - 1) as usize]),
            }),
            None => {
                plan.bank_missing = true;
                None
            }
        },
        Band::Shape(n) => match chain.find(FxKind::Shapes) {
            Some(fx) if chain.np(fx) >= shapes::COUNT => Some(Resolved {
                src: LSrc::Fx {
                    fx,
                    param: shapes::out(n as usize),
                },
                center: center(ctx.suni[(n - 1) as usize]),
            }),
            _ => {
                plan.shapes_missing = true;
                None
            }
        },
        Band::Global(n) => {
            plan.wants_global = true;
            Some(Resolved {
                src: LSrc::Midi {
                    cc: bank::cc(n as usize),
                },
                center: center(ctx.guni[(n - 1) as usize]),
            })
        }
        Band::Env(n) => {
            let i = (n - 1) as usize;
            // Les enveloppes ENV 1-4 du JSFX Notes ; le Sound Gen d'une piste
            // d'avant les porte tant qu'elle n'a pas de JSFX Notes.
            if let Some(fx) = chain.find(FxKind::Notes) {
                if chain.np(fx) > notes::ENV_OUT[i] {
                    return Some(Resolved {
                        src: LSrc::Fx {
                            fx,
                            param: notes::ENV_OUT[i],
                        },
                        center: 0.0,
                    });
                }
                plan.notes_short = true;
            }
            match chain.find(FxKind::SoundGen) {
                Some(fx) if n == 1 || chain.np(fx) >= sg::EXTRA_COUNT => Some(Resolved {
                    src: LSrc::Fx {
                        fx,
                        param: sg::ENV_OUT[i],
                    },
                    center: 0.0,
                }),
                _ => {
                    if chain.find(FxKind::Notes).is_none() {
                        plan.notes_missing = true;
                    }
                    None
                }
            }
        }
        Band::Macro(n) => {
            let fx = chain.find(FxKind::Bridge)?;
            if chain.np(fx) < 22 {
                return None;
            }
            Some(Resolved {
                src: LSrc::Fx {
                    fx,
                    param: bridge::MACRO_OUT + (n - 1) as usize,
                },
                center: 0.0,
            })
        }
        Band::Seq(n) => {
            let fx = chain.find(FxKind::Seq)?;
            let p = seq::MOD_OUT[(n - 1) as usize];
            (chain.np(fx) > p).then_some(Resolved {
                src: LSrc::Fx { fx, param: p },
                center: center(false),
            })
        }
        Band::Note(n) => match chain.find(FxKind::Notes) {
            Some(fx) => Some(Resolved {
                src: LSrc::Fx {
                    fx,
                    param: (n - 1) as usize,
                },
                center: center(false),
            }),
            None => {
                plan.notes_missing = true;
                None
            }
        },
        Band::PadX | Band::PadY => {
            let fx = chain.find(FxKind::Bridge)?;
            let p = if b == Band::PadX {
                bridge::X_OUT
            } else {
                bridge::Y_OUT
            };
            Some(Resolved {
                src: LSrc::Fx { fx, param: p },
                center: 0.5,
            })
        }
        Band::Pad => None,
    }
}

/// Ou se lit la sortie d'une source sur cette chaine : (effet, curseur).
/// Aucun : elle n'y est pas, ou elle arrive par un CC.
pub fn output_of(slot: i32, chain: &Chain) -> Option<(usize, usize)> {
    match resolve(slot, chain, &Ctx::default(), &mut Plan::default())?.src {
        LSrc::Fx { fx, param } => Some((fx, param)),
        LSrc::Midi { .. } => None,
    }
}

/// Le neutre d'un lien : sa polarite propre, sinon celle de la source.
fn link_center(r: &Resolved, pol: Option<crate::slots::Pol>) -> f64 {
    pol.map_or(r.center, |p| p.center())
}

/// La source du bridge et l'ancre pour des pastilles X / Y.
fn pad_source(x: bool, y: bool, ax: f64, ay: f64) -> Option<(usize, f64)> {
    match (x, y) {
        (true, true) => Some((bridge::XY_MIX, (ax + ay) / 2.0)),
        (true, false) => Some((bridge::X_OUT, ax)),
        (false, true) => Some((bridge::Y_OUT, ay)),
        _ => None,
    }
}

/// Le plan de la piste `t` sur la chaine `chain`.
pub fn plan(t: &Track, chain: &Chain, ctx: &Ctx) -> Plan {
    let mut p = Plan::default();
    let g = t.pad.gesture_range;
    // Un bridge d'avant sert tel qu'il est : ses sorties du pad existent
    // depuis sa deuxieme version (6 curseurs) ; les macros en demandent 22.
    let bridge_fx = chain
        .find(FxKind::Bridge)
        .filter(|&i| chain.np(i) > bridge::XY_MIX);
    let mix_fx = chain.find(FxKind::Mix);
    let mix_ok = mix_fx.filter(|&i| chain.np(i) >= mix::COUNT);
    let want_pad = !t.pad.granular && bridge_fx.is_some();

    // Les parametres dont l'effet est sur la piste, dans l'ordre de la
    // chaine (un plan stable d'une passe a l'autre).
    let mut keys: Vec<(usize, usize, &String)> = t
        .params
        .iter()
        .filter(|(_, ps)| ps.sel)
        .filter_map(|(k, _)| {
            let (gd, i) = split_pkey(k)?;
            let fx = chain.index_of(gd)?;
            let ok = match chain.kind(fx) {
                FxKind::User | FxKind::SoundGen | FxKind::Seq | FxKind::Bank => true,
                // Les formes : leurs reglages continus.
                FxKind::Shapes => shapes::modulable(i),
                // CP Source, cachee mais menee : ses reglages, jamais ses
                // boites aux lettres.
                FxKind::Source => source_modulable(i),
                // Le bridge : ses macros (leurs entrees), jamais x_pos / y_pos
                // (les axes du pad ont leur propre lien).
                FxKind::Bridge => (bridge::MACRO_IN..bridge::MACRO_IN + 8).contains(&i),
                // Le JSFX Notes : les reglages de ses enveloppes, jamais ses
                // sorties.
                FxKind::Notes => notes::is_env_setting(i),
                _ => false,
            };
            ok.then_some((fx, i, k))
        })
        .collect();
    keys.sort();

    // Qui veut un bus : plusieurs sources, ou le pad en plus d'une source.
    let pad_rides = |ps: &crate::model::PState| {
        want_pad && !ps.srcs.is_empty() && ps.srcs.len() < 4 && (ps.x || ps.y)
    };

    // LA MODULATION INTERNE : les sources internes de chaque reglage de CP
    // Source, et ce qui reste a REAPER (voir le module).
    let shapes_fx = chain
        .find(FxKind::Shapes)
        .filter(|&f| chain.np(f) >= shapes::COUNT);
    let driven = driven_shapes(t, chain);
    let mut rest: BTreeMap<String, crate::model::PState> = BTreeMap::new();
    let mut inner: Vec<(usize, usize, String, Vec<usize>)> = Vec::new();
    if shapes_fx.is_some() {
        for &(fx, param, k) in &keys {
            let ps = &t.params[k];
            // Un CP Source d'avant la table (128 reglages) : tout reste a
            // REAPER (un lien de profondeur nulle y ferait taire la source).
            if chain.kind(fx) != FxKind::Source
                || chain.np(fx) < cp_source::modu::END
                || !cp_source::modu::is_dst(param)
                || pad_rides(ps)
            {
                continue;
            }
            let ins: Vec<usize> = (0..ps.srcs.len())
                .filter(|&i| internal_src(&ps.srcs[i], &driven))
                .collect();
            if ins.is_empty() {
                continue;
            }
            rest.insert(k.clone(), reaper_part(ps, &ins));
            inner.push((fx, param, k.clone(), ins));
        }
    }
    let ps_of = |k: &String| rest.get(k).unwrap_or(&t.params[k]);
    let mut want_bus: Vec<&String> = Vec::new();
    let mut riders: Vec<&String> = Vec::new();
    for (_, _, k) in &keys {
        let ps = ps_of(k);
        if ps.srcs.len() >= 2 || ps.srcs.iter().any(|s| !s.dmods.is_empty()) {
            want_bus.push(k);
        } else if pad_rides(ps) {
            riders.push(k);
        }
    }
    // Les bus : celui qu'un parametre tient deja reste a lui ; puis les
    // sources multiples ; puis le pad qui roule avec une source.
    let mut taken = [false; mix::BUSES + 1];
    let mut assign: BTreeMap<String, usize> = BTreeMap::new();
    let claimers: Vec<&String> = want_bus.iter().chain(riders.iter()).copied().collect();
    if mix_ok.is_some() {
        for k in &claimers {
            if let Some(&b) = ctx.prev_bus.get(*k) {
                if (1..=mix::BUSES).contains(&b) && !taken[b] {
                    taken[b] = true;
                    assign.insert((*k).clone(), b);
                }
            }
        }
    }
    for (i, k) in claimers.iter().enumerate() {
        if assign.contains_key(*k) {
            continue;
        }
        let rider = i >= want_bus.len();
        if mix_ok.is_none() {
            if !rider {
                p.mix_missing = true;
            }
            continue;
        }
        match (1..=mix::BUSES).find(|&b| !taken[b]) {
            Some(b) => {
                taken[b] = true;
                assign.insert((*k).clone(), b);
            }
            None => {
                if !rider {
                    p.mix_full = true;
                }
            }
        }
    }
    if mix_fx.is_some() && mix_ok.is_none() && !claimers.is_empty() {
        p.mix_missing = true;
    }

    let mut nodes: Vec<Node> = Vec::new();
    for &(fx, param, k) in &keys {
        let ps = ps_of(k);
        // Toutes ses sources sont internes : un lien de profondeur nulle
        // garde la base (la modulation est dans CP Source).
        if ps.srcs.is_empty()
            && let Some((_, _, _, ins)) = inner.iter().find(|x| &x.2 == k)
        {
            let full = &t.params[k];
            if let (Some(sfx), Some(n)) = (shapes_fx, shapes::slot(full.srcs[ins[0]].slot)) {
                p.links.push(Link {
                    fx,
                    param,
                    src: LSrc::Fx {
                        fx: sfx,
                        param: shapes::out(n),
                    },
                    offset: 0.0,
                    scale: 0.0,
                    baseline: full.base,
                });
            }
            continue;
        }
        if ps.srcs.is_empty() {
            // Le pad seul.
            if !want_pad {
                continue;
            }
            let Some(bfx) = bridge_fx else { continue };
            if let Some((bp, anchor)) = pad_source(ps.x, ps.y, t.pad.ax, t.pad.ay) {
                p.links.push(Link {
                    fx,
                    param,
                    src: LSrc::Fx { fx: bfx, param: bp },
                    offset: -anchor,
                    scale: ps.span(0, g),
                    baseline: ps.base,
                });
            }
            continue;
        }
        if let (Some(&b), Some(mfx)) = (assign.get(k), mix_ok) {
            // Le bus.
            p.bus_of.insert(k.clone(), b);
            p.links.push(Link {
                fx,
                param,
                src: LSrc::Fx {
                    fx: mfx,
                    param: mix::out(b),
                },
                offset: -0.5,
                scale: 2.0,
                baseline: ps.base,
            });
            let mut used = 0;
            for (i, s) in ps.srcs.iter().enumerate() {
                let kk = i + 1;
                match resolve(s.slot, chain, ctx, &mut p) {
                    Some(r) => {
                        p.links.push(Link {
                            fx: mfx,
                            param: mix::input(b, kk),
                            src: r.src,
                            offset: 0.0,
                            scale: 1.0,
                            baseline: 0.0,
                        });
                        p.raws.push(Raw {
                            fx: mfx,
                            param: mix::amt(b, kk),
                            value: ps.span_eff(i, g).clamp(-1.0, 1.0),
                        });
                        p.raws.push(Raw {
                            fx: mfx,
                            param: mix::ctr(b, kk),
                            value: link_center(&r, s.pol),
                        });
                    }
                    None => p.raws.push(Raw {
                        fx: mfx,
                        param: mix::amt(b, kk),
                        value: 0.0,
                    }),
                }
                used = kk;
            }
            // Les liens sur ces liens : des voies de profondeur.
            for (i, s) in ps.srcs.iter().enumerate() {
                let code = (b - 1) * mix::INPUTS + i + 1;
                for dm in &s.dmods {
                    depth_node(&mut nodes, dm, Tgt::Input(code), s.off, g);
                }
            }
            if pad_rides(ps) {
                if let Some(bfx) = bridge_fx {
                    if let Some((bp, anchor)) = pad_source(ps.x, ps.y, t.pad.ax, t.pad.ay) {
                        let kk = used + 1;
                        p.links.push(Link {
                            fx: mfx,
                            param: mix::input(b, kk),
                            src: LSrc::Fx { fx: bfx, param: bp },
                            offset: 0.0,
                            scale: 1.0,
                            baseline: 0.0,
                        });
                        p.raws.push(Raw {
                            fx: mfx,
                            param: mix::amt(b, kk),
                            value: ps.span(0, g).clamp(-1.0, 1.0),
                        });
                        p.raws.push(Raw {
                            fx: mfx,
                            param: mix::ctr(b, kk),
                            value: anchor,
                        });
                        used = kk;
                    }
                }
            }
            for kk in used + 1..=mix::INPUTS {
                p.raws.push(Raw {
                    fx: mfx,
                    param: mix::amt(b, kk),
                    value: 0.0,
                });
            }
            continue;
        }
        // Une source seule (ou la premiere, faute de bus).
        if pad_rides(ps) {
            p.standby.insert(k.clone());
        }
        let s = &ps.srcs[0];
        if let Some(r) = resolve(s.slot, chain, ctx, &mut p) {
            p.links.push(Link {
                fx,
                param,
                src: r.src,
                offset: -link_center(&r, s.pol),
                scale: ps.span_eff(0, g),
                baseline: ps.base,
            });
        }
    }

    // Les voies de profondeur : ce qui module une voie passe avant elle
    // (l'ordre inverse de la creation met chaque modulateur avant ce qu'il
    // module).
    if let Some(mfx) = mix_ok {
        let order: Vec<usize> = (0..nodes.len()).rev().collect();
        let voice_of = |id: usize| order.iter().position(|&o| o == id).map(|v| v + 1);
        let mut used = 0;
        for (v, &id) in order.iter().enumerate() {
            let d = v + 1;
            if d > mix::VOICES {
                p.mix_full = true;
                break;
            }
            let n = &nodes[id];
            let Some(r) = resolve(n.slot, chain, ctx, &mut p) else {
                p.raws.push(Raw {
                    fx: mfx,
                    param: mix::dm_tgt(d),
                    value: 0.0,
                });
                p.raws.push(Raw {
                    fx: mfx,
                    param: mix::dm_amt(d),
                    value: 0.0,
                });
                used = d;
                continue;
            };
            let tgt = match n.tgt {
                Tgt::Input(c) => c as f64,
                Tgt::Node(t) => match voice_of(t) {
                    Some(vt) if vt <= mix::VOICES => (mix::BUSES * mix::INPUTS + vt) as f64,
                    // Sa cible n'a pas eu de voie : celle-ci ne module rien.
                    _ => 0.0,
                },
            };
            p.links.push(Link {
                fx: mfx,
                param: mix::dm_in(d),
                src: r.src,
                offset: 0.0,
                scale: 1.0,
                baseline: 0.0,
            });
            p.raws.push(Raw {
                fx: mfx,
                param: mix::dm_tgt(d),
                value: tgt,
            });
            p.raws.push(Raw {
                fx: mfx,
                param: mix::dm_amt(d),
                value: if n.dead { 0.0 } else { n.amt.clamp(-1.0, 1.0) },
            });
            p.raws.push(Raw {
                fx: mfx,
                param: mix::dm_ctr(d),
                value: link_center(&r, n.pol),
            });
            used = d;
        }
        for d in used + 1..=mix::VOICES {
            p.raws.push(Raw {
                fx: mfx,
                param: mix::dm_tgt(d),
                value: 0.0,
            });
            p.raws.push(Raw {
                fx: mfx,
                param: mix::dm_amt(d),
                value: 0.0,
            });
        }
    } else if !nodes.is_empty() {
        p.mix_missing = true;
    }

    // Les bus que plus personne ne tient : a zero.
    if let Some(mfx) = mix_ok {
        for (b, &held) in taken.iter().enumerate().skip(1) {
            if !held {
                for kk in 1..=mix::INPUTS {
                    p.raws.push(Raw {
                        fx: mfx,
                        param: mix::amt(b, kk),
                        value: 0.0,
                    });
                }
            }
        }
    }
    p.mix_unused = mix_fx.is_some() && assign.is_empty() && !p.mix_missing;

    // Les axes du pad menes par une source.
    if let Some(bfx) = bridge_fx {
        let z = t.pad.zone_ordered();
        for (axis, slot) in [(0usize, t.pad.src_x), (1usize, t.pad.src_y)] {
            if slot == 0 || matches!(band_of(slot), Some(Band::PadX | Band::PadY) | None) {
                continue;
            }
            if let Some(r) = resolve(slot, chain, ctx, &mut p) {
                let (lo, hi) = if axis == 0 {
                    (z[0], z[1])
                } else {
                    (z[2], z[3])
                };
                p.links.push(Link {
                    fx: bfx,
                    param: if axis == 0 {
                        bridge::X_POS
                    } else {
                        bridge::Y_POS
                    },
                    src: r.src,
                    offset: 0.0,
                    scale: hi - lo,
                    baseline: lo,
                });
                if axis == 0 {
                    p.pad_link_x = true;
                } else {
                    p.pad_link_y = true;
                }
            }
        }
    }

    // Les routes internes : chaque source interne, puis ce qui mene sa
    // profondeur (en profondeur).
    for (fx, param, k, ins) in &inner {
        let ps = &t.params[k];
        let bus = ins.len() >= 2 || ins.iter().any(|&i| !ps.srcs[i].dmods.is_empty());
        for &i in ins {
            let s = &ps.srcs[i];
            let Some(n) = shapes::slot(s.slot) else {
                continue;
            };
            let Some(r) = resolve(s.slot, chain, ctx, &mut p) else {
                continue;
            };
            let d = ps.span_eff(i, g);
            let id = p.internal.len();
            p.internal.push(IRoute {
                fx: *fx,
                param: *param,
                slot: n,
                depth: if bus { d.clamp(-1.0, 1.0) } else { d },
                center: link_center(&r, s.pol),
                parent: None,
            });
            for dm in &s.dmods {
                inner_depth(&mut p, chain, ctx, dm, *fx, *param, id, s.off, g);
            }
        }
        p.internal_keys.insert(k.clone());
    }

    // Le JSFX Notes est voulu par une source de note ou une enveloppe (des
    // liens, des liens sur des liens, les axes du pad), ou par un de ses
    // reglages mene. Une enveloppe seule ne le reclame pas tant qu'un Sound
    // Gen la porte (une piste d'avant, avant sa conversion).
    let mut slots: Vec<i32> = vec![t.pad.src_x, t.pad.src_y];
    fn walk(s: &crate::model::Src, out: &mut Vec<i32>) {
        out.push(s.slot);
        for d in &s.dmods {
            walk(d, out);
        }
    }
    for ps in t.params.values().filter(|ps| ps.sel) {
        for s in &ps.srcs {
            walk(s, &mut slots);
        }
    }
    let note_wanted = slots
        .iter()
        .any(|&s| matches!(band_of(s), Some(Band::Note(_))));
    let env_wanted = slots
        .iter()
        .any(|&s| matches!(band_of(s), Some(Band::Env(_))));
    let notes_fx = chain.find(FxKind::Notes);
    let setting_led = keys
        .iter()
        .any(|&(fx, _, _)| chain.kind(fx) == FxKind::Notes);
    let notes_wanted = note_wanted || env_wanted || setting_led || ctx.keep_notes;
    p.notes_unused = notes_fx.is_some() && !notes_wanted;
    let sg_env = chain.find(FxKind::SoundGen).is_some();
    if notes_fx.is_none() && (note_wanted || (env_wanted && !sg_env) || ctx.keep_notes) {
        p.notes_missing = true;
    }
    p
}

/// Ce qu'une voie de profondeur module.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tgt {
    /// Une entree de bus (1..64).
    Input(usize),
    /// Une autre voie (par son numero de creation).
    Node(usize),
}

/// Une voie de profondeur a cabler.
struct Node {
    slot: i32,
    amt: f64,
    pol: Option<crate::slots::Pol>,
    tgt: Tgt,
    /// Elle ou un lien au-dessus d'elle est contourne : elle joue 0 (une
    /// voie AJOUTE a sa cible, meme quand la cible joue 0).
    dead: bool,
}

/// Une voie pour `dm`, puis celles qui la modulent (en profondeur).
fn depth_node(nodes: &mut Vec<Node>, dm: &crate::model::Src, tgt: Tgt, dead: bool, g: f64) {
    let id = nodes.len();
    let dead = dead || dm.off;
    nodes.push(Node {
        slot: dm.slot,
        amt: dm.depth * g,
        pol: dm.pol,
        tgt,
        dead,
    });
    for c in &dm.dmods {
        depth_node(nodes, c, Tgt::Node(id), dead, g);
    }
}

/// Les slots de formes (1..16) dont un reglage est mene par un lien (une
/// source ou le pad) : leur copie dans CP Source ne l'entendrait pas, ils
/// restent a REAPER.
fn driven_shapes(t: &Track, chain: &Chain) -> [bool; shapes::SLOTS + 1] {
    let mut d = [false; shapes::SLOTS + 1];
    let Some(g) = chain
        .find(FxKind::Shapes)
        .and_then(|i| chain.fx.get(i))
        .map(|f| f.guid.clone())
    else {
        return d;
    };
    for (k, ps) in &t.params {
        if !ps.led() {
            continue;
        }
        if let Some((kg, i)) = split_pkey(k)
            && kg == g
            && let Some((n, _)) = shapes::field_of(i)
        {
            d[n + 1] = true;
        }
    }
    d
}

/// Une source qui court dans CP Source : une forme non menee, et tout ce
/// qui mene sa profondeur aussi.
fn internal_src(s: &crate::model::Src, driven: &[bool; shapes::SLOTS + 1]) -> bool {
    shapes::slot(s.slot).is_some_and(|n| !driven[n])
        && s.dmods.iter().all(|d| internal_src(d, driven))
}

/// Ce qui reste a REAPER d'un reglage dont les sources `ins` sont internes :
/// les autres sources, la premiere portant sa profondeur dans la portee.
fn reaper_part(ps: &crate::model::PState, ins: &[usize]) -> crate::model::PState {
    let mut r = ps.clone();
    let keep: Vec<usize> = (0..ps.srcs.len()).filter(|i| !ins.contains(i)).collect();
    r.srcs = keep.iter().map(|&i| ps.srcs[i].clone()).collect();
    if let Some(&j) = keep.first() {
        // La portee d'une source est `range` pour la premiere, `depth`
        // pour les autres (en unites du geste).
        let d = if j == 0 {
            ps.range * if ps.inv { -1.0 } else { 1.0 }
        } else {
            ps.srcs[j].depth
        };
        r.range = d.abs().min(1.0);
        r.inv = d < 0.0;
    }
    r
}

/// Une route interne pour `dm`, qui mene la profondeur de la route `parent`,
/// puis celles qui la menent.
#[allow(clippy::too_many_arguments)]
fn inner_depth(
    p: &mut Plan,
    chain: &Chain,
    ctx: &Ctx,
    dm: &crate::model::Src,
    fx: usize,
    param: usize,
    parent: usize,
    dead: bool,
    g: f64,
) {
    let dead = dead || dm.off;
    let Some(n) = shapes::slot(dm.slot) else {
        return;
    };
    let Some(r) = resolve(dm.slot, chain, ctx, p) else {
        return;
    };
    let id = p.internal.len();
    p.internal.push(IRoute {
        fx,
        param,
        slot: n,
        depth: if dead {
            0.0
        } else {
            (dm.depth * g).clamp(-1.0, 1.0)
        },
        center: link_center(&r, dm.pol),
        parent: Some(parent),
    });
    for c in &dm.dmods {
        inner_depth(p, chain, ctx, c, fx, param, id, dead, g);
    }
}

/// La valeur qu'un lien donne a une source `v` (ce que REAPER calcule).
pub fn link_value(l: &Link, v: f64) -> f64 {
    (l.baseline + (v + l.offset) * l.scale).clamp(0.0, 1.0)
}

/// La fenetre que la modulation parcourt (pour l'anneau du bouton) :
/// (bas, haut), chacun borne a 0..1 ; une profondeur negative les croise.
pub fn mod_window(base: f64, depth: f64, center: f64) -> (f64, f64) {
    let lo = (base - center * depth).clamp(0.0, 1.0);
    let hi = (base + (1.0 - center) * depth).clamp(0.0, 1.0);
    (lo, hi)
}

/// Pose un lien sur un lien : `slot` module la profondeur de la source `i`
/// du parametre `key`, par une voie de profondeur du Mod Mix (profondeur
/// [`crate::model::DMOD_DEPTH`]). Les limites sont dites et rien ne change
/// alors : quatre sources par profondeur, les voies du Mod Mix
/// ([`mix::VOICES`] par piste), un bus de somme libre (`plan` : celui de la
/// piste a cet instant).
pub fn add_dmod(
    t: &mut Track,
    plan: &Plan,
    key: &str,
    i: usize,
    slot: i32,
) -> Result<(), &'static str> {
    if slot == 0 {
        return Err("nothing to modulate this depth with");
    }
    let voices = t.depth_voices();
    let Some(ps) = t.params.get(key).filter(|p| p.sel) else {
        return Err("this link is gone");
    };
    let Some(s) = ps.srcs.get(i) else {
        return Err("this link is gone");
    };
    if s.dmods.iter().any(|d| d.slot == slot) {
        return Err("it already modulates this depth");
    }
    if s.dmods.len() >= crate::model::MAX_SOURCES {
        return Err("four sources at most on one depth");
    }
    if voices >= mix::VOICES {
        return Err("eight depth modulations at most on one track");
    }
    if !plan.bus_of.contains_key(key) && plan.bus_of.len() >= mix::BUSES {
        return Err("no sum bus left on this track");
    }
    if let Some(s) = t.param_mut(key).srcs.get_mut(i) {
        s.dmods
            .push(crate::model::Src::new(slot, crate::model::DMOD_DEPTH));
    }
    Ok(())
}

/// Ce que vaut la profondeur d'un lien quand des liens sur lui la modulent
/// (le Mod Mix y ajoute `profondeur x (source - neutre)` de chacun, a toute
/// profondeur) : (la plus basse, la plus haute, celle de l'instant). `d0` :
/// sa profondeur posee (deja multipliee par `gesture_range`, `g`) ;
/// `center(slot, pol)` : le neutre d'une source ; `now(slot)` : sa valeur
/// 0..1 (aucune : a son neutre). Un lien sur un lien contourne n'ajoute
/// rien. Sans calcul de liste : rien ne s'alloue.
pub fn depth_reach(
    s: &crate::model::Src,
    d0: f64,
    g: f64,
    center: &dyn Fn(i32, Option<crate::slots::Pol>) -> f64,
    now: &dyn Fn(i32) -> Option<f64>,
) -> (f64, f64, f64) {
    let (mut lo, mut hi, mut at) = (d0, d0, d0);
    for dm in s.dmods.iter().filter(|d| !d.off) {
        let (dlo, dhi, dnow) = depth_reach(dm, dm.depth * g, g, center, now);
        let c = center(dm.slot, dm.pol);
        // Les coins : la profondeur du modulateur a ses deux bouts, sa
        // source a ses deux bouts.
        let corners = [dlo * -c, dlo * (1.0 - c), dhi * -c, dhi * (1.0 - c)];
        lo += corners.iter().copied().fold(f64::INFINITY, f64::min);
        hi += corners.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        at += dnow * (now(dm.slot).unwrap_or(c) - c);
    }
    (lo, hi, at)
}

/// LA BASE D'UN LIEN, EXACTE. REAPER la garde entiere mais ne la DIT qu'a
/// quatre decimales (`0.000034765` se lit `0`, mesure du 2026-12-23) : sur la
/// vitesse d'une forme (1 kHz de course) c'est un cran de 0,1 Hz, un LFO lent
/// tombait a 0,01 Hz quand son lien partait. `known` : ce que nous savons
/// avoir ecrit ; le premier que la lecture confirme, sinon la lecture (un
/// autre l'a changee).
///
/// `read` : tel que REAPER le dit, dans l'unite du reglage (`u`) ; le reste
/// est normalise.
pub fn exact_base(read: f64, u: &Unit, known: impl IntoIterator<Item = f64>) -> f64 {
    let mut known = known.into_iter();
    known
        .find(|k| (u.raw(*k) - read).abs() <= 0.000_051)
        .unwrap_or(u.norm(read))
}

/// L'UNITE D'UN REGLAGE : ses bornes et son milieu, comme REAPER les dit
/// (`TrackFX_GetParamEx`).
///
/// ⚠ LA BASE D'UN LIEN (`mod.baseline`) S'ECRIT DANS CETTE UNITE, pas en
/// 0..1 : un Mix de 0 a 100 dont la base s'ecrivait `0.4` etait mene autour de
/// 0,4 %, et plus rien ne s'entendait a portee nulle (mesure du 2026-12-24,
/// huit formes de curseur, ReaComp, ReaDelay, ReaEQ). La portee, elle, est
/// une part de la course. Le modele et la vue ne parlent que normalise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    pub lo: f64,
    pub hi: f64,
    /// La valeur a mi-course (0 dB, pour un gain de ReaEQ).
    pub mid: f64,
}

impl Unit {
    pub const ONE: Unit = Unit {
        lo: 0.0,
        hi: 1.0,
        mid: 0.5,
    };

    pub fn new(lo: f64, hi: f64, mid: f64) -> Unit {
        if !(lo.is_finite() && hi.is_finite()) || (hi - lo).abs() < 1e-12 {
            return Unit::ONE;
        }
        let inside = (mid - lo) * (hi - mid) > 0.0;
        let mid = if inside { mid } else { (lo + hi) / 2.0 };
        Unit { lo, hi, mid }
    }

    /// 0..1 vers l'unite du reglage.
    pub fn raw(&self, v: f64) -> f64 {
        let v = v.clamp(0.0, 1.0) * 2.0;
        if v < 1.0 {
            self.lo + v * (self.mid - self.lo)
        } else {
            self.mid + (v - 1.0) * (self.hi - self.mid)
        }
    }

    /// L'unite du reglage vers 0..1.
    pub fn norm(&self, x: f64) -> f64 {
        let v = (x - self.lo) / (self.mid - self.lo);
        let v = if v < 1.0 {
            v / 2.0
        } else {
            0.5 + (x - self.mid) / (self.hi - self.mid) / 2.0
        };
        v.clamp(0.0, 1.0)
    }
}

/// Le genre d'un lien existant : a nous (on peut le relacher) ou a
/// l'utilisateur (jamais touche). `src_kind` est le genre de l'effet
/// source ; `msg2` le second octet d'un lien MIDI.
pub fn owned(src_kind: Option<FxKind>, midi_msg2: Option<i32>) -> bool {
    // Un lien MIDI est a nous s'il lit la paire 14 bits d'un CC 16..23 (ce
    // que la banque globale emet) ; un bouton materiel en CC 7 bits reste a
    // l'utilisateur.
    if let Some(m) = midi_msg2 {
        return (128 + 16..=128 + 23).contains(&m);
    }
    matches!(
        src_kind,
        Some(
            FxKind::Bridge
                | FxKind::Bank
                | FxKind::Shapes
                | FxKind::Mix
                | FxKind::Notes
                | FxKind::Seq
                | FxKind::SoundGen
        )
    )
}
