//! L'auto-test dans le VRAI REAPER, en silence.
//!
//! Il ne tourne que si la variable d'environnement `CP_STUDIO_SELFTEST` est
//! posee au lancement de REAPER (`1` : rester ouvert ; `quit` : fermer REAPER a
//! la fin). Cedric ne le declenche jamais par accident.
//!
//! Ce qu'il prouve, et que le faux REAPER ne peut pas prouver :
//! - REAPER decode nos fichiers par `PCM_Source_CreateFromFileEx` et notre
//!   lecture rend CHAQUE echantillon a sa place (WAV flottant 32 bits, et 16
//!   bits a un autre taux) ;
//! - l'apercu materiel est tire une fois par bloc, entre les deux passages du
//!   crochet : les compteurs « trop / pas assez lu » et « rembobine / saute »
//!   restent a zero ;
//! - la part du fil audio que le moteur coute.
//!
//! Tout joue a gain 0 : on n'entend rien. Le resultat va dans le journal et
//! dans `%TEMP%\cp_selftest\result.txt`.

mod scope;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cp_audio::{AudioHost, ClipH, Load};
use cp_engine::VoiceH;
use cp_sys::win::{self, Hwnd};

pub struct SelfTest {
    quit: bool,
    t0: Option<Instant>,
    phase: Phase,
    lines: Vec<String>,
    ok: bool,
    files: Vec<TestFile>,
    voices: Vec<VoiceH>,
    loop_clip: Option<ClipH>,
    played_at: Option<Instant>,
    /// Les cuissons en cours : (ticket, tempo, hauteur, frames source,
    /// clics ?), et quand elles ont commence.
    stretches: Vec<(u32, f64, f64, usize, bool)>,
    stretch_at: Option<Instant>,
    /// La piste de sortie (GUID), la voix, l'etape et son heure.
    route: Option<(String, cp_audio::VoiceH, u8, Instant)>,
    /// La position de la voix quand l'etirement temps reel commence.
    rt_pos0: f64,
    /// La prise de l'essai : son numero, son debut, sa fin, son heure.
    rec: Option<(u32, i64, i64, Instant)>,
    /// La carte pretee : la demande (tombee : on attend la reprise), son
    /// heure, les blocs d'avant.
    lend: Option<(Option<cp_sys::release::Guest>, Instant, i64)>,
    /// Le long fichier de l'essai du flux.
    stream: Option<StreamT>,
    /// La prise MIDI de l'essai : son numero, sa fin, son heure.
    mrec: Option<(u32, i64, Instant)>,
    /// La sonde du tempo : etape, heure, tempo et vitesse d'avant, et les
    /// mesures (heure, position en secondes, en noires).
    probe: Probe,
    ui_at: Option<Instant>,
    keys_step: u8,
    /// Harmony : le dernier etat de ses sons journalise.
    hmy_seen: Option<String>,
    scp: scope::ScopeT,
    /// Les kits d'usine a poser, et ou on en est.
    smp_kits: Vec<String>,
    smp_at: usize,
    /// La piste de l'auto-test du navigateur d'effets (effacee a la fin).
    fxb_track: Option<String>,
    /// La mesure du silence de l'arrangement (lanes fixes) : sa piste, la
    /// crete muette.
    hush: Option<String>,
    hush_peak: f32,
    /// Les trois pistes du sidechain (leurs GUID).
    key_args: String,
    /// La piste deja en lanes fixes, et ses lanes avant que la Session la
    /// prenne (`mode/joue,joue`).
    hush2: Option<(String, String)>,
    wheels: u32,
    last_tick: Option<Instant>,
    max_gap_ms: f64,
    throttled0: u64,
    docked0: bool,
    /// CP Transport etait-il pose avant le test (on le rend tel quel).
    transport0: bool,
    /// L'auto-test a pose CP Transport pour essayer ses popovers (il le
    /// retire ensuite : la config reste comme elle etait).
    tp_posed: bool,
    /// La place du navigateur avant le test.
    place0: String,
    frames0: cp_abi::FrameInfo,
    snapped: bool,
    /// La poignee mesuree : (docker de depart, boite du docker, fenetres
    /// du processus avant l'appui) ; ou va le glisser (fenetre, x, y) ;
    /// l'essai par l'API (docker de depart, docker vise).
    grip: Option<(i32, isize, usize)>,
    grip_to: Option<(isize, i32, i32)>,
    grip_api: Option<(i32, i32)>,
}

/// La sonde du tempo : etape, heure, tempo et vitesse d'avant, mesures.
type Probe = (u8, Option<Instant>, f64, f64, Vec<(Instant, f64, f64)>);

/// L'essai du flux : le fichier, son ticket, son clip, la piste de sortie,
/// la voix, l'etape et son heure.
struct StreamT {
    path: PathBuf,
    ticket: u32,
    clip: Option<ClipH>,
    track: Option<String>,
    voice: Option<cp_audio::VoiceH>,
    step: u8,
    t: Instant,
    t_load: Instant,
}

/// Les vrais tirages de ROLL (`keys_step` a partir d'ici, deux par tirage :
/// il part, il se relit).
const ROLL_STEP: u8 = 100;
const ROLLS: u8 = 8;

/// Le long fichier : 12 minutes en stereo 16 bits a 48 kHz (138 Mo sur le
/// disque, 276 Mo decodes : au-dela du seuil du flux). A gauche un La a 0,25 ;
/// a droite la seconde jouee, 0,9 * (s mod 1000) / 1000 : ce qu'on entend dit
/// ou l'on est.
const STREAM_S: usize = 12 * 60;

fn stream_right(sec: usize) -> f32 {
    let v = 0.9 * (sec % 1000) as f32 / 1000.0;
    (v * 32768.0) as i16 as f32 / 32768.0
}

fn write_long_wav(path: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;
    let srate = 48000usize;
    let frames = STREAM_S * srate;
    let data_len = frames * 4;
    let mut w = std::io::BufWriter::with_capacity(1 << 20, fs::File::create(path)?);
    w.write_all(b"RIFF")?;
    w.write_all(&((36 + data_len) as u32).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?;
    w.write_all(&2u16.to_le_bytes())?;
    w.write_all(&(srate as u32).to_le_bytes())?;
    w.write_all(&(srate as u32 * 4).to_le_bytes())?;
    w.write_all(&4u16.to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&(data_len as u32).to_le_bytes())?;
    let mut buf = Vec::with_capacity(srate * 4);
    for sec in 0..STREAM_S {
        buf.clear();
        let r = ((stream_right(sec) * 32768.0) as i16).to_le_bytes();
        for i in 0..srate {
            let t = (sec * srate + i) as f64 / srate as f64;
            let l = ((std::f64::consts::TAU * 440.0 * t).sin() * 0.25 * 32768.0) as i16;
            buf.extend(l.to_le_bytes());
            buf.extend(r);
        }
        w.write_all(&buf)?;
    }
    w.flush()
}

struct TestFile {
    name: &'static str,
    path: PathBuf,
    want: Vec<f32>,
    nch: usize,
    srate: f64,
    ticket: u32,
    clip: Option<ClipH>,
    done: bool,
}

#[derive(PartialEq, Eq, Debug)]
enum Phase {
    Wait,
    Decoding,
    Playing,
    /// L'etireur de REAPER : durees exactes, clics a leur place, hauteur.
    Stretch,
    /// La carte pretee au gardien d'Audio Check, puis reprise.
    Lend,
    /// Une colonne qui joue DANS une piste, puis la piste effacee en jouant.
    Route,
    /// Une prise de l'entree de la carte : sa duree exacte.
    Record,
    /// Un long fichier lu en flux : la bonne seconde apres un saut, la
    /// memoire bornee, les pics de tout le fichier.
    Stream,
    /// Ce que fait REAPER quand le tempo ou la vitesse change en jouant (la
    /// phase d'une clock externe en depend).
    TempoProbe,
    /// L'etirement EN TEMPS REEL rendu hors ligne (un second moteur, sans
    /// crochet) avec le vrai elastique : attaques a leur place, depart date
    /// a l'heure, hauteur, duree.
    RtStretch,
    /// Une prise MIDI de toutes les entrees : finie a l'heure, rien de perdu.
    MidiRec,
    /// La suite se passe hors du moteur audio : insertion, interface.
    Insert,
    OpenUi,
    Watch,
    Dock,
    Keys,
    /// CP Transport a la place du transport de REAPER.
    Transport,
    /// Le navigateur a la place de l'arrangement.
    Band,
    /// Guitar Tab sur un riff connu.
    GuitarTab,
    /// La Session : un clip MIDI joue par une lane dans une piste avec
    /// ReaSynth, une case audio dans une autre ; le son mesure dans chaque
    /// piste.
    Session,
    /// Ctrl+Z dans l'editeur ancre, sur une case de la Session, par le vrai
    /// chemin des touches (un raccourci global de REAPER passait devant).
    EditUndo,
    /// Le panneau de l'editeur : FEEL sur une case qui joue, le cadenas, un
    /// item et une case audio relus dans REAPER.
    EditPanel,
    /// Le navigateur d'effets : ajouter, deplacer, contourner, copier, le de,
    /// la recherche ; « View: Show FX browser window » passe par lui.
    FxBrowser,
    /// Le Sampler : un kit, un son, sa boite aux lettres, un pad qui sonne.
    Sampler,
    /// Harmony : un accord par la carte, une idee, le projet, le son.
    Harmony,
    /// Scope : la maitre, une piste et sa prise invisible, l'annulation, le
    /// plein ecran.
    Scope,
    /// FX Constellation : suivre un parametre, le pad, une source, deux
    /// sources (le Mod Mix en tete), ROLL, un preset, le Sound Gen, le
    /// sequenceur, l'etat de la piste.
    Fxc,
    /// La poignee native d'un docker : REAPER prend-il un appui envoye par
    /// message (pour qu'une poignee a nous lui passe le glisser) ? Et
    /// l'API des dockers deplace-t-elle une vue d'un docker a l'autre ?
    DockGrip,
    Done,
}

/// `Some` si l'auto-test est demande.
pub fn requested() -> Option<SelfTest> {
    let v = std::env::var("CP_STUDIO_SELFTEST").ok()?;
    Some(SelfTest {
        quit: v.trim().eq_ignore_ascii_case("quit"),
        t0: None,
        phase: Phase::Wait,
        lines: Vec::new(),
        ok: true,
        files: Vec::new(),
        voices: Vec::new(),
        loop_clip: None,
        played_at: None,
        stretches: Vec::new(),
        stretch_at: None,
        route: None,
        rt_pos0: 0.0,
        rec: None,
        lend: None,
        stream: None,
        mrec: None,
        probe: (0, None, 0.0, 1.0, Vec::new()),
        ui_at: None,
        keys_step: 0,
        hmy_seen: None,
        scp: Default::default(),
        smp_kits: Vec::new(),
        smp_at: 0,
        fxb_track: None,
        hush: None,
        hush_peak: 0.0,
        key_args: String::new(),
        hush2: None,
        wheels: 0,
        last_tick: None,
        max_gap_ms: 0.0,
        throttled0: 0,
        docked0: false,
        transport0: false,
        tp_posed: false,
        place0: String::new(),
        frames0: cp_abi::FrameInfo::default(),
        snapped: false,
        grip: None,
        grip_to: None,
        grip_api: None,
    })
}

fn dir() -> PathBuf {
    std::env::temp_dir().join("cp_selftest")
}

/// Une matiere pseudo-aleatoire, exactement representable dans le format vise.
fn noise(frames: usize, nch: usize, seed: u32, bits16: bool) -> Vec<f32> {
    let mut x = seed;
    (0..frames * nch)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = (x >> 8) as f32 / (1u32 << 24) as f32 * 1.8 - 0.9;
            if bits16 {
                (v * 32768.0).round().clamp(-32768.0, 32767.0) / 32768.0
            } else {
                v
            }
        })
        .collect()
}

