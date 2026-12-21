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
//!
//! LE RACCORD (21 decembre, « des clics quand je modifie les courbes et les
//! points pendant que le son tourne ») : une forme qui change en courant (ses
//! points, son point SUSTAIN, sa phase ; ou son mode, sa division, sa
//! polarite, sa graine) ne fait jamais sauter la sortie. L'ecart entre ce
//! qu'elle rendait a la fin du bloc d'avant et ce que la nouvelle rend au
//! meme instant (meme position, meme etat : la phase et l'etat ne bougent
//! pas) s'ajoute a la sortie et retombe en ligne droite a zero en
//! [`GLIDE_S`]. La sortie glisse ainsi de l'ancienne forme a la nouvelle ;
//! deux changements qui se suivent se raccordent l'un a l'autre (l'ecart part
//! de ce qui sortait, raccord compris). Le JSFX fait exactement la meme chose
//! (`tests/jsfx_exact.rs`). Sans changement, rien ne bouge : la sortie reste
//! la forme au bit pres.

use crate::model::{Draw, K_LINEAR, Mode, Point, Seg, Shape, clamp01, eval};

/// Le pas de la grille, en echantillons.
pub const TICK: u32 = 32;

/// LE RACCORD d'une forme qui change en courant (secondes) : l'ecart retombe
/// a zero en ligne droite en ce temps.
///
/// POURQUOI 20 MS : un lien de REAPER lit la sortie du JSFX une fois par bloc
/// audio (512 echantillons a 48 kHz : 10,7 ms). Un raccord plus court qu'un
/// bloc ne raccorderait rien pour un effet tiers : le saut arriverait entier
/// au bloc suivant. 20 ms le coupent en deux marches au moins a 512, en huit
/// a 128 ; un geste du grand editeur ecrit toutes les 40 ms, chaque raccord
/// finit avant le suivant. Dans CP Source (a l'echantillon), c'est une rampe
/// de 20 ms : un saut de toute la course y monte au plus de 1/960 par
/// echantillon, la pente d'un sinus plein de 8 Hz, bien sous l'audible.
pub const GLIDE_S: f64 = 0.02;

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
///
/// Le coureur est une forme et son etat ([`Core`]) : CP Source fait courir
/// une meme forme dans chacune de ses voix, chaque voix avec son etat seul.
#[derive(Clone, Debug)]
pub struct Runner {
    shape: Shape,
    core: Core,
}

impl Runner {
    pub fn new(shape: Shape) -> Runner {
        let core = Core::new(&shape);
        Runner { shape, core }
    }

    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// L'etat seul (ce qu'une voix de CP Source garde).
    pub fn core(&self) -> &Core {
        &self.core
    }

    /// Une forme neuve (ses points, ses reglages) : l'etat reste, la phase
    /// aussi. Un point SUSTAIN tenu suit son nouveau x. Un autre mode remet
    /// l'etat au repos au bloc suivant. La sortie s'y raccorde
    /// ([`GLIDE_S`]).
    pub fn set_shape(&mut self, shape: Shape) {
        let old = std::mem::replace(&mut self.shape, shape);
        self.core.reshape_from(&old, &self.shape);
    }

    /// Un raccord court-il (la sortie glisse encore vers la forme) ?
    pub fn gliding(&self) -> bool {
        self.core.gliding()
    }

    /// La sortie (0..1) a la fin du dernier bloc : ce que le curseur cache
    /// du JSFX porte.
    pub fn output(&self) -> f64 {
        self.core.output()
    }

    /// Ou la tete de lecture est dans la forme (0..1), a la fin du dernier
    /// bloc.
    pub fn phase(&self) -> f64 {
        self.core.phase()
    }

    pub fn state(&self) -> State {
        self.core.state()
    }

    /// La position brute (passes, ou 0..1).
    pub fn position(&self) -> f64 {
        self.core.position()
    }

    /// Le debut d'un bloc : les reglages, le transport.
    pub fn begin(&mut self, c: &Clock) {
        self.core.begin(&self.shape, c);
    }

    /// `n` echantillons du bloc ; un pas de la grille a chaque multiple de
    /// 32 (absolu).
    pub fn advance(&mut self, n: u32) {
        self.core.advance(&self.shape, n);
    }

    /// Un slot eteint : le temps passe sur la grille, rien d'autre.
    pub fn idle(&mut self, n: u32) {
        self.core.idle(n);
    }

