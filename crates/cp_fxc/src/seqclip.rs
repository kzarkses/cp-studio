//! Un pattern du sequenceur de la WorkStation rendu en notes : ce que le
//! JSFX « FX Constellation - Sequencer » joue d'un tour, pour en faire un
//! clip MIDI de la Session.
//!
//! LA LOI EST CELLE DU JSFX, operation par operation (`blk_params`, `lane_k`,
//! `lane_pos`, `seq_hash`, `lane_per`, `tsw`, `fire`, `deg_semi`,
//! `seq_mask`), en f64 et dans le meme ordre : les `floor` tombent pareil.
//! `tests/seq_exact.rs` le joue dans le vrai EEL2 et compare.
//!
//! - Un tour : `lane_per` pas de TRIG (sa longueur ; `2n - 2` en
//!   aller-retour), de `stepT = stepB / vitesse de TRIG` noires chacun.
//!   Chaque voie lit son pas a la date du pas de TRIG, avec sa propre
//!   longueur et sa propre vitesse (la polyrythmie).
//! - La hauteur : `tonique + degre de la gamme (PITCH), deplace par l'accord
//!   de la ligne CHORDS (`chords`) + 12 x OCT + transposition`, arrondie, bornee a 0..127 ; la velocite arrondie,
//!   bornee a 1..127 ; le swing retarde les pas impairs.
//! - La duree : GATE % de l'ecart jusqu'au pas suivant (swing compris). Le
//!   JSFX compte en echantillons : `floor(GATE x 0,01 x ecart) - 1`, au moins
//!   16 ; ici en noires, sans ces deux retouches (un ou deux echantillons) ;
//!   une duree nulle devient un tic ([`SLIDE_OVERLAP`]).
//!
//! Ce qui est TRANCHE (le clip ne peut pas tout garder du sequenceur) :
//! - CHANCE devient la probabilite de la note (`prob`, arrondie, 0..100) :
//!   la lane de la Session la tire a chaque passe, comme le JSFX tire chaque
//!   pas. Une chance nulle ne joue jamais : pas de note, un pas muet.
//! - SLIDE : la note tient jusqu'au pas suivant. Le pas suivant joue une
//!   autre hauteur : elle finit un tic apres son debut ([`SLIDE_OVERLAP`]),
//!   pour que la note suivante parte AVANT sa fin (la lane range les fins
//!   avant les debuts a la meme date) : le legato d'un monosynthe, la ou le
//!   MIDI le permet. La meme hauteur, et les deux pas certains : UNE note (le
//!   JSFX ne relance rien), dont la fin suit le pas d'apres (sa duree, son
//!   glisse). Le pas suivant est muet : elle finit a sa date. Le dernier pas
//!   du tour glisse : la note finit au bout du clip (rien ne passe la
//!   boucle). Un pas incertain n'est jamais fondu.
//! - La MUTATION et le DE ne jouent pas : les pas tels qu'ils sont ; MOD A et
//!   MOD B ne sont pas des notes ; le mode Keys = Arp se rend par la gamme
//!   (l'arpege suit des notes tenues) ; les notes entrantes ne transposent
//!   rien.

use crate::chords::{FORCE, Hands, How, Key, Prog, Rhythm};

/// Le nombre de valeurs d'un pattern (`NPV` du JSFX).
pub const NPV: usize = 231;

/// Le recouvrement d'une note glissee sur la suivante (un tic a 960 par
/// noire) : la note suivante part avant la fin de celle-ci.
pub const SLIDE_OVERLAP: f64 = 1.0 / 960.0;

/// Les voies, dans l'ordre du JSFX.
pub const TRIG: usize = 0;
pub const PITCH: usize = 1;
pub const OCT: usize = 2;
pub const VEL: usize = 3;
pub const GATE: usize = 4;
pub const CHANCE: usize = 5;
pub const SLIDE: usize = 6;

/// La place d'une valeur dans un pattern : `head` (0..7 : division, swing,
/// sens, tonique, gamme, octave, transposition), puis neuf voies de 22
/// valeurs (16 pas, longueur, vitesse, mutation, de, bas, haut).
pub mod at {
    pub const RATE: usize = 0;
    pub const SWING: usize = 1;
    pub const DIR: usize = 2;
    pub const ROOT: usize = 3;
    pub const SCALE: usize = 4;
    pub const OCT: usize = 5;
    pub const TRANSP: usize = 6;
    /// La premiere valeur de la voie `l`.
    pub const fn lane(l: usize) -> usize {
        7 + 22 * l
    }
    pub const fn step(l: usize, j: usize) -> usize {
        lane(l) + j
    }
    pub const fn len(l: usize) -> usize {
        lane(l) + 16
    }
    pub const fn spd(l: usize) -> usize {
        lane(l) + 17
    }
    pub const fn mutation(l: usize) -> usize {
        lane(l) + 18
    }
    pub const fn dice(l: usize) -> usize {
        lane(l) + 19
    }
    pub const fn lo(l: usize) -> usize {
        lane(l) + 20
    }
    pub const fn hi(l: usize) -> usize {
        lane(l) + 21
    }
    pub const ARP_ORDER: usize = 205;
    pub const ARP_OCT: usize = 206;
    /// La ligne CHORDS : allumee, sa loi, le nombre d'accords, les accords
    /// (`chords::Prog::values`).
    pub const CHORDS: usize = 207;
    /// Comment ils se jouent (`chords::Hands::values`).
    pub const HANDS: usize = 226;
}

/// `SPDT` : les vitesses d'une voie. Les tiers du JSFX
/// (`0.33333333333333331`...) sont ces quotients au bit pres.
const SPDT: [f64; 9] = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 1.0, 1.5, 2.0, 3.0, 4.0];

/// `RATEB` : les divisions, en noires.
const RATEB: [f64; 9] = [
    0.125,
    1.0 / 6.0,
    0.25,
    1.0 / 3.0,
    0.5,
    2.0 / 3.0,
    1.0,
    2.0,
    4.0,
];

/// La duree d'un pas de TRIG (secondes) : la division `rate` et la vitesse
/// de la voie `spd` telles que leurs curseurs les rangent, au tempo `bpm`.
pub fn step_seconds(rate: f64, spd: f64, bpm: f64) -> f64 {
    let at = |v: f64| jround(v).clamp(0.0, 8.0) as usize;
    RATEB[at(rate)] / SPDT[at(spd)] * 60.0 / bpm.clamp(20.0, 960.0)
}

