//! La voix d'une case audio : ce que la case demande ([`Plan`]), ce que la
//! voix joue ([`AudioPlay`]), et comment l'une suit l'autre EN JOUANT.
//!
//! Tout ce qui se regle passe par le meme plan, au lancement comme en
//! direct : une case qu'on relance sonne comme elle sonnait.

use super::*;
use crate::clip::Audio;

/// Le croisement quand une voix en remplace une autre (secondes) : celui du
/// moteur.
const SWAP_S: f64 = 0.005;
/// Le silence apres lequel un reglage est tenu pour pose : la case se recuit
/// (l'etireur est rendu) et sa vitesse s'ajuste a la mesure.
const SETTLE_S: f64 = 0.5;

/// Les courbes de l'enveloppe, pour le moteur (attaque, chute, relachement ;
/// -1..1, 0 : droite). Elle monte vite puis se pose, et tombe comme un son :
/// a mi-chemin, 57 % de l'attaque, un quart de la chute, un tiers du
/// relachement.
pub const ENV_CURVES: [f64; 3] = [0.1435, -0.5283, -0.3406];

/// Ce qu'une voix fait de sa matiere, a part de sa region et de son gain.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Shape {
    /// -1 (gauche) .. 1 (droite).
    pub pan: f64,
    pub reverse: bool,
    /// Le fondu du depart, en secondes.
    pub fade_in: f64,
    /// Le fondu du point de boucle, en secondes de la matiere jouee.
    pub xfade: f64,
    /// Attaque, chute (secondes), tenue (0..1), relachement (secondes).
    pub env: Option<[f64; 4]>,
}

/// Ce que la case demande, en frames du FICHIER.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub src: AudioSrc,
    pub start: i64,
    pub end: i64,
    pub looped: bool,
    pub gain: f64,
    /// La vitesse qui change la hauteur, celle qui ne la change pas, et la
    /// hauteur a part (des rapports ; 1 : sans).
    pub rate: f64,
    pub tempo: f64,
    pub shift: f64,
    pub shape: Shape,
    pub fade_out: f64,
    /// La vitesse avant l'ajustement a la mesure : si elle n'a pas change,
    /// une region qu'on tire ne change pas la hauteur sous la souris.
    base: (TempoMode, f64),
}

impl Plan {
    /// Secondes de fichier par seconde entendue.
    pub fn speed(&self) -> f64 {
        self.rate * self.tempo
    }
    fn span(&self) -> f64 {
        (self.end - self.start).max(1) as f64
    }
    /// L'etireur est necessaire.
    fn elastic(&self) -> bool {
        (self.tempo - 1.0).abs() > 1e-4 || (self.shift - 1.0).abs() > 1e-4
    }
}

/// Pourquoi une voix part.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    /// La case : son fondu d'entree, son attaque.
    Cell,
    /// Elle prend la suite d'une voix qui sonne : un croisement.
    Swap,
    /// Pareil, pendant un reglage : par le fichier (une version cuite se
    /// demandera quand il ne bougera plus).
    Live,
}

/// La voix d'une case, et ce qu'il faut pour la relancer.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioPlay {
    pub plan: Plan,
    /// Ce que la voix joue pour de vrai : le fichier, ou sa version cuite.
    pub src: AudioSrc,
    pub start: i64,
    pub end: i64,
    pub rate: f64,
    pub looped: bool,
    /// La version cuite joue : frames de fichier par frame cuite.
    baked: Option<f64>,
    /// La voix passe par l'etireur en direct.
    live: bool,
    /// Plus d'etireur libre : la case change de hauteur, on le dit une fois.
    pub flat: bool,
    /// Une version cuite est attendue, a demander a partir de ce frame.
    pub bake: Option<i64>,
    /// La vitesse s'ajuste a la mesure a partir de ce frame.
    settle: Option<i64>,
    /// La passe suivante d'un one-shot deja programmee (son frame).
    pub next_pass: i64,
    /// La voix de la passe d'avant (un one-shot qui sonne encore).
    pub prev: Option<u32>,
    /// La fin deja datee de la voix, et de celle d'avant (le fondu de fin
    /// d'un one-shot, la fin d'une case « une fois »).
    ends: (i64, i64),
    /// Le frame du moteur ou la tete aurait ete au debut de la region.
    zero: f64,
}

