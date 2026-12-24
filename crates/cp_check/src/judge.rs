//! Le verdict : des passages de pilotes a une phrase, et un coeur ou aller.

use cp_sys::cores::{self, Cpu};
use cp_sys::ktrace::Trace;

/// Un passage plus long retarde l'audio : a 64 echantillons, un bloc entier
/// dure 1,3 a 1,5 ms.
pub const LATE_US: f32 = 500.0;
/// Celui-la suffit a lui seul.
pub const BAD_US: f32 = 1000.0;

/// Un processeur logique pendant la mesure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    /// Le plus long passage.
    pub worst: f32,
    /// La part du temps tenue par les pilotes (0..1).
    pub busy: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// Rien ne retarde la carte son.
    Clear,
    /// `who` la bloque ; elle serait tranquille sur `to`.
    Blocked { who: String, us: f32, to: u8 },
    /// `who` la bloque, et aucun coeur n'est plus calme.
    Stuck { who: String, us: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// Par processeur logique (groupe 0).
    pub loads: Vec<Load>,
    /// Le processeur qui recoit les interruptions de la carte son.
    pub card: u8,
    /// Le plus long passage d'un AUTRE pilote sur ce processeur.
    pub worst: f32,
    pub verdict: Verdict,
}

/// Les pilotes qui portent l'USB, et ceux du son integre.
const USB: [&str; 5] = [
    "wdf01000.sys",
    "usbxhci.sys",
    "usbport.sys",
    "usbehci.sys",
    "ucx01000.sys",
];
const SOUND: [&str; 3] = ["hdaudbus.sys", "portcls.sys", "hdaudio.sys"];

/// Le nom qu'une personne donne a un pilote.
pub fn who(driver: &str) -> String {
    let d = driver.to_lowercase();
    let is = |l: &[&str]| l.iter().any(|p| d.starts_with(p));
    let s = if is(&["nvlddmkm", "nvhda"]) {
        "NVIDIA"
    } else if is(&["amdkmdag", "atikmdag", "amdwddmg"]) {
        "AMD graphics"
    } else if is(&["igdkmd", "igfx"]) {
        "Intel graphics"
    } else if is(&["dxgkrnl", "dxgmms"]) {
        "Graphics"
    } else if is(&[
        "ndis", "tcpip", "afd", "netio", "rt6", "rt2", "e1", "e2", "netwtw", "bcmwl", "ath",
        "mtkwl",
    ]) {
        "Network"
    } else if is(&["storport", "stornvme", "storahci", "iastor", "classpnp"]) {
        "Disk"
    } else if is(&["acpi", "intelppm", "amdppm", "processr"]) {
        "Power management"
    } else if is(&["wdf01000", "usb", "ucx"]) {
        "USB"
    } else if is(&["ntoskrnl", "hal."]) {
        "Windows"
    } else if d == "?" {
        "A driver"
    } else {
        return driver.to_string();
    };
    s.to_string()
}