/// `seq_mask` : les degres de chaque gamme (le bit k : k demi-tons au-dessus
/// de la tonique).
const MASKS: [u32; 16] = [
    4095, 2741, 1453, 1709, 1451, 2773, 1717, 1387, 2477, 2733, 661, 1193, 1257, 1365, 129, 1,
];

/// Le defaut d'un pas de chaque voie, ses bornes de tirage (bas, haut).
const STEP_DEF: [f64; 9] = [1.0, 0.0, 0.0, 100.0, 50.0, 100.0, 0.0, 0.5, 0.5];
const LO_DEF: [f64; 9] = [0.0, 0.0, 0.0, 70.0, 25.0, 50.0, 0.0, 0.0, 0.0];
const HI_DEF: [f64; 9] = [0.75, 7.0, 1.0, 127.0, 90.0, 100.0, 0.2, 1.0, 1.0];
const HEAD_DEF: [f64; 7] = [2.0, 0.0, 0.0, 0.0, 2.0, 4.0, 0.0];

/// Le defaut de la valeur `i` (`PDEF`).
pub fn default_of(i: usize) -> f64 {
    match i {
        0..7 => HEAD_DEF[i],
        7..205 => {
            let (l, j) = ((i - 7) / 22, (i - 7) % 22);
            match j {
                0..16 => STEP_DEF[l],
                16 => 16.0,
                17 => 4.0,
                18 => 0.0,
                19 => 50.0,
                20 => LO_DEF[l],
                _ => HI_DEF[l],
            }
        }
        205 => 0.0,
        206 => 1.0,
        207 => 1.0,
        226 => 0.35,
        227 => 0.9,
        228 => 0.75,
        229 => 1_575_431.0,
        230 => 6_308_224.0,
        _ => 0.0,
    }
}

/// Un pattern : ses 231 valeurs dans l'ordre du JSFX (PATP), et son rythme en
/// coups s'il en a un (sinon, ses seize pas).
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern(pub Vec<f64>, pub Option<Rhythm>);

impl Pattern {
    /// Le parametre (0-base, l'indice de TrackFX_GetParam) de la valeur i :
    /// PATP[i] - 1.
    pub fn param_of(i: usize) -> usize {
        match i {
            0..7 => 3 + i,
            7..205 => 20 + (i - 7),
            205 => 227,
            206 => 228,
            207..226 => 230 + (i - at::CHORDS),
            _ => 251 + (i - at::HANDS),
        }
    }

    /// Le pattern courant lu dans les curseurs : get(p) = la valeur brute du
    /// parametre p. Son rythme en coups n'y est pas : [`Pattern::hitting`].
    pub fn from_params(get: impl Fn(usize) -> f64) -> Pattern {
        let v = (0..NPV).map(|i| get(Pattern::param_of(i)));
        Pattern(v.collect(), None)
    }

    /// Le meme, avec ce rythme en coups (aucun : ses seize pas).
    pub fn hitting(self, r: Option<Rhythm>) -> Pattern {
        Pattern(self.0, r)
    }

    /// Son rythme, en coups.
    pub fn rhythm(&self) -> Rhythm {
        let steps = || Rhythm::of_steps(&self.hands().steps);
        self.1.clone().unwrap_or_else(steps)
    }

    /// Sa ligne CHORDS.
    pub fn prog(&self) -> Prog {
        Prog::of_values(|i| self.get(at::CHORDS + i))
    }

    pub fn set_prog(&mut self, p: &Prog) {
        for (i, v) in p.values().into_iter().enumerate() {
            self.set(at::CHORDS + i, v);
        }
    }

    /// Comment ses accords se jouent.
    pub fn hands(&self) -> Hands {
        Hands::of(self.prog().hands, |i| self.get(at::HANDS + i))
    }

    pub fn set_hands(&mut self, h: &Hands) {
        let mut p = self.prog();
        p.hands = h.bits();
        self.set(at::CHORDS, p.values()[0]);
        for (i, v) in h.values().into_iter().enumerate() {
            self.set(at::HANDS + i, v);
        }
    }

    /// Le meme, sous la grille d'un autre pattern : ses accords, sa tonalite
    /// (la grille globale).
    pub fn under(&self, of: &Pattern) -> Pattern {
        let mut p = self.clone();
        let mut g = self.prog();
        g.list = of.prog().list;
        p.set_prog(&g);
        for i in [at::ROOT, at::SCALE] {
            p.set(i, of.get(i));
        }
        p
    }

    /// Sa tonalite.
    pub fn key(&self) -> Key {
        let law = Law::of(self);
        let d: Vec<i32> = law.degs.iter().map(|x| *x as i32).collect();
        Key::new(jround(self.get(at::ROOT)) as i32, &d, false)
    }

    /// Les defauts (PDEF) : un pattern efface.
    pub fn defaults() -> Pattern {
        Pattern((0..NPV).map(default_of).collect(), None)
    }

    /// La valeur `i` (son defaut si le pattern est trop court).
    pub fn get(&self, i: usize) -> f64 {
        self.0.get(i).copied().unwrap_or_else(|| default_of(i))
    }

    /// Pose la valeur `i` (le pattern s'allonge de ses defauts s'il le faut).
    pub fn set(&mut self, i: usize, v: f64) {
        while self.0.len() <= i {
            let k = self.0.len();
            self.0.push(default_of(k));
        }
        self.0[i] = v;
    }
}

/// Ce que @serialize range : le courant, le masque des patterns definis, les
/// seize (None : jamais defini).
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    pub cur: usize,
    pub mask: u16,
    pub pats: Vec<Option<Pattern>>,
}

/// La marque des donnees du sequenceur (`s_mk`).
const MARK: f64 = 7301.0;

/// Les donnees `<JS_SER` decodees (`chain::js_ser`) : 32 bits d'abord (la
/// marque 7301), sinon 64 bits, comme `convert::sg_sample_path`. Un pattern
/// range plus court que NPV prend ses valeurs manquantes a leur defaut
/// (comme le JSFX) ; une valeur qui manque au bout du flux vaut 0 (le JSFX
/// pose 0 avant de lire).
pub fn bank_of_ser(ser: &[u8]) -> Option<Bank> {
    let f32s: Vec<f64> = ser
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64)
        .collect();
    if f32s.first() == Some(&MARK) {
        return Some(read_bank(&f32s));
    }
    let f64s: Vec<f64> = ser
        .chunks_exact(8)
        .map(|c| f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
        .collect();
    (f64s.first() == Some(&MARK)).then(|| read_bank(&f64s))
}