impl AudioPlay {
    pub(super) fn new(plan: Plan) -> AudioPlay {
        AudioPlay {
            src: plan.src.clone(),
            start: plan.start,
            end: plan.end,
            rate: plan.rate,
            looped: plan.looped,
            plan,
            baked: None,
            live: false,
            flat: false,
            bake: None,
            settle: None,
            next_pass: i64::MIN,
            prev: None,
            ends: (i64::MAX, i64::MAX),
            zero: 0.0,
        }
    }

    pub fn is_baked(&self) -> bool {
        self.baked.is_some()
    }

    /// Frames de fichier par frame du moteur.
    fn per_frame(&self, out_sr: f64) -> f64 {
        self.plan.speed() * self.plan.src.srate.max(1.0) / out_sr
    }

    /// Ou en est la tete dans la region, en frames de fichier depuis son
    /// debut (dans l'ordre joue).
    fn head(&self, at: f64, out_sr: f64) -> f64 {
        let o = (at - self.zero) * self.per_frame(out_sr);
        if self.plan.looped {
            o.rem_euclid(self.plan.span())
        } else {
            o.max(0.0)
        }
    }

    /// La tete, en secondes du fichier (l'editeur). Une fois finie : rien.
    pub fn file_pos(&self, at: i64, out_sr: f64) -> Option<f64> {
        let o = self.head(at as f64, out_sr);
        let p = &self.plan;
        if o >= p.span() || (at as f64) < self.zero {
            return None;
        }
        let f = if p.shape.reverse {
            p.end as f64 - 1.0 - o
        } else {
            p.start as f64 + o
        };
        Some(f / p.src.srate.max(1.0))
    }

    /// Pose la tete : `off` frames de fichier depuis le debut de la region.
    fn seek(&mut self, e: &mut dyn Engine, v: u32, off: f64, at: f64, out_sr: f64) {
        let o = off / self.baked.unwrap_or(1.0);
        let pos = if self.plan.shape.reverse {
            self.end as f64 - 1.0 - o
        } else {
            self.start as f64 + o
        };
        e.voice_seek(v, pos);
        self.zero = at - off / self.per_frame(out_sr).max(1e-12);
    }

    /// Apres un saut du transport : la tete a `s` secondes du debut de la
    /// passe.
    pub(super) fn jump(&mut self, e: &mut dyn Engine, v: u32, s: f64, at: i64) {
        let out_sr = e.srate().max(1.0);
        let mut off = s * out_sr * self.per_frame(out_sr);
        if self.plan.looped {
            off = off.rem_euclid(self.plan.span());
        }
        self.seek(e, v, off, at as f64, out_sr);
    }

    /// La matiere de la prochaine voix : la version cuite si elle est prete
    /// (l'etireur en direct n'a que seize voix), sinon le fichier.
    fn stock(&mut self, e: &mut dyn Engine, ask: bool) {
        let p = &self.plan;
        (self.src, self.start, self.end) = (p.src.clone(), p.start, p.end);
        (self.rate, self.looped) = (p.rate, p.looped);
        (self.baked, self.live, self.bake) = (None, false, None);
        if !p.elastic() || !ask {
            return;
        }
        // Le fondu de boucle lit la matiere d'avant la region : elle se cuit
        // avec.
        let pre = if p.looped {
            ((p.shape.xfade * p.src.srate) as i64).clamp(0, p.start.min((p.end - p.start) / 2))
        } else {
            0
        };
        match e.baked(&p.src, p.start - pre, p.end, p.tempo, p.shift) {
            Some(st) => {
                self.start = (pre as f64 / p.tempo).round() as i64;
                self.end = st.frames;
                self.src = st;
                self.baked = Some(p.tempo);
            }
            None => self.bake = Some(i64::MIN),
        }
    }