/// `card` : le processeur impose par le reglage en vigueur, si on le connait.
/// `usb` : la carte est en USB. `cpus` : ceux de ce PC.
pub fn judge(t: &Trace, cpus: &[Cpu], usb: bool, card: Option<u8>) -> Report {
    let n = cpus
        .iter()
        .filter(|c| c.group == 0)
        .map(|c| c.index as usize + 1)
        .max()
        .unwrap_or(1)
        .min(64);
    let mut loads = vec![Load::default(); n];
    let bus: Vec<bool> = t
        .drivers
        .iter()
        .map(|d| {
            let d = d.to_lowercase();
            if usb { &USB[..] } else { &SOUND[..] }.contains(&d.as_str())
        })
        .collect();
    let own = |d: u16| bus.get(d as usize).copied().unwrap_or(false);
    let mut irqs = vec![0u32; n];
    for h in &t.holds {
        let Some(l) = loads.get_mut(h.cpu as usize) else {
            continue;
        };
        l.worst = l.worst.max(h.us);
        l.busy += h.us / 1e6 / t.secs.max(0.001) as f32;
        if h.isr && own(h.driver) {
            irqs[h.cpu as usize] += 1;
        }
    }
    // Sans reglage : la ou l'on voit passer les interruptions de son bus ;
    // sans aucune, le premier coeur, ou Windows met tout.
    let card = card.filter(|&c| (c as usize) < n).unwrap_or_else(|| {
        let best = irqs.iter().max().copied().unwrap_or(0);
        irqs.iter().position(|&v| v == best && v > 0).unwrap_or(0) as u8
    });
    let others = || {
        t.holds
            .iter()
            .filter(|h| h.cpu == card as u16 && !own(h.driver))
    };
    let top = others().max_by(|a, b| a.us.total_cmp(&b.us));
    let worst = top.map_or(0.0, |h| h.us);
    let late = others().filter(|h| h.us >= LATE_US).count();
    let verdict = match top {
        Some(h) if late >= 2 || worst >= BAD_US => {
            let who = who(t.drivers.get(h.driver as usize).map_or("?", |s| s));
            match quiet(&loads, cpus, card) {
                Some(to) if loads[to as usize].worst < worst * 0.5 => {
                    Verdict::Blocked { who, us: worst, to }
                }
                _ => Verdict::Stuck { who, us: worst },
            }
        }
        _ => Verdict::Clear,
    };
    Report {
        loads,
        card,
        worst,
        verdict,
    }
}

/// Le processeur le plus calme, loin du premier coeur (Windows y met toutes
/// les interruptions neuves) et de celui de la carte. Deux processeurs
/// logiques d'un meme coeur se genent : ils comptent ensemble. Les coeurs
/// puissants d'abord.
fn quiet(loads: &[Load], cpus: &[Cpu], card: u8) -> Option<u8> {
    let away = cores::away_from_first(cpus);
    let all: Vec<Cpu> = if away.is_empty() { cpus.to_vec() } else { away };
    let mine = cpus
        .iter()
        .find(|c| c.group == 0 && c.index == card)
        .map(|c| c.core);
    let pool: Vec<&Cpu> = all
        .iter()
        .filter(|c| c.group == 0 && (c.index as usize) < loads.len() && Some(c.core) != mine)
        .collect();
    let core = |k: u8| {
        cpus.iter()
            .filter(move |c| c.group == 0 && c.core == k)
            .filter_map(|c| loads.get(c.index as usize))
            .fold((0.0f32, 0.0f32), |(w, b), l| (w.max(l.worst), b + l.busy))
    };
    pool.iter()
        .min_by(|a, b| {
            let ((wa, ba), (wb, bb)) = (core(a.core), core(b.core));
            // Deux coeurs a 0,1 ms pres se valent : le moins occupe gagne.
            let step = |w: f32| (w / 100.0) as i32;
            (b.class.cmp(&a.class))
                .then(step(wa).cmp(&step(wb)))
                .then(ba.total_cmp(&bb))
                .then(a.index.cmp(&b.index))
        })
        .map(|c| c.index)
}