/// La lecture de @serialize, pas a pas (le flux commence par la marque).
fn read_bank(v: &[f64]) -> Bank {
    let mut pos = 1usize;
    // `s_x = 0 ; file_var(0, s_x)` : une valeur absente reste a son depart.
    let mut next = |start: f64| {
        let x = v.get(pos).copied().unwrap_or(start);
        pos += 1;
        x
    };
    let ver = next(0.0);
    let nv = next(0.0);
    let cur = next(0.0);
    let msk = next(1.0);
    let nv = jround(nv).clamp(0.0, 4096.0) as usize;
    let cur = jround(cur).clamp(0.0, 15.0) as usize;
    let mask = ((jround(msk) as i64 & 65535) as u16) | (1 << cur);
    let mut pats = vec![None; 16];
    for (k, slot) in pats.iter_mut().enumerate() {
        if (mask >> k) & 1 == 0 {
            continue;
        }
        let mut p = Vec::with_capacity(NPV);
        for i in 0..nv {
            let x = next(0.0);
            if i < NPV {
                p.push(x);
            }
        }
        while p.len() < NPV {
            p.push(default_of(p.len()));
        }
        *slot = Some(Pattern(p, None));
    }
    // Depuis la version 2 : les rythmes en coups, dans le meme ordre.
    if ver > 1.5 {
        for p in pats.iter_mut().flatten() {
            if next(0.0) < 0.5 {
                continue;
            }
            let mut w = vec![1.0, next(f64::from(Rhythm::BAR)), next(0.0)];
            let n = (jround(w[2]).max(0.0) as usize).min(Rhythm::MOST);
            w.extend((0..2 * n).map(|_| next(0.0)));
            p.1 = Rhythm::of_words(|i| w.get(i).copied().unwrap_or(0.0));
        }
    }
    Bank { cur, mask, pats }
}

/// Une note rendue, en noires depuis le debut du clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeqNote {
    pub start: f64,
    pub len: f64,
    pub pitch: u8,
    pub vel: u8,
    pub chan: u8,
    /// Probabilite en % (100 : toujours).
    pub prob: u8,
}

/// Un tour rendu : ses notes, sa duree en noires, son nombre de pas de TRIG.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub notes: Vec<SeqNote>,
    pub beats: f64,
    pub steps: usize,
}

/// L'arrondi du JSFX, `floor(x + 0.5)`.
fn jround(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `m_mod` : le reste toujours positif.
fn m_mod(x: f64, n: f64) -> f64 {
    x - (x / n).floor() * n
}

/// `seq_hash` : le hasard du sens « Random », une fonction du pas.
fn seq_hash(k: f64, l: f64) -> f64 {
    let a = m_mod(k, 32768.0);
    let h = m_mod(a * 1103.0 + l * 7919.0 + 12345.0, 32749.0);
    let h = m_mod(h * h + 1013.0, 32749.0);
    (h / 7.0).floor()
}

/// Ce que `blk_params` lit d'un pattern.
struct Law {
    dir: f64,
    step_b: f64,
    step_t: f64,
    swd: f64,
    lena: [f64; 9],
    spdf: [f64; 9],
    degs: Vec<f64>,
    tonic: f64,
    transp: f64,
    /// La ligne CHORDS, si la boucle la suit, et sa tonalite.
    prog: Option<(Prog, Key)>,
}

impl Law {
    fn of(p: &Pattern) -> Law {
        let dir = jround(p.get(at::DIR));
        let ri = jround(p.get(at::RATE)).clamp(0.0, 8.0);
        let step_b = RATEB[ri as usize];
        let mut lena = [16.0; 9];
        let mut spdf = [1.0; 9];
        for l in 0..9 {
            lena[l] = jround(p.get(at::len(l))).clamp(1.0, 16.0);
            let si = jround(p.get(at::spd(l))).clamp(0.0, 8.0);
            spdf[l] = SPDT[si as usize];
        }
        let step_t = step_b / spdf[0];
        let swd = p.get(at::SWING) * 0.005 * step_t;
        let sc = jround(p.get(at::SCALE));
        // `seq_mask` : sous 0,5 la chromatique, au-dela de 14,5 les octaves.
        let mask = if sc < 0.5 {
            MASKS[0]
        } else if sc >= 14.5 {
            MASKS[15]
        } else {
            MASKS[sc as usize]
        };
        let mut degs: Vec<f64> = (0..12)
            .filter(|k| (mask >> k) & 1 != 0)
            .map(|k| k as f64)
            .collect();
        if degs.is_empty() {
            degs.push(0.0);
        }
        let root = jround(p.get(at::ROOT));
        let prog = p.prog();
        let prog = prog.plays().then(|| {
            let d: Vec<i32> = degs.iter().map(|x| *x as i32).collect();
            (prog, Key::new(root as i32, &d, false))
        });
        Law {
            dir,
            step_b,
            step_t,
            swd,
            lena,
            spdf,
            degs,
            tonic: 12.0 * (jround(p.get(at::OCT)) + 1.0) + root,
            transp: jround(p.get(at::TRANSP)),
            prog,
        }
    }

    /// `ch_under` : une note a `w` demi-tons de la tonique, sous l'accord de
    /// la date `t`.
    fn under(&self, w: f64, t: f64) -> f64 {
        let Some((p, k)) = &self.prog else { return w };
        match p.at_beat(t) {
            Some(i) => f64::from(k.under(w as i32, &p.list[i], p.follow)),
            None => w,
        }
    }

    /// `lane_per` : la periode d'une voie de n pas.
    fn per(&self, n: f64) -> f64 {
        if self.dir > 1.5 && self.dir < 2.5 {
            if n > 1.0 { 2.0 * n - 2.0 } else { 1.0 }
        } else {
            n
        }
    }

    /// `lane_pos` : le pas joue au pas absolu k.
    fn pos(&self, l: usize, k: f64, n: f64) -> f64 {
        if self.dir < 0.5 {
            m_mod(k, n)
        } else if self.dir < 1.5 {
            n - 1.0 - m_mod(k, n)
        } else if self.dir < 2.5 {
            if n < 2.0 {
                0.0
            } else {
                let i = m_mod(k, 2.0 * n - 2.0);
                if i < n { i } else { 2.0 * n - 2.0 - i }
            }
        } else {
            m_mod(seq_hash(k, l as f64), n)
        }
    }

    /// `lane_k` puis `lane_pos` : le pas de la voie l au temps t (noires).
    fn step_of(&self, l: usize, t: f64) -> usize {
        let k = (t * self.spdf[l] / self.step_b + 0.000001).floor();
        self.pos(l, k, self.lena[l]) as usize
    }

    /// `tsw` : la date d'un pas de TRIG, swing compris.
    fn tsw(&self, k: f64) -> f64 {
        k * self.step_t + if m_mod(k, 2.0) > 0.5 { self.swd } else { 0.0 }
    }

    /// `deg_semi` : les demi-tons du degre d.
    fn deg_semi(&self, d: f64) -> f64 {
        let n = self.degs.len() as f64;
        let d = jround(d);
        let oc = (d / n).floor();
        let i = d - oc * n;
        oc * 12.0 + self.degs[i as usize]
    }
}

/// Un pas de TRIG lu : ce qu'il jouerait.
struct Step {
    /// 0 : muet (TRIG eteint, ou chance nulle).
    prob: u8,
    pitch: u8,
    vel: u8,
    /// La date (noires, absolue) et la duree de son GATE.
    t: f64,
    gate: f64,
    slide: bool,
}

fn step_at(p: &Pattern, law: &Law, k: usize) -> Step {
    let kf = k as f64;
    let t_t = kf * law.step_t;
    let sp = |l: usize| p.get(at::step(l, law.step_of(l, t_t)));
    let t = law.tsw(kf);
    let mut prob = 0u8;
    if sp(TRIG) > 0.5 {
        let pr = sp(CHANCE);
        prob = if pr >= 100.0 {
            100
        } else if pr <= 0.0 {
            0
        } else {
            jround(pr).clamp(1.0, 99.0) as u8
        };
    }
    let nt =
        law.tonic + law.under(law.deg_semi(sp(PITCH)), t_t) + 12.0 * jround(sp(OCT)) + law.transp;
    let pitch = jround(nt).clamp(0.0, 127.0) as u8;
    let vel = jround(sp(VEL)).clamp(1.0, 127.0) as u8;
    let gate = (sp(GATE) * 0.01 * (law.tsw(kf + 1.0) - t)).max(SLIDE_OVERLAP);
    Step {
        prob,
        pitch,
        vel,
        t,
        gate,
        slide: sp(SLIDE) > 0.5,
    }
}

/// Les notes qu'un tour du pattern joue (transport depuis le temps 0, sans
/// note entrante), en noires ; chan 0..15. Sous des accords, le tour est
/// celui de la suite ([`round`]).
pub fn render(p: &Pattern, chan: u8) -> Rendered {
    render_span(p, chan, 0, round(p))
}

/// CE QU'UN CLIP PREND DU PATTERN : ses accords, sa boucle, ou les deux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Take {
    pub chords: bool,
    pub looped: bool,
}

