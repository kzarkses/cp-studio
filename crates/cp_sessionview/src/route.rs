//! Les envois d'une tranche, purs : ce que le panneau d'un envoi propose
//! (ses canaux, son mode), et ou brancher une piste qu'un effet va ecouter
//! ([`key_plan`]). Le module l'applique dans REAPER (`I_SRCCHAN`,
//! `I_DSTCHAN`, `I_NCHAN`, `C_MAINSEND_NCH`, les broches).

use std::ffi::CStr;

use cp_ui::Icon;
use cp_ui::pop::{Out, Panel, Row, Section};

/// Les modes d'un envoi (`I_SENDMODE`), dans l'ordre du panneau. Le 2
/// (« post-FX », deprecie) se montre comme le 3.
pub const MODES: [(&str, i32); 3] = [("Post-fader", 0), ("Pre-FX", 1), ("Post-FX", 3)];

/// La place d'un `I_SENDMODE` dans [`MODES`].
pub fn mode_index(v: i32) -> usize {
    match v {
        1 => 1,
        2 | 3 => 2,
        _ => 0,
    }
}

/// Le texte d'un `I_SRCCHAN` : -1 aucun son (le MIDI seul) ; les 10 bits du
/// bas le premier canal, au-dessus le nombre (0 stereo, 1 mono, k : 2k).
pub fn src_label(v: i32) -> String {
    if v < 0 {
        return "None".into();
    }
    let first = (v & 1023) + 1;
    match v >> 10 {
        0 => format!("{first}/{}", first + 1),
        1 => format!("{first}"),
        k => format!("{first}-{}", first + 2 * k - 1),
    }
}

/// Le texte d'un `I_DSTCHAN` : les 10 bits du bas le premier canal, 1024
/// melange en mono.
pub fn dst_label(v: i32) -> String {
    let first = (v.max(0) & 1023) + 1;
    if v & 1024 != 0 {
        format!("{first} mono")
    } else {
        format!("{first}/{}", first + 1)
    }
}

/// Les paires d'une piste de `nchan` canaux : 0 (1/2), 2 (3/4)... (huit au
/// plus : le panneau n'en montre pas plus ; une autre paire choisie dans
/// REAPER s'ajoute comme valeur courante).
fn pairs(nchan: i32) -> impl Iterator<Item = i32> {
    (0..nchan.clamp(2, 16) / 2).map(|k| 2 * k)
}

/// Les choix « From » d'un envoi : les paires de la source, puis « None »
/// (le MIDI seul) ; la valeur courante s'ajoute si elle n'y est pas (un
/// canal mono, un envoi a 4 canaux). Rend (textes, valeurs, choix courant).
pub fn src_choices(nchan: i32, cur: i32) -> (Vec<String>, Vec<i32>, usize) {
    let mut vals: Vec<i32> = pairs(nchan).collect();
    vals.push(-1);
    if !vals.contains(&cur) {
        vals.push(cur);
    }
    let at = vals.iter().position(|&v| v == cur).unwrap_or(0);
    (vals.iter().map(|&v| src_label(v)).collect(), vals, at)
}

/// Les choix « To » : les paires de la destination, au moins jusqu'a 3/4
/// (l'entree laterale d'un compresseur ; le module ajoute les canaux qui
/// manquent), et la valeur courante si elle n'y est pas.
pub fn dst_choices(nchan: i32, cur: i32) -> (Vec<String>, Vec<i32>, usize) {
    let mut vals: Vec<i32> = pairs(nchan.max(4)).collect();
    if !vals.contains(&cur) {
        vals.push(cur);
    }
    let at = vals.iter().position(|&v| v == cur).unwrap_or(0);
    (vals.iter().map(|&v| dst_label(v)).collect(), vals, at)
}

/// Les canaux qu'une destination doit avoir pour recevoir sur `dst`
/// (`I_DSTCHAN`) : `None` si elle en a assez.
pub fn nchan_for(dest_nchan: i32, dst: i32) -> Option<i32> {
    let need = (dst & 1023) + if dst & 1024 != 0 { 1 } else { 2 };
    let need = (need + 1) / 2 * 2;
    (dest_nchan < need).then_some(need.min(128))
}

/// Un envoi qui arrive sur la piste qui ecoute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrive {
    /// Son rang chez la source qu'on branche ; aucun : il vient d'ailleurs.
    pub mine: Option<usize>,
    /// `I_SRCCHAN`, `I_DSTCHAN`.
    pub src: i32,
    pub dst: i32,
    pub mute: bool,
}