    /// Le slot se rallume : la sortie repart de la forme (sans lissage), et
    /// un transport deja en marche compte comme un Play.
    pub fn wake(&mut self) {
        self.core.wake();
    }

    /// Un bloc entier : `edges` dates dans le bloc, dans l'ordre.
    pub fn block(&mut self, c: &Clock, n: u32, edges: &[(u32, Edge)]) {
        self.core.block(&self.shape, c, n, edges);
    }

    /// La fin du bloc : la sortie et la tete, a cet echantillon.
    pub fn finish(&mut self) {
        self.core.finish(&self.shape);
    }

    /// Chaque echantillon de `out` recoit la sortie a cet echantillon,
    /// exactement ce que `advance(1)` puis `finish()` y rendraient.
    pub fn render(&mut self, out: &mut [f64]) {
        self.core.render(&self.shape, out);
        self.core.pho = self.core.place(&self.shape).0;
    }

    /// La valeur de la forme maintenant (avant le neutre, amount, le
    /// lissage) : tiree, et mise a l'echelle apres un relacher.
    pub fn raw(&self) -> f64 {
        self.core.raw(&self.shape)
    }

    /// Une note commence.
    pub fn strike(&mut self) {
        self.core.strike(&self.shape);
    }

    /// Plus rien n'est tenu : SUSTAIN joue la fin, depuis le niveau atteint.
    pub fn release(&mut self) {
        self.core.release(&self.shape);
    }
}

/// L'ETAT d'une forme qui court, sans la forme : chaque methode la recoit.
/// [`Runner`] en est l'enveloppe (une forme, un etat) ; CP Source garde une
/// forme et un etat par voix. La forme donnee doit rester la meme d'un
/// appel au suivant, sauf par [`Core::reshape`].
#[derive(Clone, Copy, Debug)]
pub struct Core {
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
    /// La graine vue au bloc precedent (une autre : un raccord).
    seed: u32,
    // Les sorties.
    out: f64,
    pho: f64,
    /// LE RACCORD : l'ecart au depart (0 : aucun), les echantillons passes
    /// depuis son depart au debut du bloc, sa longueur ; la sortie avant
    /// lissage (raccord compris) au dernier echantillon rendu, et si elle est
    /// connue ; une forme neuve attend le debut du bloc pour se raccorder.
    gl: f64,
    glc: f64,
    gn: f64,
    o_end: f64,
    o_ok: bool,
    join: bool,
    /// Le segment lu au dernier echantillon (le rendu a l'echantillon).
    seg: SegCache,
}

/// LE SEGMENT EN CACHE : ou il commence et finit, ses deux hauteurs tirees
/// (pour une note et un cycle), et les constantes de sa loi (le denominateur
/// d'une courbe, l'arc d'un sinus). Il rend au bit pres ce que rend
/// l'evaluation complete (les memes operations dans le meme ordre), sans la
/// recherche du segment, le hachage du hasard, ni que la moitie des
/// exponentielles et des cosinus : un seul par echantillon.
#[derive(Clone, Copy, Debug)]
struct SegCache {
    ok: bool,
    /// Le rang du segment ; `usize::MAX` : apres le dernier point.
    j: usize,
    n: f64,
    c: f64,
    x0: f64,
    x1: f64,
    w: f64,
    y0: f64,
    y1: f64,
    law: Law,
}

#[derive(Clone, Copy, Debug)]
enum Law {
    /// La valeur tenue (une marche, apres le dernier point).
    Hold,
    Line,
    /// `(e^(k t) - 1) / den`.
    Curve {
        k: f64,
        den: f64,
    },
    /// `(-cos(a + ba t) - c0) / den`.
    Sine {
        a: f64,
        ba: f64,
        c0: f64,
        den: f64,
    },
}

impl SegCache {
    const NONE: SegCache = SegCache {
        ok: false,
        j: 0,
        n: 0.0,
        c: 0.0,
        x0: 0.0,
        x1: 0.0,
        w: 1.0,
        y0: 0.0,
        y1: 0.0,
        law: Law::Hold,
    };