    /// Fait partir une voix a `at`, deja entree de `into` secondes dans sa
    /// region. `until` : elle se tait la.
    fn spawn(
        &mut self,
        e: &mut dyn Engine,
        port: u32,
        at: i64,
        into: f64,
        how: Start,
        until: i64,
    ) -> Option<u32> {
        self.stock(e, how != Start::Live);
        let out_sr = e.srate().max(1.0);
        // Sans etireur libre, la case change de hauteur : c'est le taux de
        // depart, l'etireur le reprend s'il est la.
        let live = self.plan.elastic() && self.baked.is_none();
        if live {
            self.rate = self.plan.speed();
        }
        let v = e.voice_play(
            port,
            &self.src,
            self.start,
            self.end,
            self.looped,
            self.plan.gain,
            self.rate,
            at,
        )?;
        self.flat = false;
        if live {
            self.stretch(e, v);
        }
        let mut sh = self.shape();
        if how != Start::Cell {
            sh.fade_in = SWAP_S;
            // L'enveloppe est deja a sa tenue : pas une attaque de plus.
            if let Some(env) = &mut sh.env {
                (env[0], env[1]) = (0.0, 0.0);
            }
        }
        e.voice_shape(v, &sh, None);
        let mut off = into.max(0.0) * out_sr * self.per_frame(out_sr);
        if self.plan.looped {
            off = off.rem_euclid(self.plan.span());
        } else {
            off = off.min(self.plan.span() - 1.0);
        }
        self.zero = at as f64 - off / self.per_frame(out_sr).max(1e-12);
        if off >= 1.0 {
            // Avant le depart, le moteur compte depuis le debut de la region
            // dans les deux sens.
            e.voice_seek(v, self.start as f64 + off / self.baked.unwrap_or(1.0));
        }
        self.ends.0 = i64::MAX;
        self.date(e, v, until, out_sr);
        Some(v)
    }

    /// Le tempo et la hauteur par l'etireur ; plus aucun de libre : la case
    /// change de hauteur, comme en attendant sa version cuite.
    fn stretch(&mut self, e: &mut dyn Engine, v: u32) {
        let p = &self.plan;
        self.flat = !e.voice_elastic(v, p.tempo, p.shift);
        self.live = !self.flat;
        let rate = if self.flat { p.speed() } else { p.rate };
        if (rate - self.rate).abs() > 1e-12 {
            self.rate = rate;
            e.voice_rate(v, rate);
        }
    }

    fn shape(&self) -> Shape {
        let mut s = self.plan.shape;
        s.xfade /= self.baked.unwrap_or(1.0);
        s
    }

    /// Date la fin de la voix : celle de la region d'un one-shot qui finit en
    /// fondu ou au milieu du son, ou celle d'une case « une fois ».
    fn date(&mut self, e: &mut dyn Engine, v: u32, until: i64, out_sr: f64) {
        let p = &self.plan;
        let mut end = until;
        if !p.looped && (p.fade_out > 0.0 || p.end < p.src.frames) {
            let n = self.zero + p.span() / self.per_frame(out_sr).max(1e-12);
            end = end.min(n.round() as i64);
        }
        if end == self.ends.0 {
            return;
        }
        if end == i64::MAX {
            e.voice_keep(v);
        } else {
            let (at, f) = self.stop_spec(end, out_sr);
            e.voice_stop(v, Some(at), f);
        }
        self.ends.0 = end;
    }

    /// Un arret a `at` : le fondu de fin y finit ; sans lui, l'enveloppe se
    /// relache a partir de la.
    fn stop_spec(&self, at: i64, out_sr: f64) -> (i64, f64) {
        let p = &self.plan;
        let r = p.shape.env.map_or(0.0, |e| e[3]);
        // Un one-shot finit avec sa matiere : son relachement est dedans.
        if p.fade_out <= 0.0 && r > SWAP_S && p.looped {
            return (at + (r * out_sr) as i64, r);
        }
        let room = p.span() / self.per_frame(out_sr).max(1e-12) / out_sr;
        (at, p.fade_out.clamp(SWAP_S, room.max(SWAP_S)))
    }