/// La paire laterale ou arrive un envoi (2 : 3/4, 4 : 5/6...) ; aucune : il
/// s'entend (1/2) ou ne porte pas de son.
pub fn side_pair(src: i32, dst: i32) -> Option<i32> {
    let p = (dst & 1023) & !1;
    (src >= 0 && dst >= 0 && p >= 2).then_some(p)
}

/// Le bit d'une paire (0 : 1/2, 2 : 3/4...) dans un ensemble de paires.
pub fn pair_bit(pair: i32) -> u32 {
    1u32.checked_shl((pair.max(0) / 2) as u32).unwrap_or(0)
}

/// Les paires que touchent des broches (un masque de canaux chacune).
pub fn pairs_of(masks: impl IntoIterator<Item = u64>) -> u32 {
    masks.into_iter().fold(0, |a, m| {
        (0..32).fold(a, |a, k| a | if m >> (2 * k) & 3 != 0 { 1 << k } else { 0 })
    })
}

/// Ce que la piste qui ecoute est deja.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Room {
    /// `I_NCHAN`.
    pub nchan: i32,
    /// `B_MAINSEND` ; `C_MAINSEND_NCH` (0 : tous ses canaux).
    pub main: bool,
    pub main_n: i32,
    pub arrives: Vec<Arrive>,
    /// Les paires qu'un effet d'avant remplit (ses sorties) : on n'y arrive
    /// jamais.
    pub filled: u32,
    /// Celles qu'un autre effet ecoute : on les laisse tant qu'il en reste.
    pub heard: u32,
}

/// Le plan d'une ecoute : la piste source arrive sur une paire a elle de la
/// piste qui ecoute, sans se meler a son son ni a celui d'une autre source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPlan {
    /// La paire : 2 pour 3/4 (`I_DSTCHAN`).
    pub pair: i32,
    /// L'envoi deja la, reutilise (son rang chez la source).
    pub reuse: Option<usize>,
    /// Les canaux a poser sur la piste (`None` : elle en a assez).
    pub nchan: Option<i32>,
    /// `C_MAINSEND_NCH` a poser : ce qui va au dossier ou au master s'arrete
    /// avant la paire (sinon la source s'y entendrait).
    pub main: Option<i32>,
}

/// Un envoi neuf qui ne s'entend pas : `I_SRCCHAN` (1/2), `I_MIDIFLAGS` (pas
/// de MIDI : il ferait jouer un synthe), `I_SENDMODE` (apres les effets,
/// avant le fader : baisser la source ne change pas ce qu'on ecoute).
pub const KEY_SRC: i32 = 0;
pub const KEY_MIDI: i32 = 31;
pub const KEY_MODE: i32 = 3;

impl KeyPlan {
    /// Les broches de l'effet (la 3 et la 4) et leurs canaux.
    pub fn pins(&self) -> [(usize, u64); 2] {
        pins_on(self.pair)
    }
}

/// Les broches 3 et 4 d'un effet sur la paire `pair`.
pub fn pins_on(pair: i32) -> [(usize, u64); 2] {
    let bit = |c: i32| 1u64.checked_shl(c as u32).unwrap_or(0);
    [(2, bit(pair)), (3, bit(pair + 1))]
}

/// Ou brancher la source : la paire ou elle arrive deja, sinon la premiere
/// libre. Rien : la piste n'a plus un canal a donner (64).
pub fn key_plan(room: &Room) -> Option<KeyPlan> {
    let ours = room.arrives.iter().find_map(|a| {
        let p = side_pair(a.src, a.dst)?;
        let clean = !a.mute && a.src == KEY_SRC && a.dst == p;
        (clean && a.mine.is_some()).then_some((p, a.mine))
    });
    let taken = room
        .arrives
        .iter()
        .filter_map(|a| side_pair(a.src, a.dst))
        .fold(room.filled, |t, p| t | pair_bit(p));
    let free = |no: u32| (1..32).map(|k| 2 * k).find(|p| no & pair_bit(*p) == 0);
    let (pair, reuse) = match ours {
        Some(o) => o,
        None => (free(taken | room.heard).or_else(|| free(taken))?, None),
    };
    Some(KeyPlan {
        pair,
        reuse,
        nchan: nchan_for(room.nchan, pair),
        main: (room.main && (room.main_n == 0 || room.main_n > pair)).then_some(pair),
    })
}

