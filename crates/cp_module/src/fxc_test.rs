//! L'auto-test de FX Constellation dans le vrai REAPER (`cargo xtask
//! reaper-test`, phase Fxc). Une piste « CPC test » avec ReaEQ : suivre un
//! parametre (le bridge arrive, le lien du pad aussi), bouger le pad, tirer
//! une forme (le JSFX des formes arrive), une deuxieme source (le Mod Mix
//! arrive en tete, les liens suivent), ROLL, un preset enregistre puis
//! rappele, le sequenceur pose puis retire. Puis la Source : un Sound Gen
//! converti en CP Source (son ENV 2 devient une forme), CP Source cachee et
//! gardee par Init, le clavier en vrai MIDI (le JSFX Keys en tete, le JSFX
//! Notes voit la note), un preset qui la rend telle quelle. Enfin Init : une
//! piste chargee de tout (un son, une forme sur CP Source et un lien sur son
//! lien, l'ampli dessine, un pattern, ROLL, PATCH), Init la rend neuve,
//! Init refait ne change rien, Ctrl+Z rend tout. Et une piste neuve ou l'on
//! tire, a la souris, le point d'une forme qui n'existe pas encore, celui de
//! la tete de son editeur et celui d'une source de note : chaque lacher pose
//! ce qu'il faut et le lie, en un pas d'annulation.

use cp_fxc::convert::{SG_DEFAULTS, sg_to_source, sgi};
use cp_fxc::model::{PState, pkey};
use cp_fxc::slots::{FxKind, bridge, kbd, keys, mix, notes, sg, shapes};
use cp_fxcview::{Act, Ctl, panels};
use cp_sys::fxc::Tk;
use cp_ui::{Button, Ev, Mods};

use crate::{App, Place, SECTION};

const TRACK: &str = "CPC test";
const PRESET: &str = "CPC selftest";
const PRESET_SRC: &str = "CPC selftest source";