    /// Les voix de la case se taisent a `at` (une releve, un arret). Une
    /// voix deja datee plus tot garde sa fin.
    pub(super) fn hush(&self, e: &mut dyn Engine, v: Option<u32>, at: i64) {
        let out_sr = e.srate().max(1.0);
        for (v, end) in [(v, self.ends.0), (self.prev, self.ends.1)] {
            if let Some(v) = v.filter(|_| end > at) {
                let (at, f) = self.stop_spec(at, out_sr);
                e.voice_stop(v, Some(at), f);
            }
        }
    }

    /// Un arret annule avant son heure : la fin que la case avait revient.
    pub(super) fn keep(&self, e: &mut dyn Engine, v: Option<u32>) {
        let out_sr = e.srate().max(1.0);
        for (v, end) in [(v, self.ends.0), (self.prev, self.ends.1)] {
            let Some(v) = v else { continue };
            e.voice_keep(v);
            if end < i64::MAX {
                let (at, f) = self.stop_spec(end, out_sr);
                e.voice_stop(v, Some(at), f);
            }
        }
    }
}

impl Play {
    /// Les voix de la case se taisent a `at` (une case MIDI : rien, sa lane
    /// a son propre arret).
    pub(super) fn hush(&self, e: &mut dyn Engine, at: i64) {
        if let Some(a) = &self.audio {
            a.hush(e, self.voice, at);
        }
    }
}

impl Session {
    /// Ce qu'une case audio demande, et la longueur de sa passe en mesures
    /// (la sienne, ou la plus courte qui contient la region).
    pub(super) fn audio_plan(
        &self,
        clip: &Clip,
        a: &Audio,
        src: &AudioSrc,
        srate: f64,
    ) -> (Plan, f64) {
        let sr = src.srate.max(1.0);
        let frames = src.frames.max(1);
        let start = ((a.offs * sr) as i64).clamp(0, frames - 1);
        let end = if a.len > 0.0 {
            (((a.offs + a.len) * sr) as i64).clamp(start + 1, frames)
        } else {
            frames
        };
        let (bpm, _) = source_tempo(clip, src, self.tl.qpb, self.bpm);
        let base = match (a.tempo, bpm) {
            (TempoMode::None, _) | (_, None) => 1.0,
            (_, Some(b)) => self.bpm / b,
        };
        let qpb = clip.qpb(self.tl.qpb);
        let region_s = (end - start) as f64 / sr;
        let bars = if clip.bars > 0.0 {
            clip.bars
        } else {
            bars_for(region_s / base * self.bpm / 60.0, qpb)
        };
        let mut speed = base;
        if a.tempo != TempoMode::None {
            let pass_s = bars * qpb * self.tl.fpb / srate;
            speed = rate_for_pass(region_s, base, pass_s).unwrap_or(base);
        }
        let (rate, tempo) = if a.tempo == TempoMode::Stretch {
            (1.0, speed)
        } else {
            (speed, 1.0)
        };
        let shift = if a.pitch.abs() > 1e-6 {
            (a.pitch / 12.0).exp2()
        } else {
            1.0
        };
        let plan = Plan {
            src: src.clone(),
            start,
            end,
            looped: a.looped,
            gain: a.gain,
            rate,
            tempo,
            shift,
            shape: Shape {
                pan: a.pan,
                reverse: a.reverse,
                fade_in: a.fade_in.max(0.0),
                xfade: a.xfade.max(0.0),
                env: a.env.map(|v| [v.a, v.d, v.s, v.r]),
            },
            fade_out: a.fade_out.max(0.0),
            base: (a.tempo, base),
        };
        (plan, bars)
    }