    /// Le segment `j` (le premier dont l'arrivee est apres x), tire pour
    /// (n, c).
    fn fill(sh: &Shape, d: &Draw, j: usize, n: f64, c: f64) -> SegCache {
        let pts: &[Point] = sh.points();
        let last = pts.len() - 1;
        if j >= last {
            return SegCache {
                ok: true,
                j: usize::MAX,
                n,
                c,
                x0: pts[last].x,
                x1: f64::INFINITY,
                w: 1.0,
                y0: d.y(sh, last),
                y1: 0.0,
                law: Law::Hold,
            };
        }
        let (p, q) = (pts[j], pts[j + 1]);
        let y0 = d.y(sh, j);
        let law = match p.seg {
            Seg::Step => Law::Hold,
            Seg::Curve(k) => {
                if k.abs() < K_LINEAR {
                    Law::Line
                } else {
                    Law::Curve {
                        k,
                        den: k.exp() - 1.0,
                    }
                }
            }
            Seg::Sine(u) => {
                let h = std::f64::consts::PI / 2.0;
                let (a, b) = ((-u).max(0.0) * h, std::f64::consts::PI - u.max(0.0) * h);
                let c0 = -a.cos();
                let c1 = -b.cos();
                Law::Sine {
                    a,
                    ba: b - a,
                    c0,
                    den: c1 - c0,
                }
            }
        };
        let y1 = if matches!(law, Law::Hold) {
            0.0
        } else {
            d.y(sh, j + 1)
        };
        SegCache {
            ok: true,
            j,
            n,
            c,
            x0: p.x,
            x1: q.x,
            w: (q.x - p.x).max(0.000000001),
            y0,
            y1,
            law,
        }
    }

    #[inline]
    fn value(&self, x: f64) -> f64 {
        let t = || (x - self.x0) / self.w;
        match self.law {
            Law::Hold => self.y0,
            Law::Line => self.y0 + (self.y1 - self.y0) * t(),
            Law::Curve { k, den } => {
                self.y0 + (self.y1 - self.y0) * (((k * t()).exp() - 1.0) / den)
            }
            Law::Sine { a, ba, c0, den } => {
                self.y0 + (self.y1 - self.y0) * ((-(a + ba * t()).cos() - c0) / den)
            }
        }
    }
}

impl Core {
    pub fn new(shape: &Shape) -> Core {
        Core::with(shape.neutral(), shape.sus_x())
    }

    fn with(neutral: f64, xs: f64) -> Core {
        Core {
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
            seed: 0,
            out: neutral,
            pho: 0.0,
            gl: 0.0,
            glc: 0.0,
            gn: 1.0,
            o_end: neutral,
            o_ok: false,
            join: false,
            seg: SegCache::NONE,
        }
    }

    /// Un etat au repos, sans forme (une voix de CP Source qui n'en a pas
    /// encore : le neutre 0, le point SUSTAIN au bout). Avant de courir, il
    /// recoit sa forme par [`Core::reshape`].
    pub fn blank() -> Core {
        Core::with(0.0, 1.0)
    }

    /// La forme a change (ses points, ses reglages) : l'etat reste, la
    /// position aussi. Un point SUSTAIN tenu suit son nouveau x. Sans
    /// raccord : celui qui l'appelle corrige lui-meme le saut (l'ampli de CP
    /// Source, a sa loi) ; sinon [`Core::reshape_from`].
    pub fn reshape(&mut self, sh: &Shape) {
        self.seg.ok = false;
        self.xs = sh.sus_x();
        if self.st == State::Hold {
            self.set_pos(self.xs);
        }
        // Le retard tenu suit la montee redessinee : elle reprendra la ou
        // elle passe maintenant par le niveau tenu (sinon la fin du retard
        // sauterait plus tard, hors de tout raccord).
        if self.hold_on {
            match self.delay_hold(sh, self.hold) {
                Some(x) => self.skip = x - x1(sh),
                None => self.hold_on = false,
            }
        }
    }

    /// LA FORME CHANGE EN COURANT, de `old` a `new` : l'etat et la phase
    /// restent ([`Core::reshape`]). Si ses points, son point SUSTAIN ou sa
    /// phase ont change (ce que la boite aux lettres du JSFX porte), la
    /// sortie s'y raccorde au debut du bloc suivant ([`GLIDE_S`]) ; un autre
    /// mode, une autre division, une autre polarite, une autre graine s'y
    /// raccordent d'eux-memes ([`Core::begin`]).
    pub fn reshape_from(&mut self, old: &Shape, new: &Shape) {
        if old.points() != new.points() || old.sus != new.sus || old.phase != new.phase {
            self.join = true;
        }
        self.reshape(new);
    }