/// LE CLIP D'UN PATTERN, au tempo `bpm` (le gratte se compte en secondes).
/// Avec ses accords, il dure la suite entiere ; la boucle seule, un tour
/// ([`round`]). Sans accord ecrit, la boucle reste.
pub fn clip(p: &Pattern, chan: u8, take: Take, bpm: f64) -> Rendered {
    let law = Law::of(p);
    let total = f64::from(p.prog().total()) / 4.0;
    if !take.chords || total <= 0.0 {
        return render(p, chan);
    }
    let mut out = render_chords(p, chan, bpm);
    if take.looped {
        // Assez de pas pour couvrir la suite ; ce qui depasse se coupe.
        let steps = ((total / law.step_t - 1e-6).ceil() as usize).max(1);
        let l = render_span(p, chan, 0, steps);
        let mut all: Vec<SeqNote> = l
            .notes
            .into_iter()
            .filter(|n| n.start < total - 1e-6)
            .map(|n| SeqNote {
                len: n.len.min(total - n.start),
                ..n
            })
            .collect();
        all.append(&mut out.notes);
        out.notes = all;
        out.steps = steps;
        weave(&mut out.notes);
    }
    out
}

/// Le nom d'un clip fait de ces patterns (0-base) : « Pattern 1 + 2 ».
pub fn clip_name(ks: &[u8]) -> String {
    let l: Vec<String> = ks.iter().map(|k| (k + 1).to_string()).collect();
    format!("Pattern {}", l.join(" + "))
}

/// Plusieurs patterns bout a bout.
pub fn join(parts: Vec<Rendered>) -> Rendered {
    let mut out = Rendered {
        notes: Vec::new(),
        beats: 0.0,
        steps: 0,
    };
    for r in parts {
        out.notes.extend(r.notes.into_iter().map(|n| SeqNote {
            start: n.start + out.beats,
            ..n
        }));
        out.beats += r.beats;
        out.steps += r.steps;
    }
    out
}

/// LA BOUCLE ET LES ACCORDS SUR LA MEME NOTE : une piste MIDI n'en tient
/// qu'une. Celle qui part coupe celle d'avant, et la plus longue des deux
/// tient ; parties ensemble, une seule (`n_send` du JSFX).
fn weave(notes: &mut Vec<SeqNote>) {
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut open: [Option<usize>; 128] = [None; 128];
    let mut dead = vec![false; notes.len()];
    for i in 0..notes.len() {
        let n = notes[i];
        let slot = &mut open[usize::from(n.pitch & 127)];
        if let Some(j) = *slot {
            let end = notes[j].start + notes[j].len;
            // Une note glissee mord d'un tic sur la suivante : elle reste.
            if end > n.start + 1.5 * SLIDE_OVERLAP {
                notes[j].len = n.start - notes[j].start;
                dead[j] = notes[j].len < 1e-6;
                notes[i].len = n.len.max(end - n.start);
                if dead[j] {
                    notes[i].vel = notes[j].vel;
                }
            }
        }
        *slot = Some(i);
    }
    let mut i = 0;
    notes.retain(|_| {
        i += 1;
        !dead[i - 1]
    });
}