    /// Ou en est la case audio qui joue, en secondes de son fichier, au frame
    /// `now` (a lire a l'image) : la meme reponse que la voix joue le fichier,
    /// sa version cuite ou l'etireur.
    pub fn audio_head(&self, col: usize, scene: usize, now: i64, srate: f64) -> Option<f64> {
        let p = self.cols.get(col)?.run.play.as_ref()?;
        p.audio
            .as_ref()
            .filter(|_| p.scene == scene && p.voice.is_some())?
            .file_pos(now, srate.max(1.0))
    }

    /// Une passe de la case, telle qu'elle jouerait (le glisser vers
    /// l'arrangement). `None` tant que son fichier se charge.
    pub fn one_pass(&mut self, e: &mut dyn Engine, col: usize, scene: usize) -> Option<Played> {
        let clip = self.clip(col, scene)?.clone();
        let (mut bars, mut audio) = (clip.bars, None);
        if let Kind::Audio(a) = &clip.kind {
            let src = e.audio_src(&a.path)?.ok()?;
            let (p, b) = self.audio_plan(&clip, a, &src, e.srate().max(1.0));
            bars = b;
            audio = Some((p.start, p.end, p.src.srate, p.speed(), p.looped));
        }
        let clip = Clip { bars, ..clip };
        let len = clip.len_beats(self.tl.qpb);
        Some(Played {
            track: self.cols.get(col)?.track.guid.clone(),
            from: 0.0,
            span: (0.0, len),
            len,
            start_b: 0.0,
            end_b: Some(len),
            clip,
            audio,
        })
    }

    /// Lance la voix d'une case a `tf`. Faux si le moteur la refuse.
    pub(super) fn audio_launch(
        &mut self,
        e: &mut dyn Engine,
        col: usize,
        clip: &mut Clip,
        src: &AudioSrc,
        play: &mut Play,
    ) -> bool {
        let Kind::Audio(a) = clip.kind.clone() else {
            return false;
        };
        let (now, lat, fpb) = (e.now(), self.lat(e), self.tl.fpb);
        let srate = e.srate().max(1.0);
        let (plan, bars) = self.audio_plan(clip, &a, src, srate);
        if clip.bars <= 0.0 {
            clip.bars = bars;
            if let Some(c) = self.clip_mut(col, play.scene) {
                c.bars = bars;
            }
            self.touch();
        }
        play.len = clip.len_beats(self.tl.qpb);
        play.span = (0.0, play.len);
        if clip.phase_lock {
            play.from = (play.start_b - clip.phase).rem_euclid(play.len);
        }
        let mut ap = AudioPlay::new(plan);
        // Un lancement tardif (dans la tolerance) entre en phase.
        let tf = play.start_f;
        let at = tf.max(now + lat);
        let into = (play.from * fpb + (at - tf) as f64) / srate;
        let until = if clip.once {
            next_pass_end(play, fpb, tf)
        } else {
            i64::MAX
        };
        let port = self.audio_port(col);
        let Some(v) = ap.spawn(e, port, at, into, Start::Cell, until) else {
            self.say("The engine refused the sound");
            return false;
        };
        if ap.flat {
            self.say_flat();
        }
        play.voice = Some(v);
        if !ap.looped && !clip.once {
            ap.next_pass = next_pass_end(play, fpb, tf);
        }
        play.audio = Some(ap);
        true
    }

    fn say_flat(&mut self) {
        self.say("Too many stretched clips: this one changes pitch");
    }

    /// Une passe de plus d'un one-shot, ou un one-shot devenu boucle qui
    /// repart (faux : il boucle, plus rien a programmer).
    pub(super) fn audio_pass(
        e: &mut dyn Engine,
        port: u32,
        p: &mut Play,
        at: i64,
        pass: f64,
    ) -> bool {
        let Some(a) = p.audio.as_mut() else {
            return false;
        };
        let into = (at - a.next_pass) as f64 / e.srate().max(1.0);
        let end = a.ends.0;
        if let Some(v) = a.spawn(e, port, at, into, Start::Cell, i64::MAX) {
            a.prev = p.voice.replace(v);
            a.ends.1 = end;
        }
        if a.looped {
            a.next_pass = i64::MIN;
            return false;
        }
        a.next_pass += pass.round() as i64;
        true
    }