    /// La duree libre d'une forme qui s'arrete a change sans que rien ne la
    /// recommence (l'ampli de CP Source, dont le bloc ne recommence pas) : le
    /// pas suit, la position reste.
    pub fn retime(&mut self, sh: &Shape) {
        if sh.mode.loops() || sh.sync.is_some() || self.sr <= 0.0 {
            return;
        }
        let inc = 1000.0 / (sh.ms * self.sr);
        if inc != self.inc {
            self.set_pos(self.pos);
            self.inc = inc;
        }
    }

    /// Un raccord court-il ?
    pub fn gliding(&self) -> bool {
        self.gl != 0.0
    }

    /// La sortie avant lissage, raccord compris : `o` plus l'ecart du
    /// raccord a cet echantillon, bornee a 0..1.
    #[inline]
    fn glide(&self, o: f64) -> f64 {
        let c = self.glc + self.boff as f64;
        if c < self.gn {
            clamp01(o + self.gl * (1.0 - c / self.gn))
        } else {
            o
        }
    }

    /// La position posee : une nouvelle base, le compte a zero.
    fn set_pos(&mut self, p: f64) {
        self.pos = p;
        self.base = p;
        self.cnt = 0.0;
    }

    /// Pose la position (de 0 a 1 pour une forme qui s'arrete) : l'ampli de
    /// CP Source y garde sa place quand ses temps changent
    /// ([`crate::amp::remap`]). Le retard tenu s'oublie.
    pub fn place_at(&mut self, p: f64) {
        if p.is_finite() {
            self.set_pos(p);
        }
        self.hold_on = false;
    }

    pub fn output(&self) -> f64 {
        self.out
    }

    pub fn phase(&self) -> f64 {
        self.pho
    }

    pub fn state(&self) -> State {
        self.st
    }

    pub fn position(&self) -> f64 {
        self.pos
    }

    /// Le rang de la note qui court (le hasard d'une forme qui suit les
    /// notes).
    pub fn note_rank(&self) -> f64 {
        self.cur_n
    }

    /// Le debut d'un bloc : les reglages, le transport.
    pub fn begin(&mut self, sh: &Shape, c: &Clock) {
        self.seg.ok = false;
        let mode = sh.mode;
        // Le raccord qui court : son compte avance du bloc d'avant ; fini, il
        // s'eteint.
        if self.gl != 0.0 {
            self.glc += self.boff as f64;
        }
        let gn = (GLIDE_S * c.srate + 0.5).floor().max(1.0);
        if self.gl != 0.0 && self.glc >= gn {
            self.gl = 0.0;
        }
        let div = match sh.sync {
            Some(d) => d.beats(c.bar),
            None => 0.0,
        };
        // Ce qui fait sauter la sortie : une forme neuve, un autre mode, une
        // autre division (calee, la position est `beat / division`), une
        // autre polarite, une autre graine. Le raccord se pose a la fin de ce
        // debut de bloc, la nouvelle forme reglee.
        let neutral = sh.neutral();
        let join = self.o_ok
            && (self.join
                || self.mode.is_some_and(|m| m != mode)
                || div != self.div
                || neutral != self.neutral
                || sh.seed != self.seed);
        self.join = false;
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
        let bps = c.tempo / (60.0 * c.srate);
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
        let (sm, amount) = (sh.smooth, sh.amount);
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
        self.seed = sh.seed;
        self.gn = gn;
        if join {
            // La nouvelle forme ici, a la position de ce debut de bloc :
            // l'ecart a ce qui sortait est le raccord.
            if self.lock {
                self.set_pos((self.beat + self.boff as f64 * self.bps) / self.div);
            }
            let o = self.neutral + (self.raw_fast(sh) - self.neutral) * self.amt;
            self.gl = self.o_end - o;
            self.glc = 0.0;
        }
    }

