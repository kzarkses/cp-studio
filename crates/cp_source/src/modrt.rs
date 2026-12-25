//! Le moteur de la modulation interne et de l'ampli en forme (voir
//! [`crate::modu`] et `cp_shape::amp`) : ce que le fil audio fait de la
//! table.
//!
//! # Ou courent les formes
//!
//! - Une forme LOOP est GLOBALE : un coeur pour toutes les voix (elle ne
//!   suit pas les notes ; calee, sa position est `beat / division`, comme sa
//!   copie dans le JSFX de la piste : la meme valeur ; libre, elle repart au
//!   Play, comme elle).
//! - TRIGGER, ONE-SHOT et SUSTAIN courent PAR VOIX : chacune repart a la note
//!   de sa voix (au rang de cette note depuis le Play, pour le hasard) et
//!   relache a sa fin.
//!
//! # A l'echantillon ou au rythme de controle
//!
//! Une forme se calcule a chaque echantillon (`Core::render`) quand elle mene
//! une destination qui s'entend a l'echantillon ([`crate::modu::Dst::audio`] :
//! la hauteur, la FM, l'amplitude, la coupure) ou quand elle est RAPIDE : plus
//! de [`FAST_SEGS`] segments par seconde (passes par seconde x segments). Sinon
//! elle se calcule a la fin de chaque tick (32 echantillons au plus) et
//! glisse en ligne droite d'une fin de tick a la suivante. LE SEUIL : un
//! sinus (quatre arcs) a 16 Hz ; l'ecart d'une droite sur 32 echantillons
//! (0,67 ms a 48 kHz) a un sinus a 16 Hz est `(2 pi f T)^2 / 8` = 5e-4 de sa
//! course ; une marche y devient une rampe de 0,67 ms (un declic en moins).
//! L'application aux reglages, elle, est toujours a l'echantillon (quelques
//! additions par route et par voix).
//!
//! # Rien ne claque
//!
//! - Une table neuve dont les routes ne changent pas (une forme redessinee,
//!   25 fois par seconde dans le grand editeur) : les formes changent tout de
//!   suite, leur etat et leur phase restent ; la sortie de chaque coeur s'y
//!   RACCORDE (`cp_shape::GLIDE_S`, le meme raccord que le JSFX de la piste :
//!   l'ecart retombe en ligne droite a zero en 20 ms), a l'echantillon comme
//!   au rythme de controle, dans chaque voix. Un autre mode (TRIGGER ->
//!   SUSTAIN) aussi : le coeur repart au repos, raccorde.
//! - Une route qui change (une autre forme, une autre cible) s'eteint en
//!   [`FADE_S`], change, puis se rallume en [`FADE_S`] ; les autres routes
//!   continuent.
//! - Les profondeurs sont des reglages lisses comme les autres (trois poles de
//!   2,2 ms).
//! - L'ampli : un temps qui change garde la voix a la meme part de la meme
//!   section (`cp_shape::amp::remap`), l'ecart qui reste retombe au pole de
//!   la chute : un Sustain qu'on tourne est rejoint a la vitesse de la chute,
//!   pendant la chute comme au palier (exactement la loi de la v0.3). Une
//!   section qui change de duree court d'un coup a une autre vitesse : le
//!   niveau s'y raccorde sans angle.
//! - Le transport part, s'arrete, saute ou boucle sous un son : une forme
//!   calee est ailleurs d'un echantillon au suivant, elle s'y raccorde.

use cp_shape::{Clock, Core, Mode, Shape, State, amp};

use crate::dsp::{Smooth, TICK};
use crate::modu::{Dst, ROUTES, SLOTS, Table, To};

/// Le fondu d'une route qui change, chaque sens.
pub(crate) const FADE_S: f64 = 0.003;
/// L'ecart d'un ampli qui change sous une note retombe au pole de la chute
/// (la loi de la v0.3), mais jamais plus vite qu'avec cette constante de
/// temps : une chute de 2 ms (pole de 0,5 ms) rattrapait un point de l'ampli
/// tire en un claquement.
pub(crate) const AMP_FIX_S: f64 = 0.005;
/// Au-dela de ce nombre de segments par seconde, une forme se calcule a
/// l'echantillon quelle que soit sa destination.
pub(crate) const FAST_SEGS: f64 = 64.0;
/// Un ecart de position plus grand qu'une avance normale : le transport a
/// saute (une demi-milliseconde a 120 BPM).
const JUMP_BEATS: f64 = 1e-3;
/// Une voix s'eteint sous ce niveau (-100 dB, comme la v0.3).
pub(crate) const ENV_END: f64 = 1e-5;
/// Pas de route : rien.
pub(crate) const NONE: usize = usize::MAX;