    /// Une case audio a change (sa region, sa boucle) : sa passe redevient la
    /// plus courte longueur qui contient la region, puis comme
    /// [`Session::audio_apply`].
    pub fn audio_changed(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        if let Some(c) = self.clip_mut(col, scene) {
            c.bars = 0.0;
        }
        self.audio_apply(e, col, scene);
    }

    /// Une case audio a change : ce qui joue suit tout de suite, sans relance
    /// et a sa place dans la mesure ; ce qui attend sa frontiere est
    /// reprogramme.
    pub fn audio_apply(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        self.touch();
        let Some(clip) = self.clip(col, scene).cloned() else {
            return;
        };
        let Kind::Audio(a) = &clip.kind else { return };
        let Some(Ok(src)) = e.audio_src(&a.path) else {
            return;
        };
        let (_, bars) = self.audio_plan(&clip, a, &src, e.srate().max(1.0));
        if let Some(c) = self.clip_mut(col, scene) {
            c.bars = bars;
        }
        let next = self.cols.get(col).and_then(|c| c.run.next.as_ref());
        if let Some((tb, tf)) = next
            .filter(|n| n.scene == scene)
            .map(|n| (n.start_b, n.start_f))
        {
            let clip = Clip { bars, ..clip };
            self.cancel_next(e, col);
            self.launch_at(e, col, scene, clip, tb, tf);
        }
        self.audio_follow(e, col);
    }

