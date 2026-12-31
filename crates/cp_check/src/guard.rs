//! LE GARDIEN : il tourne sans fenetre, et repare le son de Windows tout seul.
//!
//! Rien ne joue : il lit le niveau des sorties toutes les deux secondes, et ne
//! tient aucun flux ouvert (un flux empecherait le PC de dormir). Une sortie
//! joue : il y ouvre un silence et compare, chaque seconde, ce que Windows y
//! puise a ce que la carte joue ([`crate::drift`]).
//!
//! Hors de vitesse : il relance le service audio de Windows (trois secondes).
//! La carte ne repart que si personne ne la tient : il la demande d'abord a
//! CP Studio ([`cp_sys::release`]). REAPER joue ou enregistre : il attend.
//! Quelqu'un parle dans un micro : il attend aussi, la relance le couperait.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use cp_sys::irq;
use cp_sys::procs::{self, Proc};
use cp_sys::release::{Answer, Guest};
use cp_sys::services;
use cp_sys::wasapi::{Mic, Output, Outputs, Probe};

use crate::drift::{Drift, Pace, Retry};
use crate::journal;

const SERVICE: &str = "Audiosrv";
/// Le temps que la carte reste seule avant que Windows la reprenne.
const REST: Duration = Duration::from_secs(2);
/// Sous ce niveau, rien ne joue.
const SOUND: f32 = 1e-6;
/// Le silence apres lequel on lache la sortie.
const QUIET: f64 = 5.0;
/// La liste des sorties se relit a ce rythme.
const LOOK: f64 = 30.0;
/// REAPER occupe, une sortie perdue : on redemande a ce rythme.
const AGAIN: f64 = 5.0;
/// Le micro lache depuis ce temps : la phrase est finie.
const SPOKEN: f64 = 5.0;

struct Watch {
    out: Output,
    name: String,
    probe: Option<(Probe, Drift)>,
    /// La derniere fois qu'elle a joue.
    heard: f64,
    /// Refusee (prise en exclusif) : pas avant.
    not_before: f64,
    /// La derniere bonne mesure, et son heure.
    good: Option<(f64, String)>,
    /// Elle ne repond plus : a rouvrir.
    dead: bool,
}

/// Une sortie hors de vitesse.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub name: String,
    pub rate: f64,
    pub want: u32,
    /// La derniere fois qu'elle allait bien.
    pub good: Option<String>,
}

pub struct Guard {
    t0: Instant,
    outs: Option<Outputs>,
    watch: Vec<Watch>,
    mics: Vec<Mic>,
    /// Qui a tenu un micro en dernier : ses numeros, ses noms, quand.
    mic: Option<(Vec<u32>, String, f64)>,
    looked: f64,
    /// Tout rouvrir.
    stale: bool,
    retry: Retry,
    /// Pas de reparation avant (REAPER occupe).
    later: f64,
    /// Cette panne est au journal.
    told: bool,
    log: Option<PathBuf>,
}

impl Guard {
    /// `log` : ou ecrire (rien : un essai qui se regarde).
    pub fn new(log: Option<PathBuf>) -> Guard {
        Guard {
            t0: Instant::now(),
            outs: None,
            watch: Vec::new(),
            mics: Vec::new(),
            mic: None,
            looked: f64::MIN,
            stale: true,
            retry: Retry::default(),
            later: 0.0,
            told: false,
            log,
        }
    }

    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    fn say(&self, t: &str) {
        if let Some(f) = &self.log {
            journal::add(f, t);
        }
    }

    /// Une mesure est en cours : une fois par seconde, sinon toutes les deux.
    pub fn pace(&self) -> Duration {
        let on = self.watch.iter().any(|w| w.probe.is_some());
        Duration::from_secs(if on { 1 } else { 2 })
    }

    /// Relit la liste des sorties si elle a change.
    fn look(&mut self, now: f64) {
        if !self.stale && now - self.looked < LOOK {
            return;
        }
        self.looked = now;
        if std::mem::take(&mut self.stale) {
            self.watch.clear();
            self.mics.clear();
            self.outs = Outputs::new();
        }
        let Some(outs) = &self.outs else {
            self.stale = true;
            return;
        };
        let Ok(ids) = outs.ids() else {
            self.stale = true;
            return;
        };
        self.mics = outs.mics().unwrap_or_default();
        self.watch.retain(|w| ids.contains(&w.out.id));
        if self.watch.len() == ids.len() {
            return;
        }
        let held: Vec<String> = self.watch.iter().map(|w| w.out.id.clone()).collect();
        for out in outs.open(&held).unwrap_or_default() {
            self.watch.push(Watch {
                name: irq::endpoint_name(&out.id),
                out,
                probe: None,
                heard: f64::MIN,
                not_before: 0.0,
                good: None,
                dead: false,
            });
        }
    }

    /// Qui tient un micro ?
    fn hear(&mut self, now: f64) {
        let mut pids: Vec<u32> = self
            .mics
            .iter()
            .flat_map(|m| m.users().unwrap_or_default())
            .collect();
        if pids.is_empty() {
            return;
        }
        pids.sort_unstable();
        pids.dedup();
        match &mut self.mic {
            Some(m) if m.0 == pids => m.2 = now,
            m => {
                let names: Vec<String> = procs::all()
                    .into_iter()
                    .filter(|p| pids.contains(&p.pid))
                    .map(|p| p.name)
                    .collect();
                *m = Some((pids, names.join(", "), now));
            }
        }
    }

    /// Le programme qui tient (ou tenait) un micro, et depuis combien de
    /// secondes il l'a lache.
    pub fn mic(&self) -> Option<(&str, f64)> {
        let now = self.now();
        self.mic.as_ref().map(|m| (m.1.as_str(), now - m.2))
    }