/// Ou court une forme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Aucune route ne la lit.
    Off,
    /// Une boucle : un coeur pour toutes les voix.
    Global,
    /// Elle suit les notes : un coeur par voix.
    Voice,
}

/// Une destination menee, compilee pour le tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DstRt {
    pub dst: Dst,
    /// Plusieurs routes, ou une profondeur menee : la somme bornee a -1..1
    /// (le bus du Mod Mix).
    pub bus: bool,
    /// La base (le reglage, normalise) au debut et a la fin du tick.
    pub b0: f64,
    pub b1: f64,
}

/// Une route compilee.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RouteRt {
    /// Son rang (sa profondeur, son fondu).
    pub k: usize,
    pub slot: usize,
    pub global: bool,
    pub center: f64,
    /// La destination (rang dans `dsts`) ou la route menee (rang dans
    /// `routes`) ; l'autre vaut [`NONE`].
    pub dst: usize,
    pub up: usize,
    /// Une route globale qu'aucune route ne mene, vers un reglage : la meme
    /// pour toutes les voix, sommee une fois par tick.
    pub shared: bool,
}

/// Ce que chaque voix garde de la modulation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VoiceMod {
    pub cores: [Core; SLOTS],
    /// La valeur a la fin du dernier tick (le rythme de controle glisse
    /// depuis elle).
    pub prev: [f64; SLOTS],
}

impl Default for VoiceMod {
    fn default() -> VoiceMod {
        VoiceMod {
            cores: [Core::blank(); SLOTS],
            prev: [0.0; SLOTS],
        }
    }
}

/// L'ampli d'une voix : la forme qui court, le niveau entendu.
///
/// LA CORRECTION : quand la forme change sous une note (un reglage tourne,
/// un point de l'ampli dessine tire), l'ecart entre le niveau entendu et la
/// nouvelle forme retombe au pole de la chute. C'est exactement la loi de la
/// v0.3 pour un Sustain qu'on tourne (pendant la chute comme au palier : la
/// voix le rejoint a la vitesse de la chute) ; jamais plus vite qu'en
/// [`AMP_FIX_S`] (le pole que l'engin passe a [`Amp::render`]).
///
/// LE RACCORD : la ou la forme part en angle (un relacher de quelques ms, un
/// temps qui change et fait courir la section vingt fois plus vite), le niveau
/// entendu passe de celui qu'il tenait a la forme en fondu, sans angle.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Amp {
    pub core: Core,
    /// Le niveau que la voix fait entendre.
    pub env: f64,
    /// L'ecart a la forme, qui retombe au pole de la chute.
    pub fix: f64,
    /// Relachee (le note-off, un son qui a fini).
    pub rel: bool,
    /// Le niveau au relacher.
    pub rel_l: f64,
    /// Le niveau d'une forme finie qui le tient encore, la note lachee : il
    /// tombe au temps du relacher (NaN : pas encore finie).
    end: f64,
    /// Le raccord : le niveau d'ou il part, les echantillons qui restent, sa
    /// longueur.
    jl: f64,
    jt: f64,
    jn: f64,
}

impl Default for Amp {
    fn default() -> Amp {
        Amp {
            core: Core::blank(),
            env: 0.0,
            fix: 0.0,
            rel: true,
            rel_l: 0.0,
            end: f64::NAN,
            jl: 0.0,
            jt: 0.0,
            jn: 1.0,
        }
    }
}

impl Amp {
    /// Une note neuve, de zero.
    pub fn start(&mut self, sh: &Shape, c: &Clock) {
        self.core = Core::new(sh);
        self.core.begin(sh, c);
        self.core.strike_at(sh, Some(0.0), None);
        self.env = 0.0;
        self.fix = 0.0;
        self.jt = 0.0;
        self.rel = false;
    }

    /// Le niveau rejoint la forme depuis celui d'ici, en `n` echantillons.
    fn join(&mut self, n: f64) {
        if n >= 1.0 {
            self.jl = self.env;
            self.jt = n;
            self.jn = n;
        }
    }

    /// Une refrappe, depuis le niveau entendu.
    pub fn restrike(&mut self, sh: &Shape) {
        self.core.strike_at(sh, Some(self.env), None);
        self.fix = 0.0;
        self.jt = 0.0;
        self.rel = false;
    }