fn wav(samples: &[f32], nch: usize, srate: u32, bits16: bool) -> Vec<u8> {
    let (fmt, bps): (u16, u16) = if bits16 { (1, 16) } else { (3, 32) };
    let data_len = samples.len() * (bps as usize / 8);
    let mut b = Vec::with_capacity(44 + data_len);
    b.extend(b"RIFF");
    b.extend(((36 + data_len) as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(fmt.to_le_bytes());
    b.extend((nch as u16).to_le_bytes());
    b.extend(srate.to_le_bytes());
    b.extend((srate * nch as u32 * bps as u32 / 8).to_le_bytes());
    b.extend((nch as u16 * bps / 8).to_le_bytes());
    b.extend(bps.to_le_bytes());
    b.extend(b"data");
    b.extend((data_len as u32).to_le_bytes());
    for &v in samples {
        if bits16 {
            b.extend(((v * 32768.0) as i16).to_le_bytes());
        } else {
            b.extend(v.to_le_bytes());
        }
    }
    b
}

/// Une cuisson dont le ticket est deja rendu : on garde son clip (marque par
/// ce bit) jusqu'a ce qu'il soit complet.
const STRETCH_CLIP: u32 = 1 << 31;

/// Des attaques : une salve de 10 ms (2 kHz, fenetre de Hann) tous les
/// 4800 echantillons, centree sur 2400 + k x 4800 ; stereo, `n` frames. (Un
/// clic d'un seul echantillon dans le silence n'est pas de la musique :
/// elastique le traite comme du bruit.)
fn clicks(n: usize) -> Vec<f32> {
    let mut v = vec![0f32; n * 2];
    for c in (2400..n).step_by(4800) {
        for j in 0..480usize {
            let k = c - 240 + j;
            if k >= n {
                break;
            }
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * j as f64 / 480.0).cos();
            let x = (std::f64::consts::TAU * 2000.0 * j as f64 / 48000.0).sin() * w * 0.8;
            v[k * 2] = x as f32;
            v[k * 2 + 1] = x as f32;
        }
    }
    v
}

impl SelfTest {
    /// Lance les cuissons : des clics a 0,75 et 1,5 (la duree), un La a 440
    /// Hz monte de trois demi-tons (la hauteur).
    fn start_stretch(&mut self, a: &mut AudioHost) {
        let sr = 48000.0;
        let n = 96000usize;
        if let Ok(c) = a.load_samples(clicks(n), 2, sr) {
            for tempo in [0.75, 1.5] {
                let t = a.stretch(c, 0, 0, tempo, 1.0);
                self.stretches.push((t, tempo, 1.0, n, true));
            }
        }
        let la: Vec<f32> = (0..n)
            .flat_map(|i| {
                let x = (std::f64::consts::TAU * 440.0 * i as f64 / sr).sin() as f32 * 0.5;
                [x, x]
            })
            .collect();
        if let Ok(c) = a.load_samples(la, 2, sr) {
            let shift = 2f64.powf(3.0 / 12.0);
            let t = a.stretch(c, 0, 0, 1.0, shift);
            self.stretches.push((t, 1.0, shift, n, false));
        }
        self.stretch_at = Some(Instant::now());
        self.stretch_probe();
    }

    /// Les essais de l'etireur de REAPER : une sinusoide de 2 s a 0,75, ses
    /// niveaux par quart de seconde, selon la facon de le nourrir.
    fn stretch_probe(&mut self) {
        use cp_audio::stretch::{Shifter, run_with};
        let Some(r) = crate::REAPER.get() else { return };
        let mut modes = Vec::new();
        for m in 0..32 {
            match r.pitch_mode_name(m) {
                Some(n) => modes.push(format!("{m}={n}")),
                None => break,
            }
        }
        crate::log(
            cp_abi::LOG_INFO,
            &format!("[selftest] modes d'etirement : {}", modes.join(", ")),
        );
        let sr = 48000.0;
        let n = 96000usize;
        let sine: Vec<f32> = (0..n)
            .flat_map(|i| {
                let x = (std::f64::consts::TAU * 440.0 * i as f64 / sr).sin() as f32 * 0.5;
                [x, x]
            })
            .collect();
        let Some(mut ps) = r.pitch_shift() else {
            return;
        };
        ps.setup(sr, 2, 0.75, 1.0);
        let out = run_with(&mut ps, &sine, 2, 48000, 1024, 8192);
        let lv: Vec<f64> = out
            .chunks(12000 * 2)
            .map(|c| (c.iter().map(|x| x * x).sum::<f64>() / c.len().max(1) as f64).sqrt())
            .collect();
        // 2 s a 0,75 : 2,67 s de son, dix quarts de seconde pleins.
        let full = lv.iter().take(10).all(|&v| (0.3..0.4).contains(&v));
        self.say(
            full,
            format!(
                "elastique x0.75 sur une sinusoide : {} frames, niveau par quart de seconde {}",
                out.len() / 2,
                lv.iter()
                    .map(|v| format!("{v:.2}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        );
    }

    /// Une piste muette pour les ecoutes (sans envoi au master : rien ne sort
    /// des enceintes), le port 3 joue dedans, a plein volume.
    fn start_route(&mut self, a: &mut AudioHost) {
        let Some(r) = crate::REAPER.get() else { return };
        // Un La d'une seconde, en boucle.
        let la: Vec<f32> = (0..48000)
            .flat_map(|i| {
                let x = (std::f64::consts::TAU * 440.0 * i as f64 / 48000.0).sin() as f32 * 0.5;
                [x, x]
            })
            .collect();
        let Ok(c) = a.load_samples(la, 2, 48000.0) else {
            self.say(false, "sortie dans une piste : clip refuse".into());
            return;
        };
        let Some(g) = r.insert_track(0, "CP selftest route") else {
            self.say(false, "sortie dans une piste : piste refusee".into());
            return;
        };
        // La clock externe ecoute l'entree MIDI 0 pendant cet essai : le
        // vrai objet MIDI de REAPER se lit dans le crochet audio.
        a.set_clock_device(0);
        // Et la saisie pas a pas ecoute toutes les entrees en meme temps.
        a.midi_listen(true);
        // Rien ne doit sortir des enceintes de Cedric : le master du projet
        // de test se tait (la piste l'alimente, pour que REAPER la traite).
        r.set_master_mute(true);
        if !a.route_port(3, Some(&g)) || a.port_route(3).as_deref() != Some(g.as_str()) {
            self.say(
                false,
                "sortie dans une piste : PlayTrackPreview2Ex refuse".into(),
            );
            r.delete_track(&g);
            // Le master reste muet jusqu'au bout de l'auto-test.
            return;
        }
        match a.play(3, c, 0, 0, true, 1.0) {
            // Le lancement ne doit pas ramener le port a la sortie.
            Some(v) if a.port_route(3).as_deref() == Some(g.as_str()) => {
                self.route = Some((g, v, 0, Instant::now()))
            }
            Some(v) => {
                a.stop(v, 0.0);
                self.say(
                    false,
                    "sortie dans une piste : le lancement a deroute le port".into(),
                );
                r.delete_track(&g);
                // Le master reste muet jusqu'au bout de l'auto-test.
            }
            None => {
                self.say(false, "sortie dans une piste : voix refusee".into());
                r.delete_track(&g);
            }
        }
    }

    /// Rend vrai quand c'est fini.
    fn start_stream(&mut self, a: &mut AudioHost) {
        self.phase = Phase::Stream;
        let _ = fs::create_dir_all(dir());
        let path = dir().join("long_12min_stream.wav");
        let t = Instant::now();
        if let Err(e) = write_long_wav(&path) {
            self.say(false, format!("flux : ecriture du long fichier : {e}"));
            self.phase = Phase::Insert;
            return;
        }
        let written = t.elapsed().as_secs_f64();
        crate::log(
            cp_abi::LOG_INFO,
            &format!("[selftest] long fichier ecrit en {written:.1} s"),
        );
        let ticket = a.load_file(&path.to_string_lossy());
        self.stream = Some(StreamT {
            path,
            ticket,
            clip: None,
            track: None,
            voice: None,
            step: 0,
            t: Instant::now(),
            t_load: Instant::now(),
        });
    }

    /// L'essai du flux, une etape a la fois. Rend vrai quand il est fini.
    fn check_stream(&mut self, a: &mut AudioHost) -> bool {
        let Some(r) = crate::REAPER.get() else {
            return true;
        };
        let Some(mut st) = self.stream.take() else {
            return true;
        };
        a.poll();
        let srate = 48000.0;
        let blocks = a.stats().blocks;
        let done = match st.step {
            // Pret ? Puis un depart a 611,5 s, dans une piste dont le master
            // se tait (rien ne sort des enceintes).
            0 => match a.ticket(st.ticket) {
                cp_audio::Load::Pending if st.t.elapsed() < Duration::from_secs(10) => false,
                cp_audio::Load::Pending => {
                    self.say(false, "flux : toujours en attente apres 10 s".into());
                    true
                }
                cp_audio::Load::Failed(e) => {
                    self.say(false, format!("flux : {e}"));
                    true
                }
                cp_audio::Load::Ready(c) => {
                    st.clip = Some(c);
                    let ready_ms = st.t_load.elapsed().as_secs_f64() * 1000.0;
                    let frames = a.clip_info(c).map_or(0, |i| i.0);
                    self.say(
                        a.clip_streamed(c) && frames == (STREAM_S * 48000) as i64,
                        format!(
                            "flux : 12 min ouvertes en flux ({}), pretes en {ready_ms:.0} ms, {frames} frames",
                            a.clip_streamed(c)
                        ),
                    );
                    match r.insert_track(0, "CP selftest stream") {
                        Some(g) => {
                            r.set_master_mute(true);
                            if a.route_port(3, Some(&g)) {
                                st.voice = a.play(3, c, (611.5 * srate) as i64, 0, false, 1.0);
                                let _ = a.port_levels(3);
                            }
                            st.track = Some(g);
                        }
                        None => self.say(false, "flux : piste refusee".into()),
                    }
                    st.step = 1;
                    st.t = Instant::now();
                    st.voice.is_none()
                }
            },
            // Ce qu'on entend dit la seconde : 611 et 612 -> 0,550.
            1 if st.t.elapsed() < Duration::from_millis(800) => false,
            1 => {
                let [l, rr] = a.port_levels(3);
                let want = stream_right(612);
                let pos = st.voice.and_then(|v| a.voice(v)).map_or(0.0, |x| x.0) / srate;
                let s = a.stats();
                self.say(
                    ((rr - want).abs() < 0.003 && (l - 0.25).abs() < 0.01 && s.stream_misses == 0)
                        || blocks == 0,
                    format!(
                        "flux : depart a 611,5 s, on entend la seconde {:.3} (attendu {want:.3}), le La a {l:.3}, tete a {pos:.2} s, {} bloc(s) sans page, {} Mo en memoire",
                        rr,
                        s.stream_misses,
                        s.bytes >> 20
                    ),
                );
                // Un saut en arriere, a 100,25 s : une voix neuve.
                if let (Some(v), Some(c)) = (st.voice, st.clip) {
                    a.stop(v, 0.01);
                    st.voice = a.play(3, c, (100.25 * srate) as i64, 0, false, 1.0);
                }
                st.step = 9;
                st.t = Instant::now();
                false
            }
            // L ancienne voix s eteint en 10 ms : la crete se mesure apres.
            9 if st.t.elapsed() < Duration::from_millis(150) => false,
            9 => {
                let _ = a.port_levels(3);
                st.step = 2;
                st.t = Instant::now();
                false
            }
            2 if st.t.elapsed() < Duration::from_millis(600) => false,
            2 => {
                let [_, rr] = a.port_levels(3);
                let want = stream_right(101);
                let s = a.stats();
                self.say(
                    ((rr - want).abs() < 0.003 && s.stream_misses == 0) || blocks == 0,
                    format!(
                        "flux : saut a 100,25 s, on entend la seconde {rr:.3} (attendu {want:.3}), {} bloc(s) sans page",
                        s.stream_misses
                    ),
                );
                st.step = 3;
                st.t = Instant::now();
                false
            }
            // Les pics de tout le fichier : chaque minute monte.
            3 => {
                let c = st.clip.expect("clip");
                let (mut lo, mut hi) = (vec![0.0; 12], vec![0.0; 12]);
                let n = a.peaks(c, Some(1), 0.0, (60 * 48000) as f64, &mut lo, &mut hi);
                let full = n == 12 && hi[11] > 0.5;
                if full || st.t.elapsed() > Duration::from_secs(30) {
                    let want = stream_right(60 * 10 + 59);
                    self.say(
                        full && (hi[10] - want).abs() < 0.003,
                        format!(
                            "flux : pics des 12 minutes en {:.1} s, minute 10 : {:.3} (attendu {want:.3})",
                            st.t.elapsed().as_secs_f64(),
                            hi[10]
                        ),
                    );
                    st.step = 4;
                    st.t = Instant::now();
                }
                false
            }
            // Rendu : la voix, la piste, le clip ; les pages partent.
            _ => {
                if st.step == 4 {
                    if let Some(v) = st.voice.take() {
                        a.stop(v, 0.0);
                    }
                    a.route_port(3, None);
                    if let Some(g) = st.track.take() {
                        r.delete_track(&g);
                    }
                    // Le master reste muet jusqu'au bout de l'auto-test.
                    if let Some(c) = st.clip.take() {
                        a.release(c);
                    }
                    st.step = 5;
                }
                let s = a.stats();
                if s.streams == 0 || st.t.elapsed() > Duration::from_secs(5) {
                    self.say(
                        s.streams == 0,
                        format!(
                            "flux : le clip rendu, ses pages parties ({} flux)",
                            s.streams
                        ),
                    );
                    let _ = fs::remove_file(&st.path);
                    true
                } else {
                    false
                }
            }
        };
        if !done {
            self.stream = Some(st);
        } else if st.track.is_some() || st.voice.is_some() {
            // Une sortie en cours de route : tout rendre quand meme.
            if let Some(v) = st.voice.take() {
                a.stop(v, 0.0);
            }
            a.route_port(3, None);
            if let Some(g) = st.track.take() {
                r.delete_track(&g);
            }
            // Le master reste muet jusqu'au bout de l'auto-test.
            if let Some(c) = st.clip.take() {
                a.release(c);
            }
        }
        done
    }

    /// L'etirement temps reel, rendu hors ligne par un moteur a part (aucun
    /// son ne sort) : la voix emprunte le vrai elastique de REAPER.
    fn rt_stretch_offline(&mut self) {
        let Some(r) = crate::REAPER.get().copied() else {
            return;
        };
        if r.pitch_shift().is_none() {
            self.say(
                false,
                "etirement temps reel : pas d'etireur dans REAPER".into(),
            );
            return;
        }
        let sr = 48000.0;
        let mk = || {
            let mut h = AudioHost::new(None, sr);
            h.set_shift_factory(Box::new(move || {
                Box::new(cp_audio::stretch::RtElastique(
                    r.pitch_shift().expect("etireur"),
                )) as Box<dyn cp_engine::shift::RtShift>
            }));
            h
        };
        // Rend `secs` secondes du port 0 (mono : la gauche).
        let render = |h: &mut AudioHost, secs: f64| -> Vec<f32> {
            let mut out = Vec::new();
            let n = (secs * sr) as usize / 256;
            for _ in 0..n {
                let t = h.core().clock_now() as f64 / sr;
                let mut b = vec![0.0f64; 256 * 2];
                h.pull(0, t, 2, &mut b);
                h.core().tick(256);
                out.extend(b.chunks_exact(2).map(|x| x[0] as f32));
            }
            out
        };
        // Le centre d'energie de chaque salve attendue (a +-10 ms).
        let centers = |y: &[f32], want: &[i64]| -> Vec<i64> {
            want.iter()
                .map(|&at| {
                    let (mut m0, mut m1) = (0f64, 0f64);
                    for j in (at - 480).max(0)..(at + 480).min(y.len() as i64) {
                        let e = (y[j as usize] as f64).powi(2);
                        m0 += e;
                        m1 += e * j as f64;
                    }
                    if m0 > 1e-9 {
                        (m1 / m0).round() as i64 - at
                    } else {
                        9999
                    }
                })
                .collect()
        };
        let stat = |offs: &[i64]| -> (f64, f64) {
            let mut abs: Vec<i64> = offs.iter().map(|o| o.abs()).collect();
            abs.sort_unstable();
            let med = abs.get(abs.len() / 2).copied().unwrap_or(0) as f64 / 48.0;
            let worst = abs.last().copied().unwrap_or(0) as f64 / 48.0;
            (med, worst)
        };
        let n = 96000usize;
        let t0 = Instant::now();
        // 1. Les salves (une toutes les 0,1 s) a tempo 0,8, lancees tout de
        // suite, puis un depart DATE dans 0,3 s : chaque salve a sa place
        // etiree, la premiere comprise (l'amorcage de l'etireur).
        for (label, delay) in [("tout de suite", 0i64), ("date a +0,3 s", 14400)] {
            let mut h = mk();
            let Ok(c) = h.load_samples(clicks(n), 2, sr) else {
                self.say(false, "etirement temps reel : clip refuse".into());
                return;
            };
            let base = h.core().clock_now();
            let at = (delay > 0).then_some(base + delay);
            let Some(v) = h.play_at(0, c, 0, 0, false, 1.0, at) else {
                self.say(false, "etirement temps reel : voix refusee".into());
                return;
            };
            h.set(v, cp_engine::Param::Tempo, 0.8);
            let y = render(&mut h, 2.0 / 0.8 + 0.5 + delay as f64 / sr);
            let want: Vec<i64> = (2400..n)
                .step_by(4800)
                .map(|k| delay + (k as f64 / 0.8).round() as i64)
                .collect();
            let offs = centers(&y, &want);
            let (med, worst) = stat(&offs);
            let first = offs.first().copied().unwrap_or(9999) as f64 / 48.0;
            // La fin : le dernier echantillon audible.
            let last = y.iter().rposition(|x| x.abs() > 1e-4).unwrap_or(0) as i64 - delay;
            let end_want = ((n - 2400 + 240) as f64 / 0.8) as i64;
            crate::log(
                cp_abi::LOG_INFO,
                &format!("[selftest] elastique temps reel {label} : ecarts {offs:?}"),
            );
            self.say(
                med <= 1.0 && worst <= 5.0 && first.abs() <= 5.0,
                format!(
                    "elastique temps reel x0,8 {label} : premiere attaque a {first:+.2} ms, les autres a {med:.2} ms en mediane, {worst:.2} ms au pire ; dernier son a {:.1} ms de la fin attendue",
                    (last - end_want) as f64 / 48.0
                ),
            );
        }
        // 2. La hauteur : un La a 440 Hz, +4 demi-tons a tempo 1.
        {
            let mut h = mk();
            let la: Vec<f32> = (0..n)
                .flat_map(|i| {
                    let x = (std::f64::consts::TAU * 440.0 * i as f64 / sr).sin() as f32 * 0.5;
                    [x, x]
                })
                .collect();
            if let (Ok(c), true) = (h.load_samples(la, 2, sr), true) {
                if let Some(v) = h.play(0, c, 0, 0, true, 1.0) {
                    let ratio = 2f64.powf(4.0 / 12.0);
                    h.set(v, cp_engine::Param::Shift, ratio);
                    let y = render(&mut h, 1.5);
                    let (a0, b0) = (y.len() / 3, y.len() - 1);
                    let ups: Vec<usize> = (a0 + 1..b0)
                        .filter(|&k| y[k - 1] < 0.0 && y[k] >= 0.0)
                        .collect();
                    let hz = if ups.len() > 2 {
                        (ups.len() - 1) as f64 * sr / (ups[ups.len() - 1] - ups[0]) as f64
                    } else {
                        0.0
                    };
                    let want_hz = 440.0 * ratio;
                    let peak = y[a0..].iter().fold(0f32, |m, x| m.max(x.abs()));
                    self.say(
                        (hz / want_hz - 1.0).abs() < 0.005 && peak > 0.3,
                        format!(
                            "elastique temps reel +4 demi-tons : {hz:.1} Hz (attendu {want_hz:.1}), crete {peak:.2}"
                        ),
                    );
                }
            }
        }
        crate::log(
            cp_abi::LOG_INFO,
            &format!(
                "[selftest] etirement temps reel hors ligne en {:.0} ms",
                t0.elapsed().as_secs_f64() * 1000.0
            ),
        );
    }

    /// La sonde : REAPER joue (master muet) ; la vitesse passe a 1,01, puis
    /// le tempo monte de 1 %. A chaque battement, la position (secondes,
    /// noires) : la pente apres 300 ms, le plus grand ecart a la droite (un
    /// arret, un saut). Rend vrai quand c'est fini.
    fn tempo_probe(&mut self) -> bool {
        let Some(r) = crate::REAPER.get() else {
            return true;
        };
        let now = Instant::now();
        let (step, t, ..) = self.probe;
        let since = t.map_or(Duration::ZERO, |t| now.duration_since(t));
        let pos = r.play_position();
        if step > 0 {
            self.probe.4.push((now, pos, r.time_to_qn(pos)));
        }
        // La pente et le plus grand ecart a la droite, sur les mesures
        // posterieures a `from` (secondes depuis le changement).
        let fit = |m: &[(Instant, f64, f64)], t0: Instant, from: f64, q: bool| -> (f64, f64, f64) {
            let pts: Vec<(f64, f64)> = m
                .iter()
                .map(|x| {
                    (
                        x.0.duration_since(t0).as_secs_f64(),
                        if q { x.2 } else { x.1 },
                    )
                })
                .filter(|x| x.0 >= from)
                .collect();
            if pts.len() < 3 {
                return (f64::NAN, f64::NAN, f64::NAN);
            }
            let n = pts.len() as f64;
            let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
            let (mx, my) = (sx / n, sy / n);
            let (sxy, sxx) = pts.iter().fold((0.0, 0.0), |a, p| {
                (a.0 + (p.0 - mx) * (p.1 - my), a.1 + (p.0 - mx).powi(2))
            });
            let k = sxy / sxx;
            let dev = pts
                .iter()
                .map(|p| (p.1 - (my + k * (p.0 - mx))).abs())
                .fold(0.0, f64::max);
            (k, dev, my - k * mx)
        };
        match step {
            0 => {
                r.set_master_mute(true);
                self.probe = (1, Some(now), r.master_tempo(), r.play_rate(), Vec::new());
                r.main_on_command(1007);
            }
            1 if since < Duration::from_millis(800) => {}
            1 => {
                self.probe.4.clear();
                r.set_play_rate(1.01);
                self.probe.0 = 2;
                self.probe.1 = Some(Instant::now());
            }
            2 if since < Duration::from_millis(1600) => {}
            2 => {
                let m = std::mem::take(&mut self.probe.4);
                let t0 = t.expect("heure");
                let (k, dev, _) = fit(&m, t0, 0.3, false);
                let (k_all, dev_all, _) = fit(&m, t0, 0.0, false);
                self.say(
                    true,
                    format!(
                        "sonde REAPER : vitesse 1,01 en jouant -> {k:.4} s par seconde apres 300 ms (ecart a la droite {:.1} ms) ; depuis le changement {k_all:.4} (ecart {:.1} ms), {} mesures",
                        dev * 1000.0,
                        dev_all * 1000.0,
                        m.len()
                    ),
                );
                r.set_play_rate(self.probe.3);
                self.probe.0 = 3;
                self.probe.1 = Some(Instant::now());
            }
            3 if since < Duration::from_millis(600) => {}
            3 => {
                self.probe.4.clear();
                r.set_bpm(self.probe.2 * 1.01, false);
                self.probe.0 = 4;
                self.probe.1 = Some(Instant::now());
            }
            4 if since < Duration::from_millis(1000) => {}
            _ => {
                let m = std::mem::take(&mut self.probe.4);
                let t0 = t.expect("heure");
                let (kq, devq, bq) = fit(&m, t0, 0.3, true);
                let (ks, devs, _) = fit(&m, t0, 0.0, false);
                let bpm1 = self.probe.2 * 1.01;
                // La noire au changement, prolongee de la droite d'apres,
                // contre la noire juste avant (la premiere mesure).
                let q_first = m.first().map_or(f64::NAN, |x| x.2);
                self.say(
                    true,
                    format!(
                        "sonde REAPER : tempo +1 % en jouant -> {:.4} x le tempo apres 300 ms (ecart {:.4} noire), noire au changement {:.3} contre {q_first:.3} ; secondes : {ks:.4} par seconde (ecart {:.1} ms)",
                        kq / (bpm1 / 60.0),
                        devq,
                        bq,
                        devs * 1000.0
                    ),
                );
                r.set_bpm(self.probe.2, false);
                r.set_play_rate(self.probe.3);
                r.main_on_command(1016);
                // Le master reste muet jusqu'au bout de l'auto-test.
                return true;
            }
        }
        false
    }

    fn check_route(&mut self, a: &mut AudioHost) -> bool {
        let Some(r) = crate::REAPER.get() else {
            return true;
        };
        let Some((g, v, step, t)) = self.route.clone() else {
            return true;
        };
        if t.elapsed() < Duration::from_millis(700) {
            return false;
        }
        match step {
            0 => {
                // Le son est-il passe par nous ET par la piste ?
                let [l, rr] = a.port_levels(3);
                let tp = r.track_peak(&g);
                let blocks = a.stats().blocks;
                // Sans carte son ouverte, rien ne tourne : on le dit.
                let ok = (l > 0.01 && tp > 0.01) || blocks == 0;
                self.say(
                    ok,
                    format!(
                        "une colonne joue dans une piste : crete du port {l:.3}/{rr:.3}, crete de la piste {tp:.3}{}",
                        if blocks == 0 { " (aucun bloc audio : carte son fermee)" } else { "" }
                    ),
                );
                // Puis elastique EN TEMPS REEL sur la meme voix : tempo 0,8,
                // hauteur +4 demi-tons (1,26).
                a.set(v, cp_engine::Param::Tempo, 0.8);
                a.set(v, cp_engine::Param::Shift, 1.26);
                self.rt_pos0 = a.voice(v).map_or(0.0, |x| x.0);
                self.route = Some((g, v, 1, Instant::now()));
                false
            }
            1 => {
                let [l, rr] = a.port_levels(3);
                let tp = r.track_peak(&g);
                let (made, lent) = a.shifters_in_use();
                let st = a.stats();
                let blocks = st.blocks;
                self.say(
                    (l > 0.05 && tp > 0.05 && made >= 1 && lent >= 1 && st.busy_renders == 0)
                        || blocks == 0,
                    format!(
                        "elastique en temps reel (tempo 0,8, +4 demi-tons) : crete du port {l:.3}/{rr:.3}, de la piste {tp:.3}, {made} etireur(s) dont {lent} prete(s), {} rendu(s) refuse(s)",
                        st.busy_renders
                    ),
                );
                // Silence, puis la piste effacee EN JOUANT.
                a.set(v, cp_engine::Param::Gain, 0.0);
                r.delete_track(&g);
                self.route = Some((g, v, 2, Instant::now()));
                false
            }
            _ => {
                a.poll();
                let back = a.port_route(3).is_none();
                let alive = a.voice(v).is_some();
                self.say(
                    back && a.stats().routes_lost >= 1,
                    format!(
                        "la piste effacee en jouant : le port revient a la sortie materielle ({back}), {} piste(s) perdue(s), la voix vit encore ({alive}), REAPER tient",
                        a.stats().routes_lost
                    ),
                );
                a.stop(v, 0.0);
                let after_delete = a.port_last_stop(3);
                a.route_port(3, None);
                // Un apercu de piste arrete dans son projet, piste vivante :
                // REAPER accepte l'arret (sinon l'apercu est garde a vie).
                let mut live = None;
                if let Some(g2) = r.insert_track(0, "CP selftest route 2") {
                    a.route_port(3, Some(&g2));
                    a.route_port(3, None);
                    live = a.port_last_stop(3);
                    r.delete_track(&g2);
                }
                self.say(
                    live.is_some_and(|x| x != 0) && a.ports_stuck() == 0,
                    format!(
                        "apercu de piste arrete dans son projet : StopTrackPreview2 rend {live:?} (piste vivante), {after_delete:?} (piste effacee) ; {} garde(s) a vie",
                        a.ports_stuck()
                    ),
                );
                // Le master reste muet jusqu'au bout de l'auto-test.
                self.route = None;
                let ins = r.midi_inputs();
                let ck = a.clock_read();
                self.say(
                    ck.is_some() || a.stats().blocks == 0,
                    format!(
                        "clock externe : l'entree MIDI 0 lue dans le crochet ({} entree(s) MIDI ; {})",
                        ins.len(),
                        match ck {
                            Some((s, _)) => format!("{} impulsion(s), {} Start", s.ticks, s.starts),
                            None => "rien de publie".into(),
                        }
                    ),
                );
                a.set_clock_device(-1);
                let notes = a.midi_notes();
                a.midi_listen(false);
                self.say(
                    notes.iter().all(|e| matches!(e & 0xF0, 0x80 | 0x90)),
                    format!(
                        "saisie pas a pas : toutes les entrees MIDI ecoutees dans le crochet ({} note(s) jouee(s))",
                        notes.len()
                    ),
                );
                true
            }
        }
    }

    /// Les cuissons finies : rend vrai quand il n'en reste plus.
    fn check_stretch(&mut self, a: &mut AudioHost) -> bool {
        let mut left = Vec::new();
        for (t, tempo, shift, n, is_clicks) in std::mem::take(&mut self.stretches) {
            // Le ticket est pret des la premiere seconde (l'ecoute en flux) :
            // on ne juge qu'un clip entierement cuit.
            let st = if t & STRETCH_CLIP != 0 {
                Load::Ready(ClipH(t & !STRETCH_CLIP))
            } else {
                a.ticket(t)
            };
            match st {
                Load::Pending => left.push((t, tempo, shift, n, is_clicks)),
                Load::Failed(e) => self.say(false, format!("etirement x{tempo} : {e}")),
                Load::Ready(c) if !a.clip_complete(c) => {
                    left.push((c.0 | STRETCH_CLIP, tempo, shift, n, is_clicks));
                }
                Load::Ready(c) => {
                    let want = (n as f64 / tempo).round() as usize;
                    let (frames, nch, _) = a.clip_info(c).unwrap_or((0, 0, 0.0));
                    let s = a.clip_samples(c).unwrap_or(&[]);
                    let mono = |k: usize| s.get(k * nch.max(1)).copied().unwrap_or(0.0);
                    if is_clicks {
                        // Chaque salve : son centre d'energie, a 10 ms pres de
                        // sa place etiree.
                        let mut worst = 0i64;
                        let mut offs: Vec<i64> = Vec::new();
                        for k in (2400..n).step_by(4800) {
                            let at = (k as f64 / tempo).round() as i64;
                            let (mut m0, mut m1) = (0f64, 0f64);
                            for j in (at - 480).max(0)..(at + 480).min(frames) {
                                let e = (mono(j as usize) as f64).powi(2);
                                m0 += e;
                                m1 += e * j as f64;
                            }
                            let c = if m0 > 0.0 {
                                (m1 / m0).round() as i64
                            } else {
                                at + 480
                            };
                            worst = worst.max((c - at).abs());
                            offs.push(c - at);
                        }
                        crate::log(
                            cp_abi::LOG_INFO,
                            &format!("[selftest] elastique x{tempo} : ecarts des salves {offs:?}"),
                        );
                        let ms = worst as f64 / 48.0;
                        let mut abs: Vec<i64> = offs.iter().map(|o| o.abs()).collect();
                        abs.sort_unstable();
                        let med = abs.get(abs.len() / 2).copied().unwrap_or(0) as f64 / 48.0;
                        // Elastique lisse un peu chaque attaque (comme sur un
                        // item de REAPER) : 5 ms au pire, 1 ms en mediane.
                        self.say(
                            frames as usize == want && ms <= 5.0 && med <= 1.0,
                            format!(
                                "elastique x{tempo} : {frames} frames (attendu {want}), attaques a {med:.2} ms de leur place en mediane, {ms:.2} ms au pire"
                            ),
                        );
                    } else {
                        // La hauteur : les passages par zero montants au
                        // milieu.
                        let (a0, b0) = (frames as usize / 4, frames as usize * 3 / 4);
                        let ups: Vec<usize> = (a0 + 1..b0)
                            .filter(|&k| mono(k - 1) < 0.0 && mono(k) >= 0.0)
                            .collect();
                        let hz = if ups.len() > 2 {
                            (ups.len() - 1) as f64 * 48000.0 / (ups[ups.len() - 1] - ups[0]) as f64
                        } else {
                            0.0
                        };
                        let want_hz = 440.0 * shift;
                        self.say(
                            frames as usize == want && (hz / want_hz - 1.0).abs() < 0.01,
                            format!(
                                "elastique +3 demi-tons : {frames} frames (attendu {want}), {hz:.1} Hz (attendu {want_hz:.1})"
                            ),
                        );
                    }
                    a.release(c);
                }
            }
        }
        self.stretches = left;
        if !self.stretches.is_empty()
            && self
                .stretch_at
                .is_some_and(|t| t.elapsed() > Duration::from_secs(20))
        {
            self.say(false, "etirement toujours en cours apres 20 s".into());
            self.stretches.clear();
        }
        self.stretches.is_empty()
    }

    fn say(&mut self, ok: bool, line: String) {
        if !ok {
            self.ok = false;
        }
        let l = format!("[selftest] {} {line}", if ok { "OK  " } else { "FAIL" });
        crate::log(cp_abi::LOG_INFO, &l);
        self.lines.push(l);
    }

    /// Appele a chaque battement. Rend vrai quand c'est fini.
    pub fn tick(&mut self, a: &mut AudioHost) -> bool {
        let t0 = *self.t0.get_or_insert_with(Instant::now);
        match self.phase {
            Phase::Wait => {
                if t0.elapsed() < Duration::from_secs(1) {
                    return false;
                }
                // Rien ne sort des enceintes de Cedric pendant l'auto-test :
                // le master du projet de test muet du debut a la fin, et les
                // apercus vers la sortie materielle joues a volume nul. Les
                // mesures lisent les pistes (avant le master) : elles restent.
                if let Some(r) = crate::REAPER.get() {
                    r.set_master_mute(true);
                }
                cp_sys::audio::set_hardware_silent(true);
                let _ = fs::create_dir_all(dir());
                let specs: [(&'static str, usize, usize, u32, bool, u32); 2] = [
                    ("float32_stereo_44100.wav", 2, 103_441, 44100, false, 7),
                    ("int16_mono_48000.wav", 1, 77_777, 48000, true, 11),
                ];
                for (name, nch, frames, srate, b16, seed) in specs {
                    let want = noise(frames, nch, seed, b16);
                    let path = dir().join(name);
                    if let Err(e) = fs::write(&path, wav(&want, nch, srate, b16)) {
                        self.say(false, format!("ecriture de {name} : {e}"));
                        continue;
                    }
                    let ticket = a.load_file(&path.to_string_lossy());
                    self.files.push(TestFile {
                        name,
                        path,
                        want,
                        nch,
                        srate: srate as f64,
                        ticket,
                        clip: None,
                        done: false,
                    });
                }
                self.phase = Phase::Decoding;
            }
            Phase::Decoding => {
                let mut pending = false;
                let mut results = Vec::new();
                for (i, f) in self.files.iter_mut().enumerate() {
                    if f.ticket != 0 {
                        match a.ticket(f.ticket) {
                            Load::Pending => {}
                            Load::Ready(c) => {
                                f.clip = Some(c);
                                f.ticket = 0;
                            }
                            Load::Failed(e) => {
                                f.ticket = 0;
                                f.done = true;
                                results.push((i, Err(e)));
                            }
                        }
                    }
                    // Le clip est jouable des sa premiere seconde ; on ne le
                    // compare qu'une fois ENTIEREMENT decode.
                    if let (Some(c), false) = (f.clip, f.done) {
                        if a.clip_complete(c) {
                            f.done = true;
                            results.push((i, Ok(c)));
                        }
                    }
                    if !f.done {
                        pending = true;
                    }
                }
                for (i, r) in results {
                    let (name, path) = (self.files[i].name, self.files[i].path.clone());
                    match r {
                        Err(e) => self.say(false, format!("{name} : {e} ({})", path.display())),
                        Ok(c) => {
                            let f = &self.files[i];
                            let verdict = compare(a, c, &f.want, f.nch, f.srate);
                            let ok = verdict.is_ok();
                            let line = verdict.unwrap_or_else(|e| e);
                            self.say(ok, format!("{name} : {line}"));
                        }
                    }
                }
                // Le delai ne compte que pour un decodage ENCORE en cours : une
                // boite modale (une erreur de script au demarrage) peut geler le
                // battement bien plus longtemps que le decodage n'a dure.
                if !pending {
                    self.start_playing(a);
                } else if t0.elapsed() > Duration::from_secs(30) {
                    self.say(false, "decodage toujours en cours apres 30 s".into());
                    self.start_playing(a);
                }
            }
            Phase::Playing => {
                if self
                    .played_at
                    .is_some_and(|t| t.elapsed() > Duration::from_secs(4))
                {
                    self.audio_report(a);
                    self.start_stretch(a);
                    self.phase = Phase::Stretch;
                }
            }
            Phase::Stretch => {
                if self.check_stretch(a) {
                    self.phase = Phase::Lend;
                }
            }
            Phase::Lend => {
                if self.check_lend(a) {
                    self.start_route(a);
                    self.phase = Phase::Route;
                }
            }
            Phase::Route => {
                if self.check_route(a) {
                    // Une prise d'une demi-seconde, dans 0,1 s.
                    let s0 = a.core().clock_now() + 4800;
                    let s1 = s0 + 24000;
                    match a.rec_start(0, 1, Some(s0)) {
                        Some(id) => {
                            a.rec_stop(id, Some(s1));
                            self.rec = Some((id, s0, s1, Instant::now()));
                        }
                        None => self.say(false, "prise : refusee".into()),
                    }
                    self.phase = Phase::Record;
                }
            }
            Phase::Record => {
                let Some((id, s0, s1, t)) = self.rec else {
                    self.start_stream(a);
                    return false;
                };
                a.poll();
                match a.rec_state(id) {
                    cp_audio::RecState::Ready(c) => {
                        let (frames, nch, _) = a.clip_info(c).unwrap_or((0, 0, 0.0));
                        let lat = crate::REAPER
                            .get()
                            .map_or((0, 0), cp_sys::audio::AudioHook::io_latency);
                        self.say(
                            frames == s1 - s0 && nch == 2,
                            format!(
                                "prise de l'entree 1/2 : {frames} frames (attendu {}), latence entree {} + sortie {} retiree",
                                s1 - s0,
                                lat.0,
                                lat.1
                            ),
                        );
                        a.release(c);
                        self.start_stream(a);
                    }
                    cp_audio::RecState::Failed(e) => {
                        let rb = a.rec_ring().map(|r| r.last_block());
                        let lat = crate::REAPER
                            .get()
                            .map_or((0, 0), cp_sys::audio::AudioHook::io_latency);
                        self.say(
                            false,
                            format!(
                                "prise : {e} (debut {s0}, fin {s1}, horloge {}, dernier bloc {rb:?}, latence {lat:?})",
                                a.core().clock_now()
                            ),
                        );
                        self.start_stream(a);
                    }
                    _ if t.elapsed() > Duration::from_secs(5) => {
                        // Sans carte son ouverte, rien n'arrive : on le dit.
                        let blocks = a.stats().blocks;
                        self.say(
                            blocks == 0,
                            format!("prise : toujours en cours apres 5 s ({blocks} blocs audio)"),
                        );
                        self.start_stream(a);
                    }
                    _ => {}
                }
            }
            Phase::Stream => {
                if self.check_stream(a) {
                    self.phase = Phase::TempoProbe;
                }
            }
            Phase::TempoProbe => {
                if self.tempo_probe() {
                    self.phase = Phase::RtStretch;
                }
            }
            Phase::RtStretch => {
                self.rt_stretch_offline();
                // Une prise MIDI de 0,3 s sur toutes les entrees, dans 0,1 s.
                let s0 = a.core().clock_now() + 4800;
                let id = a.midi_rec_start(-1, Some(s0));
                a.midi_rec_stop(id, Some(s0 + 14400));
                self.mrec = Some((id, s0 + 14400, Instant::now()));
                self.phase = Phase::MidiRec;
            }
            Phase::MidiRec => {
                let Some((id, _, t)) = self.mrec else {
                    self.phase = Phase::Insert;
                    return false;
                };
                a.poll();
                if let Some(ev) = a.midi_rec_take(id) {
                    let lost = a.midi_rec_count(id).1;
                    self.say(
                        lost == 0,
                        format!(
                            "prise MIDI de toutes les entrees : finie en {:.0} ms, {} message(s), {lost} perdu(s)",
                            t.elapsed().as_secs_f64() * 1000.0,
                            ev.len()
                        ),
                    );
                    self.phase = Phase::Insert;
                } else if t.elapsed() > Duration::from_secs(3) {
                    let blocks = a.stats().blocks;
                    self.say(
                        blocks == 0,
                        format!("prise MIDI : toujours en cours apres 3 s ({blocks} blocs audio)"),
                    );
                    self.phase = Phase::Insert;
                }
            }
            Phase::Insert
            | Phase::OpenUi
            | Phase::Watch
            | Phase::Dock
            | Phase::Keys
            | Phase::Transport
            | Phase::Band
            | Phase::GuitarTab
            | Phase::Session
            | Phase::EditUndo
            | Phase::EditPanel
            | Phase::FxBrowser
            | Phase::Fxc
            | Phase::Sampler
            | Phase::Harmony
            | Phase::Scope
            | Phase::DockGrip
            | Phase::Done => {}
        }
        false
    }

    /// La partie hors moteur audio. Rend vrai quand tout est fini.
    pub fn tick_ui(&mut self) -> bool {
        // Le battement de REAPER lui-meme : le plus grand trou entre deux
        // battements dit si son fil principal a ete gele.
        let now = Instant::now();
        if let Some(t) = self.last_tick {
            self.max_gap_ms = self
                .max_gap_ms
                .max(now.duration_since(t).as_secs_f64() * 1000.0);
        }
        self.last_tick = Some(now);
        let Some(r) = crate::REAPER.get() else {
            return true;
        };
        match self.phase {
            Phase::Insert => {
                if let Some(f) = self.files.first() {
                    let path = f.path.to_string_lossy().into_owned();
                    match r.insert_media(&path, Some((0.5, 1.0))) {
                        Ok(()) => match r.first_selected_item() {
                            Some((pos, len, off)) => {
                                let ok = (len - 0.5).abs() < 1e-9 && (off - 0.5).abs() < 1e-9;
                                self.say(
                                    ok,
                                    format!("insertion d'une section : item a {pos:.3} s, longueur {len:.6} s, decalage {off:.6} s"),
                                );
                            }
                            None => self.say(
                                false,
                                "insertion : aucun item choisi apres InsertMedia".into(),
                            ),
                        },
                        Err(e) => self.say(false, format!("insertion : {e}")),
                    }
                }
                let fx = r.installed_fx();
                self.say(
                    !fx.is_empty(),
                    format!(
                        "effets installes : {} (par exemple « {} »)",
                        fx.len(),
                        fx.first().map_or("", |f| f.0.as_str())
                    ),
                );
                let bpm = r.master_tempo();
                self.say(bpm > 0.0, format!("tempo du projet : {bpm} BPM"));
                self.phase = Phase::OpenUi;
            }
            Phase::OpenUi => {
                let cmd = r.named_command("_CPSTUDIO_BROWSER");
                let perf = r.named_command("_CPSTUDIO_PERF");
                if cmd == 0 {
                    self.say(false, "l'action du navigateur n'existe pas".into());
                    self.finish_report();
                    return true;
                }
                if crate::views_count() == 0 {
                    r.main_on_command(cmd);
                }
                if perf != 0 {
                    r.main_on_command(perf);
                }
                // L'ouverture se fait au battement suivant (jamais dans un
                // message) : on la verifie un peu plus tard.
                self.frames0 = cp_abi::FrameInfo::default();
                self.ui_at = Some(Instant::now());
                self.phase = Phase::Watch;
            }
            Phase::Watch => {
                let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
                if t > 1.5 && !self.snapped {
                    self.snapped = true;
                    self.say(
                        crate::views_count() > 0,
                        format!("le navigateur s'ouvre ({} fenetre)", crate::views_count()),
                    );
                    // Le signal pour la photo (cargo xtask reaper-test) : la
                    // fenetre du navigateur.
                    let h = crate::first_view().map_or(0, |h| h.0);
                    let _ = fs::write(dir().join("snap.txt"), format!("{h}\n"));
                }
                // La mesure commence APRES la photo (elle charge la machine) et
                // dure deux secondes.
                if t > 2.5 && self.frames0.qpc_freq == 0 {
                    self.frames0 = crate::views::frame_info();
                    self.frames0.qpc_freq = self.frames0.qpc_freq.max(1);
                    crate::views::reset_cost();
                    self.max_gap_ms = 0.0;
                    self.throttled0 = crate::views::throttled();
                }
                if t > 4.5 {
                    let f = crate::views::frame_info();
                    let n = f.count.saturating_sub(self.frames0.count);
                    let missed = f.missed.saturating_sub(self.frames0.missed);
                    let hz = if f.period_qpc > 0 {
                        f.qpc_freq as f64 / f.period_qpc as f64
                    } else {
                        0.0
                    };
                    self.say(
                        n > 0,
                        format!("images de l'ecran : {n} en 2 s, cadence mesuree {hz:.1} Hz"),
                    );
                    // Deux causes, deux lignes. Notre dessin doit tenir dans une
                    // periode de l'ecran : c'est NOTRE critere. Un fil principal
                    // de REAPER occupe ailleurs retarde tout ce qui vit sur lui
                    // (la souris comprise) : on le compte et on le dit, sans
                    // le confondre avec le notre.
                    let k = crate::views::cost();
                    let period_ms = if hz > 0.0 { 1000.0 / hz } else { 16.7 };
                    self.say(
                        k.max_draw_ms < period_ms,
                        format!(
                            "dessin du navigateur : {:.1} ms au pire, pour {:.1} ms par image ({} images)",
                            k.max_draw_ms, period_ms, k.frames
                        ),
                    );
                    self.say(
                        true,
                        format!(
                            "images retardees par le fil principal de REAPER : {missed} (retard max {:.1} ms)",
                            k.max_late_ms
                        ),
                    );
                    let docked = crate::first_view().is_some_and(|h| r.dock_of(h).is_some());
                    self.say(
                        self.max_gap_ms < 200.0,
                        format!(
                            "le battement de REAPER pendant l'animation ({}) : plus grand trou {:.0} ms ; images retenues pour lui laisser la main : {}",
                            if docked { "ancree" } else { "flottante" },
                            self.max_gap_ms,
                            crate::views::throttled() - self.throttled0
                        ),
                    );
                    // On remet l'affichage des mesures comme il etait.
                    let perf = r.named_command("_CPSTUDIO_PERF");
                    if perf != 0 {
                        r.main_on_command(perf);
                    }
                    // Puis l'ancrage : on bascule, on verifie, on rebascule
                    // (la preference de Cedric revient telle qu'elle etait).
                    let dock = r.named_command("_CPSTUDIO_BROWSER_DOCK");
                    self.docked0 = crate::first_view().is_some_and(|h| r.dock_of(h).is_some());
                    if dock != 0 && crate::first_view().is_some() {
                        r.main_on_command(dock);
                        self.ui_at = Some(Instant::now());
                        self.snapped = false;
                        self.phase = Phase::Dock;
                        return false;
                    }
                    self.finish_report();
                    return true;
                }
            }
            Phase::Dock => {
                let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
                if t > 1.0 && !self.snapped {
                    self.snapped = true;
                    let docked = crate::first_view().and_then(|h| r.dock_of(h));
                    self.say(
                        docked.is_some() != self.docked0,
                        if self.docked0 {
                            "le navigateur se desancre (flottant)".to_string()
                        } else {
                            format!("le navigateur s'ancre (docker {})", docked.unwrap_or(-1))
                        },
                    );
                    let h = crate::first_view().map_or(0, |h| h.0);
                    let _ = fs::write(dir().join("snap2.txt"), format!("{h}\n"));
                }
                if t > 2.5 {
                    // Rendre a Cedric sa fenetre comme elle etait.
                    let dock = r.named_command("_CPSTUDIO_BROWSER_DOCK");
                    if dock != 0 {
                        r.main_on_command(dock);
                    }
                    self.ui_at = Some(Instant::now());
                    self.keys_step = 9;
                    self.phase = Phase::Keys;
                }
            }
            Phase::Keys if self.keys_step == 9 => {
                let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
                if t > 0.5 {
                    let docked = crate::first_view().is_some_and(|h| r.dock_of(h).is_some());
                    self.say(
                        docked == self.docked0,
                        if self.docked0 {
                            "et revient au docker"
                        } else {
                            "et redevient flottante"
                        }
                        .into(),
                    );
                    // Ce que le docker garde autour de la vue (sa bande
                    // d'onglets) : a 0, la vue va jusqu'au bord.
                    if let Some(h) = crate::first_view().filter(|&h| r.dock_of(h).is_some()) {
                        let (v, p) = (
                            cp_sys::ui::window_rect(h),
                            cp_sys::ui::window_rect(cp_sys::ui::parent(h)),
                        );
                        crate::log(
                            cp_abi::LOG_INFO,
                            &format!(
                                "selftest : marges du docker autour du navigateur : gauche {}, droite {}, haut {}, bas {}",
                                v.left - p.left,
                                p.right - v.right,
                                v.top - p.top,
                                p.bottom - v.bottom
                            ),
                        );
                    }
                    // Puis le clavier, par le vrai chemin des touches.
                    if let Some(h) = crate::first_view() {
                        const WM_KEYDOWN: u32 = 0x100;
                        const WM_KEYUP: u32 = 0x101;
                        for vk in [0x24usize, 0x28, 0x28] {
                            // Debut, Bas, Bas : des dossiers, aucun son.
                            win::post_message(h, WM_KEYDOWN, vk, 1);
                            win::post_message(h, WM_KEYUP, vk, 1);
                        }
                    }
                    self.ui_at = Some(Instant::now());
                    self.keys_step = 0;
                    self.phase = Phase::Keys;
                }
            }
            Phase::Keys => {
                let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
                let state = |r: &cp_sys::reaper::Reaper| {
                    let c = r.named_command("_CPSTUDIO_BROWSER_STATE");
                    if c != 0 {
                        r.main_on_command(c);
                    }
                    r.ext_get("CP_Studio", "selftest_state").unwrap_or_default()
                };
                if self.keys_step == 0 && t > 0.5 {
                    let st = state(r);
                    self.say(
                        st.starts_with("sel=2 "),
                        format!("touches remises a la fenetre (Debut, Bas, Bas) : {st}"),
                    );
                    // La porte du focus vole : REAPER a le focus, le dernier
                    // clic etait chez nous. Une touche qui vise REAPER nous
                    // revient.
                    if let Some(h) = crate::first_view() {
                        crate::views::set_claim(h);
                        win::post_message(r.main_hwnd(), 0x100, 0x28, 1);
                        win::post_message(r.main_hwnd(), 0x101, 0x28, 1);
                    }
                    self.keys_step = 1;
                    self.ui_at = Some(Instant::now());
                } else if self.keys_step == 1 && t > 0.5 {
                    let st = state(r);
                    self.say(
                        st.starts_with("sel=3 "),
                        format!(
                            "touche adressee a REAPER, revenue au navigateur (dernier clic) : {st}"
                        ),
                    );
                    crate::views::set_claim(Hwnd(0));
                    // Le rechargement a chaud, navigateur ouvert : la fenetre
                    // reste, l'etat revient.
                    let before = crate::first_view();
                    let gen0 = crate::module_generation();
                    let ok = matches!(crate::reload(true), Some(Ok(_)));
                    let gen1 = crate::module_generation();
                    let after = crate::first_view();
                    self.say(
                        ok && gen1 == gen0 + 1 && before.is_some() && before == after,
                        format!("rechargement a chaud navigateur ouvert : generation {gen0} -> {gen1}, meme fenetre : {}", before == after),
                    );
                    self.keys_step = 2;
                    self.ui_at = Some(Instant::now());
                } else if self.keys_step == 2 && t > 0.5 {
                    let st = state(r);
                    self.say(
                        st.starts_with("sel=3 "),
                        format!("etat du navigateur apres le rechargement : {st}"),
                    );
                    // Le defilement a la molette : chaque cran redessine TOUTE
                    // la vue (la liste bouge). On mesure le dessin et le
                    // battement de REAPER.
                    crate::views::reset_cost();
                    self.max_gap_ms = 0.0;
                    self.throttled0 = crate::views::throttled();
                    self.keys_step = 3;
                    self.wheels = 0;
                    self.ui_at = Some(Instant::now());
                } else if self.keys_step == 3 {
                    if let Some(h) = crate::first_view() {
                        if self.wheels < 40 {
                            // Bas puis Haut, sur les racines (des dossiers :
                            // aucun son). La molette ne sert pas : REAPER
                            // l'envoie a la fenetre sous la VRAIE souris.
                            let vk = if self.wheels % 2 == 0 {
                                0x28usize
                            } else {
                                0x26
                            };
                            win::post_message(h, 0x100, vk, 1);
                            win::post_message(h, 0x101, vk, 1);
                            self.wheels += 1;
                        } else if t > 2.0 {
                            let k = crate::views::cost();
                            let docked = r.dock_of(h).is_some();
                            let rc = cp_sys::ui::client_rect(h);
                            self.say(
                                self.max_gap_ms < 200.0,
                                format!(
                                    "redessin complet ({}, {}x{} px, {} images) : {:.1} ms en moyenne, {:.1} au pire ; battement de REAPER {:.0} ms au pire ; images retenues {}",
                                    if docked { "ancree" } else { "flottante" },
                                    rc.right - rc.left,
                                    rc.bottom - rc.top,
                                    k.frames,
                                    k.sum_draw_ms / k.frames.max(1) as f64,
                                    k.max_draw_ms,
                                    self.max_gap_ms,
                                    crate::views::throttled() - self.throttled0
                                ),
                            );
                            self.keys_step = 0;
                            self.ui_at = Some(Instant::now());
                            self.phase = Phase::Transport;
                        }
                    }
                }
            }
            Phase::Transport => {
                if self.places_tick(r, true) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::Band;
                }
            }
            Phase::Band => {
                if self.places_tick(r, false) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::GuitarTab;
                }
            }
            Phase::GuitarTab => {
                if self.gtab_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::Session;
                }
            }
            Phase::Session => {
                if self.session_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::EditUndo;
                }
            }
            Phase::EditUndo => {
                if self.edit_undo_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::EditPanel;
                }
            }
            Phase::EditPanel => {
                if self.edit_panel_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::FxBrowser;
                }
            }
            Phase::FxBrowser => {
                if self.fxb_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::Fxc;
                }
            }
            Phase::Fxc => {
                if self.fxc_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::Sampler;
                }
            }
            Phase::Sampler => {
                if self.smp_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::Harmony;
                }
            }
            Phase::Harmony => {
                if self.hmy_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::Scope;
                }
            }
            Phase::Scope => {
                if self.scope_tick(r) {
                    self.keys_step = 0;
                    self.ui_at = Some(Instant::now());
                    self.phase = Phase::DockGrip;
                }
            }
            Phase::DockGrip => {
                if self.grip_tick(r) {
                    self.finish_report();
                    return true;
                }
            }
            Phase::Done => return true,
            _ => {}
        }
        false
    }

    /// Le Sampler : un kit pose sur une piste neuve, le son de test sur le
    /// pad 1 (la piste, la boite aux lettres, le compteur) ; puis ce que
    /// l'effet en a fait (sa boite lue, le pad charge : il faut la carte
    /// son, l'effet lit dans son bloc audio) ; le pad joue par la piste.
    fn smp_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let act = |step: &str| {
            r.ext_set("CP_Studio", "selftest_smp_step", step, false);
            r.ext_set("CP_Studio", "selftest_smp", "", false);
            let c = r.named_command("_CPSTUDIO_SAMPLER_SELFTEST");
            if c != 0 {
                r.main_on_command(c);
            }
            c != 0
        };
        let out = || r.ext_get("CP_Studio", "selftest_smp").unwrap_or_default();
        let field = |st: &str, k: &str| -> String {
            st.split_whitespace()
                .find_map(|w| w.strip_prefix(&format!("{k}=")))
                .unwrap_or("")
                .to_string()
        };
        match self.keys_step {
            0 => {
                if t < 0.3 {
                    return false;
                }
                if !act("run") {
                    self.say(false, "Sampler : l'action de test n'existe pas".into());
                    return true;
                }
                let st = out();
                // 251 curseurs, et les trois que REAPER ajoute a tout effet
                // (Bypass, Wet, Delta).
                self.say(
                    field(&st, "params") == "254" && field(&st, "name").contains("CP_Sampler"),
                    format!("Sampler : l'effet CP Sampler pose sur une piste neuve, ses 251 parametres et les 3 de REAPER ({st})"),
                );
                self.say(
                    field(&st, "kid_ok") == "1" && field(&st, "pext") == "1",
                    "Sampler : la piste garde le kit (son numero, le chemin du pad 1)".into(),
                );
                self.say(
                    field(&st, "mailbox") == "1" && field(&st, "rev") != "0",
                    "Sampler : la boite aux lettres ecrite, le compteur monte".into(),
                );
                self.keys_step = 1;
                self.ui_at = Some(Instant::now());
                false
            }
            1 => {
                if t < 1.2 {
                    return false;
                }
                act("state");
                let st = out();
                let loaded = field(&st, "loaded").parse::<u32>().unwrap_or(0);
                self.say(
                    loaded & 1 == 1 && field(&st, "seen") == field(&st, "rev"),
                    format!("Sampler : l'effet a lu sa boite et charge le pad 1 ({st})"),
                );
                act("play");
                self.keys_step = 2;
                self.ui_at = Some(Instant::now());
                false
            }
            2 => {
                if t < 0.4 {
                    return false;
                }
                act("peak");
                let st = out();
                let pk = field(&st, "track").parse::<f64>().unwrap_or(0.0);
                self.say(
                    pk > 0.01,
                    format!("Sampler : un pad joue sonne dans sa piste ({st})"),
                );
                act("kits");
                let st = out();
                let names = field(&st, "names");
                self.smp_kits = names.split(',').map(str::to_string).collect();
                // Les six synthetises sont toujours la ; Studio et Jazz
                // viennent avec `cargo xtask install`.
                self.say(
                    self.smp_kits.len() >= 6 && field(&st, "offer") != "0",
                    format!("Sampler : les kits d'usine ({st})"),
                );
                act("kit_track");
                let st = out();
                self.say(
                    field(&st, "made") == "1"
                        && field(&st, "preset") == "Eight"
                        && field(&st, "undone") == "1",
                    format!("Sampler : une piste neuve avec un kit, en un pas d'annulation ({st})"),
                );
                self.keys_step = 3;
                self.ui_at = Some(Instant::now());
                false
            }
            // Les kits l'un apres l'autre, comme avec les fleches : poser ...
            3 => {
                let Some(name) = self.smp_kits.get(self.smp_at).cloned() else {
                    act("undo");
                    self.keys_step = 5;
                    self.ui_at = Some(Instant::now());
                    return false;
                };
                act(&format!("kit:{name}"));
                let st = out();
                if field(&st, "hidden") == "1" {
                    // Un preset de l'utilisateur porte ce nom : pas le notre.
                    self.smp_kits.remove(self.smp_at);
                    return false;
                }
                self.say(
                    field(&st, "preset") == name
                        && field(&st, "files") == "16"
                        && field(&st, "step") == "1",
                    format!("Sampler : le kit {name} pose, ses 16 fichiers la ({st})"),
                );
                self.keys_step = 4;
                self.ui_at = Some(Instant::now());
                false
            }
            // ... puis attendre que l'effet ait lu CETTE boite et ses sons.
            4 | 6 => {
                if t < 0.1 {
                    return false;
                }
                act("state");
                let st = out();
                let want = if self.keys_step == 4 { "65535" } else { "1" };
                let ok = field(&st, "loaded") == want
                    && field(&st, "errors") == "0"
                    && (self.keys_step == 6 || field(&st, "seen") == field(&st, "rev"));
                if !ok && t < 5.0 {
                    return false;
                }
                if self.keys_step == 4 {
                    let name = &self.smp_kits[self.smp_at];
                    let what =
                        format!("Sampler : l'effet a lu les 16 sons de {name} ({t:.1} s ; {st})");
                    self.say(ok, what);
                    self.smp_at += 1;
                    self.keys_step = 3;
                    return false;
                }
                self.say(
                    ok,
                    format!(
                        "Sampler : tout annule, l'effet rejoue le son d'avant ({t:.1} s ; {st})"
                    ),
                );
                act("clean");
                let st = out();
                self.say(st.starts_with("cleaned"), format!("Sampler : {st}"));
                true
            }
            // Un Ctrl+Z : le kit d'avant. Les autres : le son seul du debut.
            5 => {
                if t < 0.3 {
                    return false;
                }
                let st = out();
                let before = self.smp_kits.len().checked_sub(2);
                let before = before.map_or("-", |i| self.smp_kits[i].as_str());
                let ok = field(&st, "n") == "1" && field(&st, "preset") == before;
                self.say(
                    ok,
                    format!("Sampler : un Ctrl+Z rend le kit d'avant ({st})"),
                );
                act("undo_all");
                let st = out();
                self.say(
                    field(&st, "preset") == "-" && field(&st, "sounds") == "1",
                    format!("Sampler : les autres kits annules un par un ({st})"),
                );
                self.keys_step = 6;
                self.ui_at = Some(Instant::now());
                false
            }
            _ => true,
        }
    }

    /// Harmony : l'outil ouvert, Fm7 (ii de Eb) joue par la carte, une idee
    /// gardee et mise dans le morceau ; le tableau relu du projet, les
    /// cordes chargees dans le moteur ; un accord qui sonne.
    fn hmy_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let act = |step: &str| {
            r.ext_set("CP_Studio", "selftest_hmy_step", step, false);
            r.ext_set("CP_Studio", "selftest_hmy", "", false);
            let c = r.named_command("_CPSTUDIO_HARMONY_SELFTEST");
            if c != 0 {
                r.main_on_command(c);
            }
            c != 0
        };
        let out = || r.ext_get("CP_Studio", "selftest_hmy").unwrap_or_default();
        let field = |st: &str, k: &str| -> String {
            st.split_whitespace()
                .find_map(|w| w.strip_prefix(&format!("{k}=")))
                .unwrap_or("")
                .to_string()
        };
        match self.keys_step {
            0 => {
                if t < 0.3 {
                    return false;
                }
                if !act("run") {
                    self.say(false, "Harmony : l'action de test n'existe pas".into());
                    return true;
                }
                let st = out();
                self.say(
                    field(&st, "fm7") == "ii_·_E♭"
                        && field(&st, "cur") == "Fm7"
                        && field(&st, "ctx") == "E♭",
                    format!("Harmony : Fm7, le ii de Eb, joue par la carte ({st})"),
                );
                self.say(
                    field(&st, "ideas") == "1"
                        && field(&st, "song") == "1"
                        && field(&st, "open") == "1",
                    "Harmony : une idee gardee, mise dans le morceau".into(),
                );
                self.keys_step = 1;
                self.ui_at = Some(Instant::now());
                false
            }
            1 => {
                if t < 1.5 {
                    return false;
                }
                act("state");
                let st = out();
                // Les sons s'ecrivent dans un fil a part la premiere fois :
                // on les attend (20 s au plus).
                if field(&st, "clips") != "49" && t < 20.0 {
                    if self.hmy_seen.as_deref() != Some(field(&st, "snd").as_str()) {
                        self.hmy_seen = Some(field(&st, "snd"));
                        crate::log(
                            cp_abi::LOG_INFO,
                            &format!("[selftest] Harmony attend ses sons ({t:.1} s) : {st}"),
                        );
                    }
                    return false;
                }
                self.say(
                    field(&st, "saved") == "1" && field(&st, "reloaded_cur") == "Fm7",
                    format!("Harmony : le tableau garde dans le projet et relu ({st})"),
                );
                self.say(
                    field(&st, "clips") == "49",
                    format!(
                        "Harmony : les 49 cordes et leur salle chargees dans le moteur ({t:.1} s)"
                    ),
                );
                act("perf");
                let st = out();
                let ms = |k: &str| field(&st, k).parse::<f64>().unwrap_or(999.0);
                // Une image entiere tient dans deux images a 60 Hz ; un
                // survol ne redessine que ce qui change.
                self.say(
                    ms("orbit") < 33.0 && ms("tonnetz") < 33.0 && ms("hover_avg") < ms("orbit"),
                    format!("Harmony : les images dans REAPER ({st})"),
                );
                act("ear");
                let st = out();
                let delay = field(&st, "delay_ms").parse::<f64>().unwrap_or(-1.0);
                self.say(
                    field(&st, "cur") == "B♭maj7"
                        && field(&st, "played") == "1"
                        && field(&st, "frets") == field(&st, "want")
                        && (0.0..200.0).contains(&delay),
                    format!(
                        "Harmony : un accord gratte entendu par l'oreille, avec son doigte ({st})"
                    ),
                );
                self.say(
                    field(&st, "note") == "67",
                    "Harmony : une note jouee entendue en mode Melody".into(),
                );
                act("send");
                let st = out();
                let n = field(&st, "notes");
                self.say(
                    n.parse::<u32>().unwrap_or(0) >= 3
                        && field(&st, "written") == n
                        && field(&st, "gt_ready") == "1"
                        && field(&st, "gt_doc") == n
                        && field(&st, "regions") == "1"
                        && field(&st, "file") == "1",
                    format!(
                        "Harmony : le morceau ecrit dans Guitar Tab, relu depuis son MIDI ({st})"
                    ),
                );
                act("play");
                let st = out();
                self.say(
                    field(&st, "voices").parse::<u32>().unwrap_or(0) >= 6
                        && field(&st, "wet").parse::<u32>().unwrap_or(0) >= 3,
                    format!("Harmony : un accord joue par le moteur, corde et salle ({st})"),
                );
                act("clean");
                let st = out();
                self.say(st.starts_with("cleaned"), format!("Harmony : {st}"));
                true
            }
            _ => true,
        }
    }

    /// FX Constellation : le module joue tout (« run ») sur une piste a lui
    /// et rend une ligne ; puis il nettoie (« clean »).
    fn fxc_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let act = |step: &str| {
            r.ext_set("CP_Studio", "selftest_fxc_step", step, false);
            r.ext_set("CP_Studio", "selftest_fxc", "", false);
            let c = r.named_command("_CPSTUDIO_FXC_SELFTEST");
            if c != 0 {
                r.main_on_command(c);
            }
            c != 0
        };
        let out = || r.ext_get("CP_Studio", "selftest_fxc").unwrap_or_default();
        let field = |st: &str, k: &str| -> String {
            st.split_whitespace()
                .find_map(|w| w.strip_prefix(&format!("{k}=")))
                .unwrap_or("")
                .to_string()
        };
        match self.keys_step {
            0 => {
                if t < 0.3 {
                    return false;
                }
                if !act("run") {
                    self.say(
                        false,
                        "FX Constellation : l'action de test n'existe pas".into(),
                    );
                    return true;
                }
                let st = out();
                self.say(st.starts_with("run OK"), format!("FX Constellation : {st}"));
                let checks = [
                    (
                        "pad_link",
                        "1",
                        "suivre un parametre pose le bridge et le lien du pad",
                    ),
                    (
                        "shape_link",
                        "1",
                        "une source tiree pose les Shapes, le lien la lit",
                    ),
                    ("slot2_on", "1", "la forme tiree s'allume"),
                    (
                        "bus_link",
                        "1",
                        "deux sources : le parametre lit un bus du Mod Mix",
                    ),
                    ("bus_input", "1", "l'entree du bus lit les Shapes"),
                    (
                        "pad_link_after",
                        "1",
                        "le Mod Mix en tete : le lien du pad suit son bridge",
                    ),
                    (
                        "macro_link",
                        "1",
                        "une source sur une macro : le lien va a son entree",
                    ),
                    ("self_refused", "1", "une macro ne se mene pas elle-meme"),
                    (
                        "base_pull",
                        "1",
                        "une base changee hors de FX Constellation est reprise, pas ecrasee",
                    ),
                    (
                        "order_links",
                        "1",
                        "ROLL de l'ordre : chaque lien suit son effet a sa nouvelle place",
                    ),
                    ("order_fx", "1", "ROLL de l'ordre : aucun effet perdu"),
                    (
                        "undo",
                        "1",
                        "une annulation de ROLL ramene le modele (il vit dans la piste)",
                    ),
                    (
                        "init",
                        "1",
                        "Init relache chaque lien a nous, celui de la macro aussi",
                    ),
                    (
                        "dmod",
                        "1",
                        "un lien sur un lien : une voie de profondeur du Mod Mix",
                    ),
                    (
                        "preset",
                        "1",
                        "un preset enregistre puis rappele rend les memes parametres",
                    ),
                    (
                        "seq_order",
                        "1",
                        "le sequenceur apres le clavier, avant le JSFX Notes et CP Source",
                    ),
                    ("seq_removed", "1", "le sequenceur retire"),
                    ("state", "1", "l'etat de la piste relu du projet"),
                ];
                for (k, want, what) in checks {
                    self.say(field(&st, k) == want, format!("FX Constellation : {what}"));
                }
                self.keys_step = 1;
                self.ui_at = Some(Instant::now());
                false
            }
            // La capture : armer Pad X, jouer, bouger le pad, arreter.
            1 => {
                if t < 0.3 {
                    return false;
                }
                act("cap_start");
                self.keys_step = 2;
                self.ui_at = Some(Instant::now());
                false
            }
            2 => {
                if t < 0.6 {
                    return false;
                }
                act("cap_move");
                self.keys_step = 3;
                self.ui_at = Some(Instant::now());
                false
            }
            3 => {
                if t < 0.6 {
                    return false;
                }
                act("cap_check");
                let st = out();
                let pts = field(&st, "points").parse::<i32>().unwrap_or(0);
                self.say(
                    pts >= 2,
                    format!("FX Constellation : la capture ecrit le pad en enveloppe ({st})"),
                );
                self.keys_step = 32;
                self.ui_at = Some(Instant::now());
                false
            }
            // Une piste du Sound Gen : la WorkStation arrive, CP Source le
            // remplace (les valeurs de `cp_fxc::convert`), il est range, et
            // l'ENV 2 lache sur ReaEQ devient une forme que son lien lit.
            32 => {
                if t < 0.3 {
                    return false;
                }
                act("src_convert");
                let st = out();
                self.say(
                    field(&st, "ok") == "1",
                    format!("WorkStation : un Sound Gen converti en CP Source ({st})"),
                );
                let checks = [
                    (
                        "pending",
                        "1",
                        "l'arrivee sur la piste demande la conversion",
                    ),
                    ("sg_gone", "1", "le Sound Gen quitte la chaine"),
                    (
                        "parked",
                        "1",
                        "son reglage reste dans la piste, marque converti",
                    ),
                    ("values", "1", "CP Source recoit les valeurs converties"),
                    ("known", "1", "scie, -12 et -5 demi-tons, LP 2000 Hz, 0,1 s"),
                    (
                        "env_link",
                        "1",
                        "le lien de l'ENV 2 lit la sortie de sa forme",
                    ),
                    (
                        "notes",
                        "1",
                        "les ENV 2-4 du Sound Gen deviennent des Shapes (la loi exacte, sans JSFX Notes)",
                    ),
                    (
                        "model",
                        "1",
                        "le modele garde la forme de l'ENV 2 sur ReaEQ",
                    ),
                ];
                for (k, want, what) in checks {
                    self.say(field(&st, k) == want, format!("Conversion : {what}"));
                }
                self.keys_step = 30;
                self.ui_at = Some(Instant::now());
                false
            }
            // CP Source, le plugin CLAP de la WorkStation : pose par REAPER,
            // puis un WAV par sa boite aux lettres.
            30 => {
                if t < 0.3 {
                    return false;
                }
                act("src_add");
                let st = out();
                self.say(
                    field(&st, "found") == "1",
                    format!("WorkStation : CP Source (plugin CLAP) posee sur la piste ({st})"),
                );
                self.keys_step = 31;
                self.ui_at = Some(Instant::now());
                false
            }
            31 => {
                if t < 0.3 {
                    return false;
                }
                act("src_check");
                let st = out();
                let ok = field(&st, "sample") == "cp_selftest_tone";
                if !ok && t < 4.0 {
                    return false;
                }
                self.say(
                    ok,
                    format!("CP Source : un WAV arrive par la boite aux lettres, REAPER montre son nom ({st})"),
                );
                self.keys_step = 33;
                self.ui_at = Some(Instant::now());
                false
            }
            // CP Source, un instrument du systeme.
            33 => {
                if t < 0.3 {
                    return false;
                }
                act("src_hidden");
                let st = out();
                self.say(
                    field(&st, "src") == "1"
                        && field(&st, "rows") == "0"
                        && field(&st, "pool") == "0"
                        && field(&st, "kept") == "1",
                    format!(
                        "CP Source : ni rangee dans EFFECTS ni pool de ROLL, gardee par Init ({st})"
                    ),
                );
                self.keys_step = 34;
                self.ui_at = Some(Instant::now());
                false
            }
            // Le clavier de la fenetre en vrai MIDI.
            34 => {
                if t < 0.3 {
                    return false;
                }
                act("src_keys");
                let st = out();
                self.say(
                    field(&st, "order") == "1" && field(&st, "gate") == "1",
                    format!("Clavier : une touche pose le JSFX Keys en tete, avant le sequenceur, et tient son gate ({st})"),
                );
                self.say(
                    field(&st, "seq_order") == "1" && field(&st, "trig_notes") == "1",
                    format!(
                        "Sequenceur : avant le JSFX Notes et CP Source, qui passe en Notes ({st})"
                    ),
                );
                self.keys_step = 35;
                self.ui_at = Some(Instant::now());
                false
            }
            35 => {
                if t < 0.3 {
                    return false;
                }
                act("src_keys_check");
                let st = out();
                let note = field(&st, "note").parse::<f64>().unwrap_or(-1.0);
                if note <= 0.0 && t < 3.0 {
                    return false;
                }
                self.say(
                    note > 0.0,
                    format!("Clavier : le JSFX Notes voit la note ({st})"),
                );
                self.keys_step = 36;
                self.ui_at = Some(Instant::now());
                false
            }
            36 => {
                if t < 0.2 {
                    return false;
                }
                act("src_keys_off");
                let st = out();
                self.say(
                    field(&st, "gate") == "0" && field(&st, "held") == "0",
                    format!("Clavier : la touche lachee rend son gate a 0 ({st})"),
                );
                self.keys_step = 37;
                self.ui_at = Some(Instant::now());
                false
            }
            // Un preset avec CP Source.
            37 => {
                if t < 0.3 {
                    return false;
                }
                act("src_preset");
                let st = out();
                self.say(
                    field(&st, "chain") == "1"
                        && field(&st, "values") == "1"
                        && field(&st, "fm") == "1"
                        && field(&st, "vol") == "1",
                    format!("CP Source : la FM se regle (source, type) ; un preset enregistre puis rappele rend la meme chaine, les memes valeurs, le meme volume ({st})"),
                );
                // Les sons d'usine, sur une piste qui a sa melodie.
                act("factory");
                let st = out();
                self.say(
                    field(&st, "bad") == "-"
                        && field(&st, "back") == "1"
                        && field(&st, "list") == "1",
                    format!("Sons d'usine : chacun rend sa chaine, ses liens, ses formes nommees, garde la melodie de la piste ; un seul Ctrl+Z revient ; la liste des presets reste ouverte quand on charge ({st})"),
                );
                self.keys_step = 38;
                self.ui_at = Some(Instant::now());
                false
            }
            // INIT, LE VRAI : une piste chargee de tout (un effet du pool,
            // un son, une forme sur CP Source et un lien sur son lien,
            // l'ampli dessine, un pattern, ROLL, PATCH).
            38 => {
                if t < 0.3 {
                    return false;
                }
                act("init_setup");
                let st = out();
                self.say(
                    field(&st, "eq") == "1"
                        && field(&st, "shapes") == "2"
                        && field(&st, "internal").parse::<u32>().unwrap_or(0) >= 1
                        && field(&st, "amp") == "1"
                        && field(&st, "seq") == "1",
                    format!("Init : la piste chargee (effet, son, formes sur CP Source, ampli dessine, pattern, ROLL, PATCH) ({st})"),
                );
                self.keys_step = 39;
                self.ui_at = Some(Instant::now());
                false
            }
            // Le plugin a lu son son et sa table, le JSFX a change de
            // pattern ; puis Init.
            39 => {
                if t < 0.5 {
                    return false;
                }
                act("init_ready");
                let ready = out();
                if field(&ready, "ready") != "1" && t < 4.0 {
                    return false;
                }
                self.say(
                    field(&ready, "ready") == "1",
                    format!("Init : le son, la table de CP Source et le pattern sont arrives avant Init ({ready})"),
                );
                act("init_do");
                let st = out();
                let checks = [
                    (
                        "model",
                        "1",
                        "le modele d'une piste neuve (liens, liens sur liens, pad, ROLL par bouton, formes)",
                    ),
                    (
                        "keys",
                        "1",
                        "les cles de la piste videes (formes, copies des globaux, ampli dessine, rangements)",
                    ),
                    (
                        "gone",
                        "1",
                        "le JSFX Shapes, le JSFX Notes, le Mod Mix et la banque d'avant partent",
                    ),
                    ("kept", "1", "CP Source et le sequenceur restent"),
                    ("pool", "0", "le pool de ROLL part"),
                    ("links", "0", "plus aucun lien a nous"),
                    ("seq", "1", "les curseurs du sequenceur a leur defaut"),
                    (
                        "view",
                        "1",
                        "la vue fermee, PATCH et l'histoire de ROLL oublies pour la piste",
                    ),
                    ("amp", "1", "l'ampli redevient l'ADSR"),
                    ("label", "WorkStation:_Init", "un seul pas d'annulation"),
                ];
                for (k, want, what) in checks {
                    self.say(
                        field(&st, k) == want,
                        format!("Init : {what} ({k}={})", field(&st, k)),
                    );
                }
                self.say(true, format!("Init : {st}"));
                self.keys_step = 40;
                self.ui_at = Some(Instant::now());
                false
            }
            // Ce qui arrive au bloc suivant : le son retire, la table vide,
            // les reglages de CP Source a leur defaut, un seul pattern.
            40 => {
                if t < 0.5 {
                    return false;
                }
                act("init_async");
                let st = out();
                if field(&st, "ok") != "1" && t < 4.0 {
                    return false;
                }
                self.say(
                    field(&st, "ok") == "1",
                    format!("Init : CP Source sans son, sa table vide, ses profondeurs neutres, ses reglages a leur defaut ; un seul pattern ({st})"),
                );
                self.keys_step = 41;
                self.ui_at = Some(Instant::now());
                false
            }
            // Init refait ne change rien ; Ctrl+Z rend tout.
            41 => {
                if t < 0.3 {
                    return false;
                }
                act("init_undo");
                let st = out();
                let checks = [
                    ("same", "1", "Init refait ne change rien"),
                    (
                        "label",
                        "CPC_test:_before_Init",
                        "Ctrl+Z revient avant Init",
                    ),
                    (
                        "model",
                        "1",
                        "Ctrl+Z : le modele (le lien et son lien sur lien, ROLL par bouton)",
                    ),
                    ("shapes", "1", "Ctrl+Z : les formes et le JSFX Shapes"),
                    ("link", "1", "Ctrl+Z : le lien de la forme sur CP Source"),
                    ("amp", "1", "Ctrl+Z : l'ampli dessine et son preset"),
                    ("sound", "1", "Ctrl+Z : le son de CP Source"),
                    ("routes", "1", "Ctrl+Z : la table de la modulation interne"),
                    ("src", "1", "Ctrl+Z : les reglages de CP Source"),
                    ("seq", "1", "Ctrl+Z : le pattern du sequenceur"),
                    ("pool", "1", "Ctrl+Z : l'effet du pool"),
                    (
                        "view",
                        "1",
                        "Ctrl+Z : PATCH et l'histoire de ROLL de la piste",
                    ),
                ];
                for (k, want, what) in checks {
                    self.say(
                        field(&st, k) == want,
                        format!("Init : {what} ({k}={})", field(&st, k)),
                    );
                }
                self.say(true, format!("Init : {st}"));
                self.keys_step = 60;
                self.ui_at = Some(Instant::now());
                false
            }
            // (Apres le Ctrl+Z d'Init : REAPER rend l'etat des effets un
            // instant plus tard, une forme ecrite avant serait reprise.)
            60 => {
                if t < 0.4 {
                    return false;
                }
                act("shape_live_a");
                let st = out();
                self.say(
                    field(&st, "sel") == "1",
                    format!("Canal vivant : la forme 1 choisie, plate a 0,1 ({st})"),
                );
                self.keys_step = 42;
                self.ui_at = Some(Instant::now());
                false
            }
            // UN GESTE DU GRAND EDITEUR passe par gmem, le JSFX le joue, le
            // relachement fait un pas d'annulation qui tient les points.
            42 => {
                if t < 0.4 {
                    return false;
                }
                act("shape_live_b");
                let st = out();
                let before = field(&st, "before").parse::<f64>().unwrap_or(-1.0);
                self.say(
                    (before - 0.1).abs() < 0.02,
                    format!("Canal vivant : le JSFX joue la forme posee ({st})"),
                );
                self.say(
                    field(&st, "live") == "1" && field(&st, "boxed") == "0",
                    format!(
                        "Canal vivant : une ecriture du geste passe par gmem, sans fichier ({st})"
                    ),
                );
                self.keys_step = 43;
                self.ui_at = Some(Instant::now());
                false
            }
            43 => {
                if t < 0.4 {
                    return false;
                }
                act("shape_live_c");
                let st = out();
                let played = field(&st, "played").parse::<f64>().unwrap_or(-1.0);
                self.say(
                    (played - 0.9).abs() < 0.02,
                    format!("Canal vivant : le JSFX joue les points recus par gmem ({st})"),
                );
                self.say(
                    field(&st, "label") == "WorkStation:_edit_shape",
                    format!("Canal vivant : le relachement fait un pas d'annulation ({st})"),
                );
                self.keys_step = 61;
                self.ui_at = Some(Instant::now());
                false
            }
            // Ctrl+Z, un instant apres le relachement (une main ne va pas plus
            // vite).
            61 => {
                if t < 0.4 {
                    return false;
                }
                act("shape_live_u");
                let st = out();
                self.say(
                    field(&st, "after") == "CPC_test:_flat_shape",
                    format!("Canal vivant : aucun pas au milieu du geste ({st})"),
                );
                self.keys_step = 44;
                self.ui_at = Some(Instant::now());
                false
            }
            44 => {
                if t < 0.4 {
                    return false;
                }
                act("shape_live_d");
                let st = out();
                let undone = field(&st, "undone").parse::<f64>().unwrap_or(-1.0);
                self.say(
                    (undone - 0.1).abs() < 0.02,
                    format!("Canal vivant : Ctrl+Z rend la forme d'avant le geste ({st})"),
                );
                act("pad_knob_a");
                let st = out();
                self.say(
                    field(&st, "on") == "1"
                        && field(&st, "pad") == "1"
                        && field(&st, "link") == "1",
                    format!(
                        "Bouton sous le pad : ROLL met RESO sous un axe, son lien est pose ({st})"
                    ),
                );
                self.keys_step = 45;
                self.ui_at = Some(Instant::now());
                false
            }
            // UN BOUTON DE LA SOURCE SOUS LE PAD se tourne : sa base bouge,
            // la valeur suit, Alt+clic le relache.
            45 => {
                if t < 0.3 {
                    return false;
                }
                act("pad_knob_b");
                let st = out();
                self.say(
                    field(&st, "ring") == "1",
                    format!("Bouton sous le pad : l'anneau de sa course se voit ({st})"),
                );
                self.say(
                    field(&st, "base") == "0.800"
                        && field(&st, "held") == "0.800"
                        && field(&st, "link") == "1",
                    format!("Bouton sous le pad : tourne, sa base et celle de son lien ({st})"),
                );
                self.keys_step = 46;
                self.ui_at = Some(Instant::now());
                false
            }
            46 => {
                if t < 0.3 {
                    return false;
                }
                act("pad_knob_c");
                let st = out();
                let live = field(&st, "live").parse::<f64>().unwrap_or(-1.0);
                let want = field(&st, "want").parse::<f64>().unwrap_or(-2.0);
                self.say(
                    field(&st, "base") == "0.800" && field(&st, "held") == "0.800",
                    format!("Bouton sous le pad : le pad bouge, la base tournee tient ({st})"),
                );
                self.say(
                    (live - want).abs() < 0.002 && (want - 0.8).abs() > 0.05,
                    format!("Bouton sous le pad : la valeur suit le pad depuis sa base ({st})"),
                );
                self.say(
                    field(&st, "released") == "1",
                    format!("Bouton sous le pad : Alt+clic le relache ({st})"),
                );
                self.keys_step = 47;
                self.ui_at = Some(Instant::now());
                false
            }
            47 => {
                if t < 0.4 {
                    return false;
                }
                act("pad_knob_d");
                let st = out();
                let kept = field(&st, "kept").parse::<f64>().unwrap_or(-1.0);
                self.say(
                    (kept - 0.8).abs() < 0.002,
                    format!("Bouton sous le pad : relache, le reglage garde sa base ({st})"),
                );
                self.keys_step = ROLL_STEP;
                self.ui_at = Some(Instant::now());
                false
            }
            // ROLL de tout : quatre Fresh, quatre Variations. Chacun
            // s'entend, l'histoire dit ce que REAPER tient, les niveaux ne
            // bougent pas, les Variations gardent le meme depart.
            s if (ROLL_STEP..ROLL_STEP + 2 * ROLLS).contains(&s) => {
                let (k, see) = ((s - ROLL_STEP) / 2, (s - ROLL_STEP) % 2 == 1);
                if t < if see { 0.8 } else { 0.05 } {
                    return false;
                }
                act(if see { "roll_see" } else { "roll_go" });
                let st = out();
                if see {
                    let far = field(&st, "far").parse::<f64>().unwrap_or(1.0);
                    self.say(
                        field(&st, "ok") == "1" && field(&st, "level") == "1",
                        format!("ROLL {k} de tout : il s'entend, Level intact ({st})"),
                    );
                    let n = |f| field(&st, f).parse::<i64>().unwrap_or(-1);
                    self.say(
                        // Un tirage au hasard : quelques liens sans place
                        // (un reglage deja au bord de sa portee sure) ; le
                        // defaut garde ici les rendait tous nuls.
                        n("links") > 0 && n("shapes") == 4 && n("dead") * 5 <= n("links"),
                        format!(
                            "ROLL {k} : quatre formes, des boutons lies, peu de liens nuls ({st})"
                        ),
                    );
                    let home = field(&st, "home");
                    self.say(
                        far < 0.005 && if k < 4 { home == "-1" } else { home == "4" },
                        format!("ROLL {k} : l'histoire dit ce que REAPER tient, son depart ({st})"),
                    );
                }
                let next = s + 1;
                self.keys_step = if next == ROLL_STEP + 2 * ROLLS {
                    48
                } else {
                    next
                };
                self.ui_at = Some(Instant::now());
                false
            }
            // Une piste neuve : ses quatre formes vides et ses sources de
            // note se tirent sur un bouton, ce qu'il faut nait au lacher.
            48 => {
                if t < 0.4 {
                    return false;
                }
                act("idle");
                let st = out();
                let checks = [
                    ("shown", "1", "quatre formes et quatre notes montrees"),
                    ("free", "1", "montrees, elles ne posent rien sur la piste"),
                    (
                        "born",
                        "1",
                        "le point de la forme 3 la fait naitre, allumee, dans sa place",
                    ),
                    ("tile", "1", "le bouton lit la forme 3"),
                    (
                        "click",
                        "1",
                        "un clic sur la forme 2 la fait naitre et la choisit",
                    ),
                    (
                        "head",
                        "1",
                        "le point de la tete de l'editeur lie la forme 2",
                    ),
                    ("note", "1", "VEL tire sur un bouton pose le JSFX Notes"),
                    ("l0", "WorkStation:_link", "le lacher, un pas d'annulation"),
                    (
                        "l1",
                        "WorkStation:_add_shape",
                        "le clic, un pas d'annulation",
                    ),
                    (
                        "l2",
                        "WorkStation:_link",
                        "la source de note, un pas d'annulation",
                    ),
                    ("steps", "4", "quatre gestes, quatre Ctrl+Z"),
                    ("undone", "1", "Ctrl+Z rend la piste nue"),
                ];
                for (k, want, what) in checks {
                    self.say(
                        field(&st, k) == want,
                        format!("Modulateurs : {what} ({k}={})", field(&st, k)),
                    );
                }
                // (mouse : combien des trois points tires a la souris ; les
                // autres, caches par la disposition, par le lacher seul)
                self.say(true, format!("Modulateurs : {st}"));
                self.keys_step = 49;
                self.ui_at = Some(Instant::now());
                false
            }
            // UNE PISTE SANS WORKSTATION le dit, et n'en recoit une que d'un
            // choix (la piste du test part, la WorkStation revient a la
            // sienne).
            49 => {
                if t < 0.4 {
                    return false;
                }
                act("blank");
                let st = out();
                self.say(
                    st.starts_with("blank OK"),
                    format!("Piste sans WorkStation : {st}"),
                );
                for (k, what) in [
                    ("quiet", "40 battements n'ecrivent rien sur la piste"),
                    ("page", "l'etat vide, pas les panneaux"),
                    ("fx", "« Effects » laisse sa marque"),
                    ("panels", "« Effects » montre les panneaux"),
                    ("holds", "le choix tient apres une autre piste"),
                    ("fx_undo", "Ctrl+Z reprend « Effects »"),
                    ("synth", "« Synth » pose la Source"),
                    ("synth_undo", "un seul Ctrl+Z reprend « Synth »"),
                    ("drop", "un effet lache vaut choix"),
                    ("drop_undo", "un seul Ctrl+Z reprend l'effet et le choix"),
                    ("ours", "un de nos effets seul : une WorkStation"),
                    ("state", "un etat seul, meme illisible : une WorkStation"),
                ] {
                    self.say(
                        field(&st, k) == "1",
                        format!("Piste sans WorkStation : {what}"),
                    );
                }
                // L'ampli tire comme une source, la ligne CHORDS.
                act("ampsrc");
                let st = out();
                self.say(st.starts_with("ampsrc OK"), format!("AMP, CHORDS : {st}"));
                act("chordpad");
                let st = out();
                self.say(st.starts_with("chordpad OK"), format!("CHORDS : {st}"));
                act("batch");
                let st = out();
                self.say(st.starts_with("batch OK"), format!("Lots d'effets : {st}"));
                // La barre : la piste suivante, la liste, le verrou.
                act("nav");
                let st = out();
                self.say(
                    st.starts_with("nav OK"),
                    format!("Changer de piste dans la WorkStation : {st}"),
                );
                act("laws");
                let st = out();
                self.say(
                    st.starts_with("laws OK"),
                    format!("La course de nos curseurs est celle de REAPER : {st}"),
                );
                act("kinds");
                let st = out();
                self.say(
                    st.starts_with("kinds OK"),
                    format!("ROLL, ses trois caracteres : {st}"),
                );
                self.keys_step = 4;
                self.ui_at = Some(Instant::now());
                false
            }
            // La photo de la vraie fenetre (snap5.txt : xtask la prend).
            4 => {
                if t < 0.3 {
                    return false;
                }
                act("snap");
                let st = out();
                let pad_ms = field(&st, "pad_ms").parse::<f64>().unwrap_or(99.0);
                // Une image entiere (un changement de structure) tient dans
                // une image d'un ecran a 120 Hz (8,3 ms).
                let full_ms = field(&st, "full_ms").parse::<f64>().unwrap_or(99.0);
                self.say(
                    pad_ms < 4.0 && full_ms < 8.0,
                    format!(
                        "FX Constellation : une image ou seul le pad bouge {pad_ms:.2} ms, une image entiere {full_ms:.2} ms (images entieres pendant la mesure {}, popover {})",
                        field(&st, "pad_fulls"),
                        field(&st, "pop")
                    ),
                );
                // Les ROLL d'avant ont laisse une centaine de liens : presque
                // tout bouge. Une telle image tient dans celle d'un ecran a
                // 60 Hz, avec de la marge (un seul lien : moins de 2 ms).
                let src_ms = field(&st, "src_ms").parse::<f64>().unwrap_or(99.0);
                self.say(
                    field(&st, "moving") == "1" && field(&st, "clock") == "1" && src_ms < 12.0,
                    format!(
                        "FX Constellation : un LFO pose fait tourner les images sans la souris (mobile {}, horloge {}, une image de sources {src_ms:.2} ms : {})",
                        field(&st, "moving"),
                        field(&st, "clock"),
                        field(&st, "src_at")
                    ),
                );
                self.say(
                    field(&st, "carry") == "1",
                    format!(
                        "WorkStation : ReaEQ lache dans la liste arrive au bout ; son de eteint il garde ses reglages suivis, sa punaise le tient, Ctrl le copie ; contourne, rallume, retire puis Ctrl+Z, son Wet revient ({})",
                        field(&st, "carry")
                    ),
                );
                let h = field(&st, "hwnd");
                let _ = fs::write(dir().join("snap5.txt"), format!("{h}\n"));
                self.keys_step = 5;
                self.ui_at = Some(Instant::now());
                false
            }
            // Les popovers du transport : poses sur l'ecran (la barre est trop
            // basse), la souris tenue, le clavier a eux ; photographies.
            5 => {
                if t < 2.5 {
                    return false;
                }
                // CP Transport pose (il ne l'est pas toujours a ce moment) : on
                // le pose, et on attend qu'il prenne sa place.
                use cp_abi::{PLACE_HELD, PLACE_TRANSPORT};
                if crate::places::state(PLACE_TRANSPORT).0 != PLACE_HELD {
                    if !self.tp_posed {
                        let c = r.named_command("_CPSTUDIO_TRANSPORT");
                        if c != 0 {
                            r.main_on_command(c);
                        }
                        self.tp_posed = true;
                        self.ui_at = Some(Instant::now());
                        return false;
                    }
                    if t < 6.0 {
                        return false;
                    }
                }
                act("tpop_open");
                let st = out();
                self.say(
                    field(&st, "open") == "1"
                        && field(&st, "capture") == "1"
                        && field(&st, "shown") == "1",
                    format!(
                        "CP Transport : le menu de la barre s'ouvre en popover sur l'ecran ({st})"
                    ),
                );
                let img = field(&st, "img");
                let _ = fs::write(dir().join("snap6.txt"), format!("{img}\n"));
                self.keys_step = 6;
                self.ui_at = Some(Instant::now());
                false
            }
            6 => {
                if t < 2.5 {
                    return false;
                }
                act("tpop_check");
                let st = out();
                let bpm = field(&st, "bpm").parse::<f64>().unwrap_or(0.0);
                self.say(
                    field(&st, "esc_closed") == "1"
                        && field(&st, "ask") == "1"
                        && field(&st, "focus") == "1"
                        && field(&st, "done") == "1"
                        && (bpm - 133.0).abs() < 0.05,
                    format!(
                        "CP Transport : Echap ferme le menu, le tempo se saisit au clavier ({st})"
                    ),
                );
                if std::mem::take(&mut self.tp_posed) {
                    let c = r.named_command("_CPSTUDIO_TRANSPORT");
                    if c != 0 {
                        r.main_on_command(c);
                    }
                }
                self.keys_step = 7;
                self.ui_at = Some(Instant::now());
                false
            }
            _ => {
                if t < 3.0 {
                    return false;
                }
                act("clean");
                let st = out();
                self.say(
                    st.starts_with("cleaned"),
                    format!("FX Constellation : {st}"),
                );
                true
            }
        }
    }

    /// Le navigateur d'effets sur une piste neuve : le module fait les gestes
    /// (pas « run ») et rend la chaine a chaque etape ; puis l'action native
    /// « View: Show FX browser window » doit fermer et rouvrir NOTRE
    /// fenetre (le chargeur la passe au module).
    fn fxb_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let act = |step: &str| {
            r.ext_set("CP_Studio", "selftest_fxb_step", step, false);
            r.ext_set("CP_Studio", "selftest_fxb", "", false);
            let c = r.named_command("_CPSTUDIO_FXB_SELFTEST");
            if c != 0 {
                r.main_on_command(c);
            }
            c != 0
        };
        let out = || r.ext_get("CP_Studio", "selftest_fxb").unwrap_or_default();
        let field = |st: &str, k: &str| -> String {
            st.split_whitespace()
                .find_map(|w| w.strip_prefix(&format!("{k}=")))
                .unwrap_or("")
                .to_string()
        };
        match self.keys_step {
            0 => {
                let n = r.session_tracks(false).len() as i32;
                let Some(g) = r.insert_track(n, "CPF test") else {
                    self.say(false, "FX Browser : piste de test non creee".into());
                    return true;
                };
                r.select_only_track(&g);
                self.fxb_track = Some(g);
                if !act("run") {
                    self.say(false, "FX Browser : l'action de test n'existe pas".into());
                    return true;
                }
                let st = out();
                let ok = st.starts_with("report") && !st.contains("error=");
                self.say(ok, format!("FX Browser : {st}"));
                if !ok {
                    return true;
                }
                self.say(
                    field(&st, "plugins").parse::<usize>().unwrap_or(0) > 10,
                    "FX Browser : le catalogue lu de REAPER".into(),
                );
                self.say(
                    field(&st, "order1") == "ReaComp|ReaEQ",
                    "FX Browser : un ajout a la fin, un autre en tete".into(),
                );
                self.say(
                    field(&st, "order2") == "ReaEQ|ReaComp",
                    "FX Browser : un effet glisse a la fin de la chaine".into(),
                );
                self.say(
                    field(&st, "bypass") == "1",
                    "FX Browser : contourner un effet".into(),
                );
                self.say(
                    field(&st, "copy") == "ReaEQ|ReaComp|ReaEQ",
                    "FX Browser : Ctrl+glisser copie".into(),
                );
                self.say(
                    field(&st, "dice") == "2" && field(&st, "replaced") == "1",
                    "FX Browser : le de ajoute deux effets, puis en remplace la chaine par un"
                        .into(),
                );
                self.say(
                    field(&st, "core_kept") == "1",
                    format!(
                        "FX Browser : le de garde le coeur (bridge) en remplacant la chaine ({})",
                        field(&st, "core_kept")
                    ),
                );
                self.say(
                    field(&st, "hidden") == "1" && field(&st, "toggled") == "1",
                    format!(
                        "FX Browser : la chaine cache le systeme (bridge cache {}), une rangee touche son vrai effet ({})",
                        field(&st, "hidden"),
                        field(&st, "toggled")
                    ),
                );
                self.say(
                    field(&st, "det_shown") == "1" && field(&st, "det_kept") == "1",
                    format!(
                        "FX Browser : un effet hors de ROLL est marque ({}) et le de le garde ({})",
                        field(&st, "det_shown"),
                        field(&st, "det_kept")
                    ),
                );
                self.say(
                    field(&st, "post") == "2",
                    format!(
                        "FX Browser : la post-insertion suit 2 parametres de ReaEQ ({})",
                        field(&st, "post")
                    ),
                );
                self.say(
                    field(&st, "search") == "1",
                    "FX Browser : la recherche a plusieurs mots".into(),
                );
                self.say(
                    field(&st, "stolen") == "1",
                    "FX Browser : le chargeur prend les actions de REAPER (EXT 2)".into(),
                );
                // La fenetre est ouverte : l'action native doit la fermer.
                r.kbd_main_action(40271);
                self.keys_step = 1;
                self.ui_at = Some(Instant::now());
            }
            1 => {
                if t < 0.8 {
                    return false;
                }
                act("state");
                let st = out();
                self.say(
                    field(&st, "taken") == "1",
                    format!(
                        "FX Browser : « View: Show FX browser window » passe par CP Studio ({st})"
                    ),
                );
                self.say(
                    field(&st, "open") == "0",
                    "FX Browser : et ferme le notre".into(),
                );
                r.kbd_main_action(40271);
                self.keys_step = 2;
                self.ui_at = Some(Instant::now());
            }
            2 => {
                if t < 0.8 {
                    return false;
                }
                act("state");
                let st = out();
                self.say(
                    field(&st, "open") == "1"
                        && field(&st, "shown") == "1"
                        && field(&st, "taken") == "2",
                    format!("FX Browser : une seconde fois, le rouvre ({st})"),
                );
                // Le bouton « Add » de la chaine de REAPER.
                if let Some(g) = self.fxb_track.clone() {
                    r.fx_open(&g, 0, true);
                }
                self.keys_step = 3;
                self.ui_at = Some(Instant::now());
            }
            3 => {
                if t < 0.6 {
                    return false;
                }
                let Some(add) = chain_add_button("CPF test") else {
                    self.say(
                        false,
                        "FX Browser : la fenetre de chaine de REAPER ou son bouton « Add » introuvable".into(),
                    );
                    self.keys_step = 5;
                    return false;
                };
                const BM_CLICK: u32 = 0x00F5;
                cp_sys::win::post_message(add, BM_CLICK, 0, 0);
                self.keys_step = 4;
                self.ui_at = Some(Instant::now());
            }
            4 => {
                if t < 1.0 {
                    return false;
                }
                act("state");
                let st = out();
                let reaper_box = add_fx_boxes();
                self.say(
                    field(&st, "adds") == "1"
                        && field(&st, "open") == "1"
                        && field(&st, "track") == "CPF"
                        && reaper_box.is_empty(),
                    format!(
                        "FX Browser : le bouton « Add » de la chaine de REAPER ouvre le notre, pour sa piste ({st} ; boites de REAPER restees : {:?})",
                        reaper_box
                            .iter()
                            .map(|&b| cp_sys::ui::window_text(b))
                            .collect::<Vec<_>>()
                    ),
                );
                self.keys_step = 5;
            }
            5 => {
                // Rien de REAPER ne reste ouvert (sa config est celle de
                // Cedric).
                const WM_COMMAND: u32 = 0x0111;
                for b in add_fx_boxes() {
                    cp_sys::win::post_message(b, WM_COMMAND, 2, 0);
                }
                if let Some(g) = self.fxb_track.clone() {
                    r.fx_hide_chain(&g);
                }
                act("clean");
                // La fenetre de REAPER ne reste jamais ouverte apres le test
                // (sa config est celle de Cedric).
                if r.toggle_state(40271) == 1 {
                    r.main_on_command(40271);
                }
                if let Some(g) = self.fxb_track.take() {
                    r.delete_track(&g);
                }
                return true;
            }
            _ => return true,
        }
        false
    }

    /// Une case ouverte dans l'editeur ancre, trois gestes, puis Ctrl+Z tape
    /// comme une main : la case revient pas a pas, exactement, et REAPER
    /// n'annule rien (un pas temoin reste le dernier). Un Ctrl+Z de trop ne
    /// fait rien ; Ctrl+Maj+Z et Ctrl+Y refont tout.
    fn edit_undo_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        use cp_sys::ui;
        const WITNESS: &str = "CPS_undo_witness";
        /// (Maj, touche, l'etat attendu apres).
        const KEYS: [(bool, u16, usize); 7] = [
            (false, 0x5A, 2),
            (false, 0x5A, 1),
            (false, 0x5A, 0),
            (false, 0x5A, 0),
            (true, 0x5A, 1),
            (false, 0x59, 2),
            (true, 0x5A, 3),
        ];
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let ask = |step: &str, g: &str| -> String {
            r.ext_set(
                "CP_Studio",
                "selftest_session",
                &format!("undo {step} {g}"),
                false,
            );
            let c = r.named_command("_CPSTUDIO_SESSION_SELFTEST");
            if c != 0 {
                r.main_on_command(c);
            }
            r.ext_get("CP_Studio", "selftest_session")
                .unwrap_or_default()
        };
        let field = |st: &str, k: &str| -> String {
            st.split_whitespace()
                .find_map(|w| w.strip_prefix(&format!("{k}=")))
                .unwrap_or_default()
                .to_string()
        };
        // `key_args` : la piste, la fenetre, les quatre etats.
        let args: Vec<String> = self.key_args.split(' ').map(str::to_string).collect();
        match self.keys_step {
            0 => {
                let n = r.session_tracks(false).len() as i32;
                let Some(g) = r.insert_track(n, "CPS undo") else {
                    self.say(false, "Annuler : piste de test non creee".into());
                    return true;
                };
                r.undo_point(&WITNESS.replace('_', " "));
                let st = ask("open", &g);
                if st != "undo opened" {
                    self.say(false, format!("Annuler : la case ne s'ouvre pas ({st})"));
                    return true;
                }
                self.key_args = g;
                self.keys_step = 1;
            }
            1 => {
                if t < 1.0 {
                    return false;
                }
                let st = ask("edit", &args[0]);
                let states = field(&st, "states");
                let v: Vec<&str> = states.split('|').collect();
                let h: isize = field(&st, "hwnd").parse().unwrap_or(0);
                let ok = v.len() == 4 && v.windows(2).all(|w| w[0] != w[1]);
                self.say(
                    ok && h != 0 && v.iter().all(|s| s.ends_with("v1")),
                    format!("Annuler : trois gestes dans une case ouverte ; {st}"),
                );
                if !ok || h == 0 {
                    ask("close", &args[0]);
                    r.delete_track(&args[0]);
                    return true;
                }
                // Comme apres un clic dans l'editeur.
                ui::set_foreground(Hwnd(h));
                ui::set_focus(Hwnd(h));
                crate::views::set_claim(Hwnd(h));
                self.key_args = format!("{} {h} {states}", args[0]);
                self.keys_step = 10;
            }
            k @ 10..=39 => {
                let (i, part) = ((k - 10) as usize / 3, (k - 10) % 3);
                let Some(&(shift, vk, want)) = KEYS.get(i) else {
                    ask("close", &args[0]);
                    r.delete_track(&args[0]);
                    crate::views::set_claim(Hwnd(0));
                    return true;
                };
                let h = Hwnd(args[1].parse().unwrap_or(0));
                match part {
                    0 if t > 0.1 => {
                        // Tapee : Windows la livre a la fenetre qui a le
                        // focus. REAPER derriere une autre application : la
                        // meme touche, deposee par message.
                        let mut keys = vec![(0x11, true)];
                        if shift {
                            keys.push((0x10, true));
                        }
                        keys.push((vk, true));
                        if !ui::type_keys(&keys) {
                            ui::pretend_mods(true, shift);
                            win::post_message(h, 0x100, vk as usize, 1);
                        }
                    }
                    1 if t > 0.25 => {
                        ui::type_keys(&[(vk, false), (0x10, false), (0x11, false)]);
                        ui::pretend_mods(false, false);
                    }
                    2 if t > 0.3 => {
                        let st = ask("state", &args[0]);
                        let states: Vec<&str> = args[2].split('|').collect();
                        let name = match (shift, vk) {
                            (false, 0x5A) => "Ctrl+Z",
                            (true, _) => "Ctrl+Maj+Z",
                            _ => "Ctrl+Y",
                        };
                        let label = field(&st, "label");
                        self.say(
                            field(&st, "state") == states[want] && label == WITNESS,
                            format!(
                                "Annuler : {name} (touche {}, {}) rend l'etat {want} et REAPER n'annule rien ; {st} (attendu {})",
                                i + 1,
                                if ui::foreground_is_ours() {
                                    "tapee"
                                } else {
                                    "deposee, REAPER derriere"
                                },
                                states[want]
                            ),
                        );
                    }
                    _ => return false,
                }
                self.keys_step = k + 1;
            }
            _ => return true,
        }
        self.ui_at = Some(Instant::now());
        false
    }

    /// Le panneau de l'editeur, de bout en bout. Une case d'un ancien projet,
    /// ouverte et reecrite, reste la meme ; elle joue, et FEEL (la chance de
    /// tout le clip a zero) tarit ce que la lane envoie a la piste ;
    /// l'annulation le fait revenir. Puis le cadenas, un item audio, une case
    /// audio ecrite dans l'arrangement.
    fn edit_panel_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let ask = |step: &str, g: &str| -> String {
            let what = format!("panel {step} {g}");
            r.ext_set("CP_Studio", "selftest_session", &what, false);
            let c = r.named_command("_CPSTUDIO_SESSION_SELFTEST");
            if c != 0 {
                r.main_on_command(c);
            }
            r.ext_get("CP_Studio", "selftest_session")
                .unwrap_or_default()
        };
        let has = |st: &str, k: &str| st.split_whitespace().any(|w| w == k);
        let sent = |g: &str| -> i64 {
            ask("count", g)
                .split_whitespace()
                .find_map(|w| w.strip_prefix("sent="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(-1)
        };
        // `key_args` : la piste, le dernier compte.
        let args: Vec<String> = self.key_args.split(' ').map(str::to_string).collect();
        let g = args[0].clone();
        let was: i64 = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        // Chaque etape attend que la lane ait eu le temps de jouer (huit
        // coups par mesure).
        let wait = [0.0, 1.5, 1.5, 0.6, 1.5, 1.5, 0.0];
        if t < wait.get(self.keys_step as usize).copied().unwrap_or(0.0) {
            return false;
        }
        match self.keys_step {
            0 => {
                let n = r.session_tracks(false).len() as i32;
                let Some(g) = r.insert_track(n, "CPS panel") else {
                    self.say(false, "Panneau : piste de test non creee".into());
                    return true;
                };
                let st = ask("open", &g);
                self.say(
                    has(&st, "old=1") && has(&st, "still=1") && has(&st, "info=1"),
                    format!("Panneau : une case d'un ancien projet, ouverte et reecrite, reste la meme ; {st}"),
                );
                self.key_args = g;
            }
            1 => self.key_args = format!("{g} {}", sent(&g)),
            2 => {
                let n = sent(&g);
                self.say(
                    n > was + 4,
                    format!("Panneau : la case joue (notes envoyees {was} puis {n})"),
                );
                let st = ask("feel", &g);
                self.say(
                    has(&st, "feel=0"),
                    format!("Panneau : FEEL s'ecrit dans la case ; {st}"),
                );
            }
            // Ce qui etait deja date finit.
            3 => self.key_args = format!("{g} {}", sent(&g)),
            4 => {
                let n = sent(&g);
                self.say(
                    n == was,
                    format!(
                        "Panneau : la chance a zero, la lane n'envoie plus rien ({was} puis {n})"
                    ),
                );
                let st = ask("undo", &g);
                self.say(
                    has(&st, "feel=100") && has(&st, "seen=100"),
                    format!("Panneau : l'annulation rend FEEL, dans la case et dans la vue ; {st}"),
                );
                self.key_args = format!("{g} {n}");
            }
            5 => {
                let n = sent(&g);
                self.say(
                    n > was + 4,
                    format!("Panneau : annule, la case se rentend ({was} puis {n})"),
                );
                let st = ask("lock", &g);
                self.say(
                    has(&st, "locked=1") && has(&st, "freed=1"),
                    format!("Panneau : le cadenas garde le clip ouvert ; {st}"),
                );
                let wav = r
                    .ext_get("CP_Studio", "selftest_session_wav")
                    .unwrap_or_default();
                let st = match r.insert_audio_item(&g, &wav, 10.0) {
                    Some(item) => {
                        // L'annulation revient a ce point, item compris.
                        r.undo_point("CPS panel item");
                        ask("item", &format!("{g} {item}"))
                    }
                    None => "pas d'item".into(),
                };
                self.say(
                    ["reverse=1", "rate=1", "pan=1", "back=1"]
                        .iter()
                        .all(|k| has(&st, k)),
                    format!("Panneau : un item audio a l'envers, etire (sa longueur suit), a droite, puis annule ; {st}"),
                );
            }
            6 => {
                let wav = r
                    .ext_get("CP_Studio", "selftest_session_wav")
                    .unwrap_or_default();
                let st = ask("arr", &format!("{g} {wav}"));
                if has(&st, "arr=wait") && t < 5.0 {
                    return false;
                }
                self.say(
                    has(&st, "arr=1"),
                    format!("Panneau : une case audio ecrite dans l'arrangement garde sens, volume, pan, hauteur et fondus ; {st}"),
                );
                ask("close", &g);
                r.delete_track(&g);
                return true;
            }
            _ => return true,
        }
        self.keys_step += 1;
        self.ui_at = Some(Instant::now());
        false
    }

    /// La Session de bout en bout : deux pistes neuves (ReaSynth ; rien),
    /// l'action de test du module y pose un clip MIDI et une case audio et
    /// les lance ; deux secondes plus tard, ce qui a sonne dans chaque piste.
    fn session_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let act = |name: &str| {
            let c = r.named_command(name);
            if c != 0 {
                r.main_on_command(c);
            }
            c != 0
        };
        match self.keys_step {
            0 => {
                // Un son connu : 1 s de La 440 en stereo.
                let sr = 48000u32;
                let x: Vec<f32> = (0..sr as usize * 2)
                    .map(|i| {
                        ((i / 2) as f64 * 440.0 * std::f64::consts::TAU / sr as f64).sin() as f32
                            * 0.4
                    })
                    .collect();
                let path = dir().join("session_a440.wav");
                let _ = fs::write(&path, wav(&x, 2, sr, false));
                r.ext_set(
                    "CP_Studio",
                    "selftest_session_wav",
                    &path.to_string_lossy(),
                    false,
                );
                r.ext_set("CP_Studio", "selftest_session", "", false);
                let n = r.session_tracks(false).len() as i32;
                let synth = r.insert_track(n, "CPS test synth");
                let audio = r.insert_track(n + 1, "CPS test audio");
                let (Some(s), Some(_)) = (synth, audio) else {
                    self.say(false, "Session : pistes de test non creees".into());
                    return true;
                };
                if r.track_fx_add(&s, "ReaSynth").is_none() {
                    self.say(false, "Session : ReaSynth introuvable".into());
                }
                if !act("_CPSTUDIO_SESSION_SELFTEST") {
                    self.say(false, "Session : l'action de test n'existe pas".into());
                    return true;
                }
                self.keys_step = 1;
                self.ui_at = Some(Instant::now());
            }
            1 => {
                if t < 2.5 {
                    return false;
                }
                act("_CPSTUDIO_SESSION_SELFTEST");
                self.keys_step = 2;
                self.ui_at = Some(Instant::now());
            }
            2 => {
                let st = r
                    .ext_get("CP_Studio", "selftest_session")
                    .unwrap_or_default();
                if !st.starts_with("report") {
                    if t > 5.0 {
                        self.say(false, format!("Session : pas de rapport ({st})"));
                        return true;
                    }
                    return false;
                }
                let field = |k: &str| -> f64 {
                    st.split_whitespace()
                        .find_map(|w| w.strip_prefix(&format!("{k}=")))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(-1.0)
                };
                self.say(
                    field("lanes") == 1.0 && field("lane_state") == 2.0 && field("midi_sent") > 4.0,
                    format!("Session : le clip MIDI joue par sa lane, ses notes envoyees a la piste ; {st}"),
                );
                self.say(
                    field("synth_peak") > 0.001,
                    format!(
                        "Session : ReaSynth sonne sous la lane (crete {:.3})",
                        field("synth_peak")
                    ),
                );
                self.say(
                    field("audio_peak") > 0.05,
                    format!(
                        "Session : la case audio sonne dans sa piste (crete {:.3})",
                        field("audio_peak")
                    ),
                );
                self.say(
                    field("stopped") == 1.0,
                    "Session : tout arrete a la fin (Panic)".to_string(),
                );
                // Arrange Rec : le transport joue 3 s avec la case du synthe.
                act("_CPSTUDIO_SESSION_SELFTEST");
                self.keys_step = 3;
                self.ui_at = Some(Instant::now());
            }
            3 => {
                if t < 3.0 {
                    return false;
                }
                act("_CPSTUDIO_SESSION_SELFTEST");
                self.keys_step = 4;
                self.ui_at = Some(Instant::now());
            }
            4 => {
                if t < 1.0 {
                    return false;
                }
                act("_CPSTUDIO_SESSION_SELFTEST");
                let st = r
                    .ext_get("CP_Studio", "selftest_session")
                    .unwrap_or_default();
                let field = |k: &str| -> i64 {
                    st.split_whitespace()
                        .find_map(|w| w.strip_prefix(&format!("{k}=")))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(-1)
                };
                // 3 s a 120 BPM ou plus : au moins une passe d'une mesure,
                // ses huit notes.
                self.say(
                    field("items") >= 1 && field("notes") >= 8,
                    format!("Session : Arrange Rec ecrit ce qui a joue dans l'arrangement ; {st}"),
                );
                self.say(
                    field("scene") == 1,
                    "Session : une scene supprimee revient entiere par Ctrl+Z".to_string(),
                );
                // L'arrangement sous une colonne qui joue : une piste a item
                // (mode normal), une autre deja en lanes fixes (deux lanes,
                // la premiere seule joue). Le module les prend comme a un
                // lancement : lanes fixes, aucune ne joue.
                let wav = r
                    .ext_get("CP_Studio", "selftest_session_wav")
                    .unwrap_or_default();
                let n = r.session_tracks(false).len() as i32;
                let Some(h) = r.insert_track(n, "CPS hush") else {
                    return true;
                };
                if r.insert_audio_item(&h, &wav, 0.0).is_none() {
                    return true;
                }
                // Un item par lane (REAPER retire une lane vide).
                let h2 = r.insert_track(n + 1, "CPS hush lanes").unwrap_or_default();
                r.set_track_value(&h2, "I_FREEMODE", 2.0);
                r.set_track_value(&h2, "I_NUMFIXEDLANES", 2.0);
                for k in 0..2 {
                    if let Some(it) = r.insert_audio_item(&h2, &wav, 0.0) {
                        r.set_item_value(&it, "I_FIXEDLANE", k as f64);
                    }
                }
                r.set_track_value(&h2, "C_LANEPLAYS:0", 1.0);
                r.set_track_value(&h2, "C_LANEPLAYS:1", 0.0);
                let lanes = |g: &str| -> String {
                    let n = r.track_value(g, "I_NUMFIXEDLANES").unwrap_or(1.0).max(1.0) as usize;
                    let plays: Vec<String> = (0..n)
                        .map(|k| {
                            (r.track_value(g, &format!("C_LANEPLAYS:{k}")).unwrap_or(0.0) as i32)
                                .to_string()
                        })
                        .collect();
                    format!(
                        "{}/{}",
                        r.track_value(g, "I_FREEMODE").unwrap_or(-1.0),
                        plays.join(",")
                    )
                };
                let before2 = lanes(&h2);
                r.ext_set(
                    "CP_Studio",
                    "selftest_session",
                    &format!("hush {h} {h2}"),
                    false,
                );
                act("_CPSTUDIO_SESSION_SELFTEST");
                let st = r
                    .ext_get("CP_Studio", "selftest_session")
                    .unwrap_or_default();
                let w: Vec<&str> = st.split_whitespace().collect();
                let silent = |x: &str| {
                    x.strip_prefix("2/")
                        .is_some_and(|p| p.split(',').all(|v| v == "0"))
                };
                self.say(
                    w.len() == 3 && w[0] == "hushed" && silent(w[1]) && silent(w[2]),
                    format!(
                        "Session : une colonne qui part tait l'arrangement de sa piste (lanes fixes, aucune ne joue) ; {st} (la piste deja en lanes : {before2} avant)"
                    ),
                );
                r.set_edit_cursor(0.0);
                r.main_on_command(1007);
                self.hush = Some(h);
                self.hush2 = Some((h2, before2));
                self.keys_step = 5;
                self.ui_at = Some(Instant::now());
            }
            5 => {
                if t < 0.8 {
                    return false;
                }
                let Some(h) = self.hush.clone() else {
                    return true;
                };
                let muted = r.track_peak(&h);
                // Back to Arrangement : rien ne joue dans la Session, les
                // pistes sont rendues telles qu'elles etaient.
                r.ext_set("CP_Studio", "selftest_session", "give", false);
                act("_CPSTUDIO_SESSION_SELFTEST");
                let st = r
                    .ext_get("CP_Studio", "selftest_session")
                    .unwrap_or_default();
                let w: Vec<&str> = st.split_whitespace().collect();
                let before2 = self.hush2.as_ref().map(|x| x.1.clone()).unwrap_or_default();
                // Rendues : toutes les pistes tenues, dans l'ordre ou elles
                // l'ont ete (les colonnes lancees plus tot dans l'auto-test
                // aussi, depuis que lancer une colonne tait sa piste) ; les
                // deux d'ici en dernier : « CPS hush » (normale) puis « CPS
                // hush lanes » (ses lanes d'avant).
                let n = w.len();
                self.say(
                    // (`left` : les pistes encore tenues, celle d'une colonne
                    // qui joue jusqu'a sa frontiere.)
                    n >= 4
                        && w[1] == "left=0"
                        && w[2..n - 1].iter().all(|x| x.starts_with("0/"))
                        && w[n - 1] == before2,
                    format!(
                        "Session : Back to Arrangement rend chaque piste telle qu'elle etait ; {st} (attendu : 0/.. puis {before2})"
                    ),
                );
                self.hush_peak = muted;
                self.keys_step = 6;
                self.ui_at = Some(Instant::now());
            }
            6 => {
                if t < 0.5 {
                    return false;
                }
                let Some(h) = self.hush.take() else {
                    return true;
                };
                let open = r.track_peak(&h);
                r.main_on_command(1016);
                // Le son (il demande la carte son) : au journal.
                self.say(
                    true,
                    format!(
                        "Session (mesure) : l'arrangement tu -> crete {:.3} ; rendu -> crete {:.3}",
                        self.hush_peak, open
                    ),
                );
                // Le sidechain : une source qui sonne, la piste qui ecoute, une
                // autre. Le module branche, on joue une seconde, il mesure,
                // retire, annule.
                let wav = r
                    .ext_get("CP_Studio", "selftest_session_wav")
                    .unwrap_or_default();
                let n = r.session_tracks(false).len() as i32;
                let made: Vec<String> = ["CPS key kick", "CPS key bass", "CPS key pad"]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, name)| r.insert_track(n + i as i32, name))
                    .collect();
                if made.len() != 3 || r.insert_audio_item(&made[0], &wav, 0.0).is_none() {
                    self.say(false, "Session : pistes du sidechain non creees".into());
                    return true;
                }
                let args = made.join(" ");
                r.ext_set(
                    "CP_Studio",
                    "selftest_session",
                    &format!("key a {args}"),
                    false,
                );
                act("_CPSTUDIO_SESSION_SELFTEST");
                let st = r
                    .ext_get("CP_Studio", "selftest_session")
                    .unwrap_or_default();
                let ok = |k: &str| st.split_whitespace().any(|w| w == format!("{k}=1"));
                self.say(
                    ok("wired") && ok("shown") && ok("round"),
                    format!(
                        "Session : un cable sur une case vide pose un Compressor qui ecoute (envoi 1/2 vers 3/4 sans MIDI, broches, canaux, rien de plus vers le dossier, cle posee, panneau ouvert) ; {st}"
                    ),
                );
                self.say(
                    ok("second"),
                    "Session : une deuxieme source arrive sur sa paire a elle (5/6)".to_string(),
                );
                self.say(
                    ok("comp") && ok("follow"),
                    "Session : ReaComp prend la paire, un reglage de ReaEQ suit la source"
                        .to_string(),
                );
                r.set_edit_cursor(0.0);
                r.main_on_command(1007);
                self.key_args = args;
                self.keys_step = 7;
                self.ui_at = Some(Instant::now());
            }
            7 => {
                // La source dure une seconde : on mesure pendant.
                if t < 0.6 {
                    return false;
                }
                r.ext_set(
                    "CP_Studio",
                    "selftest_session",
                    &format!("key b {}", self.key_args),
                    false,
                );
                act("_CPSTUDIO_SESSION_SELFTEST");
                r.main_on_command(1016);
                let st = r
                    .ext_get("CP_Studio", "selftest_session")
                    .unwrap_or_default();
                let ok = |k: &str| st.split_whitespace().any(|w| w == format!("{k}=1"));
                self.say(
                    ok("ear"),
                    "Session : l'oreille fait entendre la source, fermer le panneau la coupe ; le sens se retourne"
                        .to_string(),
                );
                self.say(
                    ok("gone") && ok("back"),
                    format!(
                        "Session : ne plus ecouter retire la cle et son envoi, un seul Ctrl+Z rend tout ; {st}"
                    ),
                );
                self.say(
                    ok("kept") && ok("freed") && ok("cut"),
                    "Session : un envoi part avec le dernier effet qui l'ecoutait, et l'inverse"
                        .to_string(),
                );
                self.say(
                    ok("knob"),
                    "Session : un bouton d'un mini-appareil tourne en un seul pas".to_string(),
                );
                // Le son : il demande la carte son (rien n'arrive sans elle).
                self.say(
                    ok("hears") || ok("mute"),
                    "Session : la source pousse notre effet et le reglage du tiers qui la suit"
                        .to_string(),
                );
                self.keys_step = 8;
                self.ui_at = Some(Instant::now());
            }
            // La fenetre d'un effet maison : ouverte, tournee, fermee (elle
            // s'ouvre et se ferme au battement : un pas de temps entre deux).
            s @ 8..=10 => {
                if t < 0.5 {
                    return false;
                }
                let step = ["a", "b", "c"][s as usize - 8];
                r.ext_set(
                    "CP_Studio",
                    "selftest_session",
                    &format!("win {step} {}", self.key_args),
                    false,
                );
                act("_CPSTUDIO_SESSION_SELFTEST");
                let st = r
                    .ext_get("CP_Studio", "selftest_session")
                    .unwrap_or_default();
                let ok = |k: &str| st.split_whitespace().any(|w| w == format!("{k}=1"));
                match s {
                    8 => {
                        self.say(
                            ok("theirs"),
                            format!("Session : un clic sur un effet tiers ouvre la fenetre de REAPER ; {st}"),
                        );
                        self.say(
                            ok("master"),
                            "Session : le master se regle, et se cache".to_string(),
                        );
                        self.say(
                            ok("color"),
                            "Session : une piste et une scene se colorent, un seul Ctrl+Z"
                                .to_string(),
                        );
                    }
                    9 => self.say(
                        ok("open") && ok("knob"),
                        format!("Session : un clic sur un des notres ouvre sa fenetre, un bouton s'y tourne en un pas ; {st}"),
                    ),
                    _ => self.say(
                        ok("closed"),
                        "Session : un second clic ferme la fenetre".to_string(),
                    ),
                }
                self.keys_step = s + 1;
                self.ui_at = Some(Instant::now());
            }
            // Le decompte d'une prise, puis Space : (l'etape, ce qu'on
            // attend avant elle, ce qu'elle prouve).
            s @ 11..=17 => {
                const STEPS: [(&str, f64, &str); 7] = [
                    ("warm", 0.3, "les sons du decompte se preparent"),
                    (
                        "go",
                        0.8,
                        "In 1 : la prise attend une mesure, pas sa longueur",
                    ),
                    ("hear", 1.0, "le decompte s'entend sur son port"),
                    ("done", 6.0, "la prise finit seule apres Rec mesures"),
                    ("stop", 0.6, "Space sur la case editee : elle joue"),
                    ("again", 0.6, "Space ailleurs : la derniere lancee s'arrete"),
                    ("end", 0.6, "Space encore : elle revient, sans le transport"),
                ];
                let (step, wait, what) = STEPS[s as usize - 11];
                if t < wait {
                    return false;
                }
                r.ext_set(
                    "CP_Studio",
                    "selftest_session",
                    &format!("take {step}"),
                    false,
                );
                act("_CPSTUDIO_SESSION_SELFTEST");
                let st = r
                    .ext_get("CP_Studio", "selftest_session")
                    .unwrap_or_default();
                let ok = |k: &str| st.split_whitespace().any(|w| w == format!("{k}=1"));
                self.say(ok("ok"), format!("Session : {what} ; {st}"));
                if step == "hear" {
                    self.say(
                        ok("master"),
                        "Session : le clic du decompte ne passe pas par le master".to_string(),
                    );
                }
                if s == 17 {
                    return true;
                }
                self.keys_step = s + 1;
                self.ui_at = Some(Instant::now());
            }
            _ => return true,
        }
        false
    }

    /// La poignee des dockers, mesuree. 1) Un appui envoye par message a la
    /// poignee native de 6 px (en bas du docker du navigateur), un
    /// deplacement, un lacher : qui tient la souris, quelles fenetres
    /// paraissent, ou finit la vue. 2) L'API : la vue envoyee dans un autre
    /// docker (Dock_UpdateDockID, retiree puis rajoutee), puis ramenee.
    /// Rien n'echoue : ce sont des mesures, au journal.
    fn grip_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        use cp_sys::ui;
        const WM_MOUSEMOVE: u32 = 0x0200;
        const WM_LBUTTONDOWN: u32 = 0x0201;
        const WM_LBUTTONUP: u32 = 0x0202;
        const MK_LBUTTON: usize = 1;
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let lp = |x: i32, y: i32| ((y as u16 as isize) << 16) | (x as u16 as isize);
        let Some(h) = crate::first_view() else {
            self.say(true, "poignee : pas de navigateur, rien a mesurer".into());
            return true;
        };
        match self.keys_step {
            0 => {
                let Some(d0) = r.dock_of(h) else {
                    self.say(true, "poignee : navigateur flottant, rien a mesurer".into());
                    return true;
                };
                let mut host = ui::parent(h);
                let (hr, vr) = (ui::window_rect(host), ui::window_rect(h));
                let (sx, sy) = ((hr.left + hr.right) / 2, hr.bottom - 3);
                // Les enfants de la boite : la poignee est-elle une fenetre ?
                for c in ui::children(host) {
                    let cr = ui::window_rect(c);
                    let under = sx >= cr.left && sx < cr.right && sy >= cr.top && sy < cr.bottom;
                    crate::log(
                        cp_abi::LOG_INFO,
                        &format!(
                            "selftest : poignee : enfant {} « {} » {}x{} en {},{}{}",
                            ui::class_name(c),
                            ui::window_text(c),
                            cr.right - cr.left,
                            cr.bottom - cr.top,
                            cr.left - hr.left,
                            cr.top - hr.top,
                            if under { " (sous la poignee)" } else { "" }
                        ),
                    );
                    if under && c != h {
                        host = c;
                    }
                }
                let (cx, cy) = ui::screen_to_client(host, sx, sy);
                self.grip = Some((d0, host.0, ui::process_windows().len()));
                crate::log(
                    cp_abi::LOG_INFO,
                    &format!(
                        "selftest : poignee : docker {d0} (place {}), boite {} {}x{}, vue en bas a {} px du bord ; appui a ({cx},{cy}) dans la boite",
                        r.dock_position(d0),
                        ui::class_name(host),
                        hr.right - hr.left,
                        hr.bottom - hr.top,
                        hr.bottom - vr.bottom
                    ),
                );
                cp_sys::win::post_message(host, WM_LBUTTONDOWN, MK_LBUTTON, lp(cx, cy));
                self.keys_step = 1;
                self.ui_at = Some(Instant::now());
            }
            1 if t > 0.2 => {
                let cap = ui::capture_window();
                let (d0, host, _) = self.grip.unwrap_or((0, 0, 0));
                let to = if cap.0 != 0 {
                    cap
                } else {
                    cp_sys::win::Hwnd(host)
                };
                // Vers le milieu de la fenetre principale.
                let m = ui::window_rect(r.main_hwnd());
                let (tx, ty) = ((m.left + m.right) / 2, (m.top + m.bottom) / 2);
                let (cx, cy) = ui::screen_to_client(to, tx, ty);
                crate::log(
                    cp_abi::LOG_INFO,
                    &format!(
                        "selftest : poignee : apres l'appui, la souris est tenue par {} ({}), docker {d0}",
                        if cap.0 == 0 {
                            "personne".to_string()
                        } else {
                            ui::class_name(cap)
                        },
                        if cap.0 == host {
                            "la boite du docker"
                        } else if cap.0 == 0 {
                            "-"
                        } else {
                            "une autre fenetre"
                        }
                    ),
                );
                for k in 1..=4 {
                    let f = k as f32 / 4.0;
                    let (mx, my) = ((cx as f32 * f) as i32, (cy as f32 * f) as i32);
                    cp_sys::win::post_message(to, WM_MOUSEMOVE, MK_LBUTTON, lp(mx, my));
                }
                self.grip_to = Some((to.0, cx, cy));
                self.keys_step = 2;
                self.ui_at = Some(Instant::now());
            }
            2 if t > 0.3 => {
                let (_, _, n0) = self.grip.unwrap_or((0, 0, 0));
                let n1 = ui::process_windows().len();
                let (to, cx, cy) = self.grip_to.unwrap_or((0, 0, 0));
                crate::log(
                    cp_abi::LOG_INFO,
                    &format!(
                        "selftest : poignee : pendant le glisser, {} fenetre(s) de plus ; souris tenue : {}",
                        n1 as i64 - n0 as i64,
                        ui::class_name(ui::capture_window())
                    ),
                );
                cp_sys::win::post_message(cp_sys::win::Hwnd(to), WM_LBUTTONUP, 0, lp(cx, cy));
                self.keys_step = 3;
                self.ui_at = Some(Instant::now());
            }
            3 if t > 0.6 => {
                let (d0, _, _) = self.grip.unwrap_or((0, 0, 0));
                let d1 = r.dock_of(h);
                if ui::capture_window().0 != 0 {
                    ui::release_capture();
                }
                self.say(
                    true,
                    format!(
                        "poignee native par message : docker {d0} -> {} ; souris rendue : {}",
                        d1.map_or("flottante".to_string(), |d| d.to_string()),
                        ui::capture_window().0 == 0
                    ),
                );
                // L'API : un autre docker, puis le retour.
                let cur = d1.unwrap_or(d0);
                let d2 = (cur + 1) % 16;
                r.dock_set_target("cp_studio_browser", d2);
                r.dock_remove(h);
                r.dock_add(h, "CP Browser", "cp_studio_browser");
                r.dock_activate(h);
                self.grip_api = Some((cur, d2));
                self.keys_step = 4;
                self.ui_at = Some(Instant::now());
            }
            4 if t > 0.4 => {
                let (cur, d2) = self.grip_api.unwrap_or((0, 1));
                let now = r.dock_of(h);
                self.say(
                    now == Some(d2),
                    format!(
                        "poignee par l'API : docker {cur} -> {} (attendu {d2}, place {})",
                        now.map_or("flottante".to_string(), |d| d.to_string()),
                        r.dock_position(d2)
                    ),
                );
                // Le retour au docker du depart : l'auto-test tourne sur la
                // configuration de Cedric (reaper.ini), il la rend telle
                // quelle.
                let (d0, _, _) = self.grip.unwrap_or((cur, 0, 0));
                r.dock_set_target("cp_studio_browser", d0);
                r.dock_remove(h);
                r.dock_add(h, "CP Browser", "cp_studio_browser");
                r.dock_activate(h);
                self.keys_step = 5;
                self.ui_at = Some(Instant::now());
            }
            5 if t > 0.4 => {
                let (d0, _, _) = self.grip.unwrap_or((0, 0, 0));
                let now = r.dock_of(h);
                self.say(
                    now == Some(d0),
                    format!(
                        "et revient a son docker de depart : {}",
                        now.map_or("flottante".to_string(), |d| d.to_string())
                    ),
                );
                self.keys_step = 6;
                self.ui_at = Some(Instant::now());
            }
            // Nos onglets : montres (seul dans son docker, REAPER cache ses
            // onglets) ; l'onglet appuye puis tire, le glisser est a nous
            // (docking.rs : zones de depot, puis l'API de REAPER).
            6 if t > 0.8 => {
                let st = r
                    .ext_get("CP_Studio", "selftest_handle")
                    .unwrap_or_default();
                self.say(
                    st.contains("browser=1") && st.contains("grip=1"),
                    format!("poignee du navigateur montree dans son docker ({st})"),
                );
                // La petite poignee de REAPER : cachee sous la vue, qui
                // s'etend sur sa place (cp_module/src/grip.rs).
                let vr = ui::window_rect(h);
                let hidden = ui::children(ui::parent(h)).into_iter().find(|&c| {
                    let g = ui::window_rect(c);
                    c != h
                        && ui::class_name(c) == "WDLTabCtrl"
                        && (1..=10).contains(&(g.bottom - g.top).min(g.right - g.left))
                });
                self.say(
                    hidden.is_some_and(|g| {
                        let gr = ui::window_rect(g);
                        !ui::is_visible(g)
                            && vr.left <= gr.left
                            && vr.top <= gr.top
                            && vr.right >= gr.right
                            && vr.bottom >= gr.bottom
                    }),
                    "la petite poignee de REAPER cachee sous la vue".to_string(),
                );
                r.ext_set("CP_Studio", "selftest_drag", "", false);
                // L'onglet : en bas a gauche de la vue (en bas a droite dans
                // un docker de droite), 20 px de haut a 96 DPI.
                let s = cp_sys::ui::dpi(h) as f32 / 96.0;
                let cr = ui::client_rect(h);
                let right = r.dock_of(h).map(|d| r.dock_position(d)) == Some(3);
                let x = if right {
                    cr.right - cr.left - (16.0 * s) as i32
                } else {
                    (16.0 * s) as i32
                };
                let y = cr.bottom - cr.top - (10.0 * s) as i32;
                cp_sys::win::post_message(h, WM_LBUTTONDOWN, MK_LBUTTON, lp(x, y));
                cp_sys::win::post_message(h, WM_MOUSEMOVE, MK_LBUTTON, lp(x + 30, y - 20));
                self.keys_step = 7;
                self.ui_at = Some(Instant::now());
            }
            7 if t > 0.4 => {
                let cap = ui::capture_window();
                let (d0, _, _) = self.grip.unwrap_or((0, 0, 0));
                let st = r.ext_get("CP_Studio", "selftest_drag").unwrap_or_default();
                self.say(
                    cap == h && st.starts_with("zones="),
                    format!(
                        "l'onglet tire : le glisser est a nous (souris tenue par {}, {st})",
                        if cap.0 == 0 {
                            "personne".to_string()
                        } else {
                            ui::class_name(cap)
                        }
                    ),
                );
                // Le lacher sur la zone d'un autre bord : en bas, ou a
                // droite si la vue est deja en bas.
                let p0 = r.dock_position(d0);
                let want = if p0 == 0 { 3 } else { 0 };
                let main = r.main_hwnd();
                let mc = ui::client_rect(main);
                let (w, hh) = (mc.right - mc.left, mc.bottom - mc.top);
                let s = cp_sys::ui::dpi(main) as f32 / 96.0;
                let m = (24.0 * s) as i32;
                let (zx, zy) = if want == 0 {
                    (w / 2, hh - m)
                } else {
                    (w - m, hh / 2)
                };
                let (sx, sy) = ui::client_to_screen(main, zx, zy);
                let (vx, vy) = ui::screen_to_client(h, sx, sy);
                cp_sys::win::post_message(h, WM_MOUSEMOVE, MK_LBUTTON, lp(vx, vy));
                cp_sys::win::post_message(h, WM_LBUTTONUP, 0, lp(vx, vy));
                self.grip_api = Some((d0, want));
                self.keys_step = 8;
                self.ui_at = Some(Instant::now());
            }
            8 if t > 0.8 => {
                let (d0, _, _) = self.grip.unwrap_or((0, 0, 0));
                let want = self.grip_api.map_or(0, |g| g.1);
                let moved = r.dock_of(h);
                self.say(
                    moved.is_some_and(|d| d != d0 && r.dock_position(d) == want)
                        && ui::capture_window().0 == 0,
                    format!(
                        "lache sur une zone : la vue change de docker ({d0} -> {}, place {want} attendue), souris rendue",
                        moved.map_or("flottante".to_string(), |d| format!(
                            "{d}, place {}",
                            r.dock_position(d)
                        ))
                    ),
                );
                let mut now = moved;
                if now != Some(d0) {
                    // Rendre a Cedric son docker, quoi qu'il arrive.
                    r.dock_set_target("cp_studio_browser", d0);
                    r.dock_remove(h);
                    r.dock_add(h, "CP Browser", "cp_studio_browser");
                    r.dock_activate(h);
                    now = r.dock_of(h);
                }
                self.say(
                    now == Some(d0),
                    format!(
                        "et revient a son docker de depart : {}",
                        now.map_or("flottante".to_string(), |d| d.to_string())
                    ),
                );
                return true;
            }
            _ => {}
        }
        false
    }

    /// Guitar Tab de bout en bout : un riff de huit noires (dents de scie a
    /// 112 BPM, les hauteurs connues), pose dans le projet, transcrit par
    /// l'action ; on lit ce que le module a ecrit (ExtState) et le fichier.
    fn gtab_tick(&mut self, r: &cp_sys::reaper::Reaper) -> bool {
        const RIFF: [i32; 8] = [45, 52, 57, 52, 45, 52, 57, 60];
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        match self.keys_step {
            0 => {
                let sr = 44100u32;
                let beat = 60.0 / 112.0;
                let n = (beat * RIFF.len() as f64 * sr as f64) as usize + sr as usize / 2;
                let mut x = vec![0f32; n];
                for (k, &p) in RIFF.iter().enumerate() {
                    let f = 440.0 * 2f64.powf((p - 69) as f64 / 12.0);
                    let a = (k as f64 * beat * sr as f64) as usize;
                    let len = (beat * 0.95 * sr as f64) as usize;
                    for i in 0..len {
                        let ph = (i as f64 * f / sr as f64).fract();
                        let env = (-(i as f64) / sr as f64 * 3.0).exp();
                        x[a + i] += ((2.0 * ph - 1.0) * 0.35 * env) as f32;
                    }
                }
                let path = dir().join("riff.wav");
                let _ = fs::write(&path, wav(&x, 1, sr, false));
                r.ext_set("CP_Studio", "selftest_gtab", "", false);
                r.ext_set("CP_Studio", "selftest_pages", "", false);
                r.ext_set("CP_Studio", "selftest_editor", "", false);
                // Le riff seul choisi : InsertMedia AJOUTE a la selection.
                let unsel = r.command_text(40289);
                if !(unsel.to_lowercase().contains("unselect")
                    && unsel.to_lowercase().contains("all items"))
                {
                    self.say(
                        false,
                        format!("40289 n'est pas « unselect all items » : {unsel:?}"),
                    );
                    return true;
                }
                r.main_on_command(40289);
                let p = path.to_string_lossy().into_owned();
                match r.insert_media(&p, None) {
                    Ok(()) => {
                        let c = r.named_command("_CPSTUDIO_GUITARTAB");
                        if c == 0 {
                            self.say(false, "l'action Guitar Tab n'existe pas".into());
                            return true;
                        }
                        r.main_on_command(c);
                    }
                    Err(e) => {
                        self.say(false, format!("Guitar Tab : riff non pose ({e})"));
                        return true;
                    }
                }
                self.keys_step = 1;
                self.ui_at = Some(Instant::now());
            }
            1 => {
                let st = r.ext_get("CP_Studio", "selftest_gtab").unwrap_or_default();
                if st.is_empty() {
                    if t > 40.0 {
                        self.say(false, "Guitar Tab : pas de resultat en 40 s".into());
                        return true;
                    }
                    return false;
                }
                let field = |k: &str| -> String {
                    st.split_whitespace()
                        .find_map(|w| w.strip_prefix(&format!("{k}=")).map(String::from))
                        .unwrap_or_default()
                };
                let pitches: Vec<i32> = field("pitches")
                    .split(',')
                    .filter_map(|v| v.parse().ok())
                    .collect();
                let file = st.split("file=").nth(1).unwrap_or("").to_string();
                let xml = fs::read_to_string(&file).unwrap_or_default();
                self.say(
                    pitches == RIFF,
                    format!("Guitar Tab : hauteurs du riff {pitches:?} (attendu {RIFF:?})"),
                );
                self.say(
                    field("midi") == "1" && xml.contains("<sign>TAB</sign>") && xml.contains("<fret>"),
                    format!(
                        "Guitar Tab : piste MIDI posee, partition ecrite ({} octets) en {t:.1} s ; {}",
                        xml.len(),
                        st.split(" file=").next().unwrap_or("")
                    ),
                );
                // Huit noires a 112 BPM sur la grille : chaque note dure une
                // noire (4 cases de double croche) dans la portee.
                let quarters = xml.matches("<type>quarter</type><staff>1</staff>").count();
                self.say(
                    quarters >= 6,
                    format!("Guitar Tab : rythme, {quarters} noires sur la portee (8 jouees)"),
                );
                // L'editeur, sur le MIDI du riff.
                let ed = r
                    .ext_get("CP_Studio", "selftest_editor")
                    .unwrap_or_default();
                self.say(
                    ed.contains("notes=8")
                        && ed.contains("transpose=1")
                        && ed.contains("canaux=1")
                        && ed.contains("annule=1"),
                    format!("Editeur : un demi-ton plus haut ecrit dans l'item, canaux gardes, annule ; {ed}"),
                );
                // Un bend d'un ton pose par la palette, relu dans REAPER.
                self.say(
                    ed.contains("bend=2.00,annule"),
                    format!("Editeur : un bend d'un ton ecrit, relu sur sa note, annule ; {ed}"),
                );
                // Le mode Pages : la mise en page dans le projet, et son PDF.
                let pg = r.ext_get("CP_Studio", "selftest_pages").unwrap_or_default();
                self.say(
                    pg.contains("saved=1")
                        && pg.contains("synced=1")
                        && pg.contains("pdf_pages=2")
                        && pg.contains("systems=3")
                        && pg.contains("kept=1")
                        && pg.contains("texts=1")
                        && pg.contains("undone=1"),
                    format!("Guitar Tab, mode Pages : mise en page retenue dans le projet, relue, et le PDF la suit (3 lignes, 2 pages) ; notes placees, texte, air retenus ; Ctrl+Z defait une mise en page ; {pg}"),
                );
                return true;
            }
            _ => return true,
        }
        false
    }

    /// Une etape des places natives ; vrai quand la phase est finie.
    fn places_tick(&mut self, r: &cp_sys::reaper::Reaper, transport: bool) -> bool {
        use cp_abi::{PLACE_ARRANGE, PLACE_HELD, PLACE_TRANSPORT};
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let act = |name: &str| {
            let c = r.named_command(name);
            if c != 0 {
                r.main_on_command(c);
            }
            c != 0
        };
        let rect_eq = |a: win::Rect, b: win::Rect| {
            (a.left - b.left).abs() <= 1
                && (a.top - b.top).abs() <= 1
                && (a.right - b.right).abs() <= 1
                && (a.bottom - b.bottom).abs() <= 1
        };
        if transport {
            match self.keys_step {
                0 => {
                    // Les actions que pilote le transport, par leur nom.
                    let want = [
                        (40042, "start"),
                        (1007, "play"),
                        (1016, "stop"),
                        (1008, "pause"),
                        (1013, "record"),
                        (1068, "repeat"),
                        (40364, "metronome"),
                        (1134, "tap"),
                        (40021, "project settings"),
                        (40259, "transport"),
                        (40252, "record mode to normal"),
                        (40076, "time selection auto-punch"),
                        (40253, "selected item auto-punch"),
                    ];
                    let mut bad = Vec::new();
                    for (c, k) in want {
                        let n = r.command_text(c);
                        if !n.to_lowercase().contains(k) {
                            bad.push(format!("{c} = {n:?}"));
                        }
                    }
                    self.say(
                        bad.is_empty(),
                        if bad.is_empty() {
                            "les actions du transport portent les noms attendus".into()
                        } else {
                            format!("actions du transport inattendues : {}", bad.join(", "))
                        },
                    );
                    self.transport0 = crate::places::state(PLACE_TRANSPORT).0 == PLACE_HELD;
                    if !self.transport0 && !act("_CPSTUDIO_TRANSPORT") {
                        self.say(false, "l'action de CP Transport n'existe pas".into());
                        return true;
                    }
                    self.keys_step = 1;
                    self.ui_at = Some(Instant::now());
                }
                1 if t > 1.2 => {
                    match crate::places::probe(r, PLACE_TRANSPORT) {
                        Some((shown, want, ours, visible, _)) => self.say(
                            shown && rect_eq(want, ours) && visible == 0,
                            format!(
                                "CP Transport a la place du transport de REAPER : pose {shown}, rectangle {}x{} en {},{} (le notre {}x{} en {},{}), transport natif visible : {visible}",
                                want.right - want.left,
                                want.bottom - want.top,
                                want.left,
                                want.top,
                                ours.right - ours.left,
                                ours.bottom - ours.top,
                                ours.left,
                                ours.top
                            ),
                        ),
                        None => self.say(false, "le transport de REAPER est introuvable".into()),
                    }
                    let h = crate::view_titled("CP Transport").map_or(0, |h| h.0);
                    let _ = fs::write(dir().join("snap3.txt"), format!("{h}\n"));
                    self.keys_step = 2;
                    self.ui_at = Some(Instant::now());
                }
                2 if t > 1.5 => {
                    // Cedric rallume le transport de REAPER : on lui cede.
                    r.main_on_command(40259);
                    self.keys_step = 3;
                    self.ui_at = Some(Instant::now());
                }
                3 if t > 1.0 => {
                    let st = crate::places::state(PLACE_TRANSPORT).0;
                    let gone = crate::view_titled("CP Transport").is_none();
                    let native = crate::places::probe(r, PLACE_TRANSPORT).is_some_and(|p| p.3 == 1);
                    self.say(
                        st != PLACE_HELD && gone && native,
                        format!(
                            "transport de REAPER rallume : CP Transport lui cede la place (etat {st}, fenetre fermee {gone}, natif visible {native})"
                        ),
                    );
                    if self.transport0 {
                        act("_CPSTUDIO_TRANSPORT");
                    }
                    self.keys_step = 4;
                    self.ui_at = Some(Instant::now());
                }
                4 if t > 1.0 => return true,
                _ => {}
            }
            return false;
        }
        match self.keys_step {
            0 => {
                self.place0 = r.ext_get("CP_Studio", "browser_place").unwrap_or_else(|| {
                    if r.ext_get("CP_Studio", "browser_docked").as_deref() == Some("1") {
                        "dock".into()
                    } else {
                        "float".into()
                    }
                });
                act("_CPSTUDIO_BROWSER_IN_ARRANGE");
                self.keys_step = 1;
                self.ui_at = Some(Instant::now());
            }
            1 if t > 1.5 => {
                match crate::places::probe(r, PLACE_ARRANGE) {
                    Some((shown, want, ours, visible, _)) => self.say(
                        shown && rect_eq(want, ours) && visible == 0,
                        format!(
                            "le navigateur a la place de l'arrangement : pose {shown}, bande {}x{} en {},{} (le notre {}x{}), vues natives encore visibles : {visible}",
                            want.right - want.left,
                            want.bottom - want.top,
                            want.left,
                            want.top,
                            ours.right - ours.left,
                            ours.bottom - ours.top
                        ),
                    ),
                    None => self.say(false, "l'arrangement est introuvable".into()),
                }
                let h = crate::first_view().map_or(0, |h| h.0);
                let _ = fs::write(dir().join("snap4.txt"), format!("{h}\n"));
                if let Some(h) = crate::first_view() {
                    // Debut, Bas : les touches arrivent a la vue posee.
                    for vk in [0x24usize, 0x28] {
                        win::post_message(h, 0x100, vk, 1);
                        win::post_message(h, 0x101, vk, 1);
                    }
                }
                self.keys_step = 2;
                self.ui_at = Some(Instant::now());
            }
            2 if t > 1.5 => {
                let c = r.named_command("_CPSTUDIO_BROWSER_STATE");
                if c != 0 {
                    r.main_on_command(c);
                }
                let st = r.ext_get("CP_Studio", "selftest_state").unwrap_or_default();
                self.say(
                    st.starts_with("sel=1 ") && st.contains("band=1"),
                    format!("touches de la vue posee (Debut, Bas) : {st}"),
                );
                // Le rechargement a chaud : la vue reste a sa place.
                let before = crate::first_view();
                let ok = matches!(crate::reload(true), Some(Ok(_)));
                let held = crate::places::state(PLACE_ARRANGE);
                self.say(
                    ok && before.is_some_and(|h| held.0 == PLACE_HELD && held.1 == h.0),
                    "rechargement a chaud : le navigateur reste a la place de l'arrangement".into(),
                );
                act("_CPSTUDIO_VIEW_ARRANGE");
                self.keys_step = 3;
                self.ui_at = Some(Instant::now());
            }
            3 if t > 1.0 => {
                let p = crate::places::probe(r, PLACE_ARRANGE);
                let parked = crate::first_view().is_some_and(|h| !cp_sys::ui::is_visible(h));
                self.say(
                    p.is_some_and(|p| !p.0 && p.3 > 0) && parked,
                    format!(
                        "« Arrange » : l'arrangement revient ({} vues natives visibles), le navigateur est gare : {parked}",
                        p.map_or(0, |p| p.3)
                    ),
                );
                act("_CPSTUDIO_VIEW_BROWSER");
                self.keys_step = 4;
                self.ui_at = Some(Instant::now());
            }
            4 if t > 1.0 => {
                let held = crate::places::state(PLACE_ARRANGE).0 == PLACE_HELD;
                self.say(
                    held,
                    "« Browser » : le navigateur gare revient a sa place".into(),
                );
                // Rendre a Cedric sa place d'origine.
                match self.place0.as_str() {
                    "dock" => {
                        act("_CPSTUDIO_BROWSER_DOCKED");
                    }
                    "float" => {
                        act("_CPSTUDIO_BROWSER_FLOATING");
                    }
                    _ => {}
                }
                self.keys_step = 6;
                self.ui_at = Some(Instant::now());
            }
            6 if t > 1.5 => {
                let p = crate::places::probe(r, PLACE_ARRANGE);
                let place = r.ext_get("CP_Studio", "browser_place").unwrap_or_default();
                let back = place == self.place0;
                self.say(
                    back && (self.place0 == "arrange" || p.is_some_and(|p| !p.0 && p.3 > 0)),
                    format!("le navigateur retrouve sa place ({place}), l'arrangement est rendu"),
                );
                return true;
            }
            _ => {}
        }
        false
    }

    pub fn wants_audio(&self) -> bool {
        matches!(
            self.phase,
            Phase::Wait
                | Phase::Decoding
                | Phase::Playing
                | Phase::Stretch
                | Phase::Lend
                | Phase::Route
                | Phase::Record
                | Phase::Stream
                | Phase::TempoProbe
                | Phase::RtStretch
                | Phase::MidiRec
        )
    }

    /// Demande la carte comme le gardien : REAPER la lache, puis la reprend et
    /// le crochet repart. Vrai quand c'est fini.
    fn check_lend(&mut self, a: &AudioHost) -> bool {
        use cp_sys::release::{Answer, Guest};
        let Some(r) = crate::REAPER.get() else {
            return true;
        };
        let blocks = a.core().block_index();
        let Some((ask, t, before)) = &mut self.lend else {
            let g = Guest::ask(cp_sys::shm::process_id());
            if g.is_none() {
                self.say(false, "carte pretee : la memoire partagee manque".into());
                return true;
            }
            self.lend = Some((g, Instant::now(), blocks));
            return false;
        };
        let open = cp_sys::audio::device_running(r);
        let (ms, gone) = (t.elapsed().as_millis(), blocks - *before);
        let done = match ask.as_ref().map(Guest::answer) {
            // Une seconde de carte lachee, comme pendant une reparation.
            Some(Answer::Free) if ms < 1000 => return false,
            Some(Answer::Free) if !open => {
                *ask = None;
                (*t, *before) = (Instant::now(), blocks);
                return false;
            }
            None if open && gone > 50 => (
                true,
                format!("carte pretee puis reprise : {gone} blocs en {ms} ms"),
            ),
            _ if ms < 6000 => return false,
            a => (
                false,
                format!("carte pretee : {a:?}, son ouvert {open}, {gone} blocs"),
            ),
        };
        self.lend = None;
        self.say(done.0, done.1);
        true
    }

    fn start_playing(&mut self, a: &mut AudioHost) {
        let sr = a.core().srate();
        let (s, _) = cp_audio::testloop::synth(sr);
        match a.load_samples(s, 2, sr) {
            Ok(c) => {
                self.loop_clip = Some(c);
                if let Some(v) = a.play(0, c, 0, 0, true, 0.0) {
                    self.voices.push(v);
                }
            }
            Err(e) => self.say(false, format!("boucle de test : {e}")),
        }
        let clips: Vec<ClipH> = self.files.iter().filter_map(|f| f.clip).collect();
        for c in clips {
            if let Some(v) = a.play(1, c, 0, 0, true, 0.0) {
                self.voices.push(v);
            }
        }
        // La vignette du premier fichier (basse priorite : apres les clips).
        if let Some(f) = self.files.first() {
            let _ = a.thumb(&f.path.to_string_lossy());
        }
        self.played_at = Some(Instant::now());
        self.phase = Phase::Playing;
    }

    fn audio_report(&mut self, a: &mut AudioHost) {
        if let Some(f) = self.files.first() {
            let p = f.path.to_string_lossy().into_owned();
            let peak = f.want.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            match a.thumb(&p) {
                cp_audio::Thumb::Ready(d) => {
                    let hi = d.iter().fold(0.0f32, |m, e| m.max(e[1]).max(-e[0]));
                    self.say(
                        d.len() == cp_audio::THUMB_POINTS && (hi - peak).abs() < 1e-6,
                        format!(
                            "vignette : {} tranches, crete {hi} (fichier : {peak})",
                            d.len()
                        ),
                    );
                }
                other => self.say(false, format!("vignette : {other:?}")),
            }
        }
        let st = a.stats();
        self.say(
            st.hook,
            format!(
                "crochet audio : {}",
                if st.hook { "pose" } else { "REFUSE" }
            ),
        );
        match cp_audio::place::placed() {
            Some(p) => self.say(
                p.ok && p.blocks > 50 && p.on_first * 100 <= p.blocks,
                format!(
                    "fil audio loin du coeur 0 : {} blocs sur {} y sont tombes ({} processeurs sur {})",
                    p.on_first, p.blocks, p.kept.0, p.kept.1
                ),
            ),
            None => self.say(true, "fil audio : rien a placer sur ce PC".into()),
        }
        self.say(
            st.calls > 50,
            format!(
                "apercus tires {} fois ({} blocs de {} frames a {} Hz)",
                st.calls, st.blocks, st.last_block, st.srate
            ),
        );
        self.say(
            st.over_pulls == 0 && st.under_pulls == 0,
            format!(
                "lu en trop {} / pas assez {}",
                st.over_pulls, st.under_pulls
            ),
        );
        self.say(
            st.rewinds == 0 && st.skips == 0,
            format!("demandes rembobinees {} / sautees {}", st.rewinds, st.skips),
        );
        self.say(
            st.busy_renders == 0 && st.dropped_commands == 0,
            format!(
                "rendus refuses {} / commandes perdues {}",
                st.busy_renders, st.dropped_commands
            ),
        );
        self.say(
            true,
            format!(
                "charge : {:.4} % du fil audio pour {} voix",
                st.load_percent(),
                st.active_voices
            ),
        );
        for v in self.voices.drain(..) {
            a.stop(v, 0.0);
        }
        if let Some(c) = self.loop_clip.take() {
            a.release(c);
        }
        for f in &self.files {
            if let Some(c) = f.clip {
                a.release(c);
            }
        }
    }

    fn finish_report(&mut self) {
        let verdict = if self.ok { "PASS" } else { "FAIL" };
        crate::log(cp_abi::LOG_INFO, &format!("[selftest] {verdict}"));
        let mut text = self.lines.join("\n");
        text.push_str(&format!("\n{verdict}\n"));
        let _ = fs::write(dir().join("result.txt"), text);
        self.phase = Phase::Done;
    }

    pub fn quit_after(&self) -> bool {
        self.quit
    }
}