/// Pour chaque piste de `cols`, les autres pistes de `cols` ou son signal
/// arrive, de pres ou de loin (`edges` : envois et dossiers, de la source a
/// l'arrivee). Les rangs rendus sont ceux de `cols`.
pub fn feeds(cols: &[Option<usize>], edges: &[(usize, usize)]) -> Vec<Vec<usize>> {
    let n = edges
        .iter()
        .map(|e| e.0.max(e.1) + 1)
        .chain(cols.iter().flatten().map(|c| c + 1))
        .max()
        .unwrap_or(0);
    let mut out = vec![Vec::new(); n];
    for &(a, b) in edges {
        out[a].push(b);
    }
    cols.iter()
        .map(|c| {
            let Some(c) = *c else { return Vec::new() };
            let mut seen = vec![false; n];
            let mut todo = vec![c];
            while let Some(a) = todo.pop() {
                for &b in &out[a] {
                    if !std::mem::replace(&mut seen[b], true) {
                        todo.push(b);
                    }
                }
            }
            cols.iter()
                .enumerate()
                .filter(|(_, d)| d.is_some_and(|d| d != c && seen[d]))
                .map(|(k, _)| k)
                .collect()
        })
        .collect()
}

/// Le parent de chaque piste, lu des `I_FOLDERDEPTH` dans l'ordre du projet.
pub fn parents(depth: &[i32]) -> Vec<Option<usize>> {
    let mut stack: Vec<usize> = Vec::new();
    depth
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            let up = stack.last().copied();
            if d > 0 {
                stack.push(i);
            } else {
                for _ in 0..d.unsigned_abs() {
                    stack.pop();
                }
            }
            up
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Le panneau d'un envoi
// ---------------------------------------------------------------------------

/// Ce qu'un envoi est, lu dans REAPER : le panneau le montre, un geste le
/// change.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SendState {
    /// La piste ou il va.
    pub dest: String,
    /// Gain lineaire (1 = 0 dB), pan -1..1.
    pub vol: f64,
    pub pan: f64,
    pub mute: bool,
    pub phase: bool,
    pub mono: bool,
    /// `I_MIDIFLAGS` (les 5 bits du bas a 31 : pas de MIDI).
    pub midi_flags: i32,
    /// `I_SENDMODE`, `I_SRCCHAN`, `I_DSTCHAN`.
    pub mode: i32,
    pub src: i32,
    pub dst: i32,
    /// Les canaux de la source et de la destination (`I_NCHAN`).
    pub src_n: i32,
    pub dst_n: i32,
}

/// Le curseur du volume (0..1) : -60 dB a +12 dB, lineaire en dB ; tout en
/// bas, le silence.
pub fn vol_v(db: f64) -> f64 {
    ((db + 60.0) / 72.0).clamp(0.0, 1.0)
}

/// Le dB d'une place du curseur du volume (-150 : le silence).
pub fn v_db(v: f64) -> f64 {
    if v <= 0.001 {
        -150.0
    } else {
        (v.min(1.0) * 72.0 - 60.0).clamp(-60.0, 12.0)
    }
}

pub fn db_text(db: f64) -> String {
    if db <= -149.0 {
        "-inf".into()
    } else {
        format!("{db:+.1} dB")
    }
}

/// Le pan lisible : « C », « 30% L », « 100% R ».
pub fn pan_text(p: f64) -> String {
    let k = (p * 100.0).round() as i32;
    match k {
        0 => "C".into(),
        k if k < 0 => format!("{}% L", -k),
        k => format!("{k}% R"),
    }
}

/// Le panneau d'un envoi : volume, pan, coupe, phase, mono, MIDI, mode, les
/// canaux de depart et d'arrivee (3/4 toujours offert).
pub fn send_panel(s: &SendState) -> Panel {
    let db = crate::db_of(s.vol);
    let (src, _, src_at) = src_choices(s.src_n, s.src);
    let (dst, _, dst_at) = dst_choices(s.dst_n, s.dst);
    Panel {
        title: format!("Send \u{2192} {}", s.dest),
        icon: Icon::Volume,
        sections: vec![Section {
            label: s.dest.clone(),
            icon: Icon::Volume,
            rows: vec![
                Row::Slider {
                    id: 1,
                    label: "Volume".into(),
                    v: vol_v(db),
                    text: db_text(db),
                },
                Row::Slider {
                    id: 2,
                    label: "Pan".into(),
                    v: ((s.pan + 1.0) * 0.5).clamp(0.0, 1.0),
                    text: pan_text(s.pan),
                },
                Row::Toggle {
                    id: 3,
                    label: "Mute".into(),
                    on: s.mute,
                },
                Row::Toggle {
                    id: 4,
                    label: "Phase invert".into(),
                    on: s.phase,
                },
                Row::Toggle {
                    id: 5,
                    label: "Mono".into(),
                    on: s.mono,
                },
                Row::Toggle {
                    id: 6,
                    label: "MIDI".into(),
                    on: s.midi_flags & 31 != 31,
                },
                Row::Seg {
                    id: 7,
                    label: "Mode".into(),
                    opts: MODES.iter().map(|m| m.0.to_string()).collect(),
                    cur: mode_index(s.mode),
                },
                Row::Seg {
                    id: 8,
                    label: "From".into(),
                    opts: src,
                    cur: src_at,
                },
                Row::Seg {
                    id: 9,
                    label: "To".into(),
                    opts: dst,
                    cur: dst_at,
                },
            ],
        }],
    }
}