    /// Le relacher, depuis le niveau entendu ; `round` : l'arrondi de son
    /// depart, en echantillons (0 : aucun).
    pub fn release(&mut self, sh: &Shape, round: f64) {
        if self.rel {
            return;
        }
        self.rel = true;
        self.rel_l = self.env;
        self.core.release_at(sh, self.env);
        self.fix = 0.0;
        self.end = f64::NAN;
        self.jt = 0.0;
        self.join(round);
    }

    /// La forme de l'ampli a change : la voix garde sa place (la meme part
    /// de la meme section) et avance desormais a la duree de la nouvelle
    /// forme (un temps tourne : le reste de la note suit) ; l'ecart qui reste
    /// retombe au pole de la chute (pas le raccord des formes : la loi de la
    /// v0.3). Une forme finie qui tient sa fin sous la note aussi : sa fin
    /// redessinee ne saute pas. Un temps qui change pendant que la forme court
    /// la rejoint en `join` echantillons.
    pub fn reshape(&mut self, old: &Shape, new: &Shape, join: f64) {
        let st = self.core.state();
        if matches!(st, State::Run | State::Release) {
            let x = amp::remap(old, new, self.core.position());
            self.core.place_at(x);
        }
        self.core.reshape(new);
        self.core.retime(new);
        self.core.finish(new);
        if !(self.rel && st == State::End) {
            self.fix = self.env - self.core.output();
        }
        let timed = old.ms != new.ms
            || old.len() != new.len()
            || old
                .points()
                .iter()
                .zip(new.points())
                .any(|(a, b)| a.x != b.x);
        if timed && matches!(st, State::Run | State::Release) {
            self.join(join);
        }
    }

    /// UN TICK : le niveau de chaque echantillon dans `out` ; rend faux
    /// quand la voix s'eteint (sous -100 dB et plus rien a venir : au bout
    /// du tick, la v0.3 l'eteignait a l'echantillon, l'ecart reste sous
    /// 1e-5). La forme se rend d'un trait (le chemin court du coeur) : rien
    /// ne la refrappe ni ne la relache pendant un tick (les notes, les fronts
    /// de la porte, l'accord coupent les ticks). `dec` : le pole de la chute
    /// (l'ecart a la forme y retombe) ; `rel` : celui du relacher, quand une
    /// forme finie tient encore un niveau apres le note-off.
    #[inline]
    pub fn render(&mut self, sh: &Shape, dec: f64, rel: f64, out: &mut [f64]) -> bool {
        let ended = self.rel && self.core.state() == State::End;
        if ended && self.end.is_nan() {
            self.end = self.core.output();
        }
        self.core.render(sh, out);
        if ended {
            // Une forme finie qui tient un niveau, la note lachee : elle
            // s'eteint au temps du relacher.
            for o in out.iter_mut() {
                self.end -= self.end * rel;
                *o = self.end;
            }
        } else if self.fix != 0.0 {
            for o in out.iter_mut() {
                self.fix -= self.fix * dec;
                *o += self.fix;
            }
            if self.fix.abs() < 1e-12 {
                self.fix = 0.0;
            }
        }
        if self.jt > 0.0 {
            for o in out.iter_mut() {
                self.jt = (self.jt - 1.0).max(0.0);
                let t = self.jt / self.jn;
                *o += (self.jl - *o) * t * t * (3.0 - 2.0 * t);
            }
        }
        if let Some(&last) = out.last() {
            self.env = if last.is_finite() { last } else { 0.0 };
        }
        if self.env < ENV_END {
            let t = self.core.output();
            let dead = match self.core.state() {
                State::End => true,
                State::Hold => t < ENV_END,
                State::Release => self.future(sh) < ENV_END,
                _ => false,
            };
            if dead {
                return false;
            }
        }
        true
    }

    /// La plus haute valeur que le relacher peut encore atteindre (la fin
    /// mise a l'echelle du niveau du relacher).
    fn future(&self, sh: &Shape) -> f64 {
        let pts = sh.points();
        let ye = pts[pts.len() - 1].y;
        let ys = sh.value_at(sh.sus_x());
        let g = if (ys - ye).abs() > 1e-9 {
            (self.rel_l - ye) / (ys - ye)
        } else {
            1.0
        };
        let m = amp::max_after(sh, self.core.position());
        (ye + (m - ye) * g).abs()
    }
}

