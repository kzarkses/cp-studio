//! L'auto-test de FX Constellation dans le vrai REAPER (`cargo xtask
//! reaper-test`, phase Fxc). Une piste « CPC test » avec ReaEQ : suivre un
//! parametre (le bridge arrive, le lien du pad aussi), bouger le pad, tirer
//! une forme (le JSFX des formes arrive), une deuxieme source (le Mod Mix
//! arrive en tete, les liens suivent), ROLL, un preset enregistre puis
//! rappele, le sequenceur pose puis retire. Puis la Source : un Sound Gen
//! converti en CP Source (son ENV 2 devient une forme), CP Source cachee et
//! gardee par Init, le clavier en vrai MIDI (le JSFX Keys en tete, le JSFX
//! Notes voit la note), un preset qui la rend telle quelle.

use cp_fxc::convert::{SG_DEFAULTS, sg_to_source, sgi};
use cp_fxc::model::pkey;
use cp_fxc::slots::{FxKind, bridge, kbd, mix, notes, sg, shapes};
use cp_fxcview::{Act, Ctl, panels};
use cp_sys::fxc::Tk;
use cp_ui::Mods;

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

impl App {
    pub(crate) fn fxc_selftest(&mut self) {
        let r = self.r;
        let step = r.ext_get(SECTION, "selftest_fxc_step").unwrap_or_default();
        let out = match step.as_str() {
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
                let (moving, clock, src_ms) = self.fxc_selftest_live();
                let carry = self.fxc_selftest_carry();
                format!(
                    "snap hwnd={h} full_ms={full:.2} pad_ms={part:.2} pad_fulls={fulls} pop={pop} carry={carry} moving={moving} clock={clock} src_ms={src_ms:.2}"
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

    /// Une source posee fait tourner les images sans la souris : un LFO lache
    /// sur un parametre, puis un battement. Rend (la fenetre se sait mobile,
    /// l'horloge de l'ecran tourne, le pire cout de 5 images ou seules les
    /// sources sont relues).
    fn fxc_selftest_live(&mut self) -> (u8, u8, f64) {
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
            return (0, 0, 99.0);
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
        let mut worst = 0.0f64;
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
            worst = worst.max(t0.elapsed().as_secs_f64() * 1000.0);
        }
        (moving, clock, worst)
    }

    /// Le glisser commun : ReaEQ lache dans la colonne DETACHED de la vraie
    /// fenetre arrive sur la piste, detache, sans parametre suivi. Rend
    /// « 1 » si tout y est, sinon ce qui manque.
    fn fxc_selftest_carry(&mut self) -> String {
        let r = self.r;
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
        let Some(pool) = self
            .fxc
            .view
            .items()
            .iter()
            .find(|i| i.ctl == Ctl::Pool(true))
            .map(|i| i.r)
        else {
            return "no_pool".into();
        };
        let before = r.xc_fx_count(t);
        let p = crate::carry::Payload::Plugins(vec![eq]);
        let took = self.fxc_takes(&p) && self.fxc_carry_drop(p, pool.cx(), pool.bottom() - 2.0);
        let after = r.xc_fx_count(t);
        let g = after
            .checked_sub(1)
            .and_then(|i| r.xc_fx_guid(t, i))
            .unwrap_or_default();
        let guid = self.fxc.guid.clone();
        let det = self.fxc_detached_of(&guid).contains(&g);
        let free = !self.fxc.t.tracked().any(|(k, _)| k.starts_with(&g));
        if took && after == before + 1 && det && free {
            "1".into()
        } else {
            format!(
                "took{}_added{}_det{}_free{}",
                took as u8,
                after - before,
                det as u8,
                free as u8
            )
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
                    let led = a
                        .fxc
                        .t
                        .params
                        .get(&pkey(&g, p))
                        .is_some_and(|ps| ps.sel && !ps.srcs.is_empty());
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
        let before_fx = names(&r);
        let before = values(self);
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
            "spre chain={} values={} n={} bad={}",
            same_chain as u8,
            same_values as u8,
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

    /// Le scenario principal, avec les reglages de ROLL par defaut : ceux de
    /// Cedric (jusqu'a 40 parametres) feraient mentir le compte des
    /// parametres suivis. Les siens reviennent apres.
    fn fxc_selftest_run(&mut self) -> String {
        let his = std::mem::take(&mut self.fxc.roll);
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