    /// `n` echantillons du bloc ; un pas de la grille a chaque multiple de
    /// 32 (absolu).
    pub fn advance(&mut self, sh: &Shape, mut n: u32) {
        while n > 0 {
            let k = n.min(self.tleft);
            self.step(sh, k);
            n -= k;
            self.tleft -= k;
            self.boff += k;
            if self.tleft == 0 {
                self.tick(sh);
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
        // Rien ne sortait : rien a raccorder.
        self.o_ok = false;
        self.gl = 0.0;
        self.join = false;
    }

    /// Un bloc entier : `edges` dates dans le bloc, dans l'ordre.
    pub fn block(&mut self, sh: &Shape, c: &Clock, n: u32, edges: &[(u32, Edge)]) {
        self.begin(sh, c);
        let mut at = 0;
        for &(o, e) in edges {
            let o = o.clamp(at, n);
            self.advance(sh, o - at);
            at = o;
            match e {
                Edge::Strike => self.strike(sh),
                Edge::Release => self.release(sh),
            }
        }
        self.advance(sh, n - at);
        self.finish(sh);
    }

    /// La fin du bloc : la sortie et la tete, a cet echantillon. La valeur
    /// exacte, lissee depuis le dernier pas de la grille (`m` echantillons)
    /// sans changer l'etat du lissage.
    pub fn finish(&mut self, sh: &Shape) {
        self.settle(sh);
        self.pho = self.place(sh).0;
    }

    /// [`Core::finish`] sans la tete de lecture (le rendu a l'echantillon la
    /// pose une fois, a la fin).
    #[inline]
    fn settle(&mut self, sh: &Shape) {
        if self.lock {
            self.set_pos((self.beat + self.boff as f64 * self.bps) / self.div);
        }
        let mut o = self.neutral + (self.raw_fast(sh) - self.neutral) * self.amt;
        if self.gl != 0.0 {
            o = self.glide(o);
        }
        self.o_end = o;
        self.o_ok = true;
        self.out = if self.fresh || self.sm <= 0.0 {
            o
        } else {
            let m = (TICK - self.tleft) as f64;
            self.s + (o - self.s) * (1.0 - (-m * 1000.0 / (self.sm * self.sr)).exp())
        };
    }

    /// LA SORTIE A CHAQUE ECHANTILLON : `out[i]` est exactement ce que
    /// `advance(1)` puis `finish()` rendraient a cet echantillon (la
    /// modulation a la frequence audio de CP Source). Sans allocation. La
    /// tete de lecture ([`Core::phase`]) n'y est pas tenue a jour (le
    /// [`Runner`] la pose).
    ///
    /// LE CHEMIN COURT : sans lissage ni calage, une boucle, ou une forme
    /// qui s'arrete loin de ses bornes, avance d'un echantillon a l'autre
    /// dans le segment en cache, sans repasser par la machinerie generale
    /// (les memes operations, au bit pres : le test le verifie).
    pub fn render(&mut self, sh: &Shape, out: &mut [f64]) {
        let mut i = 0;
        while i < out.len() {
            if self.sm <= 0.0 && !self.lock && !self.hold_on && self.gl == 0.0 {
                let m = self.render_fast(sh, &mut out[i..]);
                if m > 0 {
                    i += m;
                    continue;
                }
            }
            // advance(1), en ligne : un pas de la grille au bout de 32.
            self.step(sh, 1);
            self.tleft -= 1;
            self.boff += 1;
            if self.tleft == 0 {
                self.tick(sh);
                self.tleft = TICK;
            }
            self.settle(sh);
            out[i] = self.out;
            i += 1;
        }
    }

    /// Le chemin court jusqu'au prochain pas de la grille (ou la fin de
    /// `out`) ; rend le nombre d'echantillons rendus (0 : la machinerie
    /// generale prend cet echantillon, une borne est franchie).
    fn render_fast(&mut self, sh: &Shape, out: &mut [f64]) -> usize {
        let m = (self.tleft as usize).min(out.len());
        let (neutral, amt) = (self.neutral, self.amt);
        let mut done = 0;
        match sh.mode {
            Mode::Loop | Mode::Trigger => {
                let n = if sh.mode == Mode::Trigger {
                    self.cur_n
                } else {
                    0.0
                };
                let ph = sh.phase;
                for o in out[..m].iter_mut() {
                    self.cnt += 1.0;
                    self.pos = self.base + self.inc * self.cnt;
                    let u = self.pos + ph;
                    let k = &self.seg;
                    let hit = k.ok && k.n == n && u >= k.c && u < k.c + 1.0 && {
                        let x = u - k.c;
                        x > 0.0 && x >= k.x0 && x < k.x1
                    };
                    let v = if hit {
                        k.value(u - k.c)
                    } else {
                        self.raw_fast(sh)
                    };
                    *o = neutral + (v - neutral) * amt;
                    done += 1;
                }
            }
            Mode::OneShot | Mode::Sustain => {
                let n = self.cur_n;
                let sustain = sh.mode == Mode::Sustain;
                let limit = match self.st {
                    State::Run if sustain => self.xs,
                    State::Run | State::Release => 1.0,
                    _ => f64::INFINITY,
                };
                let moving = matches!(self.st, State::Run | State::Release);
                let scaled = sustain && matches!(self.st, State::Release | State::End);
                // Tenue (le palier, la fin, le repos) : la meme valeur a
                // chaque echantillon, calculee une fois.
                let mut held: Option<f64> = None;
                for o in out[..m].iter_mut() {
                    if let Some(h) = held {
                        *o = h;
                        done += 1;
                        continue;
                    }
                    if moving {
                        let p = self.base + self.inc * (self.cnt + 1.0);
                        if p >= limit {
                            break;
                        }
                        self.cnt += 1.0;
                        self.pos = p;
                    }
                    let x = self.pos;
                    let k = &self.seg;
                    let hit = k.ok && k.n == n && k.c == 0.0 && x > 0.0 && x >= k.x0 && x < k.x1;
                    let mut v = if hit {
                        k.value(x)
                    } else {
                        let pts = sh.points();
                        if x <= pts[0].x {
                            Draw::of(sh, n, 0.0, false).y(sh, 0)
                        } else {
                            self.eval_fast(sh, x, n, 0.0, false)
                        }
                    };
                    if scaled {
                        let t = if self.xs < 1.0 {
                            (x - self.xs) / (1.0 - self.xs)
                        } else {
                            1.0
                        };
                        let t = t.clamp(0.0, 1.0);
                        v = self.ye + (v - self.ye) * self.g + (1.0 - t) * self.d;
                        v = clamp01(v);
                    }
                    *o = neutral + (v - neutral) * amt;
                    if !moving {
                        held = Some(*o);
                    }
                    done += 1;
                }
            }
        }
        if done > 0 {
            self.tleft -= done as u32;
            self.boff += done as u32;
            if self.tleft == 0 {
                self.tick(sh);
                self.tleft = TICK;
            }
            // Sans lissage ni raccord, la sortie est la sortie avant lissage.
            self.out = out[done - 1];
            self.o_end = self.out;
            self.o_ok = true;
        }
        done
    }

    fn step(&mut self, sh: &Shape, k: u32) {
        let kf = k as f64;
        if sh.mode.loops() {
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
                if self.hold_on && p >= x1(sh) {
                    p += self.skip;
                }
                if sh.mode == Mode::OneShot {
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
    fn place(&self, sh: &Shape) -> (f64, f64, f64, bool) {
        match sh.mode {
            Mode::Loop | Mode::Trigger => {
                let u = self.pos + sh.phase;
                let c = u.floor();
                let n = if sh.mode == Mode::Trigger {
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
    pub fn raw(&self, sh: &Shape) -> f64 {
        let (x, n, c, loops) = self.place(sh);
        if self.hold_on && self.st == State::Run && x < x1(sh) {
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

    /// [`Core::raw`] par le segment en cache : les memes nombres au bit
    /// pres.
    fn raw_fast(&mut self, sh: &Shape) -> f64 {
        let (x, n, c, loops) = match sh.mode {
            Mode::Loop | Mode::Trigger => {
                let u = self.pos + sh.phase;
                // Le cycle du cache tant que u y reste (floor sans appel).
                let k = &self.seg;
                let c = if k.ok && u >= k.c && u < k.c + 1.0 {
                    k.c
                } else {
                    u.floor()
                };
                let n = if sh.mode == Mode::Trigger {
                    self.cur_n
                } else {
                    0.0
                };
                (u - c, n, c, true)
            }
            _ => (self.pos, self.cur_n, 0.0, false),
        };
        if self.hold_on && self.st == State::Run && x < x1(sh) {
            return self.hold;
        }
        let mut v = self.eval_fast(sh, x, n, c, loops);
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

    /// Le chemin du cache, pour les tests (il doit rendre [`Core::raw`] au
    /// bit pres).
    #[cfg(test)]
    pub(crate) fn raw_cached(&mut self, sh: &Shape) -> f64 {
        self.raw_fast(sh)
    }

    /// L'evaluation (`model::eval`) par le segment en cache.
    fn eval_fast(&mut self, sh: &Shape, x: f64, n: f64, c: f64, loops: bool) -> f64 {
        let pts = sh.points();
        if x <= pts[0].x {
            return Draw::of(sh, n, c, loops).y(sh, 0);
        }
        let k = &self.seg;
        if k.ok && k.n == n && k.c == c && x >= k.x0 && x < k.x1 {
            return k.value(x);
        }
        let d = Draw::of(sh, n, c, loops);
        // Le premier segment dont l'arrivee est apres x : depuis celui du
        // cache s'il est avant x (aucun segment d'avant ne finit apres lui).
        let last = pts.len() - 1;
        let from = if k.ok && k.j < last && x >= pts[k.j].x {
            k.j
        } else {
            0
        };
        let mut j = last;
        for i in from..last {
            if x < pts[i + 1].x {
                j = i;
                break;
            }
        }
        self.seg = SegCache::fill(sh, &d, j, n, c);
        self.seg.value(x)
    }

    fn tick(&mut self, sh: &Shape) {
        if self.lock {
            self.set_pos((self.beat + self.boff as f64 * self.bps) / self.div);
        }
        let mut o = self.neutral + (self.raw_fast(sh) - self.neutral) * self.amt;
        if self.gl != 0.0 {
            o = self.glide(o);
        }
        if self.fresh {
            self.s = o;
            self.fresh = false;
        } else {
            self.s += (o - self.s) * self.a;
        }
    }

    /// Une note commence.
    pub fn strike(&mut self, sh: &Shape) {
        self.strike_from(sh, None, None);
    }

    /// Une note commence, depuis le niveau `level` (celui que l'ampli de CP
    /// Source fait entendre, qui peut s'ecarter de la forme : le palier qui
    /// glisse) et, s'il est donne, au rang de note `n` (le hasard d'une voix
    /// de CP Source : la n-ieme note depuis le Play, comme la copie de la
    /// piste).
    pub fn strike_at(&mut self, sh: &Shape, level: Option<f64>, n: Option<f64>) {
        self.strike_from(sh, level, n);
    }

    fn strike_from(&mut self, sh: &Shape, level: Option<f64>, n: Option<f64>) {
        match sh.mode {
            Mode::Loop => {}
            Mode::Trigger => {
                self.n_count = match n {
                    Some(n) => n,
                    None => self.n_count + 1.0,
                };
                self.cur_n = self.n_count;
                self.set_pos(0.0);
            }
            Mode::OneShot | Mode::Sustain => {
                let l = match level {
                    Some(l) => l,
                    None => self.raw(sh),
                };
                self.n_count = match n {
                    Some(n) => n,
                    None => self.n_count + 1.0,
                };
                self.cur_n = self.n_count;
                self.g = 1.0;
                self.d = 0.0;
                self.hold_on = false;
                let mut p = self.legato(sh, l);
                if let Some(x) = self.delay_hold(sh, l) {
                    self.hold_on = true;
                    self.hold = l;
                    self.skip = x - x1(sh);
                }
                self.st = State::Run;
                if sh.mode == Mode::Sustain && p >= self.xs {
                    p = self.xs;
                    self.st = State::Hold;
                    self.hold_on = false;
                }
                self.set_pos(p);
            }
        }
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
    /// tant que la note court, [`Core::running`]) ; sinon 0. Pas en
    /// SUSTAIN quand le point SUSTAIN est le premier.
    fn legato(&self, sh: &Shape, l: f64) -> f64 {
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
    /// courant `l` (comme [`Core::legato`]). Rend le x ou la
    /// montee passe par `l` : la marche tient `l`, puis la forme reprend la.
    /// Rien ailleurs (et pas en SUSTAIN quand le point SUSTAIN est dans le
    /// retard ou a son bout).
    fn delay_hold(&self, sh: &Shape, l: f64) -> Option<f64> {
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
    pub fn release(&mut self, sh: &Shape) {
        self.release_from(sh, None);
    }

    /// Le relacher depuis le niveau `level` (celui que l'ampli de CP Source
    /// fait entendre).
    pub fn release_at(&mut self, sh: &Shape, level: f64) {
        self.release_from(sh, Some(level));
    }

    fn release_from(&mut self, sh: &Shape, level: Option<f64>) {
        if sh.mode != Mode::Sustain || !matches!(self.st, State::Run | State::Hold) {
            return;
        }
        let l = match level {
            Some(l) => l,
            None => self.raw(sh),
        };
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

/// Le x du point 1 (le bout du premier segment).
fn x1(sh: &Shape) -> f64 {
    sh.points()[1].x
}