/// LA MODULATION INTERNE, ce que le moteur garde : la table qui joue (et
/// celle qui attend la fin d'un fondu), les profondeurs, les coeurs des
/// formes globales, le plan compile.
pub(crate) struct ModRt {
    pub table: Box<Table>,
    pending: Box<Table>,
    has_pending: bool,
    /// Le fondu de chaque route : sa valeur au debut et a la fin du tick,
    /// sa cible.
    pub g0: [f64; ROUTES],
    pub g1: [f64; ROUTES],
    gt: [f64; ROUTES],
    /// Les profondeurs : brutes (le reglage), lissees, au debut du tick.
    raw: [f64; ROUTES],
    depth: [Smooth; ROUTES],
    pub d0: [f64; ROUTES],
    pub d1: [f64; ROUTES],
    /// Le plan : les routes dans l'ordre (une route menee apres celles qui la
    /// menent), les destinations.
    pub routes: [RouteRt; ROUTES],
    pub n_routes: usize,
    pub dsts: [DstRt; ROUTES],
    pub n_dsts: usize,
    /// Par tick, pour toutes les voix : la profondeur et le fondu de chaque
    /// route (par rang dans `routes`), la base de chaque destination, et la
    /// somme des routes partagees.
    pub dep: Box<[[f64; TICK]; ROUTES]>,
    pub gain: Box<[[f64; TICK]; ROUTES]>,
    pub bases: Box<[[f64; TICK]; ROUTES]>,
    pub shared: Box<[[f64; TICK]; ROUTES]>,
    /// Les routes que chaque voix somme elle-meme (rangs dans `routes`).
    pub own: [usize; ROUTES],
    pub n_own: usize,
    pub kind: [Kind; SLOTS],
    /// Ou couraient les formes avant le dernier plan.
    pub kind_before: [Kind; SLOTS],
    /// A l'echantillon (sinon au rythme de controle).
    pub fast: [bool; SLOTS],
    /// Le niveau de sortie est mene : le gain passe dans chaque voix.
    pub level_pv: bool,
    // Les formes globales.
    gcore: [Core; SLOTS],
    pub gbuf: [[f64; TICK]; SLOTS],
    gprev: [f64; SLOTS],
    gfresh: [bool; SLOTS],
    /// Le rang des notes depuis le Play (le hasard des formes par voix).
    pub rank: f64,
    was_playing: bool,
    /// Le temps attendu au prochain tick, si le transport ne saute pas ; et
    /// s'il vient de sauter (le depart, l'arret, un deplacement, une boucle).
    next_beat: f64,
    jumped: bool,
    /// Une forme qu'aucune autre n'egale (sa phase est hors de tout) : les
    /// coeurs se raccordent depuis elle quand le transport saute.
    other: Box<Shape>,
    pub clock: Clock,
    sr: f64,
}

impl ModRt {
    pub fn new(sr: f64) -> ModRt {
        let blank_r = RouteRt {
            k: 0,
            slot: 0,
            global: true,
            center: 0.0,
            dst: NONE,
            up: NONE,
            shared: false,
        };
        let blank_d = DstRt {
            dst: Dst::Level,
            bus: false,
            b0: 0.0,
            b1: 0.0,
        };
        ModRt {
            table: Box::default(),
            pending: Box::default(),
            has_pending: false,
            g0: [0.0; ROUTES],
            g1: [0.0; ROUTES],
            gt: [0.0; ROUTES],
            raw: [0.5; ROUTES],
            depth: [Smooth::at(0.0); ROUTES],
            d0: [0.0; ROUTES],
            d1: [0.0; ROUTES],
            routes: [blank_r; ROUTES],
            n_routes: 0,
            dsts: [blank_d; ROUTES],
            n_dsts: 0,
            dep: Box::new([[0.0; TICK]; ROUTES]),
            gain: Box::new([[0.0; TICK]; ROUTES]),
            bases: Box::new([[0.0; TICK]; ROUTES]),
            shared: Box::new([[0.0; TICK]; ROUTES]),
            own: [0; ROUTES],
            n_own: 0,
            kind: [Kind::Off; SLOTS],
            kind_before: [Kind::Off; SLOTS],
            fast: [false; SLOTS],
            level_pv: false,
            gcore: [Core::blank(); SLOTS],
            gbuf: [[0.0; TICK]; SLOTS],
            gprev: [0.0; SLOTS],
            gfresh: [true; SLOTS],
            rank: 0.0,
            was_playing: false,
            next_beat: 0.0,
            jumped: false,
            other: {
                let mut sh = Box::<Shape>::default();
                sh.phase = -1.0;
                sh
            },
            clock: Clock::stopped(sr, 120.0),
            sr,
        }
    }

