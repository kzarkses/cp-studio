//! Le coureur : une forme qui avance dans le temps, comme le JSFX la fait
//! avancer sur une piste.
//!
//! LE TEMPS : la position avance a l'echantillon pres (une note agit a son
//! echantillon). Elle se calcule `base + pas x compte` (le compte des
//! echantillons depuis la derniere base) et non par sommes : la meme
//! position au bit pres quelle que soit la decoupe en blocs (une marche ne
//! change pas de case selon l'arrondi d'une somme). Le LISSAGE vit sur une grille de 32 echantillons, absolue
//! (comptee depuis la creation du coureur, comme le JSFX depuis son @init) :
//! a chaque pas, la valeur se calcule et le lissage avance d'un pas. La
//! SORTIE se calcule a la fin du bloc, a l'echantillon : la valeur exacte,
//! lissee du dernier pas jusqu'a elle (sans toucher l'etat de la grille).
//! Elle ne depend donc pas de la taille des blocs ; sans lissage, elle est
//! exactement la forme a cet instant (deux copies calees : la meme valeur,
//! quelle que soit leur grille).
//!
//! Aucune allocation : la forme est un tableau fixe, l'etat quelques
//! nombres.

use crate::model::{Draw, Mode, Seg, Shape, clamp01, eval};

/// Le pas de la grille, en echantillons.
pub const TICK: u32 = 32;

/// Le transport au debut d'un bloc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub srate: f64,
    /// Le tempo (noires par minute).
    pub tempo: f64,
    /// Une mesure, en noires ([`Clock::bar_of`]).
    pub bar: f64,
    pub playing: bool,
    /// La position en noires au debut du bloc (`beat_position`).
    pub beat: f64,
}

impl Clock {
    /// Une mesure en noires, comme le JSFX : `ts_num * 4 / ts_denom`, 4 si
    /// la signature manque.
    pub fn bar_of(num: f64, den: f64) -> f64 {
        if num > 0.0 && den > 0.0 {
            num * 4.0 / den
        } else {
            4.0
        }
    }

    /// Un transport a l'arret.
    pub fn stopped(srate: f64, tempo: f64) -> Clock {
        Clock {
            srate,
            tempo,
            bar: 4.0,
            playing: false,
            beat: 0.0,
        }
    }
}

/// Ce que les notes disent aux formes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Une note commence (chaque note, meme sous une autre tenue).
    Strike,
    /// Plus rien n'est tenu (ni touche, ni pedale).
    Release,
}

/// Les notes tenues d'une piste, partagees par ses formes (le JSFX en a une
/// pour ses 16 slots) : les touches enfoncees, celles que la pedale tient.
/// La touche compte, pas le canal (comme les enveloppes du JSFX Notes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    held: u128,
    kept: u128,
    pedal: bool,
    count: u32,
}

impl Gate {
    /// Les touches tenues (pedale comprise).
    pub fn count(&self) -> u32 {
        self.count
    }

