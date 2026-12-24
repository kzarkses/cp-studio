//! La phase « Scope » : ce qui sort de la carte arrive au module ; une piste
//! regardee arrive a son niveau, par une prise que rien ne voit, qui n'ajoute
//! aucun pas d'annulation, laisse Annuler et Refaire marcher, et s'en va avec
//! la fenetre ; l'entree d'EQ 3 ; le plein ecran, et la fenetre rendue a sa
//! place.
//!
//! LA MAITRE EST MUETTE pendant l'auto-test : d'elle, on ne juge que le
//! compte ; les niveaux se jugent sur la piste.

use std::time::Instant;

use cp_sys::fxtap::chain_watch;
use cp_sys::reaper::Reaper;

use super::SelfTest;

/// Le ton de l'essai (`selftest_session_wav`) : une sinusoide a 0,4.
const TONE: f64 = 0.4 * std::f64::consts::FRAC_1_SQRT_2;
const EQ3: &str = "JS:CP FX Constellation/CP_FC_EQ3.jsfx";
const PLAY: i32 = 1007;
const STOP: i32 = 1016;
const UNDO: i32 = 40029;
const REDO: i32 = 40030;

/// Ce que la phase retient d'un pas a l'autre.
#[derive(Default)]
pub(super) struct ScopeT {
    g: String,
    /// La place de la fenetre avant le plein ecran, et son docker.
    rect: String,
    dock: String,
}

fn field(st: &str, k: &str) -> String {
    st.split_whitespace()
        .find_map(|w| w.strip_prefix(&format!("{k}=")))
        .unwrap_or("")
        .to_string()
}

fn num(st: &str, k: &str) -> f64 {
    field(st, k).parse().unwrap_or(-1.0)
}

fn has(st: &str, want: &[&str]) -> bool {
    want.iter().all(|w| st.split_whitespace().any(|x| x == *w))
}

fn near(v: f64, want: f64) -> bool {
    (v - want).abs() <= want * 0.08
}

fn ask(r: &Reaper, step: &str) -> String {
    r.ext_set("CP_Studio", "selftest_scp_step", step, false);
    r.ext_set("CP_Studio", "selftest_scp", "", false);
    let c = r.named_command("_CPSTUDIO_SCOPE_SELFTEST");
    if c != 0 {
        r.main_on_command(c);
    }
    r.ext_get("CP_Studio", "selftest_scp").unwrap_or_default()
}

fn name_of(r: &Reaper, g: &str) -> String {
    r.session_tracks(false)
        .into_iter()
        .find(|t| t.guid == g)
        .map_or(String::new(), |t| t.name)
}