    /// La modulation mene-t-elle ce reglage ?
    pub fn leads(&self, i: usize) -> bool {
        Dst::of(i).is_some_and(|d| self.dsts[..self.n_dsts].iter().any(|x| x.dst == d))
    }

    /// Une route au moins joue.
    pub fn active(&self) -> bool {
        self.n_routes > 0
    }

    /// La profondeur brute d'une route (le reglage 0..1), sans lissage
    /// (l'activation, un etat relu).
    pub fn snap_depth(&mut self, k: usize, v: f64) {
        if k < ROUTES {
            self.raw[k] = v;
            let d = crate::modu::depth_of(v);
            self.depth[k].snap(d);
            self.d0[k] = d;
            self.d1[k] = d;
        }
    }

    /// La profondeur d'une route qui arrive (lissee).
    pub fn set_depth(&mut self, k: usize, v: f64) {
        if k < ROUTES && v != self.raw[k] {
            self.raw[k] = v;
            self.depth[k].set(crate::modu::depth_of(v));
        }
    }

    pub fn raw_depth(&self, k: usize) -> f64 {
        self.raw.get(k).copied().unwrap_or(0.5)
    }

    /// UNE TABLE ARRIVE. Les routes qui ne changent pas continuent ; celles
    /// qui changent s'eteignent d'abord (la table attend la fin du fondu).
    /// Rend vrai si la table s'est posee tout de suite.
    pub fn offer(&mut self, t: &Table) -> bool {
        (*self.pending).clone_from(t);
        self.has_pending = true;
        let mut fade = false;
        for k in 0..ROUTES {
            if self.route_moves(k) {
                self.gt[k] = 0.0;
                fade |= self.g1[k] > 0.0;
            } else if self.table.routes[k].is_some() {
                // Une route qui s'eteignait pour une table d'avant et que
                // celle-ci garde : elle se rallume.
                self.gt[k] = 1.0;
            }
        }
        !fade
    }