    /// La voix qui joue prend le plan de sa case (un reglage, un tempo).
    pub(super) fn audio_follow(&mut self, e: &mut dyn Engine, col: usize) {
        let Some(scene) = self
            .cols
            .get(col)
            .and_then(|c| c.run.play.as_ref())
            .filter(|p| p.audio.is_some())
            .map(|p| p.scene)
        else {
            return;
        };
        let Some(clip) = self.clip(col, scene).cloned() else {
            return;
        };
        let Kind::Audio(a) = &clip.kind else { return };
        let Some(Ok(src)) = e.audio_src(&a.path) else {
            return;
        };
        let out_sr = e.srate().max(1.0);
        let (mut plan, bars) = self.audio_plan(&clip, a, &src, out_sr);
        let (fpb, now, lat) = (self.tl.fpb, e.now(), self.lat(e));
        let port = self.audio_port(col);
        let (now_b, len) = (self.tl.beat(now), bars * clip.qpb(self.tl.qpb));
        let Some(p) = self.cols[col].run.play.as_mut() else {
            return;
        };
        // La place dans la passe, puis la passe neuve, a partir de maintenant.
        if (len - p.len).abs() > 1e-9 && now >= p.start_f {
            let u = (now - p.start_f) as f64 / fpb.max(1.0);
            let pos = crate::clip_pos(p.span, p.len, p.from, u);
            (p.from, p.start_f, p.start_b) = (pos.rem_euclid(len.max(1e-9)), now, now_b);
            (p.len, p.span) = (len, (0.0, len));
        }
        let pos = {
            let u = (now - p.start_f).max(0) as f64 / fpb.max(1.0);
            crate::clip_pos(p.span, p.len, p.from, u)
        };
        let np = next_pass_end(p, fpb, now + 1);
        let once = clip.once;
        let until = if once { np } else { i64::MAX };
        let voice = p.voice;
        let Some(ap) = p.audio.as_mut() else { return };
        let settled = now + (SETTLE_S * out_sr) as i64;
        let old = ap.plan.clone();
        if old.src != plan.src {
            return;
        }
        let region = (old.start, old.end, old.looped) != (plan.start, plan.end, plan.looped);
        if region && old.base == plan.base {
            (plan.rate, plan.tempo) = (old.rate, old.tempo);
            ap.settle = Some(settled);
        }
        let turned = old.shape.reverse != plan.shape.reverse;
        let ratio = plan.tempo / old.tempo;
        let speed = (plan.speed() - old.speed()).abs() > 1e-9 || plan.rate != old.rate;
        let pitch = (plan.shift - old.shift).abs() > 1e-9;
        // Ce que la region neuve ajoute au chemin deja parcouru.
        let slid = if old.shape.reverse {
            plan.end - old.end
        } else {
            old.start - plan.start
        } as f64;
        // Ou en est la tete sous l'ancien plan (dans l'ordre joue), avant que
        // rien ne bouge.
        let here = voice.and_then(|v| e.voice_pos(v));
        let was = ap.head(now as f64, out_sr);
        // La passe suivante d'un one-shot est deja programmee, pas partie.
        let waiting = ap.zero > now as f64;
        // Ou elle doit etre : la grille le dit, pour une boucle.
        let grid = |pl: &Plan, pos: f64| {
            let o = pos * fpb / out_sr * pl.speed() * pl.src.srate.max(1.0);
            o.rem_euclid(pl.span())
        };
        // Une version cuite ne suit que ce que la voix sait faire : un petit
        // ecart de tempo, le gain, la balance, l'enveloppe.
        let rebake = ap.is_baked()
            && (region
                || pitch
                || (ratio - 1.0).abs() > 0.02
                || !plan.elastic()
                || plan.shape.xfade != old.shape.xfade);
        ap.plan = plan;
        if let (Some(v), true, Some(_)) = (voice, rebake, here) {
            // L'etireur en direct (ou le fichier) prend la suite, a sa place.
            let at = now + lat;
            let off = if ap.plan.looped && (region || turned) {
                grid(&ap.plan, pos + lat as f64 / fpb)
            } else {
                was + slid + (at - now) as f64 * ap.per_frame(out_sr)
            };
            let into = off.max(0.0) / ap.per_frame(out_sr).max(1e-12) / out_sr;
            e.voice_stop(v, Some(at + (SWAP_S * out_sr) as i64), SWAP_S);
            // (Un one-shot raccourci sous sa tete : plus rien a jouer.)
            if ap.plan.looped || off < ap.plan.span() {
                p.voice = ap.spawn(e, port, at, into, Start::Live, until);
            }
            ap.bake = ap.plan.elastic().then_some(settled);
        } else if !ap.is_baked() || !rebake {
            let old_shape = Shape {
                xfade: old.shape.xfade / ap.baked.unwrap_or(1.0),
                ..old.shape
            };
            let wanted = ap.plan.clone();
            if !ap.is_baked() {
                (ap.start, ap.end) = (wanted.start, wanted.end);
            }
            ap.looped = wanted.looped;
            for v in [voice, ap.prev].into_iter().flatten() {
                if e.voice_pos(v).is_none() {
                    continue;
                }
                if speed || pitch {
                    if let Some(b) = ap.baked {
                        ap.rate = wanted.rate * wanted.tempo / b;
                        e.voice_rate(v, ap.rate);
                    } else if wanted.elastic() || ap.live {
                        ap.stretch(e, v);
                    } else {
                        ap.rate = wanted.rate;
                        e.voice_rate(v, ap.rate);
                    }
                }
                if region || wanted.gain != old.gain {
                    e.voice_region(v, ap.start, ap.end, ap.looped, wanted.gain);
                }
                let s = ap.shape();
                if s != old_shape {
                    e.voice_shape(v, &s, Some(&old_shape));
                }
            }
            if !ap.is_baked() && ap.plan.elastic() && (speed || pitch || region) {
                ap.bake = Some(settled);
            }
            // La tete garde sa place, a la nouvelle vitesse et dans la
            // nouvelle region.
            let mut o = was + slid;
            if turned {
                o = ap.plan.span() - 1.0 - o;
            }
            if !waiting {
                ap.zero = now as f64 - o / ap.per_frame(out_sr).max(1e-12);
            }
            if region || turned {
                // Une boucle repart a sa place dans la mesure (un saut croise,
                // et seulement s'il en faut un).
                if let (Some(v), Some(h), true) = (voice, here, ap.plan.looped) {
                    let want = grid(&ap.plan, pos);
                    // La tete publiee d'une voix etiree est en avance de la
                    // reserve de l'etireur : la sienne se calcule.
                    let h = if ap.live || ap.is_baked() {
                        o
                    } else if old.shape.reverse {
                        (ap.plan.end - 1) as f64 - h
                    } else {
                        h - ap.plan.start as f64
                    };
                    if turned || (want - h).abs() > 0.01 * ap.plan.src.srate {
                        ap.seek(e, v, want, now as f64, out_sr);
                    }
                }
            }
            if let Some(v) = voice.filter(|_| here.is_some()) {
                ap.date(e, v, until, out_sr);
            }
        }
        let flat = ap.flat && !old.elastic();
        match (old.looped, ap.plan.looped) {
            // Une case « une fois » n'a pas de passe suivante.
            _ if once => ap.next_pass = i64::MIN,
            // Devenue one-shot : ses passes se programment.
            (_, false) => {
                ap.next_pass = np;
                if waiting {
                    // Sa passe a bouge : elle se reprogramme.
                    if (ap.zero - np as f64).abs() > 1.0 {
                        if let Some(v) = voice {
                            e.voice_stop(v, None, 0.0);
                        }
                        p.voice = ap.prev.take();
                        ap.ends.0 = std::mem::replace(&mut ap.ends.1, i64::MAX);
                    } else {
                        ap.next_pass += (len * fpb).round() as i64;
                    }
                }
            }
            // Un one-shot qui sonne encore boucle sur place ; fini, il
            // repart a la passe suivante.
            (false, true) if here.is_some() => ap.next_pass = i64::MIN,
            _ => {}
        }
        if flat {
            self.say_flat();
        }
    }