fn compare(
    a: &AudioHost,
    c: ClipH,
    want: &[f32],
    nch: usize,
    srate: f64,
) -> Result<String, String> {
    let Some((frames, cn, sr)) = a.clip_info(c) else {
        return Err("clip absent".into());
    };
    let wf = want.len() / nch;
    if cn != nch || sr != srate || frames as usize != wf {
        return Err(format!(
            "forme {frames} frames x {cn} canaux a {sr} Hz, attendu {wf} x {nch} a {srate}"
        ));
    }
    let got = a.clip_samples(c).ok_or("matiere absente")?;
    if let Some(i) = (0..want.len()).find(|&i| got[i].to_bits() != want[i].to_bits()) {
        return Err(format!(
            "premier ecart a l'echantillon {i} (frame {}) : {} au lieu de {}",
            i / nch,
            got[i],
            want[i]
        ));
    }
    Ok(format!("{wf} frames x {nch} canaux, identiques au bit"))
}

/// Les fenetres du processus, ancrees comprises.
fn all_windows() -> Vec<cp_sys::win::Hwnd> {
    let mut v = Vec::new();
    for t in cp_sys::ui::process_windows() {
        v.push(t);
        v.extend(cp_sys::ui::descendants(t));
    }
    v
}

/// Le bouton « Add » de la fenetre de chaine d'une piste (son nom).
fn chain_add_button(track: &str) -> Option<cp_sys::win::Hwnd> {
    let chain = all_windows().into_iter().find(|&h| {
        let t = cp_sys::ui::window_text(h);
        t.starts_with("FX: ") && t.contains(track) && cp_sys::ui::is_visible(h)
    })?;
    cp_sys::ui::descendants(chain).into_iter().find(|&b| {
        cp_sys::ui::class_name(b).eq_ignore_ascii_case("Button")
            && cp_sys::ui::window_text(b).replace('&', "") == "Add"
    })
}

/// Les boites « Add FX to ... » de REAPER montrees.
fn add_fx_boxes() -> Vec<cp_sys::win::Hwnd> {
    all_windows()
        .into_iter()
        .filter(|&h| {
            cp_sys::ui::window_text(h).starts_with("Add FX to") && cp_sys::ui::is_visible(h)
        })
        .collect()
}