    /// La route `k` change-t-elle avec la table qui attend (une autre forme
    /// ou une autre sorte de forme, une autre cible, un autre neutre) ?
    fn route_moves(&self, k: usize) -> bool {
        let (a, b) = (self.table.routes[k], self.pending.routes[k]);
        match (a, b) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                let kind = |t: &Table, s: usize| t.slots[s].as_ref().map(|s| s.mode == Mode::Loop);
                a != b || kind(&self.table, a.slot) != kind(&self.pending, b.slot)
            }
            _ => true,
        }
    }

    /// La table qui attend se pose si les routes qui changent sont eteintes.
    /// Rend vrai si elle s'est posee (le moteur refait alors l'ampli et les
    /// voix).
    pub fn settle(&mut self) -> bool {
        if !self.has_pending {
            return false;
        }
        let ready = (0..ROUTES).all(|k| !self.route_moves(k) || self.g1[k] <= 0.0);
        if !ready {
            return false;
        }
        self.has_pending = false;
        std::mem::swap(&mut self.table, &mut self.pending);
        for k in 0..ROUTES {
            self.gt[k] = if self.table.routes[k].is_some() {
                1.0
            } else {
                0.0
            };
        }
        true
    }

    /// La table d'avant (celle que `settle` vient de remplacer).
    pub fn previous(&self) -> &Table {
        &self.pending
    }

    /// Les formes qui ont change entre la table d'avant et celle-ci : leurs
    /// coeurs prennent la nouvelle, leur phase reste, leur sortie s'y
    /// raccorde (`cp_shape::Core::reshape_from`).
    pub fn reshape_globals(&mut self) {
        for s in 0..SLOTS {
            let (old, new) = (&self.pending.slots[s], &self.table.slots[s]);
            if old == new {
                continue;
            }
            let Some(sh) = new.as_ref() else {
                continue;
            };
            match old {
                Some(o) if o.mode == sh.mode => self.gcore[s].reshape_from(o, sh),
                _ => {
                    self.gcore[s] = Core::new(sh);
                    self.gfresh[s] = true;
                }
            }
        }
    }

    /// LE PLAN : les routes dans l'ordre, les destinations, ou court chaque
    /// forme. Apres chaque table posee, et quand le tempo change (la vitesse
    /// d'une forme calee).
    pub fn compile(&mut self, tempo: f64, bar: f64) {
        let t = &self.table;
        let old = self.dsts;
        let old_n = self.n_dsts;
        let mut nd = 0;
        let mut dst_of = [NONE; crate::N_PARAMS];
        let mut kids = [0usize; ROUTES];
        for r in t.routes.iter().flatten() {
            if let To::Route(j) = r.to {
                kids[j] += 1;
            }
        }
        // Les destinations, et leur sorte (bus ou lien simple).
        for (k, r) in t.routes.iter().enumerate() {
            let Some(r) = r else { continue };
            let To::Param(i) = r.to else { continue };
            let Some(d) = Dst::of(i) else { continue };
            if dst_of[i] == NONE {
                dst_of[i] = nd;
                // La base d'une destination deja menee continue ; une neuve
                // part de la valeur du reglage (au prochain tick).
                let b = old[..old_n]
                    .iter()
                    .find(|o| o.dst == d)
                    .map_or(f64::NAN, |o| o.b1);
                self.dsts[nd] = DstRt {
                    dst: d,
                    bus: false,
                    b0: b,
                    b1: b,
                };
                nd += 1;
            } else {
                self.dsts[dst_of[i]].bus = true;
            }
            if kids[k] > 0 {
                self.dsts[dst_of[i]].bus = true;
            }
        }
        self.n_dsts = nd;
        // Les routes dans l'ordre de leur rang : une route menee a un rang
        // plus haut que celles qui la menent.
        let mut pos = [NONE; ROUTES];
        let mut n = 0;
        for (k, r) in t.routes.iter().enumerate() {
            if r.is_some() {
                pos[k] = n;
                n += 1;
            }
        }
        let mut kind = [Kind::Off; SLOTS];
        let mut audio = [false; SLOTS];
        let mut i = 0;
        for (k, r) in t.routes.iter().enumerate() {
            let Some(r) = r else { continue };
            let global = t.slots[r.slot]
                .as_ref()
                .is_some_and(|s| s.mode == Mode::Loop);
            kind[r.slot] = if global { Kind::Global } else { Kind::Voice };
            let (dst, up) = match r.to {
                To::Param(p) => {
                    let d = dst_of[p];
                    if Dst::of(p).is_some_and(|d| d.audio()) {
                        audio[r.slot] = true;
                    }
                    (d, NONE)
                }
                To::Route(j) => (NONE, pos[j]),
            };
            self.routes[i] = RouteRt {
                k,
                slot: r.slot,
                global,
                center: r.center,
                dst,
                up,
                shared: global && kids[k] == 0 && dst != NONE,
            };
            i += 1;
        }
        self.n_routes = n;
        self.n_own = 0;
        for q in 0..n {
            if !self.routes[q].shared {
                self.own[self.n_own] = q;
                self.n_own += 1;
            }
        }
        self.kind_before = self.kind;
        for s in 0..SLOTS {
            if kind[s] == Kind::Global && self.kind[s] != Kind::Global {
                if let Some(sh) = t.slots[s].as_ref() {
                    self.gcore[s] = Core::new(sh);
                }
                self.gfresh[s] = true;
            }
            self.kind[s] = kind[s];
            self.fast[s] = audio[s]
                || t.slots[s]
                    .as_ref()
                    .is_some_and(|sh| segs_per_s(sh, tempo, bar) >= FAST_SEGS);
        }
        self.level_pv = (0..nd).any(|d| self.dsts[d].dst == Dst::Level);
    }

    /// LE DEBUT D'UN TICK de `n` echantillons : le transport, les fondus,
    /// les profondeurs, les formes globales. `base(i)` : la valeur lissee
    /// (normalisee) du reglage `i` a la fin du tick ; `heard` : quelque chose
    /// sonne.
    pub fn tick(
        &mut self,
        n: usize,
        clock: Clock,
        kk: f64,
        heard: bool,
        base: &dyn Fn(usize) -> f64,
    ) {
        if clock.playing && !self.was_playing {
            self.rank = 0.0;
        }
        // LE TRANSPORT SAUTE : une boucle calee est ailleurs d'un echantillon
        // au suivant, une boucle libre repart. Sous un son, elle s'y raccorde
        // (`cp_shape::GLIDE_S`) ; dans le silence, rien a raccorder : la
        // premiere note la trouve a sa place.
        let beats = clock.tempo / (60.0 * clock.srate) * n as f64;
        self.jumped = heard
            && (clock.playing != self.was_playing
                || (clock.playing && (clock.beat - self.next_beat).abs() > JUMP_BEATS));
        self.next_beat = clock.beat + beats;
        self.was_playing = clock.playing;
        self.clock = clock;
        let step = n as f64 / (FADE_S * self.sr);
        for k in 0..ROUTES {
            self.g0[k] = self.g1[k];
            self.g1[k] = if self.gt[k] > self.g1[k] {
                (self.g1[k] + step).min(self.gt[k])
            } else {
                (self.g1[k] - step).max(self.gt[k])
            };
            self.d0[k] = self.d1[k];
            self.depth[k].tick(kk);
            self.d1[k] = self.depth[k].z;
        }
        for d in 0..self.n_dsts {
            let nb = base(self.dsts[d].dst.param());
            let b = &mut self.dsts[d];
            b.b0 = if b.b1.is_nan() { nb } else { b.b1 };
            b.b1 = nb;
        }
        for s in 0..SLOTS {
            if self.kind[s] != Kind::Global {
                continue;
            }
            let Some(sh) = self.table.slots[s].as_ref() else {
                continue;
            };
            let core = &mut self.gcore[s];
            if self.jumped {
                core.reshape_from(&self.other, sh);
            }
            core.begin(sh, &clock);
            if self.gfresh[s] {
                core.finish(sh);
                self.gprev[s] = core.output();
                self.gfresh[s] = false;
            }
            let buf = &mut self.gbuf[s];
            if self.fast[s] {
                core.render(sh, &mut buf[..n]);
                self.gprev[s] = buf[n - 1];
            } else {
                core.advance(sh, n as u32);
                core.finish(sh);
                ramp(&mut buf[..n], self.gprev[s], core.output());
                self.gprev[s] = core.output();
            }
        }
        self.tick_ramps(n);
    }

    /// Les ramps du tick pour toutes les voix (apres les formes globales).
    fn tick_ramps(&mut self, n: usize) {
        let inv = 1.0 / n as f64;
        for q in 0..self.n_routes {
            let k = self.routes[q].k;
            let (d0, dd) = (self.d0[k], self.d1[k] - self.d0[k]);
            let (g0, gd) = (self.g0[k], self.g1[k] - self.g0[k]);
            for i in 0..n {
                let f = (i + 1) as f64 * inv;
                self.dep[q][i] = d0 + dd * f;
                self.gain[q][i] = g0 + gd * f;
            }
        }
        for d in 0..self.n_dsts {
            let (b0, bd) = (self.dsts[d].b0, self.dsts[d].b1 - self.dsts[d].b0);
            for (i, b) in self.bases[d][..n].iter_mut().enumerate() {
                *b = b0 + bd * ((i + 1) as f64 * inv);
            }
            self.shared[d][..n].fill(0.0);
        }
        for q in 0..self.n_routes {
            let r = self.routes[q];
            if !r.shared {
                continue;
            }
            let v = &self.gbuf[r.slot];
            for i in 0..n {
                self.shared[r.dst][i] += self.dep[q][i] * (v[i] - r.center) * self.gain[q][i];
            }
        }
    }

    /// Une voix part : ses formes partent de zero, a la note (au rang de
    /// cette note).
    pub fn voice_start(&self, vm: &mut VoiceMod) {
        for s in 0..SLOTS {
            if self.kind[s] != Kind::Voice {
                continue;
            }
            let Some(sh) = self.table.slots[s].as_ref() else {
                continue;
            };
            let c = &mut vm.cores[s];
            *c = Core::new(sh);
            c.begin(sh, &self.clock);
            c.strike_at(sh, None, Some(self.rank));
            c.finish(sh);
            vm.prev[s] = c.output();
        }
    }

    /// Une voix qui part sans note (un bourdon) : ses formes attendent.
    pub fn voice_rest(&self, vm: &mut VoiceMod) {
        for s in 0..SLOTS {
            if self.kind[s] != Kind::Voice {
                continue;
            }
            if let Some(sh) = self.table.slots[s].as_ref() {
                self.core_rest(vm, s, sh);
            }
        }
    }

    /// La forme `sh` du slot `s` d'une voix, neuve et au repos.
    fn core_rest(&self, vm: &mut VoiceMod, s: usize, sh: &Shape) {
        let c = &mut vm.cores[s];
        *c = Core::new(sh);
        c.begin(sh, &self.clock);
        c.finish(sh);
        vm.prev[s] = c.output();
    }

    /// Une voix refrappee : ses formes repartent depuis leur niveau.
    pub fn voice_restrike(&self, vm: &mut VoiceMod) {
        for s in 0..SLOTS {
            if self.kind[s] != Kind::Voice {
                continue;
            }
            if let Some(sh) = self.table.slots[s].as_ref() {
                vm.cores[s].strike_at(sh, None, Some(self.rank));
            }
        }
    }

    /// Une voix relachee : ses formes SUSTAIN jouent leur fin.
    pub fn voice_release(&self, vm: &mut VoiceMod) {
        for s in 0..SLOTS {
            if self.kind[s] != Kind::Voice {
                continue;
            }
            if let Some(sh) = self.table.slots[s].as_ref() {
                vm.cores[s].release(sh);
            }
        }
    }

    /// Une table posee : les formes changees de chaque voix prennent la
    /// nouvelle (leur etat et leur phase restent, leur sortie s'y raccorde ;
    /// un autre mode repart au repos, raccorde lui aussi), une forme neuve
    /// part au repos.
    pub fn voice_reshape(&self, vm: &mut VoiceMod) {
        for s in 0..SLOTS {
            let (old, new) = (&self.pending.slots[s], &self.table.slots[s]);
            let was = self.kind_before[s] == Kind::Voice;
            if self.kind[s] != Kind::Voice || (old == new && was) {
                continue;
            }
            let Some(sh) = new.as_ref() else {
                continue;
            };
            match old {
                Some(o) if was => vm.cores[s].reshape_from(o, sh),
                _ => self.core_rest(vm, s, sh),
            }
        }
    }

    /// Les formes d'une voix pour le tick : `buf[s][..n]`.
    pub fn voice_tick(&self, vm: &mut VoiceMod, n: usize, buf: &mut [[f64; TICK]; SLOTS]) {
        for s in 0..SLOTS {
            if self.kind[s] != Kind::Voice {
                continue;
            }
            let Some(sh) = self.table.slots[s].as_ref() else {
                continue;
            };
            let c = &mut vm.cores[s];
            if self.jumped {
                c.reshape_from(&self.other, sh);
            }
            c.begin(sh, &self.clock);
            let b = &mut buf[s];
            if self.fast[s] {
                c.render(sh, &mut b[..n]);
                vm.prev[s] = b[n - 1];
            } else {
                c.advance(sh, n as u32);
                c.finish(sh);
                ramp(&mut b[..n], vm.prev[s], c.output());
                vm.prev[s] = c.output();
            }
        }
    }

    /// LES SOMMES d'un echantillon : ce que les routes ajoutent a chaque
    /// destination (`out[d]`, bornee pour un bus), a l'echantillon `i` du
    /// tick. `vbuf` : les formes de la voix. Les routes partagees sont deja
    /// sommees ; une voix ne somme que les siennes.
    #[inline]
    pub fn sums(&self, i: usize, vbuf: &[[f64; TICK]; SLOTS], out: &mut [f64; ROUTES]) {
        let nd = self.n_dsts;
        for (o, sh) in out[..nd].iter_mut().zip(self.shared[..nd].iter()) {
            *o = sh[i];
        }
        let mut up = [0.0f64; ROUTES];
        for &q in &self.own[..self.n_own] {
            let r = &self.routes[q];
            let v = if r.global {
                self.gbuf[r.slot][i]
            } else {
                vbuf[r.slot][i]
            };
            let x = (self.dep[q][i] + up[q]) * (v - r.center) * self.gain[q][i];
            if r.dst != NONE {
                out[r.dst] += x;
            } else if r.up != NONE {
                up[r.up] += x;
            }
        }
        for (d, o) in self.dsts[..nd].iter().zip(out.iter_mut()) {
            if d.bus {
                *o = o.clamp(-1.0, 1.0);
            }
            if !o.is_finite() {
                *o = 0.0;
            }
        }
    }

    /// La base d'une destination a l'echantillon `i` du tick.
    #[inline]
    pub fn base(&self, d: usize, i: usize) -> f64 {
        self.bases[d][i]
    }
}

/// Une droite de `a` (la fin du tick d'avant) a `b` (la fin de celui-ci).
fn ramp(buf: &mut [f64], a: f64, b: f64) {
    let n = buf.len() as f64;
    for (i, v) in buf.iter_mut().enumerate() {
        *v = a + (b - a) * (i + 1) as f64 / n;
    }
}

/// La vitesse d'une forme : ses segments par seconde (passes par seconde x
/// segments).
pub(crate) fn segs_per_s(sh: &Shape, tempo: f64, bar: f64) -> f64 {
    let passes = match sh.sync {
        Some(d) => tempo / 60.0 / d.beats(bar).max(1e-9),
        None if sh.mode.loops() => sh.hz,
        None => 1000.0 / sh.ms.max(1e-9),
    };
    passes * (sh.len().saturating_sub(1)).max(1) as f64
}