/// LES ACCORDS D'UN PATTERN, un tour de la suite depuis le temps 0
/// (`cp_step`, `cp_strike` du JSFX), au tempo `bpm`.
pub fn render_chords(p: &Pattern, chan: u8, bpm: f64) -> Rendered {
    let (prog, h) = (p.prog(), p.hands());
    let beat = bpm.clamp(20.0, 960.0) / 60.0;
    let key = p.key();
    let tr = {
        let d = (jround(p.get(at::TRANSP)) as i32).rem_euclid(12);
        if d > 6 { d - 12 } else { d }
    };
    let notes = key.chain(&prog.list, &h, tr);
    let total = prog.total();
    // Le swing de la boucle retarde les seiziemes impairs.
    let swing = p.get(at::SWING) * 0.005;
    let date = |k: u32| (f64::from(k) + if k % 2 == 1 { swing } else { 0.0 }) * 0.25;
    // Entre deux seiziemes, les coups s'etirent avec eux (`c_date`), en 48es.
    let step = u32::from(Rhythm::STEP);
    let fine = |x: u32| {
        let (k, f) = (x / step, f64::from(x % step) / f64::from(step));
        date(k) + (date(k + 1) - date(k)) * f
    };
    // Les frappes : date, duree, force, accord.
    let mut hits: Vec<(f64, f64, f64, usize)> = Vec::new();
    let mut a = 0;
    for (i, c) in prog.list.iter().enumerate() {
        let n = u32::from(c.n);
        if let (How::Rhythm, Some(r)) = (h.how, &p.1) {
            // Le motif tourne depuis le debut de la suite ; un coup s'arrete
            // avec son accord.
            let (from, to) = (a * step, (a + n) * step);
            let one = u32::from(r.len);
            for z in (from / one)..=(to / one) {
                for x in r.played() {
                    let at = z * one + u32::from(x.at);
                    if (from..to).contains(&at) {
                        let end = (at + u32::from(x.len)).min(to);
                        let len = ((fine(end) - fine(at)) * h.gate).max(0.0625);
                        hits.push((fine(at), len, f64::from(x.force) / 127.0, i));
                    }
                }
            }
        } else if h.how == How::Rhythm {
            let lv = |k: u32| h.steps[(k % 16) as usize];
            for q in (0..n).filter(|q| lv(a + q) > 0) {
                let run = (1..16)
                    .find(|r| q + r >= n || lv(a + q + r) > 0)
                    .unwrap_or(16);
                let len = ((date(a + q + run) - date(a + q)) * h.gate).max(0.0625);
                hits.push((date(a + q), len, f64::from(lv(a + q)) / f64::from(FORCE), i));
            }
        } else {
            let len = f64::from(n) * (0.35 + 0.65 * h.gate) * 0.25;
            hits.push((date(a), len, 1.0, i));
        }
        a += n;
    }
    let end = f64::from(total) / 4.0;
    let mut out = Vec::new();
    for (k, (t, len, f, i)) in hits.iter().enumerate() {
        // Une frappe coupe la precedente ; la derniere, le bout du clip.
        let cut = hits.get(k + 1).map_or(end, |n| n.0);
        for (j, m) in notes[*i].iter().enumerate() {
            let g = j as f64 * h.gap() * beat;
            let (s, e) = (t + g, (t + len.max(g + 0.05 * beat)).min(cut));
            if e - s > 1e-6 {
                out.push(SeqNote {
                    start: s,
                    len: e - s,
                    pitch: *m,
                    vel: h.velocity(*f),
                    chan: chan.min(15),
                    prob: 100,
                });
            }
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    Rendered {
        notes: out,
        beats: end,
        steps: total as usize,
    }
}

/// Les pas de TRIG d'un tour. Sous des accords : assez de boucles pour que la
/// boucle et la suite retombent ensemble sur leur debut ; au-dela de
/// [`ROUND_BARS`] mesures, les boucles qui couvrent la suite une fois.
pub fn round(p: &Pattern) -> usize {
    let law = Law::of(p);
    let per = law.per(law.lena[TRIG]) as usize;
    let Some((prog, _)) = &law.prog else {
        return per;
    };
    let one = per as f64 * law.step_t;
    let all = f64::from(prog.total()) / 4.0;
    let most = ((ROUND_BARS * 4.0 / one).floor() as usize).max(1);
    let meets = |m: &usize| {
        let x = *m as f64 * one / all;
        x > 0.5 && (x - x.round()).abs() < 1e-6
    };
    per * (1..=most)
        .find(meets)
        .unwrap_or_else(|| ((all / one - 1e-6).ceil() as usize).max(1))
}

/// Un tour sous des accords, au plus (en mesures de quatre noires).
pub const ROUND_BARS: f64 = 64.0;

/// Un tour de la boucle telle qu'elle est ecrite, sans ses accords : la
/// hauteur de chaque pas (aucune : il est muet) et sa duree en noires.
pub fn melody(p: &Pattern) -> Vec<(Option<u8>, f64)> {
    let mut law = Law::of(p);
    law.prog = None;
    (0..law.per(law.lena[TRIG]) as usize)
        .map(|k| {
            let s = step_at(p, &law, k);
            ((s.prob > 0).then_some(s.pitch), law.step_t)
        })
        .collect()
}

/// `steps` pas de TRIG a partir du pas absolu `from` (le transport parti du
/// temps 0) : les dates sont comptees depuis `from x stepT`. Plusieurs tours
/// d'affilee rendent ce qu'un tour seul ne voit pas (les voies d'une autre
/// longueur continuent, une note glissee passe d'un tour a l'autre).
pub fn render_span(p: &Pattern, chan: u8, from: usize, steps: usize) -> Rendered {
    let law = Law::of(p);
    let chan = chan.min(15);
    let origin = from as f64 * law.step_t;
    let end = (from + steps) as f64 * law.step_t;
    let mut notes: Vec<SeqNote> = Vec::new();
    // La note glissee qui attend le pas suivant (son rang).
    let mut held: Option<usize> = None;
    for k in from..from + steps {
        let s = step_at(p, &law, k);
        let plays = s.prob > 0;
        if let Some(h) = held.take() {
            let n = notes[h];
            if plays && s.prob == 100 && n.prob == 100 && s.pitch == n.pitch {
                // La meme hauteur, certaine : la note continue.
                let fin = if s.slide { end } else { s.t + s.gate };
                notes[h].len = fin - origin - n.start;
                if s.slide {
                    held = Some(h);
                }
                continue;
            }
            let at = if plays && s.pitch != n.pitch {
                s.t + SLIDE_OVERLAP
            } else {
                s.t
            };
            notes[h].len = at - origin - n.start;
        }
        if !plays {
            continue;
        }
        let len = if s.slide { end - s.t } else { s.gate };
        notes.push(SeqNote {
            start: s.t - origin,
            len,
            pitch: s.pitch,
            vel: s.vel,
            chan,
            prob: s.prob,
        });
        if s.slide {
            held = Some(notes.len() - 1);
        }
    }
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    Rendered {
        notes,
        beats: end - origin,
        steps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pat() -> Pattern {
        Pattern::defaults()
    }

    /// Toutes les voies a 16 pas, sans glisse, chance 100.
    fn steps(p: &mut Pattern, l: usize, v: &[f64]) {
        for (j, x) in v.iter().enumerate() {
            p.set(at::step(l, j), *x);
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_tables_match_the_jsfx() {
        assert_eq!(Pattern::param_of(0), 3);
        assert_eq!(Pattern::param_of(6), 9);
        assert_eq!(Pattern::param_of(7), 20);
        assert_eq!(Pattern::param_of(29), 42);
        assert_eq!(Pattern::param_of(204), 217);
        assert_eq!(Pattern::param_of(205), 227);
        assert_eq!(Pattern::param_of(206), 228);
        let d = Pattern::defaults();
        assert_eq!(d.0.len(), NPV);
        assert_eq!(d.get(at::RATE), 2.0);
        assert_eq!(d.get(at::SCALE), 2.0);
        assert_eq!(d.get(at::OCT), 4.0);
        assert_eq!(d.get(at::hi(TRIG)), 0.75);
        assert_eq!(d.get(at::hi(PITCH)), 7.0);
        assert_eq!(d.get(at::lo(VEL)), 70.0);
        assert_eq!(d.get(at::step(VEL, 3)), 100.0);
        assert_eq!(d.get(at::step(GATE, 15)), 50.0);
        assert_eq!(d.get(at::hi(SLIDE)), 0.2);
        assert_eq!(d.get(at::step(8, 0)), 0.5);
        assert_eq!(d.get(at::ARP_ORDER), 0.0);
        assert_eq!(d.get(at::ARP_OCT), 1.0);
        let p = Pattern::from_params(|k| k as f64);
        assert_eq!(p.get(0), 3.0);
        assert_eq!(p.get(205), 227.0);
        assert_eq!((p.get(207), p.get(225)), (230.0, 248.0));
        assert_eq!((p.get(at::HANDS), p.get(NPV - 1)), (251.0, 255.0));
        assert_eq!(d.hands(), Hands::default());
    }

    #[test]
    fn the_default_pattern_is_sixteen_sixteenths() {
        let r = render(&pat(), 0);
        assert_eq!(r.steps, 16);
        assert!(close(r.beats, 4.0));
        assert_eq!(r.notes.len(), 16);
        for (k, n) in r.notes.iter().enumerate() {
            assert!(close(n.start, k as f64 * 0.25));
            assert!(close(n.len, 0.125));
            // C minor, octave 4 : la tonique de l'octave 4 est 60.
            assert_eq!(n.pitch, 60);
            assert_eq!((n.vel, n.chan, n.prob), (100, 0, 100));
        }
        assert_eq!(render(&pat(), 20).notes[0].chan, 15);
    }

    #[test]
    fn degrees_octaves_and_transposition() {
        let mut p = pat();
        // Mineur naturel : 0 2 3 5 7 8 10.
        steps(
            &mut p,
            PITCH,
            &[0.0, 1.0, 2.0, 6.0, 7.0, 8.0, -1.0, -7.0, -8.0, 14.0],
        );
        steps(&mut p, OCT, &[0.0, 0.0, 0.0, 0.0, 0.0, 1.0, -1.0, 0.0, 2.0]);
        p.set(at::TRANSP, 2.0);
        p.set(at::ROOT, 9.0); // A
        p.set(at::OCT, 3.0); // tonique 57
        let r = render(&p, 0);
        let got: Vec<u8> = r.notes.iter().take(10).map(|n| n.pitch).collect();
        let t = 57 + 2;
        assert_eq!(
            got,
            vec![
                t,
                t + 2,
                t + 3,
                t + 10,
                t + 12,
                t + 14 + 12,
                t - 2 - 12,
                t - 12,
                t - 14 + 24,
                t + 24
            ]
        );
        // Les bornes : tout en haut, tout en bas.
        let mut p = pat();
        p.set(at::OCT, 8.0);
        steps(&mut p, OCT, &[2.0]);
        steps(&mut p, PITCH, &[14.0]);
        assert_eq!(render(&p, 0).notes[0].pitch, 127);
        let mut p = pat();
        p.set(at::OCT, 0.0);
        p.set(at::TRANSP, -24.0);
        steps(&mut p, OCT, &[-2.0]);
        assert_eq!(render(&p, 0).notes[0].pitch, 0);
        // La velocite bornee.
        let mut p = pat();
        steps(&mut p, VEL, &[0.0, 200.0, 63.6]);
        let r = render(&p, 0);
        assert_eq!(
            (r.notes[0].vel, r.notes[1].vel, r.notes[2].vel),
            (1, 127, 64)
        );
    }

    #[test]
    fn scales_like_seq_mask() {
        let mut p = pat();
        steps(&mut p, PITCH, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        let first = |p: &Pattern| -> Vec<u8> {
            render(p, 0).notes.iter().take(6).map(|n| n.pitch).collect()
        };
        p.set(at::SCALE, 0.0);
        assert_eq!(first(&p), vec![60, 61, 62, 63, 64, 65]);
        p.set(at::SCALE, 1.0);
        assert_eq!(first(&p), vec![60, 62, 64, 65, 67, 69]);
        // Pentatonique majeure : 0 2 4 7 9.
        p.set(at::SCALE, 10.0);
        assert_eq!(first(&p), vec![60, 62, 64, 67, 69, 72]);
        // Quintes, octaves, et au-dela de la table : les octaves.
        p.set(at::SCALE, 14.0);
        assert_eq!(first(&p), vec![60, 67, 72, 79, 84, 91]);
        p.set(at::SCALE, 15.0);
        assert_eq!(first(&p)[..3], [60, 72, 84]);
        p.set(at::SCALE, 40.0);
        assert_eq!(first(&p)[..3], [60, 72, 84]);
        p.set(at::SCALE, -3.0);
        assert_eq!(first(&p)[..3], [60, 61, 62]);
    }

    #[test]
    fn rates_triplets_and_the_trig_speed() {
        let mut p = pat();
        p.set(at::RATE, 1.0); // 1/16T
        let r = render(&p, 0);
        assert!(close(r.beats, 16.0 / 6.0));
        assert!(close(r.notes[3].start, 0.5));
        p.set(at::RATE, 8.0); // une mesure
        p.set(at::len(TRIG), 3.0);
        let r = render(&p, 0);
        assert_eq!(r.steps, 3);
        assert!(close(r.beats, 12.0));
        assert!(close(r.notes[1].len, 2.0));
        // TRIG a 2x : des pas deux fois plus courts.
        let mut p = pat();
        p.set(at::spd(TRIG), 6.0);
        let r = render(&p, 0);
        assert!(close(r.beats, 2.0));
        assert!(close(r.notes[1].start, 0.125));
        // Hors bornes : la division et la longueur sont tenues.
        let mut p = pat();
        p.set(at::RATE, 12.0);
        p.set(at::len(TRIG), 40.0);
        assert!(close(render(&p, 0).beats, 64.0));
        p.set(at::len(TRIG), -2.0);
        assert_eq!(render(&p, 0).steps, 1);
    }

    #[test]
    fn polyrhythm_each_lane_its_length_and_speed() {
        let mut p = pat();
        steps(&mut p, PITCH, &[0.0, 1.0, 2.0]);
        p.set(at::len(PITCH), 3.0);
        let r = render(&p, 0);
        let got: Vec<u8> = r.notes.iter().map(|n| n.pitch).collect();
        let tri = [60u8, 62, 63];
        let want: Vec<u8> = (0..16).map(|k| tri[k % 3]).collect();
        assert_eq!(got, want);
        // PITCH a 1/2x : chaque degre tient deux pas.
        let mut p = pat();
        steps(&mut p, PITCH, &[0.0, 1.0, 2.0, 3.0]);
        p.set(at::spd(PITCH), 2.0);
        let got: Vec<u8> = render(&p, 0)
            .notes
            .iter()
            .take(6)
            .map(|n| n.pitch)
            .collect();
        assert_eq!(got, vec![60, 60, 62, 62, 63, 63]);
        // Deux tours d'affilee : la voie de 3 continue (16 = 3 x 5 + 1).
        let mut p = pat();
        steps(&mut p, PITCH, &[0.0, 1.0, 2.0]);
        p.set(at::len(PITCH), 3.0);
        let two = render_span(&p, 0, 0, 32);
        assert_eq!(two.notes[16].pitch, tri[16 % 3]);
        let second = render_span(&p, 0, 16, 16);
        assert!(close(second.notes[0].start, 0.0));
        assert_eq!(second.notes[0].pitch, tri[1]);
    }

    #[test]
    fn directions_and_their_periods() {
        let mut p = pat();
        steps(&mut p, PITCH, &[0.0, 1.0, 2.0, 3.0]);
        p.set(at::len(TRIG), 4.0);
        p.set(at::len(PITCH), 4.0);
        let pitches =
            |p: &Pattern| -> Vec<u8> { render(p, 0).notes.iter().map(|n| n.pitch).collect() };
        p.set(at::DIR, 1.0);
        assert_eq!(pitches(&p), vec![65, 63, 62, 60]);
        p.set(at::DIR, 2.0);
        let r = render(&p, 0);
        assert_eq!(r.steps, 6);
        assert_eq!(pitches(&p), vec![60, 62, 63, 65, 63, 62]);
        // Aller-retour d'un seul pas : une periode de 1.
        p.set(at::len(TRIG), 1.0);
        assert_eq!(render(&p, 0).steps, 1);
        // Le hasard : une fonction du pas (le meme a chaque rendu).
        p.set(at::DIR, 3.0);
        p.set(at::len(TRIG), 16.0);
        let a = pitches(&p);
        assert_eq!(a, pitches(&p));
        let degs = [60u8, 62, 63, 65];
        for (k, x) in a.iter().enumerate() {
            let want = degs[m_mod(seq_hash(k as f64, 1.0), 4.0) as usize];
            assert_eq!(*x, want, "pas {k}");
        }
        assert!(a.iter().any(|&x| x != a[0]));
    }

    #[test]
    fn swing_delays_the_odd_steps() {
        let mut p = pat();
        p.set(at::SWING, 50.0);
        let r = render(&p, 0);
        // swd = 50 x 0,005 x 0,25 = 0,0625.
        assert!(close(r.notes[0].start, 0.0));
        assert!(close(r.notes[1].start, 0.3125));
        assert!(close(r.notes[2].start, 0.5));
        // GATE 50 % de l'ecart jusqu'au pas suivant.
        assert!(close(r.notes[0].len, 0.5 * 0.3125));
        assert!(close(r.notes[1].len, 0.5 * 0.1875));
        assert!(close(r.beats, 4.0));
    }

    #[test]
    fn chance_is_the_probability() {
        let mut p = pat();
        steps(&mut p, CHANCE, &[0.0, 50.0, 100.0, 120.0, 0.2, 99.6]);
        steps(&mut p, TRIG, &[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0]);
        let r = render(&p, 0);
        let probs: Vec<u8> = r.notes.iter().take(4).map(|n| n.prob).collect();
        assert_eq!(probs, vec![50, 100, 100, 1]);
        assert!(close(r.notes[0].start, 0.25));
        assert_eq!(r.notes[4].prob, 99);
        // TRIG eteint au pas 6 : 16 - 1 (chance nulle) - 1.
        assert_eq!(r.notes.len(), 14);
    }

    #[test]
    fn slide_merges_ties_and_overlaps() {
        let mut p = pat();
        p.set(at::len(TRIG), 8.0);
        // 0 glisse vers 1 (autre hauteur) : legato ; 2 glisse vers 3 (meme
        // hauteur) : une note ; 4 glisse vers 5 muet ; 7 glisse au bout.
        steps(&mut p, PITCH, &[0.0, 1.0, 2.0, 2.0, 3.0, 0.0, 0.0, 4.0]);
        steps(&mut p, SLIDE, &[1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0]);
        steps(&mut p, TRIG, &[1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0]);
        let r = render(&p, 0);
        let n = &r.notes;
        assert_eq!(n.len(), 6);
        assert!(close(n[0].len, 0.25 + SLIDE_OVERLAP));
        assert_eq!(n[1].pitch, 62);
        assert!(close(n[1].len, 0.125));
        // La note fondue : du pas 2 a la fin du GATE du pas 3.
        assert!(close(n[2].start, 0.5));
        assert!(close(n[2].len, 0.25 + 0.125));
        assert!(close(n[3].start, 1.0));
        assert!(close(n[3].len, 0.25));
        assert!(close(n[4].start, 1.5));
        assert!(close(n[5].start, 1.75));
        assert!(close(n[5].start + n[5].len, r.beats));
        // Une suite incertaine n'est pas fondue.
        steps(&mut p, CHANCE, &[100.0, 100.0, 100.0, 50.0]);
        let r = render(&p, 0);
        assert_eq!(r.notes.len(), 7);
        assert!(close(r.notes[2].len, 0.25));
        assert_eq!(r.notes[3].prob, 50);
        // Glisse vers une hauteur incertaine mais autre : le legato.
        steps(&mut p, PITCH, &[0.0, 1.0, 2.0, 5.0]);
        let r = render(&p, 0);
        assert!(close(r.notes[2].len, 0.25 + SLIDE_OVERLAP));
        // Une chaine fondue sur trois pas, puis le legato.
        let mut p = pat();
        p.set(at::len(TRIG), 4.0);
        steps(&mut p, PITCH, &[0.0, 0.0, 0.0, 1.0]);
        steps(&mut p, SLIDE, &[1.0, 1.0, 1.0, 0.0]);
        let r = render(&p, 0);
        assert_eq!(r.notes.len(), 2);
        assert!(close(r.notes[0].len, 0.75 + SLIDE_OVERLAP));
    }

    #[test]
    fn a_zero_gate_is_a_tick() {
        let mut p = pat();
        steps(&mut p, GATE, &[0.0]);
        assert!(close(render(&p, 0).notes[0].len, SLIDE_OVERLAP));
    }

    fn ser_f32(v: &[f64]) -> Vec<u8> {
        v.iter().flat_map(|x| (*x as f32).to_le_bytes()).collect()
    }

    fn ser_f64(v: &[f64]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    /// Les seize pas ou les memes en coups : les memes notes.
    #[test]
    fn steps_become_hits_without_a_sound() {
        let mut p = pat();
        p.set(at::SWING, 40.0);
        let list = [(0, 16), (5, 6), (2, 10), (6, 16), (4, 3)];
        p.set_prog(&Prog {
            list: list
                .map(|(d, n)| crate::chords::Chord::new(d, 0, n))
                .to_vec(),
            ..Prog::default()
        });
        p.set_hands(&Hands {
            how: How::Rhythm,
            ..Hands::default()
        });
        let a = render_chords(&p, 0, 120.0);
        let b = render_chords(&p.clone().hitting(Some(p.rhythm())), 0, 120.0);
        assert_eq!(a.notes.len(), b.notes.len());
        assert!(a.notes.len() > 60);
        for (a, b) in a.notes.iter().zip(&b.notes) {
            assert_eq!(a.pitch, b.pitch);
            assert!(
                close(a.start, b.start) && close(a.len, b.len),
                "{a:?} {b:?}"
            );
            assert!(a.vel.abs_diff(b.vel) <= 1, "{a:?} {b:?}");
        }
    }

    #[test]
    fn the_bank_from_serialize() {
        let mut a = pat();
        a.set(at::RATE, 4.0);
        a.set(at::step(PITCH, 3), 5.0);
        let mut b = pat();
        b.set(at::step(VEL, 0), 33.0);
        let mut v = vec![7301.0, 1.0, NPV as f64, 2.0, (1 | 4) as f64];
        v.extend(&a.0);
        v.extend(&b.0);
        // En 32 bits, les valeurs passent par f32 (0,2 n'y tombe pas juste).
        let f32p = |p: &Pattern| Pattern(p.0.iter().map(|x| *x as f32 as f64).collect(), None);
        for (bytes, a, b) in [
            (ser_f32(&v), f32p(&a), f32p(&b)),
            (ser_f64(&v), a.clone(), b.clone()),
        ] {
            let bank = bank_of_ser(&bytes).unwrap();
            assert_eq!(bank.cur, 2);
            assert_eq!(bank.mask, 5);
            assert_eq!(bank.pats.len(), 16);
            assert_eq!(bank.pats[0].as_ref(), Some(&a));
            assert_eq!(bank.pats[1], None);
            assert_eq!(bank.pats[2].as_ref(), Some(&b));
        }
        // Le courant est toujours defini ; un pattern plus court prend ses
        // defauts ; un plus long perd sa queue.
        let mut v = vec![7301.0, 1.0, 10.0, 3.0, 0.0];
        v.extend([5.0; 10]);
        let bank = bank_of_ser(&ser_f32(&v)).unwrap();
        assert_eq!(bank.mask, 8);
        let p = bank.pats[3].as_ref().unwrap();
        assert_eq!(p.get(9), 5.0);
        assert_eq!(p.get(10), default_of(10));
        assert_eq!(p.0.len(), NPV);
        let mut v = vec![7301.0, 1.0, (NPV + 3) as f64, 0.0, 1.0];
        v.extend(&a.0);
        v.extend([9.0; 3]);
        let bank = bank_of_ser(&ser_f64(&v)).unwrap();
        assert_eq!(bank.pats[0].as_ref(), Some(&a));
        // Depuis la version 2, chaque pattern defini dit son rythme.
        let r = Rhythm::rolled(1536, 32, || 0.2);
        let mut v = vec![7301.0, 2.0, NPV as f64, 0.0, 5.0];
        v.extend(&a.0);
        v.extend(&b.0);
        v.push(0.0);
        v.extend(r.words());
        let bank = bank_of_ser(&ser_f64(&v)).unwrap();
        assert_eq!(bank.pats[0].as_ref(), Some(&a));
        assert_eq!(bank.pats[2], Some(b.clone().hitting(Some(r))));
        // Sans la marque : rien.
        assert!(bank_of_ser(&ser_f32(&[7300.0, 1.0])).is_none());
        assert!(bank_of_ser(&[]).is_none());
    }
}