/// Une demi-seconde de la a 440 Hz, WAV 16 bits mono.
fn selftest_tone() -> Vec<u8> {
    let sr = 44100u32;
    let body: Vec<u8> = (0..sr / 2)
        .flat_map(|i| {
            let v = (i as f64 * 440.0 / sr as f64 * std::f64::consts::TAU).sin() * 12000.0;
            (v as i16).to_le_bytes()
        })
        .collect();
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend(((36 + body.len()) as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(sr.to_le_bytes());
    b.extend((sr * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend((body.len() as u32).to_le_bytes());
    b.extend(body);
    b
}

/// Attend qu'une lecture arrive (CP Source rend ses valeurs un bloc plus
/// tard) : une demi-seconde au plus.
fn selftest_wait(mut ready: impl FnMut() -> bool) -> bool {
    for _ in 0..25 {
        if ready() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    ready()
}

impl App {
    pub(crate) fn fxc_selftest(&mut self) {
        let r = self.r;
        let step = r.ext_get(SECTION, "selftest_fxc_step").unwrap_or_default();
        let out = match step.as_str() {
            "blank" => self.fxc_selftest_blank(),
            "ampsrc" => self.fxc_selftest_ampsrc(),
            "batch" => self.fxc_selftest_batch(),
            "nav" => self.fxc_selftest_nav(),
            // L'atelier des sons d'usine (`fxc_usine`).
            "usine" => {
                let text = r.ext_get(SECTION, "usine").unwrap_or_default();
                match self.fxc_usine_build(&text) {
                    Ok(()) => "ok".into(),
                    Err(e) => format!("err {e}"),
                }
            }
            x if x.starts_with("factory_load:") => {
                self.fxc_load_preset(&x["factory_load:".len()..]);
                "ok".into()
            }
            // Un sequenceur a soi (une melodie), un global : ce qu'un son
            // d'usine trouve sur une piste deja travaillee.
            "seq_put" => {
                self.fxc_seq_add();
                if let (Some(t), Some(fx)) = (self.fxc.tk, self.fxc.chain.find(FxKind::Seq)) {
                    for (k, v) in [3.0, 1.0, 4.0, 1.0, 5.0, 9.0, 2.0, 6.0].iter().enumerate() {
                        r.xc_set_raw(t, fx, panels::lane_base(1) + k, *v);
                    }
                }
                self.mods_add(cp_fxc::mods::Cat::Global);
                "ok".into()
            }
            "factory" => self.fxc_selftest_factory(),
            "factory_state" => self.fxc_selftest_factory_state(),
            // Une variation musicale du son charge, tout compris.
            "factory_roll" => {
                use cp_fxc::rollall::{Area, Mode};
                let mut s = cp_fxc::roll::Settings {
                    mode: Mode::Variation,
                    ..Default::default()
                };
                for a in [Area::Src, Area::Shp, Area::Mac, Area::Pad] {
                    s.set_area(a, true);
                }
                let his = std::mem::replace(&mut self.fxc.roll, s.into());
                self.fxc_roll(None);
                self.fxc.roll = his;
                "ok".into()
            }
            "usine_text" => match self.fxc_usine_text() {
                Ok(s) => s,
                Err(e) => format!("err {e}"),
            },
            "kinds" => self.fxc_selftest_kinds(),
            "laws" => self.fxc_selftest_laws(),
            "chordpad" => self.fxc_selftest_chords(),
            "run" => self.fxc_selftest_run(),
            "state" => format!("state {}", self.fxc_state_line()),
            "clean" => self.fxc_selftest_clean(),
            "cap_start" => {
                self.fxc.capture.armed = vec![crate::fxc_capture::Cap::PadX];
                self.fxc_ensure_bridge();
                self.fxc_pad_to(0.2, 0.5);
                // 1007 : lecture.
                r.main_on_command(1007);
                "cap started".to_string()
            }
            "cap_move" => {
                self.fxc_pad_to(0.8, 0.5);
                "cap moved".to_string()
            }
            "cap_check" => {
                // 1016 : arret.
                r.main_on_command(1016);
                self.fxc_capture_tick();
                let n = match (self.fxc.tk, self.fxc.chain.find(FxKind::Bridge)) {
                    (Some(t), Some(b)) => r
                        .xc_fx_envelope(t, b, bridge::X_POS, false)
                        .map_or(0, |e| r.xc_env_count(e)),
                    _ => -1,
                };
                self.fxc.capture.armed.clear();
                format!("cap points={n} written={}", self.fxc.capture.points)
            }
            "snap" => {
                // La vraie fenetre, pour la photo de l'auto-test : ouverte,
                // l'onglet des parametres, repeinte en entier.
                if self.fxc.win.is_none() {
                    self.fxc_open();
                }
                self.fxc.view.tab = 0;
                // Le temps d'une image entiere, puis d'une image ou seul le
                // pad a bouge (la plus chere de 5).
                let t0 = std::time::Instant::now();
                self.fxc.view.mark_full();
                self.fxc_render(true);
                let full = t0.elapsed().as_secs_f64() * 1000.0;
                let mut part = 0.0f64;
                let full0 = self.fxc.stats.get("frame_full").copied().unwrap_or(0);
                for i in 0..5 {
                    self.fxc_pad_to(0.3 + 0.1 * i as f64, 0.6);
                    self.fxc.view.mark();
                    let t0 = std::time::Instant::now();
                    self.fxc_render(false);
                    part = part.max(t0.elapsed().as_secs_f64() * 1000.0);
                }
                let h = self.fxc.win.as_ref().map_or(0, |w| w.hwnd.0);
                let fulls = self.fxc.stats.get("frame_full").copied().unwrap_or(0) - full0;
                let pop = self.fxc.view.pop.is_some() as u8;
                let (moving, clock, mut each) = self.fxc_selftest_live();
                let src_ms = each.iter().copied().fold(0.0, f64::max);
                let each: Vec<String> = each.drain(..).map(|m| format!("{m:.1}")).collect();
                let carry = self.fxc_selftest_carry();
                format!(
                    "snap hwnd={h} full_ms={full:.2} pad_ms={part:.2} pad_fulls={fulls} pop={pop} carry={carry} moving={moving} clock={clock} src_ms={src_ms:.2} src_at={},each:{}",
                    self.fxc_selftest_cost(),
                    each.join("/")
                )
            }
            // CP Source (le plugin CLAP) : posee, puis un WAV par la boite aux
            // lettres ; le nom du son, relu plus tard, dit que REAPER a charge
            // le plugin, lui a passe le reglage, l'a rappele sur son fil
            // principal et que le fichier a ete lu.
            "src_add" => {
                let wav = std::env::temp_dir().join("cp_selftest_tone.wav");
                let _ = std::fs::write(&wav, selftest_tone());
                self.fxc_source_load(&wav.to_string_lossy());
                let found = self.fxc_source_fx();
                format!(
                    "src add found={} fx={}",
                    found.is_some() as u8,
                    found.map_or(-1, |f| f as i64)
                )
            }
            "src_convert" => self.fxc_selftest_convert(),
            "src_hidden" => self.fxc_selftest_hidden(),
            "src_keys" => self.fxc_selftest_keys(),
            "src_keys_check" => {
                // La note jouee par le JSFX Keys, vue par le JSFX Notes (sa
                // source NOTE ; 0 tant que rien n'est passe).
                let note = match (self.fxc.tk, self.fxc.chain.find(FxKind::Notes)) {
                    (Some(t), Some(n)) => r.xc_get_raw(t, n, 0).0,
                    _ => -1.0,
                };
                format!("keys note={note:.4}")
            }
            "src_keys_off" => {
                self.fxc_act(Act::Note(60, false));
                let gate = match (self.fxc.tk, self.fxc.chain.find(FxKind::Keys)) {
                    (Some(t), Some(k)) => r.xc_get_raw(t, k, kbd::GATE).0,
                    _ => -1.0,
                };
                format!(
                    "keys gate={gate:.0} held={}",
                    self.fxc.kb_note.is_some() as u8
                )
            }
            "src_preset" => self.fxc_selftest_src_preset(),
            // Init, le vrai : une piste chargee de tout, Init, tout est
            // propre ; Ctrl+Z, tout revient.
            "init_setup" => self.fxc_selftest_init_setup(),
            "init_ready" => self.fxc_selftest_init_ready(),
            "init_do" => self.fxc_selftest_init_do(),
            "init_async" => self.fxc_selftest_init_async(),
            "init_undo" => self.fxc_selftest_init_undo(),
            "shape_live_a" => self.fxc_selftest_shape_live(0),
            "shape_live_b" => self.fxc_selftest_shape_live(1),
            "shape_live_c" => self.fxc_selftest_shape_live(2),
            "shape_live_u" => self.fxc_selftest_shape_live(3),
            "shape_live_d" => self.fxc_selftest_shape_live(4),
            "pad_knob_a" => self.fxc_selftest_pad_knob(0),
            "pad_knob_b" => self.fxc_selftest_pad_knob(1),
            "pad_knob_c" => self.fxc_selftest_pad_knob(2),
            "pad_knob_d" => self.fxc_selftest_pad_knob(3),
            "idle" => self.fxc_selftest_idle(),
            "roll_go" => self.fxc_selftest_roll_go(),
            "roll_see" => self.fxc_selftest_roll_see(),
            "src_check" => match (self.fxc.tk, self.fxc_source_fx()) {
                (Some(t), Some(fx)) => {
                    // Poser la Source montre son onglet : la suite du test
                    // attend l'onglet des effets.
                    self.fxc.view.show_panel("fx");
                    format!(
                        "src sample={} mode={} on={}",
                        r.xc_format(t, fx, cp_source::mailbox::PARAM)
                            .replace(' ', "_"),
                        r.xc_format(t, fx, cp_source::p::MODE),
                        r.xc_fx_enabled(t, fx) as u8
                    )
                }
                _ => "src none".to_string(),
            },
            // Les popovers du transport (poses sur l'ecran).
            s @ ("tpop_open" | "tpop_check") => self.transport_selftest_pop(s),
            s => format!("unknown step {s}"),
        };
        r.ext_set(SECTION, "selftest_fxc", &out, false);
    }

    /// LES SONS D'USINE, un par un, sur une piste qui a deja sa melodie : la
    /// chaine entiere, chaque lien en place, les formes sous leur nom, la
    /// melodie gardee ; et un seul Ctrl+Z rend la piste d'avant.
    fn fxc_selftest_factory(&mut self) -> String {
        const TUNE: [f64; 8] = [3.0, 1.0, 4.0, 1.0, 5.0, 9.0, 2.0, 6.0];
        let r = self.r;
        let Some(t) = self.fxc.tk else {
            return "factory FAIL no_track".into();
        };
        let start = self.r.xc_fx_count(t);
        r.xc_undo_begin();
        if self.fxc.chain.find(FxKind::Seq).is_none() {
            self.fxc_seq_add();
        }
        if let Some(fx) = self.fxc.chain.find(FxKind::Seq) {
            for (k, v) in TUNE.iter().enumerate() {
                r.xc_set_raw(t, fx, panels::lane_base(1) + k, *v);
            }
        }
        r.xc_undo_end("CPC test: a tune");
        // La chaine, la melodie, les formes de la piste.
        let now = |a: &App| {
            let fx: Vec<String> = (0..r.xc_fx_count(t)).map(|i| r.xc_fx_name(t, i)).collect();
            let seq = a.fxc.chain.find(FxKind::Seq).map(|fx| {
                let at = panels::lane_base(1);
                [0, 1, 2, 3, 4, 5, 6, 7].map(|k| r.xc_get_raw(t, fx, at + k).0)
            });
            let own = r
                .xc_track_ext(t, cp_fxc::mods::TRACK_KEY)
                .unwrap_or_default();
            (fx, seq, own)
        };
        let undo = |a: &mut App| {
            // 40029 : annuler.
            r.main_on_command(40029);
            a.fxc_scan_chain();
            a.fxc_reload_if_changed();
            a.mods_tick();
        };
        let before = now(self);
        let t0 = std::time::Instant::now();
        let mut bad: Vec<String> = Vec::new();
        for name in cp_fxc::factory::names() {
            self.fxc_load_preset(name);
            let (fx, seq, _) = now(self);
            let want = cp_fxc::factory::text(name)
                .and_then(cp_fxc::preset::decode)
                .and_then(|p| p.chain)
                .map_or(0, |c| cp_fxc::chain::fx_ids(&c).len());
            let (good, wrong) = self.fxc_test_links(t);
            let own = self.own_of_track(t);
            let named = |m: &cp_fxc::mods::Own| m.shape.is_none() || !m.name.starts_with("Shape ");
            let mut miss = |ok: bool, what: String| {
                if !ok {
                    bad.push(format!("{}:{what}", name.replace(' ', "_")));
                }
            };
            miss(fx.len() == want + 1, format!("chain{}/{want}", fx.len()));
            miss(seq == Some(TUNE), "tune".into());
            miss(good >= 8 && wrong == 0, format!("links{good}/{wrong}"));
            miss(
                !own.list.is_empty() && own.list.iter().all(named),
                "shapes".into(),
            );
            miss(self.fxc.t.preset == *name, "name".into());
            undo(self);
            miss(now(self) == before, "undo".into());
        }
        let ms = t0.elapsed().as_millis();
        // La liste : un nom charge et elle reste ouverte ; Echap la ferme.
        self.fxc_act(Act::Menu(Ctl::PresetField, 40.0, 40.0));
        // Rien n'est encore dessine : ce que la liste porte, pas ses lignes.
        let held = |a: &App| {
            let p = a.fxc.view.pop.as_ref()?;
            p.bank_holds().map(|(n, c)| (n, c.map(str::to_string)))
        };
        let n = held(self).map_or(0, |h| h.0);
        self.fxc_bank_out(cp_ui::pop::BankOut::Load {
            name: "Bells".into(),
            close: false,
        });
        let list = n >= cp_fxc::factory::names().count()
            && held(self) == Some((n, Some("Bells".into())))
            && self.fxc.t.preset == "Bells";
        self.fxc.view.pop = None;
        self.fxc.ask.cancel();
        undo(self);
        undo(self);
        let back = r.xc_fx_count(t) == start;
        format!(
            "factory n={} back={} list={} ms={ms} bad={}",
            cp_fxc::factory::names().count(),
            back as u8,
            list as u8,
            if bad.is_empty() {
                "-".to_string()
            } else {
                bad.join(",")
            }
        )
    }

    /// Les liens du plan tels que REAPER les tient : (en place, non).
    fn fxc_test_links(&self, t: Tk) -> (usize, usize) {
        use cp_fxc::links::LSrc;
        let (mut good, mut bad) = (0, 0);
        for l in &self.fxc.plan.links {
            let c = self.fxc_cur(t, l.fx, l.param);
            let right = c.active()
                && match l.src {
                    LSrc::Fx { fx, param } => c.at() == (fx as i32, param as i32),
                    LSrc::Midi { .. } => c.at().0 == -100,
                };
            *(if right { &mut good } else { &mut bad }) += 1;
        }
        (good, bad)
    }

    /// Ce que la piste tient apres un preset : ses formes (nom, points), son
    /// sequenceur (les pas de PITCH), ses copies de globaux, l'ampli dessine,
    /// et chaque lien du plan compare a celui de REAPER.
    fn fxc_selftest_factory_state(&mut self) -> String {
        let r = self.r;
        let Some(t) = self.fxc.tk else {
            return "no track".into();
        };
        let own = self.own_of_track(t);
        let shapes: Vec<String> = own
            .list
            .iter()
            .filter_map(|m| {
                let s = m.shape.as_ref()?;
                let last = s.points().get(s.points().len().saturating_sub(2))?;
                Some(format!("{}:{}:{:.2}", m.name, s.points().len(), last.y))
            })
            .collect();
        let seq = self
            .fxc
            .chain
            .find(FxKind::Seq)
            .map_or(String::new(), |fx| {
                let at = panels::lane_base(1);
                let v = (0..8).map(|k| format!("{:.0}", r.xc_get_raw(t, fx, at + k).0));
                v.collect::<Vec<_>>().join(",")
            });
        let (good, bad) = self.fxc_test_links(t);
        let key = |k: &str| r.xc_track_ext(t, k).unwrap_or_default();
        format!(
            "preset={} fx={} shapes=[{}] seq=[{seq}] map=[{}] amp={} links={good} bad={bad} inner={} from={}",
            self.fxc.t.preset.replace(' ', "_"),
            r.xc_fx_count(t),
            shapes.join(" "),
            key(cp_fxc::mods::MAP_KEY),
            !key(cp_fxc::srcmod::AMP_KEY).is_empty() as u8,
            self.fxc.plan.internal.len(),
            self.fxc.preset.is_some() as u8,
        )
    }

    /// Une source posee fait tourner les images sans la souris : un LFO lache
    /// sur un parametre, puis un battement. Rend (la fenetre se sait mobile,
    /// l'horloge de l'ecran tourne, le pire cout de 5 images ou seules les
    /// sources sont relues).
    fn fxc_selftest_live(&mut self) -> (u8, u8, Vec<f64>) {
        // Init a retire les effets de la piste : un ReaEQ pour y lacher la
        // source.
        if self.fxc.rows.is_empty() {
            if let Some(t) = self.fxc.tk {
                if self.r.xc_fx_add(t, "ReaEQ", None).is_some() {
                    self.fxc_scan_chain();
                }
            }
        }
        let Some(k) = self
            .fxc
            .rows
            .first()
            .and_then(|r| r.params.first())
            .map(|p| p.key.clone())
        else {
            return (0, 0, vec![99.0]);
        };
        self.fxc_act(Act::Drop(301, Ctl::Knob(k)));
        self.fxc_sync_tick(false);
        self.fxc_sync_tick(false);
        let moving = self.fxc_moving() as u8;
        self.fxc_tick();
        let clock = self.fxc.win.as_ref().is_some_and(|w| w.frame.frames_on) as u8;
        // La banque et le lien viennent d'arriver (la structure a change) :
        // une image entiere d'abord, hors de la mesure.
        self.fxc.view.mark_full();
        self.fxc_render(true);
        let mut each = Vec::new();
        for k in 0..5 {
            let t0 = std::time::Instant::now();
            self.fxc_frame_sources();
            // La source bouge a chaque image (le son ne tourne peut-etre pas
            // pendant l'auto-test) : le point du bouton et le LFO se
            // repeignent, comme quand ca joue.
            self.fxc.src.insert(301, 0.1 + 0.2 * k as f64);
            self.fxc_relive();
            self.fxc.view.mark();
            self.fxc_render(false);
            each.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        (moving, clock, each)
    }

    /// Ou passe le temps d'une image de sources, en ms (lire les sources,
    /// les valeurs jouees, disposer, l'image entiere ; la mediane et la
    /// pire de quinze), et ce qu'elle a a montrer.
    fn fxc_selftest_cost(&mut self) -> String {
        let mut cols: [Vec<f64>; 4] = Default::default();
        let mut painted = String::new();
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
        for k in 0..15 {
            let t0 = std::time::Instant::now();
            self.fxc_frame_sources();
            cols[0].push(ms(t0));
            for (s, v) in self.fxc.src.iter_mut() {
                *v = (0.1 + 0.06 * k as f64 + 0.01 * f64::from(*s % 7)).fract();
            }
            let t1 = std::time::Instant::now();
            self.fxc_relive();
            self.fxc_relive_inner();
            cols[1].push(ms(t1));
            self.fxc.view.mark();
            let rc = self
                .fxc
                .win
                .as_ref()
                .map(|w| cp_sys::ui::client_rect(w.hwnd));
            let (w, h) = rc.map_or((0, 0), |r| (r.right - r.left, r.bottom - r.top));
            // Une image sur trois mesure la disposition seule (les dessins
            // qui changent s'y refont : une seconde fois, ils sont en cache).
            if k % 3 == 2 {
                let t2 = std::time::Instant::now();
                self.fxc_layout(w as f32, h as f32);
                cols[2].push(ms(t2));
                continue;
            }
            let t3 = std::time::Instant::now();
            self.fxc_render(false);
            cols[3].push(ms(t3));
            // Ce qu'elle a repeint : les plus grands rectangles, qui les
            // tient.
            let total = (w * h).max(1) as f32;
            painted = match self.fxc.view.damage() {
                None => "all".into(),
                Some(mut rs) => {
                    rs.sort_by(|a, b| (b.w * b.h).total_cmp(&(a.w * a.h)));
                    let sum: f32 = rs.iter().map(|r| r.w * r.h).sum();
                    let who = |r: &cp_fxcview::R| {
                        let mut on: Vec<_> = (self.fxc.view.items().iter())
                            .filter(|i| (i.r.x - r.x).abs() < 3.0 && (i.r.y - r.y).abs() < 3.0)
                            .map(|i| format!("{:?}", i.ctl).replace([' ', ','], "_"))
                            .collect();
                        on.dedup();
                        on.truncate(3);
                        format!(
                            "{:.0}x{:.0}@{:.0};{:.0}={}",
                            r.w,
                            r.h,
                            r.x,
                            r.y,
                            on.join("+")
                        )
                    };
                    format!(
                        "{}r;{:.0}%;{}",
                        rs.len(),
                        100.0 * sum / total,
                        rs.iter().take(8).map(who).collect::<Vec<_>>().join("|")
                    )
                }
            };
        }
        let c = cols.map(|mut c| {
            c.sort_by(f64::total_cmp);
            format!("{:.2}/{:.2}", c[c.len() / 2], c[c.len() - 1])
        });
        format!(
            "read:{},relive:{},layout:{},render:{},links:{},fx:{},painted:{painted}",
            c[0],
            c[1],
            c[2],
            c[3],
            self.fxc.plan.links.len(),
            self.fxc.rows.len()
        )
    }

    /// Le glisser commun : ReaEQ lache au bas de la liste de la vraie fenetre
    /// arrive au bout de la chaine ; son de eteint, ROLL le laisse et ses
    /// parametres suivis restent ; sa punaise le tient quand la chaine se
    /// melange ; Ctrl en fait une copie. Rend « 1 » si tout y est, sinon ce
    /// qui manque.
    fn fxc_selftest_carry(&mut self) -> String {
        use cp_fxcview::Pin;
        let Some(t) = self.fxc.tk else {
            return "no_track".into();
        };
        self.fxb_load();
        let Some(eq) = self
            .fxb
            .cat
            .plugins
            .iter()
            .position(|p| p.label == "ReaEQ" && p.dev == "Cockos")
        else {
            return "no_reaeq".into();
        };
        self.fxc.view.mark_full();
        self.fxc_render(true);
        let Some(list) = self
            .fxc
            .view
            .items()
            .iter()
            .find(|i| i.ctl == Ctl::FxList)
            .map(|i| i.r)
        else {
            return "no_list".into();
        };
        let guids = |a: &App| -> Vec<String> {
            (0..a.r.xc_fx_count(t))
                .filter_map(|i| a.r.xc_fx_guid(t, i))
                .collect()
        };
        let before = guids(self);
        let p = crate::carry::Payload::Plugins(vec![eq]);
        let took = self.fxc_takes(&p) && self.fxc_carry_drop(p, list.cx(), list.bottom() - 2.0);
        let Some(g) = guids(self).into_iter().find(|g| !before.contains(g)) else {
            return format!("took{}_none", took as u8);
        };
        let mut miss: Vec<&str> = Vec::new();
        let mut want = |ok: bool, what: &'static str| {
            if !ok {
                miss.push(what);
            }
        };
        let row = |a: &App| a.fxc.rows.iter().find(|x| x.guid == g).cloned();
        want(took && guids(self).len() == before.len() + 1, "one");
        want(self.fxc.rows.last().is_some_and(|x| x.guid == g), "end");
        want(row(self).is_some_and(|x| !x.detached), "dice_on");
        // Le de eteint : ROLL le laisse, ce qui est suivi le reste.
        let key = cp_fxc::model::pkey(&g, 1);
        self.fxc.t.param_mut(&key).sel = true;
        self.fxc_fx_verb(&g, 7);
        want(row(self).is_some_and(|x| x.detached), "dice_off");
        want(!self.fxc_pool().1.contains(&g), "left");
        want(self.fxc.t.params.get(&key).is_some_and(|p| p.sel), "kept");
        self.fxc_fx_verb(&g, 7);
        want(self.fxc_pool().1.contains(&g), "rolled");
        // La punaise du dernier : en fin de chaine. Ailleurs : sur place.
        self.fxc_fx_verb(&g, 8);
        want(self.fxc_pin_of(t, &g) == Pin::Last, "pin_last");
        self.fxc_fx_verb(&g, 8);
        want(self.fxc_pin_of(t, &g) == Pin::No, "pin_off");
        // Une copie juste avant lui, meme effet, un autre GUID.
        self.fxc_copy_fx(&g, Some(&g));
        let copy = guids(self)
            .into_iter()
            .find(|x| *x != g && !before.contains(x));
        want(copy.is_some(), "copy");
        if let Some(c) = &copy {
            let at = |a: &App, g: &str| a.r.xc_fx_index(t, g);
            want(at(self, c) < at(self, &g), "copy_place");
            self.fxc_fx_verb(c, 8);
            want(self.fxc_pin_of(t, c) == Pin::Here, "pin_here");
            let here = at(self, c);
            let fxs = self.fxc_pool().1;
            let mut still = true;
            for _ in 0..6 {
                self.fxc_shuffle(&fxs);
                still &= at(self, c) == here;
            }
            want(still, "pin_holds");
            self.fxc_scan_chain();
            // Contourner, rallumer, retirer : le Wet glisse et revient au bit
            // pres ; Ctrl+Z rend l'effet, son Wet avec.
            let r = self.r;
            let wet = |a: &App| -> Option<(usize, usize, f64)> {
                let i = at(a, c)?;
                let n = r.xc_param_count(t, i);
                let p = (0..n).rev().find(|&k| r.xc_param_name(t, i, k) == "Wet")?;
                Some((i, p, r.xc_get(t, i, p)))
            };
            if let Some((i, p, _)) = wet(self) {
                r.xc_undo("CPC test: Wet", || r.xc_set(t, i, p, 0.8));
            }
            let was = wet(self);
            want(was.is_some_and(|w| (w.2 - 0.8).abs() < 1e-3), "wet");
            let lit = |a: &App| at(a, c).is_some_and(|i| r.xc_fx_enabled(t, i));
            self.fxc_fx_verb(c, 1);
            want(!lit(self) && wet(self) == was, "bypass");
            self.fxc_fx_verb(c, 1);
            want(lit(self) && wet(self) == was, "enable");
            self.fxc_fx_verb(c, 6);
            want(at(self, c).is_none(), "removed");
            r.main_on_command(40029);
            self.fxc_reload_if_changed();
            self.fxc_sync_tick(false);
            self.fxc_scan_chain();
            want(lit(self) && wet(self) == was, "undo_remove");
            self.fxc_fx_verb(c, 6);
            want(at(self, c).is_none(), "copy_gone");
        }
        // Comme les phases suivantes l'attendent : au bout, sans parametre
        // suivi, laisse par ROLL.
        self.fxc_reorder(&g, None);
        for (k, p) in self.fxc.t.params.iter_mut() {
            if k.starts_with(&g) {
                p.sel = false;
            }
        }
        self.fxc_set_detached(&g, true);
        if miss.is_empty() {
            "1".into()
        } else {
            miss.join("_")
        }
    }

    fn fxc_selftest_clean(&mut self) -> String {
        for name in [PRESET, PRESET_SRC] {
            if let Some(p) = crate::fxc_sync::preset_dir(&self.r)
                .map(|d| d.join(cp_fxc::preset::file_name(name)))
            {
                let _ = std::fs::remove_file(p);
            }
        }
        self.fxc_close(false);
        let r = self.r;
        let mut n = 0;
        while let Some(t) = r.xc_find_track_named(TRACK) {
            r.xc_set_track_value(t, "I_SELECTED", 1.0);
            // 40005 : supprimer les pistes choisies.
            let others: Vec<Tk> = (0..r.xc_track_count())
                .filter_map(|i| r.xc_track_index(i))
                .filter(|&o| o != t)
                .collect();
            for o in others {
                r.xc_set_track_value(o, "I_SELECTED", 0.0);
            }
            r.main_on_command(40005);
            n += 1;
            if n > 4 {
                break;
            }
        }
        format!("cleaned {n}")
    }

    /// Le sequenceur est-il a sa place : apres le JSFX Keys, avant le JSFX
    /// Notes et CP Source (ceux qui sont la) ?
    fn fxc_selftest_seq_order(&self) -> bool {
        let c = &self.fxc.chain;
        let Some(s) = c.find(FxKind::Seq) else {
            return false;
        };
        c.find(FxKind::Keys).is_none_or(|k| k < s)
            && c.find(FxKind::Notes).is_none_or(|n| s < n)
            && c.find(FxKind::Source).is_none_or(|x| s < x)
    }

    /// Un Sound Gen connu (Triggered + MIDI, OSC 1 scie a 220 Hz, OSC 2
    /// relatif +7 demi-tons, LP 2000 Hz, attaque 0,1 s), son ENV 2 lache sur
    /// ReaEQ ; la WorkStation arrive sur la piste : CP Source le remplace,
    /// avec les valeurs de `cp_fxc::convert`, il part (range), la conversion
    /// fait de son ENV 2 une forme SUSTAIN a la loi exacte (sans passer par
    /// le JSFX Notes, qui ne se pose pas), et le lien de ReaEQ lit la sortie
    /// de la forme.
    fn fxc_selftest_convert(&mut self) -> String {
        let r = self.r;
        let Some(t) = self.fxc.tk.filter(|&t| r.xc_guid(t).is_some()) else {
            return "conv FAIL no_track".into();
        };
        self.fxc_scan_chain();
        // Une piste d'avant : ni CP Source ni JSFX Notes.
        for k in [FxKind::Source, FxKind::Notes, FxKind::SoundGen] {
            while let Some(i) = self.fxc.chain.find(k) {
                r.xc_fx_delete(t, i);
                self.fxc_scan_chain();
            }
        }
        let eq_at = r.xc_fx_count(t);
        if r.xc_fx_add(t, "ReaEQ", Some(eq_at)).is_none() {
            return "conv FAIL ReaEQ".into();
        }
        let eq_guid = r.xc_fx_guid(t, eq_at).unwrap_or_default();
        self.fxc_scan_chain();
        let Some(sgfx) = self.fxc_insert(sg::ADD, Some(0)) else {
            return "conv FAIL no_sound_gen".into();
        };
        let set = [
            (sgi::MODE, 1.0),
            (sgi::MIDI_MODE, 1.0),
            (sgi::WAVE[0], 3.0),
            (sgi::FREQ[0], 220.0),
            (sgi::ON[1], 1.0),
            (sgi::REL[1], 1.0),
            (sgi::SEMI[1], 7.0),
            (sgi::FILT_TYPE, 1.0),
            (sgi::CUTOFF, 2000.0),
            (sgi::ATTACK, 0.1),
        ];
        for (p, v) in set {
            self.fxc_sg_set(t, sgfx, p, v);
        }
        // Ce que le Sound Gen tient, relu : la conversion attendue.
        let raw = self.fxc_read_js(t, sgfx, true, true, None, &[]).raw;
        let set_ok = set.iter().all(|&(p, v)| {
            raw.get(p)
                .is_some_and(|x| (x - v).abs() < 1e-4 * v.abs().max(1.0))
        });
        let want = sg_to_source(if raw.len() >= SG_DEFAULTS.len() {
            &raw
        } else {
            &SG_DEFAULTS
        });
        // ENV 2 sur la premiere bande de ReaEQ : le Sound Gen la porte encore.
        let k0 = pkey(&eq_guid, 0);
        self.fxc_act(Act::Drop(202, Ctl::Knob(k0)));
        self.fxc_sync_tick(false);
        let eq = self.fxc.chain.index_of(&eq_guid).unwrap_or(99);
        let pre = self.fxc_test_link(t, eq, 0);
        let pre_ok = pre
            == self
                .fxc
                .chain
                .find(FxKind::SoundGen)
                .map(|g| (g as i64, sg::ENV_OUT[1] as i64));
        // La WorkStation arrive : la conversion attend le battement (REAPER a
        // l'arret).
        let guid = r.xc_guid(t).unwrap_or_default();
        self.fxc_arrive(Some(t), guid);
        let pending = self.fxc.sg_convert;
        self.fxc_sync_tick(false);
        self.fxc_sync_tick(false);
        let src = self.fxc_source_fx();
        let gone = self.fxc.chain.find(FxKind::SoundGen).is_none();
        let parked = r
            .xc_track_ext(t, crate::fxc_convert::SG_PARK)
            .is_some_and(|s| s.contains(crate::fxc_convert::SG_CONVERTED));
        let Some(sfx) = src else {
            return format!(
                "conv src=0 pending={} set={} pre_link={} sg_gone={}",
                pending as u8, set_ok as u8, pre_ok as u8, gone as u8
            );
        };
        let get = |p: usize| r.xc_get(t, sfx, p);
        let bad: Vec<String> = want
            .source
            .iter()
            .filter(|(i, v)| (get(*i) - v).abs() > 1e-5)
            .map(|(i, v)| format!("{i}:{:.4}/{v:.4}", get(*i)))
            .collect();
        use cp_source::{Mode, g, layer_param, p as sp, pitch_st};
        let a = |gi: usize| get(layer_param(0, gi));
        let b = |gi: usize| get(layer_param(1, gi));
        let known = Mode::of(a(g::MODE)) == Mode::Osc
            && (a(g::SHAPE) - 2.0 / 3.0).abs() < 1e-6
            && pitch_st(a(g::PITCH)) == -12.0
            && get(sp::B_ON) >= 0.5
            && pitch_st(b(g::PITCH)) == -5.0
            && (get(sp::CUTOFF) - 100f64.ln() / 1000f64.ln()).abs() < 1e-6
            && (get(sp::ATTACK) - cp_fxc::convert::time_v(0.1)).abs() < 1e-6
            && cp_source::enum_index(sp::TRIGGER, get(sp::TRIGGER)) == Some(0);
        let eq = self.fxc.chain.index_of(&eq_guid).unwrap_or(99);
        // ENV 2 est une forme : la table de la piste dit laquelle.
        let code = cp_fxc::migrate::CodeMap::from_text(
            &r.xc_track_ext(t, cp_fxc::mods::CODES_KEY)
                .unwrap_or_default(),
        )
        .map(202);
        let hfx = self.fxc.chain.find(FxKind::Shapes);
        let link_ok = match (hfx, shapes::slot(code)) {
            (Some(h), Some(n)) => {
                self.fxc_test_link(t, eq, 0) == Some((h as i64, shapes::out(n) as i64))
            }
            _ => false,
        };
        // Sa forme : la loi d'ENV 2 du Sound Gen, EXACTE (aucun curseur ne
        // l'arrondit entre la conversion et la forme), et pas de JSFX Notes
        // (aucune source de note ici : les enveloppes n'y vivent plus).
        let (num, den, tempo) = r.time_sig_at(0.0);
        let bar = cp_shape::Clock::bar_of(num as f64, den as f64);
        let law = cp_fxc::migrate::env_shape(&want.envs[0], bar, tempo).shape;
        let no_notes = self.fxc.chain.find(FxKind::Notes).is_none();
        let notes_ok = no_notes
            && self
                .fxc
                .own
                .shape(code)
                .is_some_and(|s| *s == law && s.mode == cp_shape::Mode::Sustain);
        // Le modele suit : la forme sur ReaEQ, rien sur le Sound Gen parti.
        let model_ok = self
            .fxc
            .t
            .params
            .get(&pkey(&eq_guid, 0))
            .is_some_and(|ps| ps.srcs.iter().any(|s| s.slot == code));
        let all = set_ok
            && pre_ok
            && pending
            && gone
            && parked
            && bad.is_empty()
            && known
            && link_ok
            && notes_ok
            && model_ok;
        format!(
            "conv ok={} src=1 pending={} set={} pre_link={} sg_gone={} parked={} values={} known={} env_link={} notes={} no_notes_fx={} model={} bad={}",
            all as u8,
            pending as u8,
            set_ok as u8,
            pre_ok as u8,
            gone as u8,
            parked as u8,
            bad.is_empty() as u8,
            known as u8,
            link_ok as u8,
            notes_ok as u8,
            no_notes as u8,
            model_ok as u8,
            if bad.is_empty() {
                "-".to_string()
            } else {
                bad.join(",")
            }
        )
    }

    /// CP Source, un instrument du systeme : aucune rangee de EFFECTS, hors
    /// du pool de ROLL, gardee par Init.
    fn fxc_selftest_hidden(&mut self) -> String {
        let Some(fx) = self.fxc_source_fx() else {
            return "hidden src=0".into();
        };
        let g = self.fxc.chain.fx[fx].guid.clone();
        let in_rows = self.fxc.rows.iter().any(|r| r.guid == g);
        let in_pool = self.fxc_pool().1.contains(&g);
        self.fxc_init();
        self.fxc_sync_tick(false);
        let kept = self.fxc_source_fx().is_some();
        format!(
            "hidden src=1 rows={} pool={} kept={}",
            in_rows as u8, in_pool as u8, kept as u8
        )
    }

    /// Le clavier en vrai MIDI : une source NOTE sur CP Source pose le JSFX
    /// Notes ; le sequenceur pose (CP Source passe en Notes) ; une touche
    /// pose le JSFX Keys en tete, avant le sequenceur, et le tient.
    fn fxc_selftest_keys(&mut self) -> String {
        let r = self.r;
        let (Some(t), Some(sfx)) = (self.fxc.tk, self.fxc_source_fx()) else {
            return "keys src=0".into();
        };
        use cp_source::{enum_index, enum_value, p as sp};
        // Un reglage de plugin CLAP ecrit se relit apres que le plugin l'a
        // recu (son bloc suivant) : on attend la relecture, au plus 0,5 s.
        let wait_trig = |want: usize| {
            for _ in 0..50 {
                let s = self.fxc.chain.find(FxKind::Source);
                if s.and_then(|s| enum_index(sp::TRIGGER, r.xc_get(t, s, sp::TRIGGER)))
                    == Some(want)
                {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        // En bourdon : ajouter le sequenceur la repasse en Notes.
        if let Some(v) = enum_value(sp::TRIGGER, 1) {
            r.xc_set(t, sfx, sp::TRIGGER, v);
        }
        wait_trig(1);
        self.fxc_act(Act::Drop(231, Ctl::Js(panels::SRC, sp::RESO)));
        self.fxc_sync_tick(false);
        self.fxc_sync_tick(false);
        self.fxc_act(Act::Click(Ctl::SeqAdd, Mods::default()));
        self.fxc_sync_tick(false);
        let wait_notes = |app: &Self| {
            for _ in 0..50 {
                let s = app.fxc.chain.find(FxKind::Source);
                if s.and_then(|s| enum_index(sp::TRIGGER, r.xc_get(t, s, sp::TRIGGER))) == Some(0) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        wait_notes(self);
        let trig = self
            .fxc_source_fx()
            .and_then(|s| enum_index(sp::TRIGGER, r.xc_get(t, s, sp::TRIGGER)));
        let seq_order = self.fxc_selftest_seq_order();
        self.fxc_act(Act::Note(60, true));
        let c = &self.fxc.chain;
        let at = |k: FxKind| c.find(k).map_or(-1, |i| i as i64);
        let (keys, seq, nts, src) = (
            at(FxKind::Keys),
            at(FxKind::Seq),
            at(FxKind::Notes),
            at(FxKind::Source),
        );
        let order = keys >= 0 && keys < seq && seq < nts && nts < src;
        let gate = c
            .find(FxKind::Keys)
            .map_or(-1.0, |k| r.xc_get_raw(t, k, kbd::GATE).0);
        let note = c
            .find(FxKind::Keys)
            .map_or(-1.0, |k| r.xc_get_raw(t, k, kbd::NOTE).0);
        format!(
            "keys order={} seq_order={} trig_notes={} gate={gate:.0} key={note:.0} at={keys}/{seq}/{nts}/{src}",
            order as u8,
            seq_order as u8,
            (trig == Some(0)) as u8
        )
    }

    /// Un preset avec CP Source (et le clavier, le sequenceur, le JSFX
    /// Notes) : enregistre, une valeur change, rappele : la meme chaine, les
    /// memes valeurs de CP Source et des enveloppes.
    fn fxc_selftest_src_preset(&mut self) -> String {
        let r = self.r;
        let Some(t) = self.fxc.tk else {
            return "spre FAIL no_track".into();
        };
        let names = |r: &cp_sys::reaper::Reaper| -> Vec<String> {
            (0..r.xc_fx_count(t)).map(|i| r.xc_fx_name(t, i)).collect()
        };
        // Les valeurs gardees de CP Source (sans celles qu'une source mene)
        // et les reglages des enveloppes.
        let values = |a: &App| -> Vec<(usize, f64)> {
            let mut v = Vec::new();
            if let Some(s) = a.fxc_source_fx() {
                let g = a.fxc.chain.fx[s].guid.clone();
                for p in (0..cp_source::N_PARAMS).filter(|&p| cp_source::is_saved(p)) {
                    let led = a.fxc.t.params.get(&pkey(&g, p)).is_some_and(PState::led);
                    if !led {
                        v.push((p, a.r.xc_get(t, s, p)));
                    }
                }
            }
            if let Some(n) = a.fxc.chain.find(FxKind::Notes) {
                for p in (0..notes::COUNT_ENV).filter(|&p| notes::is_env_setting(p)) {
                    v.push((1000 + p, a.r.xc_get_raw(t, n, p).0));
                }
            }
            v
        };
        // La FM de A, comme son menu la regle : par le bruit, en anneau (le
        // preset la garde avec le reste).
        let mut fm = false;
        if let Some(s) = self.fxc_source_fx() {
            let (from, ty) = (cp_source::fm_from(0), cp_source::fm_type(0));
            self.fxc_act(Act::Click(
                Ctl::JsSet(panels::SRC, from, 3),
                Mods::default(),
            ));
            self.fxc_act(Act::Click(Ctl::JsSet(panels::SRC, ty, 3), Mods::default()));
            // Le plugin la recoit a son bloc suivant, au plus 0,5 s.
            for _ in 0..50 {
                fm = cp_source::FmFrom::of(r.xc_get(t, s, from)) == cp_source::FmFrom::Noise
                    && cp_source::FmType::of(r.xc_get(t, s, ty)) == cp_source::FmType::Ring;
                if fm {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let before_fx = names(&r);
        let before = values(self);
        let vol = r.xc_track_value(t, "D_VOL");
        self.fxc_save_preset(PRESET_SRC);
        // Un reglage change avant le rappel : le preset le rend.
        if let Some(s) = self.fxc_source_fx() {
            r.xc_set(t, s, cp_source::p::DRIVE, 0.77);
        }
        self.fxc_load_preset(PRESET_SRC);
        self.fxc_sync_tick(false);
        let after_fx = names(&r);
        let after = values(self);
        let same_chain =
            before_fx == after_fx && before_fx.iter().any(|n| cp_fxc::slots::is_source(n));
        let bad: Vec<String> = before
            .iter()
            .zip(after.iter())
            .filter(|(a, b)| a.0 != b.0 || (a.1 - b.1).abs() > 1e-5)
            .map(|(a, b)| format!("{}:{:.4}/{:.4}", a.0, a.1, b.1))
            .collect();
        let same_values = before.len() == after.len() && !before.is_empty() && bad.is_empty();
        self.fxc.view.show_panel("fx");
        format!(
            "spre chain={} values={} fm={} vol={} n={} bad={}",
            same_chain as u8,
            same_values as u8,
            fm as u8,
            (r.xc_track_value(t, "D_VOL") == vol) as u8,
            before.len(),
            if bad.is_empty() {
                "-".to_string()
            } else {
                bad.join(",")
            }
        )
    }

    /// La source d'un lien : (effet, parametre), ou -100 pour le MIDI.
    fn fxc_test_link(&self, t: Tk, fx: usize, p: usize) -> Option<(i64, i64)> {
        let r = self.r;
        if r.xc_cfg(t, fx, &format!("param.{p}.plink.active"))
            .as_deref()
            != Some("1")
        {
            return None;
        }
        let e = r
            .xc_cfg(t, fx, &format!("param.{p}.plink.effect"))?
            .parse::<f64>()
            .ok()? as i64;
        let q = r
            .xc_cfg(t, fx, &format!("param.{p}.plink.param"))?
            .parse::<f64>()
            .ok()? as i64;
        Some((e, q))
    }

    fn fxc_test_kind(&self, t: Tk, i: i64) -> String {
        if i < 0 {
            return "-".into();
        }
        format!(
            "{:?}",
            cp_fxc::slots::fx_kind(&self.r.xc_fx_name(t, i as usize))
        )
    }

    /// UNE PISTE SANS WORKSTATION, avec un effet ordinaire : l'etat vide, et
    /// rien n'est ecrit tant qu'on n'a pas choisi. « Effects » tient quand on
    /// quitte la piste, « Synth » pose la Source, un effet lache vaut choix ;
    /// un seul Ctrl+Z reprend chacun. Un de nos effets seul, sans etat : la
    /// piste a une WorkStation. La piste du test part a la fin.
    fn fxc_selftest_blank(&mut self) -> String {
        let r = self.r;
        let prev = (self.fxc.tk, self.fxc.guid.clone(), self.fxc.locked);
        let Some(t) = r.xc_insert_track_end() else {
            return "blank FAIL no track".into();
        };
        r.xc_set_track_name(t, TRACK);
        let only = || {
            for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
                r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
            }
        };
        only();
        if r.xc_fx_add(t, "ReaEQ", None).is_none() {
            return "blank FAIL ReaEQ".into();
        }
        if self.fxc.win.is_none() {
            self.fxc_open();
        }
        let patch = std::mem::replace(&mut self.fxc.view.patch.on, false);
        let guid = r.xc_guid(t).unwrap_or_default();
        self.fxc_arrive(Some(t), guid.clone());
        self.fxc.locked = true;
        // Tel que la piste etait : un effet, aucune cle, l'etat vide.
        let bare = |a: &App| a.fxc_blank() && r.xc_fx_count(t) == 1 && !a.fxc_kept_on(t);
        // L'etat vide a l'ecran (faux : les panneaux).
        let page = |a: &mut App| {
            a.fxc.view.mark_full();
            a.fxc_render(true);
            let has = |c: Ctl| a.fxc.view.items().iter().any(|i| i.ctl == c);
            has(Ctl::StartFx) && has(Ctl::StartSynth) && !has(Ctl::FxList)
        };
        let undo = |a: &mut App| {
            // 40029 : annuler.
            r.main_on_command(40029);
            a.fxc_reload_if_changed();
            a.fxc_sync_tick(false);
            bare(a)
        };
        let click = |a: &mut App, c: Ctl| a.fxc_act(Act::Click(c, Mods::default()));
        r.xc_undo_point("CPC test: a plain track");
        for _ in 0..40 {
            self.fxc_tick();
        }
        let mut out = vec![("quiet", bare(self)), ("page", page(self))];
        // « Effects », une autre piste, le retour, l'annulation.
        click(self, Ctl::StartFx);
        out.push(("fx", !self.fxc_blank() && self.fxc_stored(t).is_some()));
        out.push(("panels", !page(self)));
        self.fxc_arrive(None, String::new());
        self.fxc_arrive(Some(t), guid.clone());
        out.push(("holds", !self.fxc_blank() && r.xc_fx_count(t) == 1));
        out.push(("fx_undo", undo(self)));
        // « Synth ».
        click(self, Ctl::StartSynth);
        out.push((
            "synth",
            !self.fxc_blank() && self.fxc_source_fx().is_some() && self.fxc_stored(t).is_some(),
        ));
        out.push(("synth_undo", undo(self)));
        // Un effet lache sur la fenetre.
        self.fxb_load();
        let eq = self
            .fxb
            .cat
            .plugins
            .iter()
            .position(|p| p.label == "ReaEQ" && p.dev == "Cockos");
        if let Some(eq) = eq {
            let p = crate::carry::Payload::Plugins(vec![eq]);
            let took = self.fxc_takes(&p) && self.fxc_carry_drop(p, 300.0, 300.0);
            out.push(("drop", took && !self.fxc_blank() && r.xc_fx_count(t) == 2));
            out.push(("drop_undo", undo(self)));
        }
        // Le bridge seul, sans etat ; puis l'etat seul, sans nos effets.
        let ours = r.xc_fx_add(t, bridge::ADD, None);
        self.fxc_arrive(Some(t), guid.clone());
        out.push(("ours", ours.is_some() && !self.fxc_blank()));
        if let Some(i) = ours {
            r.xc_fx_delete(t, i);
        }
        self.fxc.dirty_at = None;
        self.fxc_arrive(Some(t), guid.clone());
        out.push(("bare", bare(self)));
        r.xc_set_track_ext(t, keys::STATE, "a state from another version");
        self.fxc_arrive(Some(t), guid);
        out.push(("state", !self.fxc_blank()));
        // La piste part, la suite du test retrouve la sienne.
        self.fxc.dirty_at = None;
        self.fxc.view.patch.on = patch;
        self.fxc_arrive(prev.0, prev.1);
        self.fxc.locked = prev.2;
        // 40005 : supprimer les pistes choisies.
        only();
        r.main_on_command(40005);
        self.fxc_sync_tick(false);
        let ok = out.iter().all(|o| o.1);
        let list: Vec<String> = out
            .iter()
            .map(|(k, v)| format!("{k}={}", *v as u8))
            .collect();
        format!(
            "blank {} {}",
            if ok { "OK" } else { "FAIL" },
            list.join(" ")
        )
    }

    /// LA SOURCE AMP ET LA LIGNE CHORDS sur une piste neuve : le point de
    /// l'ampli tire sur CUTOFF fait naitre la forme AMP et la lie, elle suit
    /// l'attaque ; une suite d'accords s'ecrit dans le sequenceur et se
    /// relit, la tonique changee la transpose.
    fn fxc_selftest_ampsrc(&mut self) -> String {
        use cp_fxc::chords::{Chord, Follow, Prog, SEV, TRI};
        use cp_fxcview::chordui;
        use cp_source::p;
        let r = self.r;
        let prev = (self.fxc.tk, self.fxc.guid.clone(), self.fxc.locked);
        let Some(t) = r.xc_insert_track_end() else {
            return "ampsrc FAIL no track".into();
        };
        r.xc_set_track_name(t, TRACK);
        for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
            r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
        }
        if self.fxc.win.is_none() {
            self.fxc_open();
        }
        let patch = std::mem::replace(&mut self.fxc.view.patch.on, false);
        self.fxc_arrive(Some(t), r.xc_guid(t).unwrap_or_default());
        self.fxc.locked = true;
        let click = |a: &mut App, c: Ctl| a.fxc_act(Act::Click(c, Mods::default()));
        click(self, Ctl::StartSynth);
        self.fxc.view.show_panel("source");
        self.fxc_sync_tick(false);
        let mut out = vec![("place", self.mods_amp() == Some((1, false)))];
        // Le point de l'ampli sur CUTOFF.
        let cut = Ctl::Js(panels::SRC, p::CUTOFF);
        let mouse = self.fxc_selftest_drag(Ctl::AmpDot(301), cut);
        let own = |a: &App| {
            let m = a.fxc.own.get(301)?;
            Some((m.name.clone(), m.follow_amp, m.shape.clone()?))
        };
        let born = own(self);
        out.push((
            "born",
            born.as_ref().is_some_and(|b| b.0 == "AMP" && b.1)
                && self.mods_amp() == Some((1, true)),
        ));
        let (sfx, shp) = (
            self.fxc.chain.find(FxKind::Source),
            self.fxc.chain.find(FxKind::Shapes),
        );
        let link = sfx.and_then(|s| self.fxc_test_link(t, s, p::CUTOFF));
        out.push((
            "link",
            shp.is_some() && link == shp.map(|h| (h as i64, shapes::out(1) as i64)),
        ));
        out.push((
            "lit",
            shp.is_some_and(|h| r.xc_get_raw(t, h, shapes::p(1, shapes::Field::On)).0 > 0.5),
        ));
        // L'attaque change : la source la suit.
        if let Some(s) = sfx {
            r.xc_set(t, s, p::ATTACK, 0.6);
            selftest_wait(|| (r.xc_get(t, s, p::ATTACK) - 0.6).abs() < 1e-3);
        }
        self.fxc_follow_amp(true);
        out.push((
            "follows",
            born.is_some() && own(self).map(|o| o.2) != born.map(|o| o.2),
        ));
        // Le « + » laisse sa place a l'ampli et pose la forme 2.
        self.mods_add(cp_fxc::mods::Cat::Shape);
        out.push(("plus", self.fxc.own.has(302)));
        // LA BASE D'UN LIEN, TELLE QUE REAPER LA JOUE : le Mix (0 a 100) de la
        // reverbe a 40 %, portee nulle ; puis une portee, qui tourne autour.
        const MIX: usize = 5;
        const REVERB: &str = "JS:CP FX Constellation/CP_FC_Reverb.jsfx";
        let guid = r
            .xc_fx_add(t, REVERB, None)
            .and_then(|h| r.xc_fx_guid(t, h))
            .unwrap_or_default();
        self.fxc_scan_chain();
        self.fxc_sync_tick(false);
        let rv = r.xc_fx_index(t, &guid);
        let (mut still, mut swing) = (-1.0, (1.0f64, 0.0f64));
        if let Some(h) = rv {
            let k = pkey(&guid, MIX);
            let ps = self.fxc.t.param_mut(&k);
            (ps.base, ps.range) = (0.4, 0.0);
            let _ = ps.add_source(302);
            self.fxc_apply();
            // (la chaine a pu se ranger)
            let h = r.xc_fx_index(t, &guid).unwrap_or(h);
            let at = || r.xc_get(t, h, MIX);
            selftest_wait(|| at() != 0.25 && (at() - 0.4).abs() < 2e-3);
            still = at();
            self.fxc.t.param_mut(&k).range = 0.2;
            self.fxc_apply();
            std::thread::sleep(std::time::Duration::from_millis(60));
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(20));
                swing = (swing.0.min(at()), swing.1.max(at()));
            }
        }
        out.push(("base", (still - 0.4).abs() < 2e-3));
        out.push((
            "around",
            swing.0 > 0.19 && swing.1 < 0.61 && swing.1 - swing.0 > 0.02,
        ));
        // CHORDS : une suite, ecrite, relue ; puis la tonique change.
        click(self, Ctl::SeqAdd);
        self.fxc_sync_tick(false);
        let fx = self.fxc.chain.find(FxKind::Seq);
        out.push(("sliders", fx.is_some_and(|f| r.xc_param_count(t, f) >= 256)));
        let prog = Prog {
            on: true,
            follow: Follow::Key,
            hands: 0,
            list: vec![
                Chord::new(0, TRI, 16),
                Chord::new(5, SEV, 8),
                Chord {
                    alt: -1,
                    inv: 2,
                    ..Chord::new(6, TRI, 8)
                },
            ],
        };
        self.fxc_act(Act::Chords(Box::new(prog.clone())));
        let read = |a: &App| {
            let f = fx?;
            let j = cp_fxcview::Js {
                raw: (0..256).map(|i| r.xc_get_raw(t, f, i).0).collect(),
                norm: vec![0.0; 256],
                enabled: true,
            };
            let same = a.fxc.seq.as_ref().map(chordui::prog_of)?;
            let p = chordui::prog_of(&j);
            (p == same).then_some(p)
        };
        out.push(("chords", read(self).as_ref() == Some(&prog)));
        click(self, Ctl::Chord(chordui::C::Roll));
        let rolled = read(self);
        out.push((
            "dice",
            rolled.is_some_and(|p| {
                p != prog && p.list.iter().map(|c| c.n).eq(prog.list.iter().map(|c| c.n))
            }),
        ));
        // La voie se juge a l'ecran : SEQ passe devant (CHORDS peut l'etre
        // dans la disposition gardee), puis la vue revient.
        let layout = self.fxc.view.layout.clone();
        self.fxc.view.show_panel("seq");
        let motifs = self.fxc_selftest_motifs(t, fx);
        self.fxc.view.layout = layout;
        out.push(("motifs", motifs.is_ok()));
        // La piste part, la suite du test retrouve la sienne.
        self.fxc.dirty_at = None;
        self.fxc.view.patch.on = patch;
        self.fxc_arrive(prev.0, prev.1);
        self.fxc.locked = prev.2;
        for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
            r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
        }
        r.main_on_command(40005);
        self.fxc_sync_tick(false);
        let ok = out.iter().all(|o| o.1);
        let list: Vec<String> = out
            .iter()
            .map(|(k, v)| format!("{k}={}", *v as u8))
            .collect();
        format!(
            "ampsrc {} {} {} mouse={} mix={still:.3}/{:.3}..{:.3}",
            if ok { "OK" } else { "FAIL" },
            list.join(" "),
            motifs.err().unwrap_or_default(),
            mouse as u8,
            swing.0,
            swing.1
        )
    }

    /// Les motifs de base : poses sur trois voies, relus dans le sequenceur ;
    /// le reste n'a pas bouge, la carte s'ouvre et allume celui qui joue, un
    /// seul Ctrl+Z rend la voie d'avant.
    fn fxc_selftest_motifs(&mut self, t: Tk, fx: Option<usize>) -> Result<(), String> {
        use cp_fxc::seqpat::{self, Scale};
        use cp_fxcview::seqpats::P;
        let (r, Some(fx)) = (self.r, fx) else {
            return Err("no sequencer".into());
        };
        let all = || -> Vec<f64> { (0..256).map(|p| r.xc_get_raw(t, fx, p).0).collect() };
        let Some(j) = self.fxc.seq.as_ref() else {
            return Err("not read".into());
        };
        let tonal = panels::Tonal::of(j);
        let scale = Scale {
            degs: tonal.degs,
            arp: tonal.arp,
        };
        let inner = cp_fxc::slots::seq::INTERNAL;
        for (lane, name) in [(1u8, "Up Down"), (0, "Tresillo"), (3, "Swell")] {
            let list = seqpat::motifs(lane as usize, &scale);
            let Some(at) = list.iter().position(|m| m.name == name) else {
                return Err(format!("no {name}"));
            };
            let m = &list[at];
            let was = all();
            r.xc_undo_point("CPC test: before a pattern");
            self.fxc_act(Act::SeqMotif(lane, Box::new(m.clone())));
            let base = panels::lane_base(lane as usize);
            let now = all();
            let laid = m.is(&now[base..base + 16], now[base + 16].round() as u8);
            let own = base..base + 17;
            let moved = |p: usize| (was[p] - now[p]).abs() > 1e-6;
            let rest = (0..256).any(|p| moved(p) && !own.contains(&p) && !inner.contains(&p));
            self.fxc.view.open_motifs(lane);
            self.fxc.view.mark_full();
            self.fxc_render(true);
            let tile = Ctl::SeqPats(P::Tile(at as u8));
            let lit = self.fxc.view.items().iter().any(|i| i.ctl == tile)
                && self.fxc.view.pats.playing() == Some(at);
            let has = |c: Ctl| self.fxc.view.items().iter().any(|i| i.ctl == c) as u8;
            let seen = format!(
                "tile={},open={},on={:?}/{at}",
                has(tile),
                has(Ctl::SeqPats(P::Open(lane))),
                self.fxc.view.pats.playing()
            );
            r.xc_undo_point("CPC test: a pattern");
            r.main_on_command(40029);
            let back = selftest_wait(|| {
                let v = all();
                own.clone().all(|p| (v[p] - was[p]).abs() < 1e-6)
            });
            self.fxc_read_values(true);
            self.fxc.view.shut();
            if !(laid && !rest && lit && back) {
                let kept = !rest;
                return Err(format!(
                    "{name}:laid={laid},kept={kept},lit={lit},back={back},{seen}"
                ));
            }
        }
        Ok(())
    }

    /// CHORDS sur deux pistes neuves : un pad tenu et lache, REC, un accord de
    /// la ligne qu'on ecoute, la piste Global suivie et editee depuis une
    /// autre, le clip dans l'arrangement.
    fn fxc_selftest_chords(&mut self) -> String {
        use cp_fxc::chords::{Chord, Col, Hit, How, Rhythm, TRI};
        use cp_fxc::seqclip::{Pattern, Take, at};
        use cp_fxc::slots::seq;
        use cp_fxcview::chordpad::{Hear, P};
        use cp_fxcview::chordui;
        let r = self.r;
        let prev = (self.fxc.tk, self.fxc.guid.clone(), self.fxc.locked);
        if self.fxc.win.is_none() {
            self.fxc_open();
        }
        let patch = std::mem::replace(&mut self.fxc.view.patch.on, false);
        let layout = self.fxc.view.layout.clone();
        let rec = std::mem::replace(&mut self.fxc.view.play.rec, false);
        self.fxc.locked = true;
        let click = |a: &mut App, c: P| a.fxc_act(Act::Click(Ctl::Play(c), Mods::default()));
        let fresh = |a: &mut App| {
            let t = r.xc_insert_track_end()?;
            r.xc_set_track_name(t, TRACK);
            let g = r.xc_guid(t).unwrap_or_default();
            a.fxc_arrive(Some(t), g.clone());
            Some((t, g))
        };
        let raw = |t: Tk, p: usize| {
            let fx = r.xc_fx_find(t, seq::ADD)?;
            Some(r.xc_get_raw(t, fx, p).0)
        };
        let zone = |t: Tk| raw(t, seq::ZONE).map_or(0, |v| v.round().max(0.0) as usize);
        // Une image, et ce que le fil audio a dit.
        let see = |a: &mut App, held: Option<Chord>| {
            selftest_wait(|| {
                let g = r.xc_gmem(seq::GMEM);
                let z = a.fxc.tk.map_or(0, zone);
                let v = g.map_or(-1.0, |g| g.read(seq::zone(z) + seq::Z_HELD));
                v == held.map_or(0.0, |c| c.pack() + 1.0)
            });
            a.chords_frame();
            a.fxc.view.mark_full();
            a.fxc_render(true);
            a.fxc.chords.held == held && a.fxc.chords.notes.is_empty() == held.is_none()
        };
        let list = |a: &App| -> Vec<(u8, u8)> {
            let p = a.fxc.seq.as_ref().map(chordui::prog_of);
            p.map_or(Vec::new(), |p| p.list.iter().map(|c| (c.d, c.n)).collect())
        };
        let mut out: Vec<(&str, bool)> = Vec::new();
        let Some((ta, ga)) = fresh(self) else {
            return "chordpad FAIL no track".into();
        };
        // Une Source en Mono : elle prend ce qu'il faut de voix.
        let poly = |a: &App| {
            let v = a
                .fxc_source_fx()
                .map(|f| r.xc_get(ta, f, cp_source::p::POLY));
            v.map_or(0, cp_source::poly_of)
        };
        if let Some(f) = self.fxc_source_add() {
            r.xc_set(ta, f, cp_source::p::POLY, 0.0);
        }
        selftest_wait(|| poly(self) == 1);
        let mono = poly(self) == 1;
        click(self, P::Start);
        self.fxc.view.show_panel("chords");
        out.push((
            "start",
            raw(ta, seq::PLAYER) == Some(1.0) && raw(ta, 0) == Some(0.0),
        ));
        out.push(("zone", selftest_wait(|| zone(ta) > 0)));
        out.push(("quiet", see(self, None)));
        let pads = self
            .fxc
            .seq
            .as_ref()
            .map(|j| chordui::key_of(j).pads(Col::Triad).to_vec())
            .unwrap_or_default();
        let (Some(c0), Some(c5)) = (pads.first().copied(), pads.get(5).copied()) else {
            return "chordpad FAIL no pads".into();
        };
        self.fxc_act(Act::Hear(Hear::Hold(c0)));
        out.push(("hold", see(self, Some(c0))));
        // On l'entend, sans l'avance de REAPER.
        out.push(("sound", selftest_wait(|| r.track_peak(&ga) > 1e-3)));
        out.push(("voices", mono && selftest_wait(|| poly(self) >= 5)));
        out.push(("live", r.xc_track_value(ta, "I_PERFFLAGS") as i32 & 2 != 0));
        self.fxc_act(Act::Hear(Hear::Off));
        out.push(("off", see(self, None)));
        // REC, a l'arret : l'un apres l'autre, de la duree choisie.
        self.fxc.view.play.rec = true;
        for c in [c0, c5] {
            self.fxc_act(Act::Hear(Hear::Hold(c)));
            see(self, Some(c));
            self.fxc_act(Act::Hear(Hear::Off));
            see(self, None);
        }
        let n = cp_fxcview::chordpad::LENS[usize::from(self.fxc.view.play.len)];
        out.push(("rec", list(self) == [(c0.d, n), (c5.d, n)]));
        // Un accord de la ligne : on l'entend, il ne s'ecrit pas.
        self.fxc_act(Act::Hear(Hear::Cell(1)));
        out.push(("cell", see(self, Some(c5.long(n)))));
        self.fxc_act(Act::Hear(Hear::Off));
        out.push(("once", see(self, None) && list(self).len() == 2));
        self.fxc.view.play.rec = false;
        // UN SEUL ACCORD descend d'une octave : le clip le dit, l'autre reste.
        let played = Take {
            chords: true,
            looped: false,
        };
        let clip = |a: &App| -> Vec<(i64, i32)> {
            let c = a.chords_clip(&ga, &[0], played);
            c.map_or(Vec::new(), |c| {
                let n = c.notes.iter();
                n.map(|n| ((n.start * 768.0).round() as i64, i32::from(n.pitch)))
                    .collect()
            })
        };
        let was = clip(self);
        let p0 = self.fxc.seq.as_ref().map(chordui::prog_of);
        let mut p = p0.clone().unwrap_or_default();
        if let Some(c) = p.list.first_mut() {
            c.oct = -1;
        }
        self.fxc_act(Act::Chords(Box::new(p.clone())));
        let now = clip(self);
        // La basse reste ; tout le second accord aussi.
        let of_first = |l: &[(i64, i32)], first: bool| -> Vec<i32> {
            let l = l.iter().filter(|n| (n.0 == 0) == first);
            l.map(|n| n.1).collect()
        };
        let (a, b) = (of_first(&was, true), of_first(&now, true));
        out.push((
            "height",
            a.len() >= 3
                && a.iter()
                    .rev()
                    .zip(b.iter().rev())
                    .take(3)
                    .all(|(a, b)| *b == a - 12)
                && of_first(&was, false).len() >= 3
                && of_first(&was, false) == of_first(&now, false),
        ));
        let heights = format!("{a:?}>{b:?}").replace(' ', "");
        self.fxc_act(Act::Hear(Hear::Cell(0)));
        let low = p.list.first().copied().unwrap_or(c0);
        out.push(("low", see(self, Some(low))));
        self.fxc_act(Act::Hear(Hear::Off));
        out.push(("lowoff", see(self, None)));
        self.fxc_act(Act::Chords(Box::new(p0.unwrap_or_default())));
        // LE RYTHME EN COUPS : un geste s'entend sans toucher le curseur, son
        // lacher l'ecrit ; Ctrl+Z le rend ; le clip le joue.
        let of = |l: &[(u16, u16)]| Rhythm {
            len: Rhythm::BAR,
            hits: l
                .iter()
                .map(|&(at, len)| Hit {
                    at,
                    len,
                    force: 100,
                })
                .collect(),
        };
        let shown = |a: &mut App, want: &Rhythm| {
            selftest_wait(|| {
                a.chords_frame();
                a.fxc.chords.asked.is_none() && a.fxc.chords.rhythm.as_ref() == Some(want)
            })
        };
        if let Some((t, fx)) = self.fxc_js(cp_fxcview::panels::SEQ) {
            let mut q = Pattern::from_params(|p| r.xc_get_raw(t, fx, p).0);
            q.set_hands(&cp_fxc::chords::Hands {
                how: How::Rhythm,
                ..q.hands()
            });
            for (i, v) in q.0.iter().enumerate() {
                let p = Pattern::param_of(i);
                if raw(t, p) != Some(*v) {
                    r.xc_set_raw(t, fx, p, *v);
                }
            }
        }
        self.fxc_read_values(true);
        let one = of(&[(0, 64), (64, 64), (128, 64), (384, 24), (408, 24)]);
        let two = of(&[(0, 200), (411, 33)]);
        self.fxc_act(Act::SeqHits(Box::new(one.clone()), true));
        out.push(("hits", shown(self, &one)));
        let token = raw(ta, seq::RHYTHM);
        out.push(("hitclip", {
            let n = clip(self).len();
            n > 0 && n % one.hits.len() == 0 && n != was.len()
        }));
        r.xc_undo_point("CPC test: a rhythm");
        self.fxc_act(Act::SeqHits(Box::new(two.clone()), false));
        out.push(("live", shown(self, &two) && raw(ta, seq::RHYTHM) == token));
        self.fxc_act(Act::SeqHits(Box::new(two.clone()), true));
        out.push(("kept", shown(self, &two) && raw(ta, seq::RHYTHM) != token));
        r.xc_undo_point("CPC test: another rhythm");
        r.main_on_command(40029);
        let back = (shown(self, &one), raw(ta, seq::RHYTHM) == token);
        out.push(("hitundo", back == (true, true)));
        self.fxc_reload_if_changed();
        self.fxc_scan_chain();
        self.fxc_sync_tick(false);
        // GLOBAL : une autre piste la suit, la montre, l'edite.
        click(self, P::Global);
        out.push((
            "global",
            self.fxc
                .chords
                .global
                .as_ref()
                .is_some_and(|g| g.guid == ga),
        ));
        let mut item = false;
        if let Some((tb, gb)) = fresh(self) {
            click(self, P::Start);
            selftest_wait(|| zone(tb) > 0);
            let own = list(self).is_empty();
            click(self, P::From(true));
            out.push(("follow", own && list(self) == [(c0.d, n), (c5.d, n)]));
            let to = r
                .xc_gmem(seq::GMEM)
                .map_or(-1.0, |g| g.read(seq::zone(zone(tb)) + seq::Z_FOLLOW));
            out.push(("told", to == zone(ta) as f64 && zone(ta) != zone(tb)));
            let mut p = self
                .fxc
                .seq
                .as_ref()
                .map(chordui::prog_of)
                .unwrap_or_default();
            p.list.push(Chord::new(3, TRI, 8));
            self.fxc_act(Act::Chords(Box::new(p)));
            let count = Pattern::param_of(at::CHORDS + 2);
            out.push((
                "edit",
                raw(ta, count) == Some(3.0) && raw(tb, count) == Some(0.0),
            ));
            // Le clip : les accords suivis, un item, sur la piste d'a cote ;
            // sur la sienne, ses accords se taisent.
            let take = Take {
                chords: true,
                looped: false,
            };
            let want = self
                .chords_clip(&gb, &[0], take)
                .map_or(0, |c| c.notes.len());
            let got = self
                .chords_insert(&[0], take, &ga, 0.0)
                .and_then(|i| r.ed_notes(&i))
                .map_or(0, |v| v.len());
            item = want >= 9 && got == want;
            out.push(("yields", {
                self.chords_insert(&[0], take, &gb, 0.0);
                raw(tb, seq::PLAYER) == Some(4.0) && raw(ta, seq::PLAYER) == Some(3.0)
            }));
            click(self, P::From(false));
            out.push(("own", list(self).is_empty()));
            for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
                r.xc_set_track_value(o, "I_SELECTED", (o == ta || o == tb) as u8 as f64);
            }
        }
        out.push(("item", item));
        self.fxc.dirty_at = None;
        self.fxc.view.patch.on = patch;
        self.fxc.view.layout = layout;
        self.fxc.view.play.rec = rec;
        self.fxc_arrive(prev.0, prev.1);
        self.fxc.locked = prev.2;
        r.main_on_command(40005);
        self.chords_scan();
        self.fxc_sync_tick(false);
        let ok = out.iter().all(|o| o.1) && self.fxc.chords.global.is_none();
        let list: Vec<String> = out
            .iter()
            .map(|(k, v)| format!("{k}={}", *v as u8))
            .collect();
        format!(
            "chordpad {} {} heights={heights} back={back:?}",
            if ok { "OK" } else { "FAIL" },
            list.join(" ")
        )
    }

    /// LES LOTS D'EFFETS sur une piste neuve : un tirage de trois, un garde,
    /// un autre tirage, le retour (l'etat et le lien reviennent), Ctrl+Z, une
    /// tuile seule, tout retirer, garder.
    fn fxc_selftest_batch(&mut self) -> String {
        use cp_fxcview::batch as bar;
        let r = self.r;
        let prev = (self.fxc.tk, self.fxc.guid.clone(), self.fxc.locked);
        let Some(t) = r.xc_insert_track_end() else {
            return "batch FAIL no track".into();
        };
        r.xc_set_track_name(t, TRACK);
        for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
            r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
        }
        if self.fxc.win.is_none() {
            self.fxc_open();
        }
        let patch = std::mem::replace(&mut self.fxc.view.patch.on, false);
        let his = self.fxc_test_roll_sets();
        let pool = std::mem::take(&mut self.fxc.batch_pool);
        self.fxc.roll.batch = 3;
        let track = r.xc_guid(t).unwrap_or_default();
        self.fxc_arrive(Some(t), track.clone());
        self.fxc.locked = true;
        let click = |a: &mut App, c: Ctl| a.fxc_act(Act::Click(c, Mods::default()));
        click(self, Ctl::StartSynth);
        // Un effet a lui : aucun tirage n'y touche.
        let own = r
            .xc_fx_add(t, "JS:CP FX Constellation/CP_FC_Reverb.jsfx", None)
            .and_then(|i| r.xc_fx_guid(t, i))
            .unwrap_or_default();
        self.fxc_scan_chain();
        self.fxc_sync_tick(false);
        type Shot = (Vec<String>, Vec<bool>, (Option<usize>, usize));
        // Les tuiles (leurs GUID), les cadenas, le rang.
        let tiles = |a: &App| -> Shot {
            let it = a.fxc.rows.iter().filter(|r| r.tile.is_some());
            (
                it.clone().map(|r| r.guid.clone()).collect(),
                it.map(|r| r.tile == Some(true)).collect(),
                a.fxc.batch_at,
            )
        };
        // Les reglages (un vu-metre s'ecrit seul, a chaque bloc : il ne compte
        // pas).
        let vals = |g: &str| -> Vec<f64> {
            r.xc_fx_index(t, g)
                .map(|i| {
                    (0..r.xc_param_count(t, i))
                        .map(
                            |p| match cp_fxc::house::is_meter(&r.xc_param_name(t, i, p)) {
                                true => 0.0,
                                false => r.xc_get(t, i, p),
                            },
                        )
                        .collect()
                })
                .unwrap_or_default()
        };
        let near = |a: &[f64], b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
        };
        // Ce qui n'est pas revenu, par son nom.
        let off = |g: &str, b: &[f64]| -> Vec<String> {
            let Some(i) = r.xc_fx_index(t, g) else {
                return vec!["gone".into()];
            };
            let a = vals(g);
            let same = |k: usize| match (a.get(k), b.get(k)) {
                (Some(x), Some(y)) => (x - y).abs() < 1e-3,
                _ => false,
            };
            (0..a.len().max(b.len()))
                .filter(|k| !same(*k))
                .map(|k| format!("{}.{}", r.xc_fx_name(t, i), r.xc_param_name(t, i, k)))
                .map(|n| n.replace(' ', "_"))
                .collect()
        };
        let on = |g: &str| r.xc_fx_index(t, g).is_some_and(|i| r.xc_fx_enabled(t, i));
        let undo = |a: &mut App| {
            r.main_on_command(40029);
            a.fxc_reload_if_changed();
            a.fxc_scan_chain();
            a.fxc_sync_tick(false);
        };
        r.xc_undo_point("CPC test: before a batch");
        let own_was = vals(&own);
        let base = r.xc_fx_count(t);
        let t0 = std::time::Instant::now();
        click(self, Ctl::Batch(bar::ROLL));
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let a = tiles(self);
        let mut out = vec![(
            "three",
            a.0.len() == 3 && a.2 == (Some(0), 1) && r.xc_fx_count(t) == base + 3,
        )];
        out.push(("on", a.0.iter().all(|g| on(g))));
        out.push(("step", r.xc_undo_label() == "WorkStation: batch of FX"));
        let place = |g: &str| r.xc_fx_index(t, g).unwrap_or(0);
        out.push(("after", a.0.iter().all(|g| place(g) > place(&own))));
        // Un bouton de la deuxieme tuile mene par une forme ; la premiere
        // gardee.
        self.mods_add(cp_fxc::mods::Cat::Shape);
        let k = self
            .fxc
            .rows
            .iter()
            .find(|r| Some(&r.guid) == a.0.get(1))
            .and_then(|r| r.params.first())
            .map(|p| p.key.clone())
            .unwrap_or_default();
        if let Some((_, p)) = cp_fxc::model::split_pkey(&k) {
            let g = a.0[1].clone();
            let ps = self.fxc.t.param_mut(&k);
            (ps.base, ps.range) = (0.4, 0.0);
            let _ = ps.add_source(301);
            self.fxc_apply();
            // (Au plus juste : un tirage tombe pres de 0,4 ne vaut pas la base.)
            selftest_wait(|| (vals(&g).get(p).copied().unwrap_or(0.0) - 0.4).abs() < 2e-4);
        }
        let led = |a: &App, g: &str| {
            let p = cp_fxc::model::split_pkey(&k).map_or(0, |x| x.1);
            a.fxc.t.params.get(&pkey(g, p)).is_some_and(|s| s.sel)
                && r.xc_fx_index(t, g).is_some_and(|i| {
                    r.xc_cfg(t, i, &format!("param.{p}.plink.active"))
                        .as_deref()
                        == Some("1")
                })
        };
        out.push(("link", a.0.get(1).is_some_and(|g| led(self, g))));
        if let Some(g) = a.0.first() {
            click(self, Ctl::BatchTile(g.clone(), 0));
        }
        // Le Wet de la troisieme baisse : il revient aussi.
        if let Some(i) = a.0.get(2).and_then(|g| r.xc_fx_index(t, g)) {
            r.xc_set(t, i, r.xc_param_count(t, i).saturating_sub(2), 0.7);
        }
        let kept: Vec<Vec<f64>> = a.0.iter().map(|g| vals(g)).collect();
        r.xc_undo_point("CPC test: before a second batch");
        click(self, Ctl::Batch(bar::ROLL));
        let b = tiles(self);
        out.push((
            "again",
            b.0.len() == 3
                && b.2 == (Some(1), 2)
                && b.0.first() == a.0.first()
                && b.1 == [true, false, false]
                && !b.0[1..].iter().any(|g| a.0.contains(g))
                && r.xc_fx_count(t) == base + 3 + 1,
        ));
        out.push((
            "locked",
            a.0.first().is_some_and(|g| near(&vals(g), &kept[0])),
        ));
        // Le retour : les memes reglages, le lien, sous un autre GUID.
        click(self, Ctl::Batch(bar::PREV));
        self.fxc_sync_tick(false);
        let c = tiles(self);
        selftest_wait(|| c.0.get(1).is_some_and(|g| near(&vals(g), &kept[1])));
        out.push((
            "back",
            c.0.len() == 3
                && c.2 == (Some(0), 2)
                && (0..3).all(|i| near(&vals(&c.0[i]), &kept[i]))
                && c.0.iter().all(|g| on(g)),
        ));
        let lost: Vec<String> = (c.0.iter().zip(&kept))
            .flat_map(|(g, k)| off(g, k))
            .collect();
        out.push(("relink", c.0.get(1).is_some_and(|g| led(self, g))));
        // Ctrl+Z : le deuxieme lot.
        undo(self);
        let d = tiles(self);
        out.push(("undo", d.0 == b.0 && d.2 == (Some(1), 2)));
        // Une seule tuile, sur place ; Ctrl+Z.
        if let Some(g) = d.0.get(1).cloned() {
            click(self, Ctl::BatchTile(g, 1));
        }
        let e = tiles(self);
        out.push((
            "one",
            e.0.len() == 3 && e.0[0] == d.0[0] && e.0[1] != d.0[1] && e.0[2] == d.0[2],
        ));
        undo(self);
        out.push(("one_undo", tiles(self).0 == d.0));
        // Tout retirer ; Ctrl+Z.
        self.fxc_batch_out(cp_ui::pop::BatchOut::Drop);
        out.push((
            "drop",
            tiles(self).0.is_empty() && r.xc_fx_count(t) == base + 1 && self.fxc.batch_at.1 == 0,
        ));
        undo(self);
        out.push(("drop_undo", tiles(self).0 == d.0));
        // Garder : des effets comme les autres ; le lot d'apres s'ajoute.
        click(self, Ctl::Batch(bar::KEEP));
        out.push((
            "keep",
            tiles(self).0.is_empty() && d.0.iter().all(|g| on(g)),
        ));
        click(self, Ctl::Batch(bar::ROLL));
        let f = tiles(self);
        out.push((
            "next",
            f.0.len() == 3 && f.2 == (Some(0), 1) && d.0.iter().all(|g| on(g)),
        ));
        out.push(("own", near(&vals(&own), &own_was)));
        let names: Vec<String> =
            f.0.iter()
                .filter_map(|g| Some(r.xc_fx_name(t, r.xc_fx_index(t, g)?).replace(' ', "_")))
                .collect();
        // La piste part, la suite du test retrouve la sienne.
        self.fxc.batches.remove(&track);
        self.fxc.batch_pool = pool;
        self.fxc.roll = his;
        self.fxc.dirty_at = None;
        self.fxc.view.patch.on = patch;
        self.fxc_arrive(prev.0, prev.1);
        self.fxc.locked = prev.2;
        for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
            r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
        }
        r.main_on_command(40005);
        self.fxc_sync_tick(false);
        let ok = out.iter().all(|o| o.1);
        let list: Vec<String> = out
            .iter()
            .map(|(k, v)| format!("{k}={}", *v as u8))
            .collect();
        format!(
            "batch {} {} ms={ms:.0} last={} lost={}",
            if ok { "OK" } else { "FAIL" },
            list.join(" "),
            names.join(","),
            lost.join(",")
        )
    }

    /// CHANGER DE PISTE DANS LA BARRE, sur trois pistes neuves (la premiere
    /// est un dossier, la deuxieme n'a pas de nom) : les fleches, la molette,
    /// Alt + fleche, la liste qu'on filtre ; le verrou reste, se voit, suit
    /// la navigation ; la maitre. Rien de tout cela n'est un pas
    /// d'annulation. Puis renommer, et une piste neuve (un pas chacun). Les
    /// pistes du test partent a la fin.
    fn fxc_selftest_nav(&mut self) -> String {
        use crate::fxc_settings::POP_TRACKS;
        use cp_sys::fxb::MASTER;
        use cp_ui::pop::{NEW_TRACK, Out};
        use cp_ui::vk;
        let r = self.r;
        let prev = (self.fxc.tk, self.fxc.guid.clone(), self.fxc.locked);
        let mut g: Vec<String> = Vec::new();
        for (name, fold) in [("CPC nav 1", 1.0), ("", 0.0), ("CPC nav 3", -1.0)] {
            let Some(t) = r.xc_insert_track_end() else {
                return "nav FAIL no track".into();
            };
            r.xc_set_track_name(t, name);
            r.xc_set_track_value(t, "I_FOLDERDEPTH", fold);
            g.push(r.xc_guid(t).unwrap_or_default());
        }
        if self.fxc.win.is_none() {
            self.fxc_open();
        }
        self.fxc.locked = false;
        r.xc_undo_point("CPC test: three tracks");
        let label = r.xc_undo_label();
        let tracks = || (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i));
        // La vue et REAPER sur cette piste, elle seule choisie.
        let on = |a: &App, g: &str| {
            let sel = tracks().filter(|t| r.xc_track_value(*t, "I_SELECTED") != 0.0);
            a.fxc.guid == g
                && r.fx_selected_track().as_deref() == Some(g)
                && sel.count() == (g != MASTER) as usize
        };
        let click = |a: &mut App, c: Ctl| a.fxc_act(Act::Click(c, Mods::default()));
        let key = |a: &mut App, k: u32, alt: bool| {
            let mods = Mods {
                alt,
                ..Mods::default()
            };
            let ev = Ev::Key {
                vk: k,
                mods,
                text: None,
            };
            if let Some(act) = a.fxc.view.event(&ev) {
                a.fxc_act(act);
            }
        };
        let typed = |a: &mut App, s: &str| {
            for c in s.chars() {
                a.fxc.view.event(&Ev::Char(c));
            }
        };
        let beats = |a: &mut App| {
            for _ in 0..6 {
                a.fxc_tick();
            }
        };
        let shows = |a: &mut App, c: Ctl| {
            a.fxc.view.mark_full();
            a.fxc_render(true);
            a.fxc.view.items().iter().any(|i| i.ctl == c)
        };
        self.fxc_go(&g[0]);
        let mut out = vec![("go", on(self, &g[0]))];
        let t0 = std::time::Instant::now();
        click(self, Ctl::TrackNext);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        out.push(("next", on(self, &g[1])));
        click(self, Ctl::TrackPrev);
        out.push(("prev", on(self, &g[0])));
        // La molette s'arrete a la derniere piste ; une fleche fait le tour.
        for _ in 0..4 {
            self.fxc_act(Act::TrackStep { by: 1, wrap: false });
        }
        out.push(("wheel", on(self, &g[2])));
        key(self, vk::LEFT, true);
        out.push(("key", on(self, &g[1])));
        key(self, vk::RIGHT, true);
        click(self, Ctl::TrackNext);
        let first = self.fxc.guid.clone();
        click(self, Ctl::TrackPrev);
        out.push(("wrap", first != g[2] && on(self, &g[2])));
        // La liste : la suite des pistes, ce qu'on tape, Entree.
        click(self, Ctl::TrackField);
        let names = self.fxc.view.pop.as_ref().map(|p| p.track_names());
        let names = names.unwrap_or_default();
        let nameless = format!("Track {}", r.xc_track_count() - 1);
        let tail = ["CPC nav 1", nameless.as_str(), "CPC nav 3"];
        out.push((
            "list",
            names.first().is_some_and(|n| n == "Master") && names.ends_with(&tail.map(Into::into)),
        ));
        typed(self, "nav 1");
        key(self, vk::RETURN, false);
        out.push(("pick", on(self, &g[0]) && self.fxc.view.pop.is_none()));
        // Verrouillee, REAPER ailleurs : elle reste, elle le dit ; la fleche
        // emmene le verrou ; la puce rejoint REAPER.
        click(self, Ctl::Lock);
        r.select_only_track(&g[2]);
        beats(self);
        let away = self.fxc.nav.away.as_ref().map(|t| t.name.clone());
        out.push((
            "lock",
            self.fxc.guid == g[0]
                && away.as_deref() == Some("CPC nav 3")
                && shows(self, Ctl::TrackAway),
        ));
        click(self, Ctl::TrackNext);
        beats(self);
        out.push((
            "lock_moves",
            on(self, &g[1]) && self.fxc.locked && self.fxc.nav.away.is_none(),
        ));
        r.select_only_track(&g[2]);
        beats(self);
        click(self, Ctl::TrackAway);
        out.push((
            "join",
            on(self, &g[2]) && self.fxc.locked && !shows(self, Ctl::TrackAway),
        ));
        click(self, Ctl::Lock);
        // La maitre, par la liste ; le battement ne la quitte pas.
        click(self, Ctl::TrackField);
        typed(self, "master");
        key(self, vk::RETURN, false);
        beats(self);
        out.push(("master", on(self, MASTER)));
        out.push(("no_undo", r.xc_undo_label() == label));
        // Renommer celle qui n'a pas de nom : la saisie part vide.
        self.fxc_go(&g[1]);
        self.fxc_act(Act::TrackName);
        typed(self, "CPC nav 2");
        key(self, vk::RETURN, false);
        let shown = self.fxc.nav.shown.as_ref().map(|t| t.name.clone());
        out.push((
            "rename",
            shown.as_deref() == Some("CPC nav 2") && r.xc_undo_label() == "Rename track",
        ));
        // Une piste neuve, au bout, montree tout de suite.
        let n = r.xc_track_count();
        self.fxc_act(Act::Pop(POP_TRACKS, Out::Pick(NEW_TRACK)));
        let new = self.fxc.guid.clone();
        out.push((
            "new",
            r.xc_track_count() == n + 1
                && !g.contains(&new)
                && on(self, &new)
                && r.xc_undo_label() == "New track",
        ));
        // Les pistes partent, la suite du test retrouve la sienne.
        let made = |t: Tk| r.xc_guid(t).is_some_and(|x| g.contains(&x) || x == new);
        self.fxc.dirty_at = None;
        self.fxc_arrive(prev.0, prev.1);
        self.fxc.locked = prev.2;
        for t in tracks() {
            r.xc_set_track_value(t, "I_SELECTED", made(t) as u8 as f64);
        }
        // 40005 : supprimer les pistes choisies.
        r.main_on_command(40005);
        self.fxc_sync_tick(false);
        let ok = out.iter().all(|o| o.1);
        let list: Vec<String> = out
            .iter()
            .map(|(k, v)| format!("{k}={}", *v as u8))
            .collect();
        format!(
            "nav {} {} ms={ms:.1}",
            if ok { "OK" } else { "FAIL" },
            list.join(" ")
        )
    }

    /// LA COURSE DE CHAQUE CURSEUR A NOUS EST CELLE DE REAPER : son defaut
    /// normalise, et la valeur de deux positions, dans tous les effets maison
    /// et le sequenceur, contre [`cp_fxc::jsfx::Slider`]. Rien ne se dessine.
    fn fxc_selftest_laws(&mut self) -> String {
        use cp_fxc::jsfx::Shape;
        let r = self.r;
        let all = || (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i));
        let sel: Vec<Tk> = all()
            .filter(|o| r.xc_track_value(*o, "I_SELECTED") > 0.0)
            .collect();
        let Some(t) = r.xc_insert_track_end() else {
            return "laws FAIL no track".into();
        };
        r.xc_set_track_name(t, TRACK);
        let (mut n, mut bad) = (0, Vec::new());
        let mut check = |title: &str, add: &str, sl: &[cp_fxc::jsfx::Slider]| {
            let Some(fx) = r.xc_fx_add(t, add, None) else {
                bad.push(format!("{title}:absent"));
                return;
            };
            for (p, s) in sl.iter().enumerate() {
                // (Un vu-metre et le canal d'accords du Seq s'ecrivent seuls, a
                // chaque bloc ; une loi inconnue ne se dit pas.)
                let own = ["(meter)", "Chords Channel"];
                if s.shape == Shape::Other || own.iter().any(|o| s.label.contains(o)) {
                    continue;
                }
                n += 1;
                let (got, want) = (r.xc_get(t, fx, p), s.norm_default().unwrap_or(-1.0));
                if (got - want).abs() > 2e-3 {
                    bad.push(format!("{title}.{p}:{got:.4}/{want:.4}"));
                }
                let was = got;
                for v in [0.2, 0.7] {
                    r.xc_set(t, fx, p, v);
                    // (GetParam parle dans la forme : ln v, racine de v.)
                    let got = r.xc_get_raw(t, fx, p).0;
                    let got = match s.shape {
                        Shape::Log => got.exp(),
                        Shape::Sqr => got * got.abs(),
                        _ => got,
                    };
                    let want = s.value(v).unwrap_or(-1.0);
                    // Une liste se pose sur un entier.
                    let list = got.fract() == 0.0 && (got - want).abs() <= 0.501;
                    let near = 1e-3 * (s.hi - s.lo).max(want.abs() * 10.0);
                    if !list && (got - want).abs() > near {
                        bad.push(format!("{title}.{p}@{v}:{got:.3}/{want:.3}"));
                    }
                }
                r.xc_set(t, fx, p, was);
            }
            r.xc_fx_delete(t, fx);
        };
        for k in cp_fxc::house::ALL {
            let add = format!("JS:CP FX Constellation/{}", k.spec().file);
            check(k.spec().title, &add, k.sliders());
        }
        let seq = crate::fxc_sync::own_sliders(crate::fxc_sync::JS_SEQ);
        check("Seq", cp_fxc::slots::seq::ADD, seq);
        // La piste part (40005 : les pistes choisies), le choix revient.
        for o in all() {
            r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
        }
        r.main_on_command(40005);
        for o in sel {
            r.xc_set_track_value(o, "I_SELECTED", 1.0);
        }
        format!(
            "laws {} sliders={n} bad={} {}",
            if bad.is_empty() { "OK" } else { "FAIL" },
            bad.len(),
            bad.join(" ")
        )
    }

    /// Les reglages de ROLL du test (les effets suivis, un tirage doux) ;
    /// rend les siens, a remettre.
    fn fxc_test_roll_sets(&mut self) -> cp_fxc::rollkind::RollSets {
        let plain = cp_fxc::roll::Settings::default();
        std::mem::replace(&mut self.fxc.roll, plain.into())
    }

    /// LES TROIS CARACTERES DE ROLL, sur une piste a lui (la Source, un
    /// reverb) : chacun se choisit, tire en UN pas d'annulation, et signe sa
    /// tuile ; les pas de Musical restent des degres, sa transposition garde
    /// la gamme ; Apocalypse pose aussi trois effets (« + 3 FX »). L'histoire
    /// rend le caractere et le lot, Ctrl+Z la piste d'avant.
    fn fxc_selftest_kinds(&mut self) -> String {
        use cp_fxc::rollall::{Op, UNDO_ROLL};
        use cp_fxc::rollear;
        use cp_fxc::rollkind::{KINDS, RollKind};
        let r = self.r;
        let prev = (self.fxc.tk, self.fxc.guid.clone(), self.fxc.locked);
        let Some(t) = r.xc_insert_track_end() else {
            return "kinds FAIL no track".into();
        };
        r.xc_set_track_name(t, TRACK);
        for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
            r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
        }
        if self.fxc.win.is_none() {
            self.fxc_open();
        }
        let patch = std::mem::replace(&mut self.fxc.view.patch.on, false);
        let his = std::mem::take(&mut self.fxc.roll);
        let pool = std::mem::take(&mut self.fxc.batch_pool);
        let track = r.xc_guid(t).unwrap_or_default();
        self.fxc_arrive(Some(t), track.clone());
        self.fxc.locked = true;
        let click = |a: &mut App, c: Ctl| a.fxc_act(Act::Click(c, Mods::default()));
        click(self, Ctl::StartSynth);
        // La gamme de Musical se lit dans son sequenceur.
        self.fxc_seq_add();
        let own = r
            .xc_fx_add(t, "JS:CP FX Constellation/CP_FC_Reverb.jsfx", None)
            .and_then(|i| r.xc_fx_guid(t, i))
            .unwrap_or_default();
        let settle = |a: &mut App| {
            a.fxc_scan_chain();
            a.fxc_sync_tick(false);
            a.fxc_read_values(true);
        };
        settle(self);
        let tiles = |a: &App| -> Vec<String> {
            let it = a.fxc.rows.iter().filter(|r| r.tile.is_some());
            it.map(|r| r.guid.clone()).collect()
        };
        let mine = |a: &App| {
            let user = a.fxc.rows.iter().filter(|x| x.guid == own).count();
            user == 1 && a.fxc.rows.len() == 1 + tiles(a).len()
        };
        let mut out: Vec<(String, bool)> = Vec::new();
        let mut snaps = Vec::new();
        let mut ms = 0.0f64;
        for k in KINDS {
            self.fxc_act(Act::Roll(Op::Kind(k)));
            if k == RollKind::Apocalypse {
                self.fxc_act(Act::Roll(Op::FxCount(3)));
            }
            r.xc_undo_point("CPC test: before a kind");
            let was = self.fxc_roll_snap(None);
            let t0 = std::time::Instant::now();
            click(self, Ctl::Roll);
            ms = ms.max(t0.elapsed().as_secs_f64() * 1000.0);
            let label = r.xc_undo_label() == UNDO_ROLL;
            std::thread::sleep(std::time::Duration::from_millis(120));
            settle(self);
            let key = k.key();
            out.push((format!("{key}_step"), label));
            let now = self.fxc_roll_snap(None);
            out.push((format!("{key}_moved"), now.vals != was.vals));
            let h = self.fxc.hist.get(&track);
            let sign = h.and_then(|h| h.current()?.kind);
            out.push((format!("{key}_sign"), sign == Some(k)));
            let n = if k == RollKind::Apocalypse { 3 } else { 0 };
            out.push((format!("{key}_fx"), tiles(self).len() == n && mine(self)));
            if k == RollKind::Musical {
                let ctx = self.fxc_roll_ctx();
                let j = self.fxc.seq.clone();
                let raw = |p: usize| j.as_ref().map_or(0.5, |j| j.r(p));
                let b = panels::lane_base(1);
                let whole =
                    j.is_some() && (0..16).all(|i| (raw(b + i) - raw(b + i).round()).abs() < 1e-6);
                let tr = raw(9).round() as i32;
                out.push(("mus_key".into(), whole && ctx.shifts(tr)));
            }
            snaps.push(now);
        }
        // Le retour : le caractere, le lot, les reglages.
        // Une forme nee d'un tirage reste ; le reste se compare comme ROLL le
        // fait lui-meme.
        let off = |a: &App, i: usize| -> Option<String> {
            let e = a.fxc.hist.get(&track)?.entries.get(i)?;
            let loose = a.fxc_roll_loose();
            let now = cp_fxc::rollall::Snap {
                vals: a.fxc_roll_snap(None).vals,
                ..e.snap.clone()
            };
            rollear::differs(&now, &e.snap, &|k| loose.contains(k))
        };
        let last = tiles(self);
        let mut pre = None;
        let mut why = Vec::new();
        for (i, k, n) in [
            (1, RollKind::Musical, 0),
            (3, RollKind::Apocalypse, 3),
            (0, RollKind::Apocalypse, 0),
            (3, RollKind::Apocalypse, 3),
        ] {
            pre = Some(self.fxc_roll_snap(None));
            self.fxc_act(Act::RollBack(i));
            std::thread::sleep(std::time::Duration::from_millis(120));
            settle(self);
            let at = format!("back{i}_{n}");
            out.push((format!("{at}_kind"), self.fxc.roll.kind() == k));
            out.push((format!("{at}_fx"), tiles(self).len() == n && mine(self)));
            let d = off(self, i);
            out.push((format!("{at}_vals"), d.is_none()));
            if let Some(d) = d {
                why.push(format!("{at}:{d}").replace(' ', "_"));
            }
        }
        out.push(("back_new".into(), tiles(self) != last));
        // Un seul Ctrl+Z : tout ce que le retour a remis repart.
        r.main_on_command(40029);
        self.fxc_reload_if_changed();
        std::thread::sleep(std::time::Duration::from_millis(120));
        settle(self);
        out.push(("undo".into(), tiles(self).is_empty() && mine(self)));
        // Une forme nee d'un tirage reste a la piste : l'etat d'avant ce
        // retour, pas celui du depart.
        let loose = self.fxc_roll_loose();
        let far = pre
            .and_then(|f| rollear::differs(&self.fxc_roll_snap(None), &f, &|k| loose.contains(k)));
        out.push(("undo_vals".into(), far.is_none()));
        self.fxc.batches.remove(&track);
        self.fxc.hist.remove(&track);
        self.fxc.batch_pool = pool;
        self.fxc.roll = his;
        self.fxc.dirty_at = None;
        self.fxc.view.patch.on = patch;
        self.fxc_arrive(prev.0, prev.1);
        self.fxc.locked = prev.2;
        for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
            r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
        }
        r.main_on_command(40005);
        self.fxc_sync_tick(false);
        let ok = out.iter().all(|o| o.1);
        let bad: Vec<&str> = out.iter().filter(|o| !o.1).map(|o| o.0.as_str()).collect();
        format!(
            "kinds {} checks={} bad={} ms={ms:.0} why={} far={}",
            if ok { "OK" } else { "FAIL" },
            out.len(),
            if bad.is_empty() {
                "-".into()
            } else {
                bad.join(",")
            },
            why.join(","),
            far.map_or("-".into(), |d| d.replace(' ', "_")),
        )
    }

    /// Le scenario principal, avec les reglages de ROLL par defaut : ceux de
    /// Cedric (jusqu'a 40 parametres) feraient mentir le compte des
    /// parametres suivis. Les siens reviennent apres.
    fn fxc_selftest_run(&mut self) -> String {
        let his = self.fxc_test_roll_sets();
        let out = self.fxc_selftest_run_body();
        self.fxc.roll = his;
        out
    }

    fn fxc_selftest_run_body(&mut self) -> String {
        let r = self.r;
        crate::fxc_sync::install_jsfx(&r, &self.host);
        // La piste du test, choisie, avec ReaEQ.
        let Some(t) = r.xc_insert_track_end() else {
            return "run FAIL no track".into();
        };
        r.xc_set_track_name(t, TRACK);
        for i in 0..r.xc_track_count() {
            if let Some(o) = r.xc_track_index(i) {
                r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
            }
        }
        if r.xc_fx_add(t, "ReaEQ", None).is_none() {
            return "run FAIL ReaEQ".into();
        }
        let eq_guid = r.xc_fx_guid(t, 0).unwrap_or_default();
        if r.xc_fx_add(t, "ReaComp", None).is_none() {
            return "run FAIL ReaComp".into();
        }
        let comp_guid = r.xc_fx_guid(t, 1).unwrap_or_default();
        self.fxc.place = Place::Float;
        self.fxc_open();
        let guid = r.xc_guid(t).unwrap_or_default();
        self.fxc_arrive(Some(t), guid);
        self.fxc.locked = true;
        // Une piste sans WorkStation : on commence par ses effets.
        self.fxc_act(Act::Click(Ctl::StartFx, Mods::default()));
        let k0 = pkey(&eq_guid, 0);
        let k1 = pkey(&eq_guid, 1);
        let mut out = Vec::new();
        let mut ok = true;
        // 1. Suivre un parametre : le bridge arrive, le pad le mene.
        self.fxc_act(Act::Click(Ctl::Sel(k0.clone()), Mods::default()));
        self.fxc_sync_tick(false);
        let bfx = self.fxc.chain.find(FxKind::Bridge);
        let eq = self.fxc.chain.index_of(&eq_guid).unwrap_or(99);
        let l0 = self.fxc_test_link(t, eq, 0);
        let pad_ok = bfx.is_some()
            && l0.is_some_and(|(e, q)| {
                e == bfx.unwrap_or(99) as i64
                    && (bridge::X_OUT..=bridge::XY_MIX).contains(&(q as usize))
            });
        out.push(format!("pad_link={}", pad_ok as u8));
        ok &= pad_ok;
        // 1b. Une base changee hors de FX Constellation (la fenetre de
        //     l'effet, un autre script) : le modele la reprend, il ne
        //     l'ecrase pas.
        let eq = self.fxc.chain.index_of(&eq_guid).unwrap_or(99);
        r.xc_set_cfg(t, eq, "param.0.mod.baseline", "0.770000000");
        self.fxc_apply();
        let model_base = self.fxc.t.params.get(&k0).map_or(-1.0, |p| p.base);
        let link_base = r
            .xc_cfg(t, eq, "param.0.mod.baseline")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(-1.0);
        let pull_ok = (model_base - 0.77).abs() < 1e-6 && (link_base - 0.77).abs() < 1e-6;
        out.push(format!(
            "base_pull={} ({model_base:.3}/{link_base:.3})",
            pull_ok as u8
        ));
        ok &= pull_ok;
        // 2. Le pad bouge : le bridge recoit sa position.
        self.fxc_act(Act::PadPress(0.9, 0.2));
        self.fxc_act(Act::PadRelease);
        let xp = bfx.map_or(-1.0, |b| r.xc_get_raw(t, b, bridge::X_POS).0);
        let pad_moved = (xp - 0.9).abs() < 1e-6;
        out.push(format!("x_pos={xp:.3}"));
        ok &= pad_moved;
        // 3. Une forme tiree : le JSFX des formes arrive, sa forme 2
        //    s'allume, le lien lit sa sortie.
        self.fxc_act(Act::Drop(302, Ctl::Knob(k1.clone())));
        self.fxc_sync_tick(false);
        let bk = self.fxc.chain.find(FxKind::Shapes);
        let eq = self.fxc.chain.index_of(&eq_guid).unwrap_or(99);
        let l1 = self.fxc_test_link(t, eq, 1);
        let src_ok = bk.is_some() && l1 == Some((bk.unwrap_or(99) as i64, shapes::out(2) as i64));
        let on2 = bk.is_some_and(|b| r.xc_get_raw(t, b, shapes::p(2, shapes::Field::On)).0 > 0.5);
        out.push(format!(
            "shape_link={} slot2_on={}",
            src_ok as u8, on2 as u8
        ));
        ok &= src_ok && on2;
        // 4. Une deuxieme source : le Mod Mix arrive en tete, les liens
        //    suivent (le pad du parametre 0 lit toujours le bridge).
        self.fxc_act(Act::Drop(211, Ctl::Knob(k1.clone())));
        self.fxc_sync_tick(false);
        self.fxc_sync_tick(false);
        let mx = self.fxc.chain.find(FxKind::Mix);
        let eq = self.fxc.chain.index_of(&eq_guid).unwrap_or(99);
        let bfx = self.fxc.chain.find(FxKind::Bridge);
        let l1 = self.fxc_test_link(t, eq, 1);
        let l0 = self.fxc_test_link(t, eq, 0);
        let bus_ok = mx == Some(0) && l1.is_some_and(|(e, q)| e == 0 && (q as usize) < mix::BUSES);
        let in1 = mx.and_then(|m| {
            l1.and_then(|(_, b)| self.fxc_test_link(t, m, mix::input(b as usize + 1, 1)))
        });
        let in_ok = in1.is_some_and(|(e, _)| self.fxc_test_kind(t, e) == "Shapes");
        let still = l0.is_some_and(|(e, _)| Some(e as usize) == bfx);
        out.push(format!(
            "mix={} bus_link={} bus_input={} pad_link_after={}",
            mx.map_or(-1, |m| m as i64),
            bus_ok as u8,
            in_ok as u8,
            still as u8
        ));
        ok &= bus_ok && in_ok && still;
        // 4a. Un lien sur un lien : la forme 4 module la profondeur de la
        //     forme 2 sur le parametre 1 (une voie de profondeur du Mod Mix).
        if let Some(s) = self.fxc.t.param_mut(&k1).srcs.get_mut(0) {
            s.dmods.push(cp_fxc::model::Src::new(304, 0.3));
        }
        self.fxc_changed();
        self.fxc_sync_tick(false);
        let mx = self.fxc.chain.find(FxKind::Mix);
        let bk = self.fxc.chain.find(FxKind::Shapes);
        let voice = mx.and_then(|m| self.fxc_test_link(t, m, mix::dm_in(1)));
        let tgt = mx.map_or(-1.0, |m| r.xc_get_raw(t, m, mix::dm_tgt(1)).0);
        let amt = mx.map_or(-1.0, |m| r.xc_get_raw(t, m, mix::dm_amt(1)).0);
        let dmod_ok = voice == bk.map(|b| (b as i64, shapes::out(4) as i64))
            && (1.0..=64.0).contains(&tgt)
            && (amt - 0.3).abs() < 1e-3;
        out.push(format!(
            "dmod={} dm_tgt={tgt} dm_amt={amt:.3}",
            dmod_ok as u8
        ));
        ok &= dmod_ok;
        // 4b. Une source sur une macro (destination interne) ; une macro
        //     ne se mene pas elle-meme.
        self.fxc_act(Act::Drop(303, Ctl::Macro(1)));
        self.fxc_act(Act::Drop(211, Ctl::Macro(1)));
        self.fxc_sync_tick(false);
        self.fxc_sync_tick(false);
        let bfx = self.fxc.chain.find(FxKind::Bridge);
        let bk = self.fxc.chain.find(FxKind::Shapes);
        let lm = bfx.and_then(|b| self.fxc_test_link(t, b, bridge::MACRO_IN));
        let macro_ok = lm == bk.map(|k| (k as i64, shapes::out(3) as i64));
        let self_refused = self
            .fxc
            .t
            .params
            .get(&pkey(
                &r.xc_fx_guid(t, bfx.unwrap_or(0)).unwrap_or_default(),
                bridge::MACRO_IN,
            ))
            .is_some_and(|p| p.srcs.len() == 1);
        out.push(format!(
            "macro_link={} self_refused={}",
            macro_ok as u8, self_refused as u8
        ));
        ok &= macro_ok && self_refused;
        // 5. ROLL : rien ne casse, les parametres suivis restent bornes ; et
        //    une annulation ramene le modele d'avant (il vit dans la piste).
        self.fxc_save_now();
        let before_s = self.fxc_stored(t).unwrap_or_default();
        r.xc_undo_point("CPC test: before ROLL");
        let mut before_roll: Vec<String> = self.fxc.t.tracked().map(|(k, _)| k.clone()).collect();
        before_roll.sort();
        self.fxc.roll.armed = [true, true, true, true, true, false, false, false];
        self.fxc_roll(None);
        self.fxc_sync_tick(false);
        let mut after_roll: Vec<String> = self.fxc.t.tracked().map(|(k, _)| k.clone()).collect();
        after_roll.sort();
        let after_s = self.fxc_stored(t).unwrap_or_default();
        let label0 = r.xc_undo_label().replace(' ', "_");
        // 40029 : annuler.
        r.main_on_command(40029);
        let label1 = r.xc_undo_label().replace(' ', "_");
        let undone_s = self.fxc_stored(t).unwrap_or_default();
        out.push(format!(
            "undo_state={} roll_saved={} undo_before={label0} undo_after={label1}",
            (undone_s == before_s) as u8,
            (after_s != before_s) as u8,
        ));
        self.fxc_reload_if_changed();
        self.fxc_scan_chain();
        self.fxc_sync_tick(false);
        let mut undone: Vec<String> = self.fxc.t.tracked().map(|(k, _)| k.clone()).collect();
        undone.sort();
        let undo_ok = undone == before_roll;
        out.push(format!(
            "undo={} (roll changed it: {})",
            undo_ok as u8,
            (after_roll != before_roll) as u8
        ));
        ok &= undo_ok;
        // Puis ROLL pour de bon.
        self.fxc_roll(None);
        self.fxc_sync_tick(false);
        let (eqg, cg) = (eq_guid.clone(), comp_guid.clone());
        let n = self
            .fxc
            .t
            .tracked()
            .filter(|(k, _)| k.starts_with(&eqg) || k.starts_with(&cg))
            .count();
        out.push(format!("roll_tracked={n}"));
        ok &= (1..=8).contains(&n);
        // 5b. ROLL de l'ordre (et du contournement) : la chaine change, les
        //     liens suivent chaque effet a sa nouvelle place.
        self.fxc.roll.armed = [false, false, false, false, false, true, true, false];
        let mut orders = Vec::new();
        for _ in 0..3 {
            self.fxc_roll(None);
            self.fxc_sync_tick(false);
            // Une seconde passe (ce que le battement suivant ferait).
            self.fxc.links_dirty = true;
            self.fxc_sync_tick(false);
            let eq_at = r.xc_fx_index(t, &eq_guid).map_or(-1, |i| i as i64);
            let comp_at = r.xc_fx_index(t, &comp_guid).map_or(-1, |i| i as i64);
            orders.push(format!("{eq_at}/{comp_at}"));
        }
        let bad: Vec<String> = self
            .fxc
            .plan
            .links
            .iter()
            .filter_map(|l| {
                let want = match l.src {
                    cp_fxc::links::LSrc::Fx { fx, param } => Some((fx as i64, param as i64)),
                    cp_fxc::links::LSrc::Midi { .. } => self.fxc_test_link(t, l.fx, l.param),
                };
                let got = self.fxc_test_link(t, l.fx, l.param);
                (got != want).then(|| {
                    format!(
                        "{}.{}[{}|{}|n={}]:{want:?}/{got:?}",
                        l.fx,
                        l.param,
                        r.xc_fx_name(t, l.fx),
                        r.xc_param_name(t, l.fx, l.param),
                        r.xc_param_count(t, l.fx)
                    )
                })
            })
            .collect();
        let links_ok = bad.is_empty();
        if !links_ok {
            out.push(format!(
                "order_bad={} chain={}",
                bad.join(";").replace(' ', ""),
                (0..r.xc_fx_count(t))
                    .map(|i| format!("{:?}", cp_fxc::slots::fx_kind(&r.xc_fx_name(t, i))))
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        let both = r.xc_fx_index(t, &eq_guid).is_some() && r.xc_fx_index(t, &comp_guid).is_some();
        out.push(format!(
            "order={} order_links={} order_fx={}",
            orders.join(","),
            links_ok as u8,
            both as u8
        ));
        ok &= links_ok && both;
        for i in 0..r.xc_fx_count(t) {
            r.xc_fx_set_enabled(t, i, true);
        }
        // 6. Un preset : enregistre, la piste change, rappele.
        let before: Vec<String> = self.fxc.t.tracked().map(|(k, _)| k.clone()).collect();
        self.fxc_act(Act::Click(Ctl::UntrackAll, Mods::default()));
        self.fxc_sync_tick(false);
        for k in &before {
            self.fxc.t.param_mut(k).sel = true;
        }
        self.fxc_changed();
        self.fxc_sync_tick(false);
        let mut names_before: Vec<String> = before
            .iter()
            .filter_map(|k| cp_fxc::model::split_pkey(k).map(|(_, i)| i.to_string()))
            .collect();
        let chain_of = |r: &cp_sys::reaper::Reaper| -> (Vec<String>, Vec<String>) {
            (0..r.xc_fx_count(t))
                .map(|i| (r.xc_fx_name(t, i), r.xc_fx_guid(t, i).unwrap_or_default()))
                .unzip()
        };
        let (fx_before, ids_before) = chain_of(&r);
        self.fxc_save_preset(PRESET);
        self.fxc_act(Act::Click(Ctl::UntrackAll, Mods::default()));
        self.fxc_sync_tick(false);
        self.fxc_load_preset(PRESET);
        self.fxc_sync_tick(false);
        // Le rappel exact : la meme chaine dans le meme ordre, des effets aux
        // identifiants neufs, et l'etat qui les suit.
        let (fx_after, ids_after) = chain_of(&r);
        let same_chain = fx_before == fx_after && !fx_after.is_empty();
        let fresh = ids_before.iter().all(|g| !ids_after.contains(g));
        let follows = self.fxc.t.tracked().all(|(k, _)| {
            cp_fxc::model::split_pkey(k).is_some_and(|(g, _)| ids_after.iter().any(|a| a == g))
        });
        out.push(format!(
            "preset_chain={} fresh_ids={} state_follows={}",
            same_chain as u8, fresh as u8, follows as u8
        ));
        ok &= same_chain && fresh && follows;
        let mut names_after: Vec<String> = self
            .fxc
            .t
            .tracked()
            .filter_map(|(k, _)| cp_fxc::model::split_pkey(k).map(|(_, i)| i.to_string()))
            .collect();
        names_before.sort();
        names_after.sort();
        let preset_ok = names_before == names_after && !names_after.is_empty();
        out.push(format!(
            "preset={} ({}→{})",
            preset_ok as u8,
            names_before.join(","),
            names_after.join(",")
        ));
        ok &= preset_ok;
        // 8. Le sequenceur : apres le clavier, avant le JSFX Notes et CP
        //    Source (quand ils sont la), puis retire.
        self.fxc_act(Act::Click(Ctl::SeqAdd, Mods::default()));
        self.fxc_sync_tick(false);
        let seq_at = self.fxc.chain.find(FxKind::Seq);
        let seq_order = self.fxc_selftest_seq_order();
        self.fxc_act(Act::Click(Ctl::SeqRemove, Mods::default()));
        self.fxc_sync_tick(false);
        let seq_gone = self.fxc.chain.find(FxKind::Seq).is_none();
        out.push(format!(
            "seq_at={} seq_order={} seq_removed={}",
            seq_at.map_or(-1, |i| i as i64),
            seq_order as u8,
            seq_gone as u8
        ));
        ok &= seq_at.is_some() && seq_order && seq_gone;
        // 8b. Init : la chaine de ROLL part, chaque lien a nous est relache
        //     (celui de la macro aussi, que le modele oublie).
        let bfx = self.fxc.chain.find(FxKind::Bridge);
        let macro_before = bfx.and_then(|b| self.fxc_test_link(t, b, bridge::MACRO_IN));
        self.fxc_init();
        self.fxc_sync_tick(false);
        let bfx = self.fxc.chain.find(FxKind::Bridge);
        let macro_after = bfx.and_then(|b| self.fxc_test_link(t, b, bridge::MACRO_IN));
        let users = (0..r.xc_fx_count(t))
            .filter(|&i| cp_fxc::slots::fx_kind(&r.xc_fx_name(t, i)) == FxKind::User)
            .count();
        let init_ok = macro_before.is_some() && macro_after.is_none() && users == 0;
        out.push(format!(
            "init={} (macro link {}→{}, user fx {users})",
            init_ok as u8,
            macro_before.is_some() as u8,
            macro_after.is_some() as u8
        ));
        ok &= init_ok;
        // 9. L'etat se relit : la piste revisitee garde son modele.
        self.fxc_changed();
        self.fxc_save_now();
        let stored = self.fxc_stored(t).and_then(|s| cp_fxc::store::decode(&s));
        let state_ok = stored.is_some_and(|s| s.tracked_count() == self.fxc.t.tracked_count());
        out.push(format!("state={}", state_ok as u8));
        ok &= state_ok;
        format!("run {} {}", if ok { "OK" } else { "FAIL" }, out.join(" "))
    }
}

/// Le sequenceur de l'auto-test d'Init : la longueur de TRIG, la hauteur du
/// premier pas (des curseurs du pattern courant).
const SEQ_LEN: usize = 36;
const SEQ_PITCH: usize = 42;

impl App {
    fn fxc_selftest_init_track(&self) -> Option<(Tk, usize)> {
        let t = self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some())?;
        Some((t, self.fxc_source_fx()?))
    }

    /// Les liens a nous sur la piste.
    fn fxc_selftest_owned_links(&self, t: Tk) -> usize {
        let r = self.r;
        (0..r.xc_fx_count(t))
            .map(|fx| {
                (0..r.xc_param_count(t, fx))
                    .filter(|&p| self.fxc_owned(&self.fxc_cur(t, fx, p)))
                    .count()
            })
            .sum()
    }

    /// Tout ce qu'Init touche, en texte (la chaine, les cles de la piste, les
    /// reglages de CP Source, du sequenceur, du clavier, des macros et du
    /// pad) : deux Init de suite doivent le laisser identique.
    fn fxc_selftest_init_sig(&self, t: Tk) -> String {
        use cp_fxc::slots::{keys, seq};
        let r = self.r;
        let mut s = String::new();
        for i in 0..r.xc_fx_count(t) {
            s.push_str(&format!(
                "fx {} {} {}\n",
                r.xc_fx_name(t, i),
                r.xc_fx_guid(t, i).unwrap_or_default(),
                r.xc_fx_enabled(t, i) as u8
            ));
        }
        let kept = [
            keys::STATE,
            keys::DETACHED,
            keys::LAST,
            keys::PIN,
            cp_fxc::srcmod::TRACK_KEY,
        ];
        for k in cp_fxc::init::CLEARED_KEYS.iter().chain(kept.iter()) {
            s.push_str(&format!(
                "{k}={}\n",
                r.xc_track_ext(t, k).unwrap_or_default()
            ));
        }
        let c = &self.fxc.chain;
        if let Some(fx) = c.find(FxKind::Source) {
            for p in (0..cp_source::N_PARAMS).filter(|&p| !cp_source::is_output(p)) {
                s.push_str(&format!("src {p} {:.6}\n", r.xc_get(t, fx, p)));
            }
        }
        if let Some(fx) = c.find(FxKind::Seq) {
            for p in (0..r.xc_param_count(t, fx)).filter(|p| !seq::INTERNAL.contains(p)) {
                s.push_str(&format!("seq {p} {:.6}\n", r.xc_get_raw(t, fx, p).0));
            }
        }
        if let Some(fx) = c.find(FxKind::Keys) {
            for p in 0..kbd::COUNT {
                s.push_str(&format!("keys {p} {:.6}\n", r.xc_get_raw(t, fx, p).0));
            }
        }
        if let Some(fx) = c.find(FxKind::Bridge) {
            // Pas la place du pad : la phase de la capture lui a laisse une
            // enveloppe, que REAPER rejoue a chaque bloc.
            for p in bridge::MACRO_IN..bridge::MACRO_IN + 8 {
                s.push_str(&format!("bridge {p} {:.6}\n", r.xc_get_raw(t, fx, p).0));
            }
        }
        s
    }

    /// LA PISTE CHARGEE : un effet du pool, CP Source et son son, deux
    /// formes (l'une sur la coupure de CP Source, une route interne ;
    /// l'autre sur la profondeur de ce lien), l'ampli dessine, le
    /// sequenceur (une longueur, un pas, puis le pattern 4), un bouton
    /// verrouille de ROLL et un tirage dans son histoire, une place de
    /// PATCH et un parametre montre, la couche A eteinte et B allumee.
    fn fxc_selftest_init_setup(&mut self) -> String {
        use cp_fxc::mods::{Cat, TrackMods};
        use cp_fxc::rollall::{Knob, key};
        use cp_source::p as sp;
        let r = self.r;
        let Some(t) = self.fxc.tk.filter(|&t| r.xc_guid(t).is_some()) else {
            return "iset FAIL no_track".into();
        };
        let guid = self.fxc.guid.clone();
        self.fxc_scan_chain();
        let eq = r.xc_fx_add(t, "ReaEQ", None).is_some();
        self.fxc_scan_chain();
        let wav = std::env::temp_dir().join("cp_selftest_tone.wav");
        let _ = std::fs::write(&wav, selftest_tone());
        self.fxc_source_load(&wav.to_string_lossy());
        let Some(sfx) = self.fxc_source_fx() else {
            return "iset FAIL no_source".into();
        };
        let sguid = self.fxc.chain.fx[sfx].guid.clone();
        for l in [0, 1] {
            self.fxc_act(Act::Click(Ctl::SourceLayerSwitch(l), Mods::default()));
        }
        self.mods_add(Cat::Shape);
        let a = self.fxc.view.sel_slot;
        self.mods_add(Cat::Shape);
        let b = self.fxc.view.sel_slot;
        self.fxc_act(Act::Drop(a, Ctl::Js(panels::SRC, sp::CUTOFF)));
        let k = pkey(&sguid, sp::CUTOFF);
        if let Some(s) = self.fxc.t.param_mut(&k).srcs.get_mut(0) {
            s.dmods.push(cp_fxc::model::Src::new(b, 0.3));
        }
        self.fxc_changed();
        self.fxc_sync_tick(false);
        self.fxc_sync_tick(false);
        let internal = self.fxc.plan.internal.len();
        if let Some(pr) = cp_fxc::srcamp::preset("Swell") {
            self.amp_preset(pr);
        }
        if self.fxc.chain.find(FxKind::Seq).is_none() {
            self.fxc_act(Act::Click(Ctl::SeqAdd, Mods::default()));
        }
        let seq = self.fxc.chain.find(FxKind::Seq);
        if let Some(q) = seq {
            r.xc_set_raw(t, q, SEQ_LEN, 8.0);
            r.xc_set_raw(t, q, SEQ_PITCH, 5.0);
            self.fxc_seq_request(1, 3);
        }
        self.fxc.t.rk.insert(
            key::src(sp::DRIVE),
            Knob {
                include: Some(true),
                lock: true,
                lo: 0.2,
                hi: 0.6,
                amount: 0.5,
            },
        );
        let snap = self.fxc_roll_snap(None);
        self.fxc
            .hist
            .entry(guid.clone())
            .or_default()
            .push(None, snap);
        self.fxc.view.patch.track = guid;
        self.fxc.view.patch.place("src", 123.0, 45.0);
        self.fxc.view.patch.expose(&k);
        self.fxc_changed();
        self.fxc_save_now();
        self.fxc_sync_tick(false);
        let shapes = TrackMods::from_text(
            &r.xc_track_ext(t, cp_fxc::mods::TRACK_KEY)
                .unwrap_or_default(),
        )
        .shape_count();
        let amp = r
            .xc_track_ext(t, cp_fxc::srcmod::AMP_KEY)
            .is_some_and(|s| !s.is_empty());
        format!(
            "iset eq={} shapes={shapes} internal={internal} amp={} seq={} a={a} b={b}",
            eq as u8,
            amp as u8,
            seq.is_some() as u8
        )
    }

    /// La piste chargee est-elle prete (le plugin a lu son son et sa table,
    /// bascule ses couches, le JSFX a change de pattern) ?
    fn fxc_selftest_init_ready(&mut self) -> String {
        use cp_source::{mailbox, modu};
        let r = self.r;
        let Some((t, sfx)) = self.fxc_selftest_init_track() else {
            return "iready ready=0 src=0".into();
        };
        let sample = r.xc_format(t, sfx, mailbox::PARAM) == "cp_selftest_tone";
        let routes = r.xc_format(t, sfx, modu::MAILBOX);
        let routed = !routes.is_empty() && !routes.starts_with("0 routes");
        let pat = self.fxc.chain.find(FxKind::Seq).map_or(-1, |q| {
            r.xc_get_raw(t, q, cp_fxc::slots::seq::PAT).0.round() as i64
        });
        let lit = |l: usize| r.xc_get(t, sfx, cp_source::layer_on(l)) >= 0.5;
        let layers = !lit(0) && lit(1) && !lit(2);
        format!(
            "iready ready={} layers={} sample={} routes={} pat={pat}",
            (sample && routed && layers && pat == 3) as u8,
            layers as u8,
            sample as u8,
            routes.replace(' ', "_")
        )
    }

    /// INIT sur la piste chargee (apres un point d'annulation) : le modele,
    /// les cles, la chaine, les liens, le sequenceur, la vue, l'ampli.
    fn fxc_selftest_init_do(&mut self) -> String {
        use cp_fxc::init;
        let r = self.r;
        let Some((t, _)) = self.fxc_selftest_init_track() else {
            return "idone src=0".into();
        };
        let guid = self.fxc.guid.clone();
        self.fxc_save_now();
        // REAPER ne pose pas un point si rien n'a change depuis le dernier
        // (la derniere retouche du sequenceur resterait au-dessus) : une
        // marque dans la piste le rend reel.
        r.xc_set_track_ext(t, "CPC_TEST_MARK", "before Init");
        r.xc_undo_point("CPC test: before Init");
        self.fxc_init();
        self.fxc_sync_tick(false);
        let label = r.xc_undo_label().replace(' ', "_");
        let model = self.fxc.t == cp_fxc::model::Track::default() && self.fxc.own.list.is_empty();
        let keys = init::CLEARED_KEYS
            .iter()
            .all(|k| r.xc_track_ext(t, k).unwrap_or_default().is_empty());
        let c = &self.fxc.chain;
        let gone = [FxKind::Shapes, FxKind::Notes, FxKind::Mix, FxKind::Bank]
            .iter()
            .all(|&k| c.find(k).is_none());
        let kept = c.find(FxKind::Source).is_some() && c.find(FxKind::Seq).is_some();
        let pool = self.fxc_pool().1.len();
        let links = self.fxc_selftest_owned_links(t);
        let seq_ok = self.fxc.chain.find(FxKind::Seq).is_some_and(|q| {
            init::seq_writes(
                crate::fxc_sync::own_sliders(crate::fxc_sync::JS_SEQ),
                &|p| r.xc_get_raw(t, q, p).0,
            )
            .is_empty()
        });
        let v = &self.fxc.view;
        let view = v.sel_slot == 0
            && !v.big_open()
            && v.pop.is_none()
            && !v.patch.pos.iter().any(|(g, _)| *g == guid)
            && !v.patch.exposed.iter().any(|(g, _)| *g == guid)
            && !self.fxc.hist.contains_key(&guid);
        let amp =
            self.fxc.amp_drawn.is_none() && self.fxc.amp_preset == cp_fxc::srcamp::DEFAULT_PRESET;
        format!(
            "idone model={} keys={} gone={} kept={} pool={pool} links={links} seq={} view={} amp={} label={label}",
            model as u8, keys as u8, gone as u8, kept as u8, seq_ok as u8, view as u8, amp as u8
        )
    }

    /// Ce qu'Init demande et qui arrive au bloc ou au rappel suivant : le
    /// son retire, la table vide, les profondeurs neutres, chaque reglage de
    /// CP Source a son defaut, un seul pattern.
    fn fxc_selftest_init_async(&mut self) -> String {
        use cp_fxc::slots::seq;
        use cp_source::{LAYERS, mailbox, modu};
        let r = self.r;
        let Some((t, sfx)) = self.fxc_selftest_init_track() else {
            return "iasync ok=0 src=0".into();
        };
        let sounds = (0..LAYERS).all(|l| r.xc_format(t, sfx, mailbox::PARAMS[l]) == "-");
        let routes = r.xc_format(t, sfx, modu::MAILBOX).starts_with("0 routes");
        let depths =
            (0..modu::ROUTES).all(|k| (r.xc_get(t, sfx, modu::DEPTH0 + k) - 0.5).abs() < 1e-6);
        let left = cp_fxc::init::source_writes(&|p| r.xc_get(t, sfx, p));
        let table = r
            .xc_track_ext(t, cp_fxc::srcmod::TRACK_KEY)
            .and_then(|s| modu::Table::from_text(&s))
            .is_none_or(|tb| tb.is_empty() && tb.amp.is_none());
        let pat = self.fxc.chain.find(FxKind::Seq).is_some_and(|q| {
            r.xc_get_raw(t, q, seq::PAT).0.round() == 0.0
                && r.xc_get_raw(t, q, seq::MASK).0.round() == 1.0
        });
        let ok = sounds && routes && depths && left.is_empty() && table && pat;
        format!(
            "iasync ok={} sounds={} routes={} depths={} src={} left={} table={} pat={}",
            ok as u8,
            sounds as u8,
            routes as u8,
            depths as u8,
            left.is_empty() as u8,
            left.iter()
                .map(|(p, _)| p.to_string())
                .collect::<Vec<_>>()
                .join(","),
            table as u8,
            pat as u8
        )
    }

    /// Init refait ne change rien ; puis Ctrl+Z (jusqu'avant le premier) rend
    /// tout : le modele, les formes, le lien sur CP Source, l'ampli dessine,
    /// le son, la table, les reglages, le pattern, l'effet du pool, et ce
    /// que la vue avait oublie.
    fn fxc_selftest_init_undo(&mut self) -> String {
        use cp_fxc::mods::TrackMods;
        use cp_fxc::rollall::key;
        use cp_fxc::slots::seq;
        use cp_source::{Mode, g, layer_param, mailbox, modu, p as sp};
        let r = self.r;
        let Some((t, _)) = self.fxc_selftest_init_track() else {
            return "iundo src=0".into();
        };
        let guid = self.fxc.guid.clone();
        let before = self.fxc_selftest_init_sig(t);
        self.fxc_init();
        self.fxc_sync_tick(false);
        let after = self.fxc_selftest_init_sig(t);
        let same = before == after;
        let diff = before
            .lines()
            .zip(after.lines())
            .find(|(a, b)| a != b)
            .map_or("-".to_string(), |(a, b)| {
                let d = format!("{a}/{b}");
                d.split_whitespace()
                    .collect::<Vec<_>>()
                    .join("_")
                    .chars()
                    .take(160)
                    .collect()
            });
        // 40029 : annuler (le second Init, s'il a fait un pas, puis le
        // premier).
        for _ in 0..3 {
            if !r.xc_undo_label().starts_with("WorkStation: Init") {
                break;
            }
            r.main_on_command(40029);
        }
        let label = r.xc_undo_label().replace(' ', "_");
        self.fxc_reload_if_changed();
        self.fxc_scan_chain();
        self.own_load();
        self.mods_refresh_rows();
        self.fxc_amp_read();
        self.fxc_sync_tick(false);
        let Some(sfx) = self.fxc_source_fx() else {
            return format!("iundo same={} src=0 label={label}", same as u8);
        };
        let sguid = self.fxc.chain.fx[sfx].guid.clone();
        let k = pkey(&sguid, sp::CUTOFF);
        let model = self
            .fxc
            .t
            .params
            .get(&k)
            .is_some_and(|ps| ps.srcs.first().is_some_and(|s| !s.dmods.is_empty()))
            && self
                .fxc
                .t
                .rk
                .get(&key::src(sp::DRIVE))
                .is_some_and(|kn| kn.lock);
        let shapes = TrackMods::from_text(
            &r.xc_track_ext(t, cp_fxc::mods::TRACK_KEY)
                .unwrap_or_default(),
        )
        .shape_count()
            == 2
            && self.fxc.chain.find(FxKind::Shapes).is_some();
        let link = self.fxc_test_link(t, sfx, sp::CUTOFF).is_some();
        let amp = r
            .xc_track_ext(t, cp_fxc::srcmod::AMP_KEY)
            .is_some_and(|s| !s.is_empty())
            && r.xc_track_ext(t, cp_fxc::srcamp::PRESET_KEY).as_deref() == Some("Swell");
        let sound = r.xc_format(t, sfx, mailbox::PARAM) == "cp_selftest_tone";
        let routes = r.xc_format(t, sfx, modu::MAILBOX);
        let routed = !routes.is_empty() && !routes.starts_with("0 routes");
        let atk = cp_fxc::srcamp::preset("Swell").map_or(-1.0, |p| p.v[1]);
        let src = selftest_wait(|| {
            Mode::of(r.xc_get(t, sfx, layer_param(0, g::MODE))) == Mode::Sample
                && (r.xc_get(t, sfx, sp::ATTACK) - atk).abs() < 1e-3
        });
        let seq_ok = self.fxc.chain.find(FxKind::Seq).is_some_and(|q| {
            r.xc_get_raw(t, q, SEQ_LEN).0 == 8.0
                && r.xc_get_raw(t, q, SEQ_PITCH).0 == 5.0
                && r.xc_get_raw(t, q, seq::PAT).0.round() == 3.0
        });
        let pool = !self.fxc_pool().1.is_empty();
        let v = &self.fxc.view;
        let view = v
            .patch
            .pos
            .iter()
            .any(|(g, p)| *g == guid && p.iter().any(|(n, ..)| n == "src"))
            && v.patch
                .exposed
                .iter()
                .any(|(g, e)| *g == guid && e.contains(&k))
            && self.fxc.hist.contains_key(&guid);
        format!(
            "iundo same={} label={label} model={} shapes={} link={} amp={} sound={} routes={} src={} seq={} pool={} view={} diff={diff}",
            same as u8,
            model as u8,
            shapes as u8,
            link as u8,
            amp as u8,
            sound as u8,
            routed as u8,
            src as u8,
            seq_ok as u8,
            pool as u8,
            view as u8
        )
    }

    /// LE CANAL VIVANT DANS REAPER, en quatre pas (la piste d'Init, rendue
    /// par Ctrl+Z, a deux formes) :
    /// 0. la forme 1 en boucle, unipolaire, plate a 0,1 (le chemin entier) ;
    /// 1. un geste du grand editeur la met plate a 0,9 : une ecriture, par
    ///    gmem seulement ;
    /// 2. le JSFX joue 0,9 (il a lu gmem) ; le relachement fait UN pas
    ///    d'annulation ;
    /// 3. un instant plus tard, Ctrl+Z : le pas d'avant est le depart du geste
    ///    (la forme mene CP Source : sa table ne laisse aucun pas, ni au
    ///    milieu du geste ni entre les deux) ;
    /// 4. le JSFX rejoue 0,1 : son etat retenu par le pas tenait les points.
    fn fxc_selftest_shape_live(&mut self, step: u8) -> String {
        use cp_shape::jsfx::Field;
        use cp_shape::{Mode, Point, Seg};
        let r = self.r;
        let Some(t) = self.fxc.tk else {
            return "slive ok=0 track=0".into();
        };
        self.fxc_scan_chain();
        let Some(fx) = self.fxc.chain.find(FxKind::Shapes) else {
            return "slive ok=0 shapes=0".into();
        };
        // La premiere forme de la piste (la place 1 attend peut-etre l'ampli).
        let n = self.fxc.own.shape_slots().into_iter().min().unwrap_or(1) as usize;
        let code = shapes::code(n);
        let out = |r: &cp_sys::reaper::Reaper| r.xc_get_raw(t, fx, shapes::p(n, Field::Out)).0;
        let flat = |y: f64| {
            [
                Point::new(0.0, y, Seg::Curve(0.0)),
                Point::new(1.0, y, Seg::Curve(0.0)),
            ]
        };
        // Ce que l'etat du JSFX garde (ses donnees @serialize) : ses points,
        // la hauteur du premier ; sa cle, sa region.
        let sguid = self.fxc.chain.fx[fx].guid.clone();
        let held = |r: &cp_sys::reaper::Reaper| {
            let y = r
                .xc_chunk(t)
                .and_then(|c| cp_fxc::chain::js_ser(&cp_fxc::chain::chain_lines(&c), &sguid))
                .map(|b| {
                    let v: Vec<f32> = b
                        .chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                        .collect();
                    let at = 1 + (n - 1) * (4 + 64 * 4);
                    let g = |i: usize| v.get(at + i).copied().unwrap_or(-1.0);
                    format!("box{}n{}y{:.2}", g(0), g(1), g(5))
                });
            format!(
                "{}k{}r{}",
                y.unwrap_or("-".into()),
                r.xc_get_raw(t, fx, cp_shape::jsfx::KEY).0,
                r.xc_get_raw(t, fx, cp_shape::jsfx::REGION).0
            )
        };
        match step {
            0 => {
                self.fxc.view.sel_slot = code;
                self.mods_refresh_rows();
                // Son propre pas : Ctrl+Z apres le geste revient ici.
                r.xc_undo_begin();
                self.shape_edit(true, |s| {
                    s.mode = Mode::Loop;
                    s.sync = None;
                    s.hz = 2.0;
                    s.bipolar = false;
                    s.amount = 1.0;
                    s.smooth = 0.0;
                    s.random = 0.0;
                    s.set_points(&flat(0.1));
                    true
                });
                r.xc_set_raw(t, fx, shapes::p(n, Field::On), 1.0);
                r.xc_undo_end("CPC test: flat shape");
                format!(
                    "slive a sel={} held={}",
                    self.sel_shape().is_some() as u8,
                    held(&r)
                )
            }
            1 => {
                let before = out(&r);
                let had = held(&r);
                self.fxc.probe = None;
                let mut s = self.sel_shape().map(|x| x.3).unwrap_or_default();
                s.set_points(&flat(0.9));
                self.shape_draw(code, &s, false);
                let (live, boxed) = self.fxc.probe.as_ref().map_or((0, 0), |p| p.ways());
                format!("slive b before={before:.3} live={live} boxed={boxed} had={had}")
            }
            2 => {
                let played = out(&r);
                let mut s = self.sel_shape().map(|x| x.3).unwrap_or_default();
                s.set_points(&flat(0.9));
                self.shape_draw(code, &s, true);
                let label = r.xc_undo_label().replace(' ', "_");
                format!("slive c played={played:.3} label={label} held={}", held(&r))
            }
            3 => {
                let had = held(&r);
                r.main_on_command(40029);
                let after = r.xc_undo_label().replace(' ', "_");
                format!("slive u after={after} had={had} held={}", held(&r))
            }
            _ => format!("slive d undone={:.3} held={}", out(&r), held(&r)),
        }
    }

    /// UN BOUTON DE LA SOURCE SOUS LE PAD, comme ROLL l'y met (`rollmod::xy`),
    /// en quatre pas :
    /// 0. RESO part sous un axe du pad : son lien est pose ;
    /// 1. la fenetre l'habille (son anneau) ; il se tourne a 0,8 : sa base,
    ///    et celle du lien ;
    /// 2. le pad bouge : la base tient, la valeur jouee est la base et la
    ///    course ; Alt+clic le relache ;
    /// 3. le reglage a garde la base tournee ; il revient a son defaut.
    fn fxc_selftest_pad_knob(&mut self, step: u8) -> String {
        use cp_fxc::roll::Settings;
        use cp_fxc::rollall::{Area, key};
        use cp_source::p::RESO;
        let r = self.r;
        let Some((t, sfx)) = self.fxc_selftest_init_track() else {
            return "pknob src=0".into();
        };
        let c = Ctl::Js(panels::SRC, RESO);
        let k = pkey(&self.fxc.chain.fx[sfx].guid, RESO);
        let ours = |a: &App| a.fxc_owned(&a.fxc_cur(t, sfx, RESO)) as u8;
        // La base que le lien porte dans REAPER.
        let held = |r: &cp_sys::reaper::Reaper| {
            // (CP Source ne connait que 0..1 : l'unite est la meme)
            r.xc_cfg(t, sfx, &format!("param.{RESO}.mod.baseline"))
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or(-1.0)
        };
        let base = |a: &App| a.fxc.t.params.get(&k).map_or(-1.0, |p| p.base);
        let live = |a: &App| a.fxc.source.as_ref().map_or(-1.0, |j| j.n(RESO));
        match step {
            0 => {
                let mut w = self.fxc_roll_world();
                w.knobs.retain(|x| x.key == key::src(RESO));
                let mut s = Settings {
                    random_min: 1,
                    random_max: 1,
                    range_min: 0.4,
                    range_max: 0.4,
                    ..Settings::default()
                };
                s.set_area(Area::Src, true);
                let ctx = self.fxc_roll_ctx();
                // Un pas d'avant l'a lie a NOTE : ROLL ne met sous le pad que
                // ce qu'aucune source ne mene.
                self.fxc.t.params.remove(&k);
                self.fxc_changed();
                self.fxc_sync_tick(false);
                let v = self.fxc_read_norm(&k);
                self.fxc.t.pad.nav_on = false;
                let (ax, ay) = (self.fxc.t.pad.ax, self.fxc.t.pad.ay);
                self.fxc_pad_to(ax, ay);
                let on =
                    cp_fxc::rollmod::xy(&mut self.fxc.t, &w, &s, &ctx, &mut self.fxc.rng, &|_| v);
                self.fxc_ensure_bridge();
                self.fxc_changed();
                self.fxc_sync_tick(false);
                self.fxc_sync_tick(false);
                let pad = self.fxc.t.params.get(&k).is_some_and(PState::pad_drives);
                format!(
                    "pknob a on={} pad={} link={}",
                    on.len(),
                    pad as u8,
                    ours(self)
                )
            }
            1 => {
                if self.fxc.win.is_none() {
                    self.fxc_open();
                }
                let open = std::mem::replace(&mut self.fxc.view.src_open, 0xff);
                self.fxc.view.show_panel("source");
                self.fxc.view.mark_full();
                self.fxc_render(true);
                let ring = self.fxc.view.items().iter().any(|i| {
                    i.ctl == c
                        && matches!(&i.look, cp_fxcview::Look::Knob { rings, .. } if !rings.is_empty())
                });
                self.fxc.view.src_open = open;
                self.fxc.view.show_panel("fx");
                self.fxc_act(Act::Value(c.clone(), 0.8));
                self.fxc_act(Act::End(c));
                self.fxc_sync_tick(false);
                format!(
                    "pknob b ring={} base={:.3} held={:.3} link={}",
                    ring as u8,
                    base(self),
                    held(&r),
                    ours(self)
                )
            }
            2 => {
                let pad = self.fxc.t.pad.clone();
                self.fxc_pad_to(pad.ax - 0.3, pad.ay - 0.3);
                self.fxc_sync_tick(false);
                self.fxc_frame_sources();
                let want = self.fxc.t.params.get(&k).map_or(-1.0, |ps| {
                    let span = ps.span(0, pad.gesture_range);
                    cp_fxc::pad::pad_value(ps.base, span, ps.x, ps.y, &self.fxc.t.pad)
                });
                let line = format!(
                    "pknob c base={:.3} held={:.3} live={:.3} want={want:.3} read={:.3}",
                    base(self),
                    held(&r),
                    live(self),
                    r.xc_get(t, sfx, RESO)
                );
                self.fxc_pad_to(pad.ax, pad.ay);
                self.fxc_act(Act::Click(
                    c,
                    Mods {
                        alt: true,
                        ..Mods::default()
                    },
                ));
                self.fxc_sync_tick(false);
                format!("{line} released={}", 1 - ours(self))
            }
            _ => {
                let kept = r.xc_get(t, sfx, RESO);
                self.fxc_act(Act::Reset(c));
                format!("pknob d kept={kept:.3}")
            }
        }
    }

    /// Le point `from` tire sur `to`, a la souris (la vraie disposition de la
    /// fenetre). L'un des deux cache (une petite fenetre, le meme groupe
    /// d'onglets) : le lacher seul, et faux.
    fn fxc_selftest_drag(&mut self, from: Ctl, to: Ctl) -> bool {
        self.fxc.view.mark_full();
        self.fxc_render(true);
        let v = &self.fxc.view;
        let (Some((x0, y0)), Some((x1, y1))) = (v.spot(&from), v.spot(&to)) else {
            if let Ctl::TileDot(s) | Ctl::HeadDot(s) | Ctl::AmpDot(s) = from {
                self.fxc_act(Act::Drop(s, to));
            }
            return false;
        };
        let (b, mods) = (Button::Left, Mods::default());
        self.fxc_feed(Ev::Down {
            x: x0,
            y: y0,
            b,
            dbl: false,
            mods,
        });
        self.fxc_feed(Ev::Move { x: x1, y: y1, mods });
        self.fxc_feed(Ev::Up {
            x: x1,
            y: y1,
            b,
            mods,
        });
        true
    }

    /// UN VRAI TIRAGE DE TOUT, sur CP Source : Apocalypse a fond, quatre
    /// Fresh, puis des Variations. Les reglages de ROLL de l'utilisateur
    /// reviennent.
    fn fxc_selftest_roll_go(&mut self) -> String {
        use cp_fxc::rollall::{Area, Mode, SUBS, Sub};
        let k = self.fxc.stats.get("roll_test").copied().unwrap_or(0);
        if k == 0 {
            self.fxc.hist.remove(&self.fxc.guid);
        }
        let mut s = cp_fxc::roll::Settings {
            kind: cp_fxc::rollkind::RollKind::Apocalypse,
            intensity: 1.0,
            mode: Mode::Fresh,
            ..Default::default()
        };
        let own = [Area::Src, Area::Seq, Area::Shp, Area::Mac, Area::Pad];
        own.iter().for_each(|a| s.set_area(*a, true));
        let subs = SUBS
            .iter()
            .filter(|x| !matches!(x, Sub::Order | Sub::Bypass));
        s.subs = subs.fold(0, |a, x| a | x.bit());
        s.arm(cp_fxc::roll::Axis::Order, true);
        s.arm(cp_fxc::roll::Axis::Bypass, true);
        // Les modulations aussi, et des profondeurs qui s'entendent.
        s.arm(cp_fxc::roll::Axis::Mods, true);
        s.mod_prob = 0.7;
        (s.range_min, s.range_max) = (0.2, 1.0);
        if k >= 4 {
            s.mode = Mode::Variation;
            s.intensity = 0.3;
        }
        let his = std::mem::replace(&mut self.fxc.roll, s.into());
        let t0 = std::time::Instant::now();
        self.fxc_roll(None);
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        self.fxc.roll = his;
        self.fxc_count("roll_test");
        format!("rgo k={k} ms={ms:.0}")
    }

    /// Ce que le tirage a laisse, relu dans REAPER : ses valeurs sont celles
    /// de l'histoire, il s'entend, les niveaux n'ont pas bouge.
    fn fxc_selftest_roll_see(&mut self) -> String {
        use cp_fxc::rollall::key::{self, Key};
        use cp_fxc::rollear;
        let Some((t, sfx)) = self.fxc_selftest_init_track() else {
            return "rsee src=0".into();
        };
        self.fxc_read_values(true);
        let w = self.fxc_roll_world();
        let Some(player) = self.fxc_roll_player(t) else {
            return "rsee ear=0".into();
        };
        let sc = player.scene(&w, &self.fxc.t, &[], false);
        let (fresh, lost) = rollear::judge(&rollear::fresh_scene(&sc));
        let db = rollear::listen(&sc);
        let level = self.r.xc_get(t, sfx, cp_source::p::LEVEL);
        let h = self.fxc.hist.get(&self.fxc.guid);
        let band = h.and_then(|h| h.current()?.band).unwrap_or(fresh);
        let left = h.and_then(|h| h.current()).map(|e| e.snap.clone());
        let left = left.unwrap_or_default();
        let (mut far, mut worst) = (0.0f64, String::from("-"));
        for c in &w.knobs {
            let sys = matches!(key::parse(&c.key), Some(Key::Src(_) | Key::Seq(_)));
            let Some(v) = left.vals.get(&c.key).filter(|_| sys) else {
                continue;
            };
            if (v - c.v).abs() > far {
                (far, worst) = ((v - c.v).abs(), c.key.clone());
            }
        }
        let loose = self.fxc_roll_loose();
        let moved = rollear::differs(&self.fxc_roll_snap(None), &left, &|k| loose.contains(k))
            .map_or("-".into(), |d| d.replace(' ', "_"));
        // Un lien de profondeur nulle est un lien qui ne bouge rien.
        let dead = (self.fxc.t.params.values())
            .flat_map(|p| &p.srcs)
            .filter(|s| s.depth.abs() < 0.01)
            .count();
        let first = h.and_then(|h| h.entries.first()).map(|e| &e.snap.vals);
        let was = first.and_then(|v| v.get(&key::src(cp_source::p::LEVEL)).copied());
        format!(
            "rsee ear=1 ok={} db={db:.0} lo={:.0} hi={:.0} lost={} far={far:.4} worst={worst} level={} home={} n={} seq={} links={} shapes={} dead={dead} moved={moved}",
            (band.miss(db) <= 1.0) as u8,
            band.lo,
            band.hi,
            lost as u8,
            was.is_none_or(|v| (v - level).abs() < 1e-3) as u8,
            h.and_then(|h| h.home.as_ref()).map_or(-1, |x| x.n as i64),
            h.map_or(0, |h| h.entries.len()),
            player.now.seq.is_some() as u8,
            self.fxc.plan.internal.len() + self.fxc.plan.links.len(),
            // La place de l'AMP compte : ROLL la laisse a l'ampli.
            w.shapes.len() + self.mods_amp().is_some_and(|a| !a.1) as usize,
        )
    }

    /// UNE PISTE NEUVE, CE QU'ELLE MONTRE SANS L'AVOIR : quatre formes vides
    /// et les quatre sources de note, sans un effet ni une cle. Le point de
    /// la forme 3 tire sur ReaEQ la fait naitre et la lie ; la forme 2 nait
    /// d'un clic, et se lie par la tete de son editeur ; VEL pose le JSFX
    /// Notes. Un pas d'annulation chacun ; Ctrl+Z rend la piste nue.
    fn fxc_selftest_idle(&mut self) -> String {
        use cp_fxc::mods::{TRACK_KEY, TrackMods};
        // Le pas d'avant les gestes (REAPER n'en garde pas un ou rien n'a
        // change).
        const BARE: &str = "WorkStation: Effects";
        let r = self.r;
        let prev = (self.fxc.tk, self.fxc.guid.clone());
        let Some(t) = r.xc_insert_track_end() else {
            return "idle FAIL no_track".into();
        };
        r.xc_set_track_name(t, TRACK);
        if r.xc_fx_add(t, "ReaEQ", None).is_none() {
            return "idle FAIL ReaEQ".into();
        }
        let eq = r.xc_fx_guid(t, 0).unwrap_or_default();
        if self.fxc.win.is_none() {
            self.fxc_open();
        }
        let patch = std::mem::replace(&mut self.fxc.view.patch.on, false);
        self.fxc_arrive(Some(t), r.xc_guid(t).unwrap_or_default());
        // Une piste sans WorkStation ne montre aucun panneau : on commence
        // par ses effets (la marque du choix, rien d'autre sur la piste).
        self.fxc_act(Act::Click(Ctl::StartFx, Mods::default()));
        self.fxc.view.show_panel("mods");
        self.fxc.view.rack_tab = 0;
        self.fxc.view.scroll.fill(0.0);
        self.fxc_sync_tick(false);
        self.fxc.view.mark_full();
        self.fxc_render(true);
        let own = |r: &cp_sys::reaper::Reaper| {
            TrackMods::from_text(&r.xc_track_ext(t, TRACK_KEY).unwrap_or_default())
        };
        let named = |r: &cp_sys::reaper::Reaper, slot: i32, name: &str| {
            own(r).list.iter().any(|m| m.slot == slot && m.name == name)
        };
        let bare = |a: &App| {
            r.xc_fx_count(t) == 1
                && own(&r).shape_count() == 0
                && a.fxc.t.tracked_count() == 0
                && (0..3).all(|p| a.fxc_test_link(t, 0, p).is_none())
        };
        // Montrees, elles ne coutent rien.
        let shown = [301, 302, 303, 304, 231, 232, 233, 234].iter().all(|s| {
            let c = Ctl::TileDot(*s);
            self.fxc.view.items().iter().any(|i| i.ctl == c)
        });
        let free = bare(self);
        self.fxc.view.show_panel("fx");
        let k = |p: usize| Ctl::Knob(pkey(&eq, p));
        let link = |a: &App, p: usize| {
            let fx = a.fxc.chain.index_of(&eq)?;
            a.fxc_test_link(t, fx, p)
        };
        let on = |a: &App, n: usize| {
            a.fxc
                .chain
                .find(FxKind::Shapes)
                .is_some_and(|h| r.xc_get_raw(t, h, shapes::p(n, shapes::Field::On)).0 > 0.5)
        };
        let out = |a: &App, n: usize| {
            let h = a.fxc.chain.find(FxKind::Shapes)?;
            Some((h as i64, shapes::out(n) as i64))
        };
        let label = |r: &cp_sys::reaper::Reaper| r.xc_undo_label().replace(' ', "_");
        // La forme 3, vide : son point sur le premier parametre.
        let mut mouse = self.fxc_selftest_drag(Ctl::TileDot(303), k(0)) as u8;
        let l0 = label(&r);
        let born = named(&r, 303, "Shape 3") && own(&r).shape_count() == 1 && on(self, 3);
        let tile = out(self, 3).is_some() && link(self, 0) == out(self, 3);
        // La forme 2 : un clic la fait naitre dans SA place, son editeur
        // s'ouvre ; le point de sa tete sur le deuxieme parametre.
        self.fxc_act(Act::Click(Ctl::Tile(302), Mods::default()));
        let click = named(&r, 302, "Shape 2") && self.fxc.view.sel_slot == 302;
        let l1 = label(&r);
        mouse += self.fxc_selftest_drag(Ctl::HeadDot(302), k(1)) as u8;
        let head = out(self, 2).is_some() && link(self, 1) == out(self, 2);
        // VEL, sans le JSFX Notes : il se pose, le troisieme parametre le lit.
        let no_notes = self.fxc.chain.find(FxKind::Notes).is_none();
        mouse += self.fxc_selftest_drag(Ctl::TileDot(232), k(2)) as u8;
        let l2 = label(&r);
        let nfx = self.fxc.chain.find(FxKind::Notes);
        // (232 : sa deuxieme sortie)
        let note = no_notes && nfx.is_some() && link(self, 2) == nfx.map(|n| (n as i64, 1));
        // 40029 : annuler, un pas par geste (quatre gestes).
        let mut steps = 0;
        let mut seen = vec![label(&r)];
        while steps < 8 && r.xc_undo_label() != BARE {
            r.main_on_command(40029);
            steps += 1;
            seen.push(label(&r));
        }
        self.fxc_reload_if_changed();
        self.fxc_scan_chain();
        self.own_load();
        self.mods_refresh_rows();
        self.fxc_sync_tick(false);
        let undone = bare(self) && self.mods_idle(303);
        // La suite du test garde sa piste.
        self.fxc.view.patch.on = patch;
        self.fxc_arrive(prev.0, prev.1);
        self.fxc_sync_tick(false);
        format!(
            "idle shown={} free={} born={} tile={} click={} head={} note={} steps={steps} undone={} mouse={mouse} l0={l0} l1={l1} l2={l2} seen={}",
            shown as u8,
            free as u8,
            born as u8,
            tile as u8,
            click as u8,
            head as u8,
            note as u8,
            undone as u8,
            seen.join(">"),
        )
    }
}