/// Ce qu'un geste du panneau change dans REAPER.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SendEdit {
    /// Les valeurs de l'envoi (`SetTrackSendInfo_Value`).
    pub set: Vec<(&'static CStr, f64)>,
    /// Les canaux a poser sur la destination (une arrivee sur 3/4 d'une
    /// piste stereo).
    pub dest_nchan: Option<i32>,
    /// Un pas d'annulation (le relachement d'un curseur, un choix).
    pub done: bool,
}

/// Le geste `out` du panneau, sur l'envoi `s`.
pub fn send_edit(s: &SendState, out: &Out) -> SendEdit {
    let one = |k: &'static CStr, v: f64| SendEdit {
        set: vec![(k, v)],
        dest_nchan: None,
        done: true,
    };
    let flip = |b: bool| if b { 0.0 } else { 1.0 };
    match *out {
        Out::Slide { id: 1, v, done } => SendEdit {
            set: vec![(c"D_VOL", crate::vol_of(v_db(v)))],
            dest_nchan: None,
            done,
        },
        Out::Slide { id: 2, v, done } => {
            // Au centre a un pour cent pres : le centre.
            let p = (v * 2.0 - 1.0).clamp(-1.0, 1.0);
            let p = if p.abs() < 0.01 { 0.0 } else { p };
            SendEdit {
                set: vec![(c"D_PAN", p)],
                dest_nchan: None,
                done,
            }
        }
        Out::Toggle(3) => one(c"B_MUTE", flip(s.mute)),
        Out::Toggle(4) => one(c"B_PHASE", flip(s.phase)),
        Out::Toggle(5) => one(c"B_MONO", flip(s.mono)),
        Out::Toggle(6) => {
            let on = s.midi_flags & 31 != 31;
            let f = if on {
                (s.midi_flags & !31) | 31
            } else {
                s.midi_flags & !31
            };
            one(c"I_MIDIFLAGS", f as f64)
        }
        Out::Seg(7, i) => one(c"I_SENDMODE", MODES[i.min(MODES.len() - 1)].1 as f64),
        Out::Seg(8, i) => {
            let (_, vals, _) = src_choices(s.src_n, s.src);
            match vals.get(i) {
                Some(&v) => one(c"I_SRCCHAN", v as f64),
                None => SendEdit::default(),
            }
        }
        Out::Seg(9, i) => {
            let (_, vals, _) = dst_choices(s.dst_n, s.dst);
            match vals.get(i) {
                Some(&v) => SendEdit {
                    set: vec![(c"I_DSTCHAN", v as f64)],
                    dest_nchan: nchan_for(s.dst_n, v),
                    done: true,
                },
                None => SendEdit::default(),
            }
        }
        _ => SendEdit::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_panneau_d_un_envoi() {
        let s = SendState {
            dest: "Bass".into(),
            vol: 0.5,
            pan: -0.3,
            mute: false,
            phase: false,
            mono: false,
            midi_flags: 0,
            mode: 0,
            src: 0,
            dst: 0,
            src_n: 2,
            dst_n: 2,
        };
        let p = send_panel(&s);
        assert_eq!(p.title, "Send \u{2192} Bass");
        let rows = &p.sections[0].rows;
        assert!(matches!(&rows[0], Row::Slider { text, .. } if text == "-6.0 dB"));
        assert!(matches!(&rows[1], Row::Slider { text, .. } if text == "30% L"));
        assert!(matches!(&rows[5], Row::Toggle { on: true, .. }), "MIDI on");
        assert!(matches!(&rows[8], Row::Seg { opts, cur: 0, .. } if opts == &["1/2", "3/4"]));
        // Le volume : un aller-retour sans perte ; tout en bas, le silence.
        assert!((v_db(vol_v(-6.0)) + 6.0).abs() < 1e-9);
        assert_eq!(
            send_edit(
                &s,
                &Out::Slide {
                    id: 1,
                    v: 0.0,
                    done: false
                }
            )
            .set[0]
                .1,
            0.0
        );
        // Arriver sur 3/4 d'une piste stereo : elle passe a 4 canaux.
        let e = send_edit(&s, &Out::Seg(9, 1));
        assert_eq!(e.set, vec![(c"I_DSTCHAN", 2.0)]);
        assert_eq!(e.dest_nchan, Some(4));
        assert!(e.done);
        // Couper, inverser la phase, le MIDI, le mode, le depart.
        assert_eq!(send_edit(&s, &Out::Toggle(3)).set, vec![(c"B_MUTE", 1.0)]);
        assert_eq!(send_edit(&s, &Out::Toggle(4)).set, vec![(c"B_PHASE", 1.0)]);
        assert_eq!(
            send_edit(&s, &Out::Toggle(6)).set,
            vec![(c"I_MIDIFLAGS", 31.0)]
        );
        let off = SendState {
            midi_flags: 31 | (3 << 5),
            ..s.clone()
        };
        assert_eq!(
            send_edit(&off, &Out::Toggle(6)).set,
            vec![(c"I_MIDIFLAGS", (3 << 5) as f64)]
        );
        assert_eq!(
            send_edit(&s, &Out::Seg(7, 1)).set,
            vec![(c"I_SENDMODE", 1.0)]
        );
        assert_eq!(
            send_edit(&s, &Out::Seg(8, 1)).set,
            vec![(c"I_SRCCHAN", -1.0)]
        );
        // Le pan au centre a un pour cent pres ; un curseur en route n'est
        // pas un pas d'annulation.
        let e = send_edit(
            &s,
            &Out::Slide {
                id: 2,
                v: 0.502,
                done: false,
            },
        );
        assert_eq!((e.set[0].1, e.done), (0.0, false));
    }

    fn stereo() -> Room {
        Room {
            nchan: 2,
            main: true,
            ..Room::default()
        }
    }

    fn at(mine: Option<usize>, dst: i32) -> Arrive {
        Arrive {
            mine,
            src: 0,
            dst,
            mute: false,
        }
    }

    #[test]
    fn une_ecoute_prend_une_paire_a_elle() {
        // Une piste stereo : 3/4, quatre canaux, et rien de tout cela ne part
        // vers le dossier.
        let p = key_plan(&stereo()).unwrap();
        assert_eq!(
            p,
            KeyPlan {
                pair: 2,
                reuse: None,
                nchan: Some(4),
                main: Some(2)
            }
        );
        assert_eq!(p.pins(), [(2, 0b0100), (3, 0b1000)]);
        assert_eq!(dst_label(p.pair), "3/4");
        // Une autre source est en 3/4 : la suivante va en 5/6, et le dossier
        // ne recoit toujours que 1/2.
        let mut room = Room {
            nchan: 4,
            main_n: 2,
            arrives: vec![at(None, 2)],
            ..stereo()
        };
        let p = key_plan(&room).unwrap();
        assert_eq!((p.pair, p.nchan, p.main), (4, Some(6), None));
        assert_eq!(p.pins(), [(2, 1 << 4), (3, 1 << 5)]);
        // La meme source envoie deja en 5/6 : le meme envoi sert, meme si un
        // autre effet l'ecoute.
        room.arrives.push(at(Some(3), 4));
        room.nchan = 6;
        room.heard = pair_bit(4);
        let p = key_plan(&room).unwrap();
        assert_eq!((p.pair, p.reuse, p.nchan), (4, Some(3), None));
        // Coupe, ou d'un seul canal : il ne sert pas.
        room.arrives[1].mute = true;
        assert_eq!(key_plan(&room).unwrap().pair, 6);
        room.arrives[1] = Arrive {
            src: 1024,
            ..at(Some(3), 4)
        };
        assert_eq!(key_plan(&room).unwrap().pair, 6);
        // Son envoi audible (1/2) n'est pas une ecoute.
        let room = Room {
            arrives: vec![at(Some(0), 0)],
            ..stereo()
        };
        assert_eq!(key_plan(&room).unwrap().reuse, None);
    }

    #[test]
    fn une_paire_occupee_se_laisse() {
        // Un effet d'avant remplit 3/4 ; un autre ecoute 5/6 : 7/8.
        let room = Room {
            nchan: 8,
            main: false,
            filled: pairs_of([0b11, 0b1100]),
            heard: pairs_of([1 << 4, 1 << 5]),
            ..Room::default()
        };
        let p = key_plan(&room).unwrap();
        assert_eq!((p.pair, p.nchan, p.main), (6, None, None));
        // Tout est ecoute : une paire que personne ne remplit suffit.
        let room = Room {
            heard: u32::MAX,
            ..stereo()
        };
        assert_eq!(key_plan(&room).unwrap().pair, 2);
        // Tout est rempli : non.
        let room = Room {
            filled: u32::MAX,
            ..stereo()
        };
        assert_eq!(key_plan(&room), None);
        // Un dossier a qui l'on donnait quatre canaux en garde quatre quand
        // la source arrive en 5/6.
        let room = Room {
            nchan: 4,
            main_n: 4,
            arrives: vec![at(None, 2)],
            ..stereo()
        };
        assert_eq!(key_plan(&room).unwrap().main, None);
    }

    #[test]
    fn qui_arrive_ou() {
        assert_eq!(side_pair(0, 2), Some(2));
        assert_eq!(side_pair(0, 1024 + 5), Some(4));
        assert_eq!(side_pair(0, 0), None);
        assert_eq!(side_pair(-1, 2), None);
        assert_eq!(pairs_of([0b0001, 0b1000]), 0b11);
        // 0 dossier (1, 2) ; 3 seule ; 1 -> 3 par un envoi.
        assert_eq!(parents(&[1, 0, -1, 0]), [None, Some(0), Some(0), None]);
        let edges = [(1, 0), (2, 0), (1, 3)];
        let cols = [Some(0), Some(1), None, Some(3), Some(2)];
        let f = feeds(&cols, &edges);
        assert_eq!(f[1], [0, 3]);
        assert_eq!(f[4], [0]);
        assert!(f[0].is_empty() && f[2].is_empty() && f[3].is_empty());
        // De loin, et une boucle ne bloque pas.
        let f = feeds(&[Some(0), Some(2)], &[(0, 1), (1, 2), (2, 1)]);
        assert_eq!(f, [vec![1], vec![]]);
    }

    #[test]
    fn les_canaux_d_un_envoi() {
        assert_eq!(src_label(-1), "None");
        assert_eq!(src_label(0), "1/2");
        assert_eq!(src_label(2), "3/4");
        assert_eq!(src_label(1024), "1");
        assert_eq!(src_label(1024 + 3), "4");
        assert_eq!(src_label(2048), "1-4");
        assert_eq!(dst_label(0), "1/2");
        assert_eq!(dst_label(2), "3/4");
        assert_eq!(dst_label(1024), "1 mono");
        // Une source stereo : 1/2 et None ; une source a 6 canaux : trois
        // paires ; un canal mono courant s'ajoute.
        let (t, v, at) = src_choices(2, 0);
        assert_eq!(
            (t, v, at),
            (vec!["1/2".into(), "None".into()], vec![0, -1], 0)
        );
        let (t, _, at) = src_choices(6, -1);
        assert_eq!(t, vec!["1/2", "3/4", "5/6", "None"]);
        assert_eq!(at, 3);
        let (t, v, at) = src_choices(2, 1025);
        assert_eq!(t.last().map(String::as_str), Some("2"));
        assert_eq!(v[at], 1025);
        // La destination montre toujours 3/4, meme a 2 canaux.
        let (t, v, at) = dst_choices(2, 0);
        assert_eq!(t, vec!["1/2", "3/4"]);
        assert_eq!((v, at), (vec![0, 2], 0));
        let (_, v, at) = dst_choices(2, 2);
        assert_eq!(v[at], 2);
        // Les canaux qu'il faut pour recevoir.
        assert_eq!(nchan_for(2, 0), None);
        assert_eq!(nchan_for(2, 2), Some(4));
        assert_eq!(nchan_for(4, 2), None);
        assert_eq!(nchan_for(2, 4), Some(6));
        assert_eq!(nchan_for(2, 1024 + 2), Some(4));
    }

    #[test]
    fn les_modes() {
        assert_eq!(MODES[mode_index(0)].1, 0);
        assert_eq!(MODES[mode_index(1)].1, 1);
        assert_eq!(MODES[mode_index(3)].1, 3);
        assert_eq!(mode_index(2), 2);
        assert_eq!(mode_index(8), 0);
    }
}