/// Une duree : « 2.0 ms », « 0.08 ms ».
pub fn ms(us: f32) -> String {
    if us >= 995.0 {
        format!("{:.1} ms", us / 1000.0)
    } else {
        format!("{:.2} ms", us / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_sys::ktrace::Hold;

    fn pc(cores: u8, threads: u8) -> Vec<Cpu> {
        (0..cores * threads)
            .map(|i| Cpu {
                id: i as u32,
                group: 0,
                index: i,
                core: i / threads,
                class: 0,
            })
            .collect()
    }

    fn trace(holds: &[(u16, f32, bool, &str)]) -> Trace {
        let mut drivers = vec!["?".to_string()];
        let holds = holds
            .iter()
            .map(|&(cpu, us, isr, d)| {
                let i = drivers.iter().position(|x| x == d).unwrap_or_else(|| {
                    drivers.push(d.into());
                    drivers.len() - 1
                });
                Hold {
                    at: 0.0,
                    us,
                    cpu,
                    isr,
                    driver: i as u16,
                }
            })
            .collect();
        Trace {
            secs: 10.0,
            holds,
            drivers,
        }
    }

    #[test]
    fn a_graphics_driver_on_the_card_core_is_named_and_left() {
        let t = trace(&[
            (0, 1.0, true, "Wdf01000.sys"),
            (0, 2008.0, false, "nvlddmkm.sys"),
            (1, 60.0, false, "storport.sys"),
            (1, 60.0, false, "storport.sys"),
            (2, 50.0, false, "ntoskrnl.exe"),
        ]);
        let r = judge(&t, &pc(3, 1), true, None);
        assert_eq!(r.card, 0);
        assert_eq!(
            r.verdict,
            Verdict::Blocked {
                who: "NVIDIA".into(),
                us: 2008.0,
                to: 2
            }
        );
    }

    #[test]
    fn the_same_driver_on_another_core_is_harmless() {
        let t = trace(&[
            (2, 1.0, true, "Wdf01000.sys"),
            (0, 1578.0, false, "nvlddmkm.sys"),
            (2, 78.0, false, "Wdf01000.sys"),
        ]);
        for card in [None, Some(2)] {
            let r = judge(&t, &pc(6, 1), true, card);
            assert_eq!((r.card, r.verdict.clone()), (2, Verdict::Clear));
        }
    }

    #[test]
    fn one_medium_hold_is_not_a_verdict_two_are() {
        let one = [(0, 700.0, false, "ndis.sys")];
        assert_eq!(
            judge(&trace(&one), &pc(4, 1), true, None).verdict,
            Verdict::Clear
        );
        let two = [one[0], one[0]];
        assert!(matches!(
            judge(&trace(&two), &pc(4, 1), true, None).verdict,
            Verdict::Blocked { who, .. } if who == "Network"
        ));
    }

    #[test]
    fn the_card_own_bus_is_never_the_culprit() {
        let t = trace(&[
            (0, 5.0, true, "Wdf01000.sys"),
            (0, 1500.0, false, "Wdf01000.sys"),
        ]);
        assert_eq!(judge(&t, &pc(4, 1), true, None).verdict, Verdict::Clear);
    }

    #[test]
    fn both_threads_of_the_quiet_core_are_quiet() {
        // Le 3 est calme, mais son jumeau (le 2) est tenu : on va au 4.
        let t = trace(&[
            (0, 2000.0, false, "nvlddmkm.sys"),
            (2, 900.0, false, "storport.sys"),
            (6, 300.0, false, "storport.sys"),
        ]);
        assert!(matches!(
            judge(&t, &pc(4, 2), true, None).verdict,
            Verdict::Blocked { to: 4, .. }
        ));
    }

    #[test]
    fn a_strong_core_is_preferred_to_an_efficient_one() {
        let mut p = pc(6, 1);
        for c in &mut p[..3] {
            c.class = 1;
        }
        let t = trace(&[
            (0, 2000.0, false, "nvlddmkm.sys"),
            (1, 90.0, false, "ntoskrnl.exe"),
            (2, 80.0, false, "ntoskrnl.exe"),
        ]);
        assert!(matches!(
            judge(&t, &p, true, None).verdict,
            Verdict::Blocked { to: 2, .. }
        ));
    }

    #[test]
    fn nowhere_quieter_is_said() {
        let t = trace(&[(0, 2000.0, false, "bad.sys"), (1, 1900.0, false, "bad.sys")]);
        assert_eq!(
            judge(&t, &pc(2, 1), true, None).verdict,
            Verdict::Stuck {
                who: "bad.sys".into(),
                us: 2000.0
            }
        );
    }

    #[test]
    fn an_empty_trace_is_clear() {
        let r = judge(&Trace::default(), &[], true, Some(9));
        assert_eq!((r.card, r.verdict), (0, Verdict::Clear));
    }

    #[test]
    fn a_time_is_read_at_a_glance() {
        assert_eq!(ms(2008.0), "2.0 ms");
        assert_eq!(ms(78.0), "0.08 ms");
        assert_eq!(ms(999.0), "1.0 ms");
    }
}