impl SelfTest {
    pub(super) fn scope_tick(&mut self, r: &Reaper) -> bool {
        /// Ce que chaque pas attend du precedent (s).
        const WAIT: [f64; 18] = [
            0.3, 1.0, 1.5, 1.5, 1.0, 0.5, 0.6, 1.5, 0.6, 0.6, 0.8, 0.8, 0.8, 0.8, 0.6, 1.2, 0.8,
            0.6,
        ];
        let t = self.ui_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        if t < WAIT.get(self.keys_step as usize).copied().unwrap_or(0.0) {
            return false;
        }
        let g = self.scp.g.clone();
        let fx = |r: &Reaper| ask(r, &format!("fx {g}"));
        match self.keys_step {
            0 => {
                let wav = r
                    .ext_get("CP_Studio", "selftest_session_wav")
                    .unwrap_or_default();
                let n = r.session_tracks(false).len() as i32;
                let Some(g) = r.insert_track(n, "CPS scope") else {
                    self.say(false, "Scope : piste de test non creee".into());
                    return true;
                };
                let items = (0..12)
                    .filter(|k| r.insert_audio_item(&g, &wav, *k as f64).is_some())
                    .count();
                self.say(
                    items == 12,
                    format!("Scope : douze secondes de ton ({items})"),
                );
                r.undo_point("CPS scope");
                self.scp.g = g;
                if ask(r, "open dock").is_empty() {
                    self.say(false, "Scope : l'action de test n'existe pas".into());
                    return true;
                }
            }
            1 => {
                let st = ask(r, "state");
                self.say(
                    has(&st, &["open=1", "shown=1", "watch=1"]) && fx(r).starts_with("taps=0"),
                    format!("Scope : ouvert sur la maitre, aucun effet pose ; {st}"),
                );
                r.set_edit_cursor(0.0);
                r.main_on_command(PLAY);
                ask(r, "state");
            }
            2 => {
                let st = ask(r, "state");
                self.say(
                    has(&st, &["knows=1", "clock=project"])
                        && num(&st, "master_n") > 40_000.0
                        && num(&st, "master_gaps") <= 1.0,
                    format!("Scope : la maitre arrive (muette ici : son compte avance) ; {st}"),
                );
                ask(r, &format!("watch {g}"));
            }
            3 => {
                let st = ask(r, "state");
                self.say(
                    num(&st, "t0_n") > 40_000.0
                        && near(num(&st, "t0_rms"), TONE)
                        && num(&st, "t0_gaps") <= 1.0,
                    format!("Scope : la piste arrive a son niveau (attendu {TONE:.4}) ; {st}"),
                );
                self.say(
                    num(&st, "cost") < 0.3,
                    format!(
                        "Scope : une lecture par image coute {} ms (au pire {})",
                        field(&st, "cost"),
                        field(&st, "worst")
                    ),
                );
                let st = fx(r);
                self.say(
                    has(
                        &st,
                        &[
                            "taps=1",
                            "last=1",
                            "raw=1",
                            "seen=0",
                            "named=0",
                            "strip=0",
                            "strip_tap=0",
                            "kept_tap=0",
                        ],
                    ) && num(&st, "key") > 0.0,
                    format!("Scope : la prise est posee et aucune de nos vues ne la voit ; {st}"),
                );
                self.say(
                    field(&st, "undo") == "CPS_scope",
                    format!(
                        "Scope : poser la prise n'ajoute aucun pas d'annulation (« {} »)",
                        field(&st, "undo")
                    ),
                );
                r.set_track_value(&g, "D_VOL", 0.5);
                ask(r, "state");
            }
            4 => {
                let st = ask(r, "state");
                self.say(
                    near(num(&st, "t0_rms"), TONE * 0.5),
                    format!("Scope : le fader a -6 dB se voit ; {st}"),
                );
                r.set_track_value(&g, "B_MUTE", 1.0);
            }
            // Le temps que ce qui etait deja lu passe.
            5 => {
                ask(r, "state");
            }
            6 => {
                let st = ask(r, "state");
                self.say(
                    (0.0..1e-4).contains(&num(&st, "t0_peak")),
                    format!("Scope : muette, plus rien ; {st}"),
                );
                r.set_track_value(&g, "B_MUTE", 0.0);
                r.set_track_value(&g, "D_VOL", 1.0);
                // Comme nos vues le font : elles savent qu'une prise est la.
                chain_watch(true);
                let k = r.track_fx_add(&g, EQ3);
                chain_watch(false);
                let st = fx(r);
                self.say(
                    k == Some(0) && has(&st, &["taps=1", "last=1", "raw=2", "seen=1"]),
                    format!("Scope : un effet ajoute se pose avant la prise ({k:?}) ; {st}"),
                );
                ask(r, &format!("eq {g} 0"));
                ask(r, "state");
            }
            7 => {
                let st = ask(r, "state");
                self.say(
                    num(&st, "eq_n") > 30_000.0 && near(num(&st, "eq_rms"), TONE),
                    format!("Scope : ce qui entre dans EQ 3 arrive ; {st}"),
                );
                ask(r, "eq");
                r.main_on_command(STOP);
                // Comme REAPER le fait : apres la prise.
                let k = r.track_fx_add(&g, EQ3);
                self.say(k == Some(2), format!("Scope : un effet apres elle ({k:?})"));
            }
            // Un pas a part : REAPER fond en un seul deux gestes d'un meme
            // battement.
            8 => {
                let st = fx(r);
                self.say(
                    has(&st, &["taps=1", "last=1", "raw=3", "seen=2"]),
                    format!("Scope : la prise revient au bout ; {st}"),
                );
                r.set_track_name(&g, "CPS scope B");
                r.undo_point("CPS rename");
            }
            9 => {
                let st = fx(r);
                self.say(
                    field(&st, "undo") == "CPS_rename",
                    format!("Scope : le dernier pas est le geste, pas la prise ; {st}"),
                );
                r.main_on_command(UNDO);
            }
            10 => {
                let st = fx(r);
                self.say(
                    name_of(r, &g) == "CPS scope"
                        && has(&st, &["taps=1", "last=1"])
                        && field(&st, "redo") == "CPS_rename",
                    format!("Scope : annuler marche, la prise revient, Refaire reste ; {st}"),
                );
                r.main_on_command(REDO);
            }
            11 => {
                let st = fx(r);
                self.say(
                    name_of(r, &g) == "CPS scope B" && has(&st, &["taps=1", "last=1"]),
                    format!("Scope : refaire marche, une seule prise, au bout ; {st}"),
                );
                let st = ask(r, "state");
                self.scp.rect = field(&st, "rect");
                self.scp.dock = field(&st, "dock");
                ask(r, "full 1");
            }
            12 => {
                let st = ask(r, "state");
                self.say(
                    has(&st, &["full=1"]) && field(&st, "front") == field(&st, "screen"),
                    format!("Scope : le plein ecran couvre l'ecran ; {st}"),
                );
                ask(r, "full 0");
            }
            13 => {
                let st = ask(r, "state");
                self.say(
                    has(&st, &["open=1", "shown=1", "full=0"])
                        && field(&st, "rect") == self.scp.rect
                        && field(&st, "front") == self.scp.rect
                        && field(&st, "dock") == self.scp.dock,
                    format!(
                        "Scope : la fenetre est rendue a sa place ({} docker {}) ; {st}",
                        self.scp.rect, self.scp.dock
                    ),
                );
                ask(r, "close");
            }
            14 => {
                let st = fx(r);
                self.say(
                    has(&ask(r, "state"), &["open=0"])
                        && has(&st, &["taps=0", "raw=2"])
                        && field(&st, "undo") == "CPS_rename",
                    format!("Scope : fermee, la prise est partie sans pas d'annulation ; {st}"),
                );
                // Rouvrir (la piste regardee est dans le projet) entre Annuler
                // et Refaire : la prise se pose, Refaire doit survivre.
                r.main_on_command(UNDO);
                ask(r, "open dock");
            }
            15 => {
                let st = fx(r);
                self.say(
                    has(&st, &["taps=1", "last=1"]) && field(&st, "redo") == "CPS_rename",
                    format!("Scope : poser la prise ne vide pas Refaire ; {st}"),
                );
                r.main_on_command(REDO);
            }
            16 => {
                self.say(
                    name_of(r, &g) == "CPS scope B",
                    "Scope : Refaire apres la pose rend le geste".into(),
                );
                // Un effet qui tourne et un effet hors ligne, chacun son
                // reglage : retirer la prise ne perd ni l'un ni l'autre.
                r.set_track_fx_param(&g, 0, 0, 3.0);
                r.set_track_fx_param(&g, 1, 0, -5.0);
                r.track_fx_offline(&g, 1, true);
                ask(r, "close");
            }
            _ => {
                let st = fx(r);
                self.say(
                    has(&st, &["taps=0"]),
                    format!("Scope : rien ne reste sur la piste ; {st}"),
                );
                r.track_fx_offline(&g, 1, false);
                let v = [0, 1].map(|k| r.track_fx_param(&g, k, 0).unwrap_or(0.0));
                self.say(
                    v == [3.0, -5.0],
                    format!("Scope : les reglages sont restes, hors ligne aussi ({v:?})"),
                );
                r.delete_track(&g);
                return true;
            }
        }
        self.keys_step += 1;
        self.ui_at = Some(Instant::now());
        false
    }
}