    /// Un message MIDI de trois octets : ce qu'il dit aux formes. Note : une
    /// frappe ; la derniere tenue qui tombe : un relacher. CC 64 la pedale,
    /// CC 121 la leve, CC 120 / 123 relachent tout.
    pub fn midi(&mut self, b0: u8, b1: u8, b2: u8) -> Option<Edge> {
        let bit = 1u128 << (b1 & 127);
        match b0 & 0xF0 {
            0x90 if b2 > 0 => {
                if (self.held | self.kept) & bit == 0 {
                    self.count += 1;
                }
                self.held |= bit;
                self.kept &= !bit;
                Some(Edge::Strike)
            }
            0x80 | 0x90 => {
                if self.held & bit == 0 {
                    return None;
                }
                self.held &= !bit;
                if self.pedal {
                    self.kept |= bit;
                    None
                } else {
                    self.count -= 1;
                    (self.count == 0).then_some(Edge::Release)
                }
            }
            0xB0 => match b1 {
                64 if b2 >= 64 => {
                    self.pedal = true;
                    None
                }
                64 | 121 => self.pedal_up(),
                120 | 123 => {
                    self.held = 0;
                    self.kept = 0;
                    self.count = 0;
                    Some(Edge::Release)
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn pedal_up(&mut self) -> Option<Edge> {
        if !self.pedal {
            return None;
        }
        self.pedal = false;
        self.count -= self.kept.count_ones();
        self.kept = 0;
        (self.count == 0).then_some(Edge::Release)
    }
}

/// Ou en est une forme qui s'arrete (ONE-SHOT, SUSTAIN).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Avant la premiere note : la valeur du depart.
    Rest,
    /// Elle court vers la fin (ONE-SHOT) ou le point SUSTAIN.
    Run,
    /// Elle tient le point SUSTAIN (la note dure).
    Hold,
    /// Elle joue la fin, depuis le niveau du relacher.
    Release,
    /// Elle tient sa valeur de fin.
    End,
}

impl State {
    /// Son code dans le JSFX.
    pub fn code(self) -> u8 {
        match self {
            State::Rest => 0,
            State::Run => 1,
            State::Hold => 2,
            State::Release => 3,
            State::End => 4,
        }
    }
}

/// Une forme qui court. Les regles, que le JSFX suit a l'identique :
///
/// - LOOP : la position avance a `hz` (ou d'une division par passe) ; calee
///   et transport en marche, elle EST `beat / division` (deux copies sur
///   deux pistes ont la meme valeur) ; libre, elle repart de 0 a chaque Play.
/// - TRIGGER : comme une boucle libre, qui repart de 0 a chaque note.
/// - ONE-SHOT : chaque note la lance de 0 a 1, puis elle tient la fin.
/// - SUSTAIN : chaque note la lance jusqu'au point SUSTAIN, qu'elle tient ;
///   au relacher, elle joue la fin.
/// - Une note neuve en ONE-SHOT / SUSTAIN part DU NIVEAU COURANT quand le
///   premier segment y passe, son bout compris (comme l'ampli de CP Source
///   et les ENV du JSFX Notes) : pas de saut. Un premier segment en MARCHE
///   (le retard d'une enveloppe) suivi d'une montee qui passe par le niveau
///   courant : la marche TIENT ce niveau, puis la montee repart de lui (le
///   retard d'ENV refrappee). Un relacher avant le point SUSTAIN joue la fin
///   depuis le niveau atteint (la fin mise a l'echelle).
/// - Le hasard tire chaque point par (graine, rang de la note, cycle) ; le
///   rang des notes repart de 0 a chaque Play.
/// - La sortie : `neutre + (valeur - neutre) x amount`, lissee par un pole
///   (`smooth` ms) a chaque pas de la grille, lue a la fin du bloc
///   ([`Runner::finish`]).
#[derive(Clone, Debug)]
pub struct Runner {
    shape: Shape,
    st: State,
    /// La position : en passes (cycles) pour une boucle, de 0 a 1 sinon ;
    /// `base + inc x cnt` (cnt : les echantillons depuis la base).
    pos: f64,
    base: f64,
    cnt: f64,
    /// Le rang de la note qui court, et le compteur des notes.
    cur_n: f64,
    n_count: f64,
    /// La sortie lissee ; le prochain pas la pose sans lisser.
    s: f64,
    fresh: bool,
    /// Le relacher : gain, decalage, valeur de fin.
    g: f64,
    d: f64,
    ye: f64,
    /// Le retard tenu : la marche du debut tient `hold` ; passe le premier
    /// point, la position saute de `skip` (la ou la montee passe par
    /// `hold`).
    hold_on: bool,
    hold: f64,
    skip: f64,
    /// Le mode vu au bloc precedent (aucun : jamais).
    mode: Option<Mode>,
    // Les reglages du bloc.
    inc: f64,
    a: f64,
    sm: f64,
    sr: f64,
    amt: f64,
    neutral: f64,
    div: f64,
    lock: bool,
    was_playing: bool,
    beat: f64,
    bps: f64,
    boff: u32,
    tleft: u32,
    // La forme, calculee a chaque changement.
    xs: f64,
    // Les sorties.
    out: f64,
    pho: f64,
}

impl Runner {
    pub fn new(shape: Shape) -> Runner {
        let neutral = shape.neutral();
        let xs = shape.sus_x();
        Runner {
            shape,
            st: State::Rest,
            pos: 0.0,
            base: 0.0,
            cnt: 0.0,
            cur_n: 0.0,
            n_count: 0.0,
            s: 0.0,
            fresh: true,
            g: 1.0,
            d: 0.0,
            ye: 0.0,
            hold_on: false,
            hold: 0.0,
            skip: 0.0,
            mode: None,
            inc: 0.0,
            a: 1.0,
            sm: 0.0,
            sr: 48000.0,
            amt: 1.0,
            neutral,
            div: 0.0,
            lock: false,
            was_playing: false,
            beat: 0.0,
            bps: 0.0,
            boff: 0,
            tleft: TICK,
            xs,
            out: neutral,
            pho: 0.0,
        }
    }

    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// Une forme neuve (ses points, ses reglages) : l'etat reste. Un point
    /// SUSTAIN tenu suit son nouveau x. Un autre mode remet l'etat au repos
    /// au bloc suivant.
    pub fn set_shape(&mut self, shape: Shape) {
        self.shape = shape;
        self.xs = self.shape.sus_x();
        if self.st == State::Hold {
            self.set_pos(self.xs);
        }
    }

    /// La position posee : une nouvelle base, le compte a zero.
    fn set_pos(&mut self, p: f64) {
        self.pos = p;
        self.base = p;
        self.cnt = 0.0;
    }

    /// La sortie (0..1) a la fin du dernier bloc : ce que le curseur cache
    /// du JSFX porte.
    pub fn output(&self) -> f64 {
        self.out
    }

    /// Ou la tete de lecture est dans la forme (0..1), a la fin du dernier
    /// bloc.
    pub fn phase(&self) -> f64 {
        self.pho
    }

    pub fn state(&self) -> State {
        self.st
    }

    /// La position brute (passes, ou 0..1).
    pub fn position(&self) -> f64 {
        self.pos
    }

    /// Le debut d'un bloc : les reglages, le transport.
    pub fn begin(&mut self, c: &Clock) {
        let mode = self.shape.mode;
        if self.mode != Some(mode) {
            self.st = State::Rest;
            self.g = 1.0;
            self.d = 0.0;
            self.hold_on = false;
            if !mode.loops() {
                self.set_pos(0.0);
            }
            self.mode = Some(mode);
        }
        let sh = &self.shape;
        let bps = c.tempo / (60.0 * c.srate);
        let div = match sh.sync {
            Some(d) => d.beats(c.bar),
            None => 0.0,
        };
        let inc = if div > 0.0 {
            bps / div
        } else if mode.loops() {
            sh.hz / c.srate
        } else {
            1000.0 / (sh.ms * c.srate)
        };
        let a = if sh.smooth > 0.0 {
            1.0 - (-32000.0 / (sh.smooth * c.srate)).exp()
        } else {
            1.0
        };
        let (sm, amount, neutral) = (sh.smooth, sh.amount, sh.neutral());
        // Un autre pas : la position d'ici devient la base.
        if inc != self.inc {
            self.set_pos(self.pos);
        }
        self.inc = inc;
        self.a = a;
        self.sm = sm;
        self.sr = c.srate;
        self.amt = amount;
        self.neutral = neutral;
        self.div = div;
        self.lock = mode == Mode::Loop && div > 0.0 && c.playing;
        if c.playing && !self.was_playing {
            if !self.lock && mode.loops() {
                self.set_pos(0.0);
            }
            self.n_count = 0.0;
        }
        self.was_playing = c.playing;
        self.beat = c.beat;
        self.bps = bps;
        self.boff = 0;
    }

    /// `n` echantillons du bloc ; un pas de la grille a chaque multiple de
    /// 32 (absolu).
    pub fn advance(&mut self, mut n: u32) {
        while n > 0 {
            let k = n.min(self.tleft);
            self.step(k);
            n -= k;
            self.tleft -= k;
            self.boff += k;
            if self.tleft == 0 {
                self.tick();
                self.tleft = TICK;
            }
        }
    }

    /// Un slot eteint : le temps passe sur la grille, rien d'autre (le JSFX
    /// garde une grille pour ses 16 slots ; un slot eteint n'avance pas).
    pub fn idle(&mut self, n: u32) {
        let r = n % TICK;
        if r >= self.tleft {
            self.tleft = TICK - (r - self.tleft);
        } else {
            self.tleft -= r;
        }
    }

    /// Le slot se rallume : la sortie repart de la forme (sans lissage), et
    /// un transport deja en marche compte comme un Play.
    pub fn wake(&mut self) {
        self.fresh = true;
        self.was_playing = false;
    }

    /// Un bloc entier : `edges` dates dans le bloc, dans l'ordre.
    pub fn block(&mut self, c: &Clock, n: u32, edges: &[(u32, Edge)]) {
        self.begin(c);
        let mut at = 0;
        for &(o, e) in edges {
            let o = o.clamp(at, n);
            self.advance(o - at);
            at = o;
            match e {
                Edge::Strike => self.strike(),
                Edge::Release => self.release(),
            }
        }
        self.advance(n - at);
        self.finish();
    }

    /// La fin du bloc : la sortie et la tete, a cet echantillon. La valeur
    /// exacte, lissee depuis le dernier pas de la grille (`m` echantillons)
    /// sans changer l'etat du lissage.
    pub fn finish(&mut self) {
        if self.lock {
            self.set_pos((self.beat + self.boff as f64 * self.bps) / self.div);
        }
        let o = self.neutral + (self.raw() - self.neutral) * self.amt;
        let m = (TICK - self.tleft) as f64;
        self.out = if self.fresh || self.sm <= 0.0 {
            o
        } else {
            self.s + (o - self.s) * (1.0 - (-m * 1000.0 / (self.sm * self.sr)).exp())
        };
        self.pho = self.place().0;
    }

    fn step(&mut self, k: u32) {
        let kf = k as f64;
        if self.shape.mode.loops() {
            if !self.lock {
                self.cnt += kf;
                self.pos = self.base + self.inc * self.cnt;
            }
            return;
        }
        match self.st {
            State::Run => {
                self.cnt += kf;
                let mut p = self.base + self.inc * self.cnt;
                // Le retard tenu passe : la montee reprend la ou elle passe
                // par le niveau tenu (la base ne bouge pas : la position
                // reste la meme quelle que soit la decoupe en blocs).
                if self.hold_on && p >= self.x1() {
                    p += self.skip;
                }
                if self.shape.mode == Mode::OneShot {
                    if p >= 1.0 {
                        self.set_pos(1.0);
                        self.st = State::End;
                        self.hold_on = false;
                    } else {
                        self.pos = p;
                    }
                } else if p >= self.xs {
                    self.set_pos(self.xs);
                    self.st = State::Hold;
                    self.hold_on = false;
                } else {
                    self.pos = p;
                }
            }
            State::Release => {
                self.cnt += kf;
                let p = self.base + self.inc * self.cnt;
                if p >= 1.0 {
                    self.set_pos(1.0);
                    self.st = State::End;
                } else {
                    self.pos = p;
                }
            }
            _ => {}
        }
    }

    /// Ou lire la forme : x, le rang de la note, le cycle, et si la boucle
    /// se referme sur le cycle suivant.
    fn place(&self) -> (f64, f64, f64, bool) {
        match self.shape.mode {
            Mode::Loop | Mode::Trigger => {
                let u = self.pos + self.shape.phase;
                let c = u.floor();
                let n = if self.shape.mode == Mode::Trigger {
                    self.cur_n
                } else {
                    0.0
                };
                (u - c, n, c, true)
            }
            _ => (self.pos, self.cur_n, 0.0, false),
        }
    }

    /// La valeur de la forme maintenant (avant le neutre, amount, le
    /// lissage) : tiree, et mise a l'echelle apres un relacher.
    pub fn raw(&self) -> f64 {
        let sh = &self.shape;
        let (x, n, c, loops) = self.place();
        if self.hold_on && self.st == State::Run && x < self.x1() {
            return self.hold;
        }
        let d = Draw::of(sh, n, c, loops);
        let mut v = eval(sh.points(), x, |j| d.y(sh, j));
        if sh.mode == Mode::Sustain && matches!(self.st, State::Release | State::End) {
            let t = if self.xs < 1.0 {
                (x - self.xs) / (1.0 - self.xs)
            } else {
                1.0
            };
            let t = t.clamp(0.0, 1.0);
            v = self.ye + (v - self.ye) * self.g + (1.0 - t) * self.d;
            v = clamp01(v);
        }
        v
    }

    fn tick(&mut self) {
        if self.lock {
            self.set_pos((self.beat + self.boff as f64 * self.bps) / self.div);
        }
        let o = self.neutral + (self.raw() - self.neutral) * self.amt;
        if self.fresh {
            self.s = o;
            self.fresh = false;
        } else {
            self.s += (o - self.s) * self.a;
        }
    }

    /// Une note commence.
    pub fn strike(&mut self) {
        match self.shape.mode {
            Mode::Loop => {}
            Mode::Trigger => {
                self.n_count += 1.0;
                self.cur_n = self.n_count;
                self.set_pos(0.0);
            }
            Mode::OneShot | Mode::Sustain => {
                let l = self.raw();
                self.n_count += 1.0;
                self.cur_n = self.n_count;
                self.g = 1.0;
                self.d = 0.0;
                self.hold_on = false;
                let mut p = self.legato(l);
                if let Some(x) = self.delay_hold(l) {
                    self.hold_on = true;
                    self.hold = l;
                    self.skip = x - self.x1();
                }
                self.st = State::Run;
                if self.shape.mode == Mode::Sustain && p >= self.xs {
                    p = self.xs;
                    self.st = State::Hold;
                    self.hold_on = false;
                }
                self.set_pos(p);
            }
        }
    }

    /// Le x du point 1 (le bout du premier segment).
    fn x1(&self) -> f64 {
        self.shape.points()[1].x
    }

    /// Une note court encore (elle va au point SUSTAIN ou le tient) : une
    /// refrappe au bout du premier segment y reste (le sommet d'une attaque,
    /// comme ENV refrappee dans son maintien). Une forme finie qui tient son
    /// bout repart, elle, du debut.
    fn running(&self) -> bool {
        matches!(self.st, State::Run | State::Hold)
    }

    /// Le depart d'une note neuve : le x du premier segment ou il passe par
    /// le niveau courant `l`, s'il y passe (apres son depart ; son bout aussi
    /// tant que la note court, [`Runner::running`]) ; sinon 0. Pas en
    /// SUSTAIN quand le point SUSTAIN est le premier.
    fn legato(&self, l: f64) -> f64 {
        let sh = &self.shape;
        if sh.mode == Mode::Sustain && sh.sus < 1 {
            return 0.0;
        }
        let pts = sh.points();
        let d = Draw::of(sh, self.cur_n, 0.0, false);
        let y0 = d.y(sh, 0);
        let y1 = d.y(sh, 1);
        let seg = pts[0].seg;
        if seg == Seg::Step || (y1 - y0).abs() <= 0.000000001 {
            return 0.0;
        }
        let f = (l - y0) / (y1 - y0);
        if f > 0.0 && (f < 1.0 || (f <= 1.0 && self.running())) {
            let t = seg.inv(f).unwrap_or(0.0);
            pts[0].x + (pts[1].x - pts[0].x) * t
        } else {
            0.0
        }
    }

    /// LE RETARD TENU : un premier segment en marche (le retard d'une
    /// enveloppe), puis une montee (pas une marche) qui passe par le niveau
    /// courant `l` (comme [`Runner::legato`]). Rend le x ou la
    /// montee passe par `l` : la marche tient `l`, puis la forme reprend la.
    /// Rien ailleurs (et pas en SUSTAIN quand le point SUSTAIN est dans le
    /// retard ou a son bout).
    fn delay_hold(&self, l: f64) -> Option<f64> {
        let sh = &self.shape;
        let pts = sh.points();
        if pts.len() < 3 || pts[0].seg != Seg::Step || pts[1].seg == Seg::Step {
            return None;
        }
        if sh.mode == Mode::Sustain && sh.sus < 2 {
            return None;
        }
        let d = Draw::of(sh, self.cur_n, 0.0, false);
        let y1 = d.y(sh, 1);
        let y2 = d.y(sh, 2);
        if (y2 - y1).abs() <= 0.000000001 {
            return None;
        }
        let f = (l - y1) / (y2 - y1);
        if f > 0.0 && (f < 1.0 || (f <= 1.0 && self.running())) {
            let t = pts[1].seg.inv(f).unwrap_or(0.0);
            Some(pts[1].x + (pts[2].x - pts[1].x) * t)
        } else {
            None
        }
    }

    /// Plus rien n'est tenu : SUSTAIN joue la fin, depuis le niveau atteint.
    pub fn release(&mut self) {
        if self.shape.mode != Mode::Sustain || !matches!(self.st, State::Run | State::Hold) {
            return;
        }
        let l = self.raw();
        let sh = &self.shape;
        let d = Draw::of(sh, self.cur_n, 0.0, false);
        let ys = eval(sh.points(), self.xs, |j| d.y(sh, j));
        let ye = eval(sh.points(), 1.0, |j| d.y(sh, j));
        if (ys - ye).abs() > 0.000000001 {
            self.g = (l - ye) / (ys - ye);
            self.d = 0.0;
        } else {
            self.g = 1.0;
            self.d = l - ys;
        }
        self.ye = ye;
        self.hold_on = false;
        self.set_pos(self.xs);
        self.st = if self.xs >= 1.0 {
            State::End
        } else {
            State::Release
        };
    }
}