    /// Une case etiree dont la version cuite est prete la prend a la fin de
    /// la passe (l'etireur en direct est rendu) ; une region qui ne bouge
    /// plus prend la vitesse qui remplit la mesure.
    pub(super) fn tick_bakes(&mut self, e: &mut dyn Engine) {
        let (now, lat, fpb) = (e.now(), self.lat(e), self.tl.fpb);
        let out_sr = e.srate().max(1.0);
        for i in 0..self.cols.len() {
            let port = self.audio_port(i);
            let run = &mut self.cols[i].run;
            if run.next.is_some() || run.stop_at.is_some() {
                continue;
            }
            let Some(p) = run.play.as_mut() else { continue };
            let Some(a) = p.audio.as_mut() else { continue };
            if a.settle.is_some_and(|s| s <= now) {
                a.settle = None;
                self.audio_follow(e, i);
                continue;
            }
            if a.bake.is_none_or(|b| b > now) {
                continue;
            }
            let pl = &a.plan;
            if !a.plan.looped {
                // Chaque passe d'un one-shot est une voix neuve : elle
                // prendra la version cuite toute seule. La demander suffit.
                if e.baked(&pl.src, pl.start, pl.end, pl.tempo, pl.shift)
                    .is_some()
                {
                    a.bake = None;
                }
                continue;
            }
            let mut ready = a.clone();
            ready.stock(e, true);
            if !ready.is_baked() {
                continue;
            }
            let end = a.ends.0;
            let at = next_pass_end(p, fpb, now + lat);
            let Some(a) = p.audio.as_mut() else { continue };
            if end <= at {
                continue;
            }
            // La region ne tombe pas forcement sur la passe : la tete garde
            // sa place (a un arrondi pres, son debut).
            let per = a.per_frame(out_sr).max(1e-12);
            let mut off = a.head(at as f64, out_sr);
            if a.plan.span() - off < 2.0 * per {
                off = 0.0;
            }
            let into = off / per / out_sr;
            if let Some(v) = a.spawn(e, port, at, into, Start::Swap, end) {
                if let Some(old) = p.voice.replace(v) {
                    e.voice_stop(old, Some(at + (SWAP_S * out_sr) as i64), SWAP_S);
                }
            }
        }
    }
}