    /// Un battement : la premiere sortie hors de vitesse, s'il y en a une.
    pub fn step(&mut self) -> Option<Fault> {
        let now = self.now();
        self.look(now);
        self.hear(now);
        let (mut fault, mut fine) = (None, false);
        for w in &mut self.watch {
            match w.out.peak() {
                Ok(p) if p > SOUND => w.heard = now,
                Ok(_) => {}
                Err(_) => {
                    w.dead = true;
                    continue;
                }
            }
            if now - w.heard > QUIET {
                w.probe = None;
                continue;
            }
            let Some((probe, drift)) = &mut w.probe else {
                if now >= w.not_before {
                    match Probe::open(&w.out) {
                        Ok(p) => {
                            let d = Drift::new(p.rate);
                            w.probe = Some((p, d));
                        }
                        Err(_) => w.not_before = now + LOOK,
                    }
                }
                continue;
            };
            // L'heure se lit avec la mesure : les sorties d'avant ont pris
            // leur temps.
            let Ok(eaten) = probe.eaten() else {
                w.dead = true;
                continue;
            };
            match drift.feed(self.t0.elapsed().as_secs_f64(), eaten) {
                Pace::Wait => {}
                Pace::Good(r) => {
                    w.good = Some((r, journal::stamp()));
                    fine = true;
                }
                Pace::Off(rate) => {
                    fault = fault.or(Some(Fault {
                        name: w.name.clone(),
                        rate,
                        want: probe.rate,
                        good: w.good.as_ref().map(|g| g.1.clone()),
                    }));
                }
            }
        }
        // Une sortie perdue n'emporte pas les autres : elle se rouvre un peu
        // plus tard. Toutes perdues : le son de Windows a ete relance.
        let n = self.watch.len();
        self.watch.retain(|w| !w.dead);
        if self.watch.len() < n {
            self.looked = now - LOOK + AGAIN;
            self.stale = self.watch.is_empty();
        }
        if fault.is_none() && fine {
            self.retry.good(now);
            (self.told, self.later) = (false, 0.0);
        }
        fault
    }

    /// Ce qui se mesure en ce moment : (sortie, echantillons par seconde).
    pub fn rates(&self) -> Vec<(&str, f64)> {
        self.watch
            .iter()
            .filter(|w| w.probe.is_some())
            .filter_map(|w| Some((w.name.as_str(), w.good.as_ref()?.0)))
            .collect()
    }

    /// Repare, si c'est le moment. Vrai : le son de Windows a ete relance.
    pub fn heal(&mut self, f: &Fault) -> bool {
        let now = self.now();
        let open = procs::all();
        if !std::mem::replace(&mut self.told, true) {
            self.say(&format!(
                "FAULT {}: {:.0} instead of {}, good until {}, mic: {}, just opened: {}",
                f.name,
                f.rate,
                f.want,
                f.good.as_deref().unwrap_or("?"),
                self.mic()
                    .map_or("never".into(), |(n, s)| format!("{n} {s:.0} s ago")),
                young(&open)
            ));
        }
        if now < self.later || !self.retry.may(now) {
            return false;
        }
        if let Some((n, _)) = self.mic().filter(|m| m.1 < SPOKEN) {
            if self.later == 0.0 {
                self.say(&format!("{n} is using the microphone, later"));
            }
            self.later = now + 1.0;
            return false;
        }
        // La carte, si REAPER la tient. Les demandes tombent a la fin.
        let mut lent = Vec::new();
        for p in open
            .iter()
            .filter(|p| p.name.eq_ignore_ascii_case("reaper.exe"))
        {
            let Some(g) = Guest::ask(p.pid) else {
                self.say("REAPER is open without CP Studio");
                continue;
            };
            match g.wait(Duration::from_secs(3)) {
                Answer::Free => lent.push(g),
                a => {
                    if self.later == 0.0 {
                        self.say(match a {
                            Answer::Busy => "REAPER is playing, later",
                            _ => "REAPER does not answer, later",
                        });
                    }
                    self.later = now + AGAIN;
                    return false;
                }
            }
        }
        self.restart(!lent.is_empty());
        true
    }

    /// Relance le son de Windows et repart de zero.
    pub fn restart(&mut self, lent: bool) {
        self.watch.clear();
        self.mics.clear();
        self.outs = None;
        let t = Instant::now();
        let r = services::restart(SERVICE, REST);
        self.say(&match r {
            Ok(()) => format!(
                "{} in {:.1} s{}",
                journal::REPAIRED,
                t.elapsed().as_secs_f32(),
                if lent { ", REAPER let go" } else { "" }
            ),
            Err(e) => format!("Windows refused: {e}"),
        });
        self.retry.tried(self.now());
        self.stale = true;
        self.later = 0.0;
        self.told = false;
    }
}

/// Les programmes ouverts depuis moins de trois minutes, le plus recent
/// d'abord.
fn young(open: &[Proc]) -> String {
    let mut v: Vec<(f64, &str)> = open
        .iter()
        .filter_map(|p| Some((procs::age(p.pid)?, p.name.as_str())))
        .filter(|p| p.0 < 180.0)
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.dedup_by(|a, b| a.1 == b.1);
    if v.is_empty() {
        return "nothing".into();
    }
    v.iter()
        .take(24)
        .map(|(s, n)| format!("{n} {s:.0} s"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Tourne jusqu'a la fin de la session.
pub fn run(log: PathBuf) -> ! {
    // Arrete au milieu d'une reparation, il a pu laisser Windows sans son.
    let _ = services::start(SERVICE);
    let mut g = Guard::new(Some(log));
    loop {
        std::thread::sleep(g.pace());
        if let Some(f) = g.step() {
            g.heal(&f);
        }
    }
}
