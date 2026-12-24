//! LES RECETTES : six batteries, seize coups chacune, aux memes places
//! ([`crate::Role`]). Un motif ecrit sur l'une se joue sur les autres.
//!
//! - Eight : la boite analogique, ronde et longue.
//! - Nine : house et techno, sec et percutant.
//! - Dust : une batterie reechantillonnee, douze bits, une petite piece.
//! - Trap : une grosse caisse qui tient la basse, des charlestons minuscules.
//! - Industrial : la tole, la saturation, le bruit.
//! - Minimal : des clics, des gouttes, presque rien.

use crate::dsp::*;
use crate::voice::*;
use crate::{Role, Take, mono, wide};

pub type Recipe = fn(Role) -> Take;

/// La charleston des vieilles boites, plus ou moins longue.
fn box_hat(tune: f64, hp: f64, t60: f64) -> Metal {
    Metal {
        tune,
        cross: 0.25,
        bands: [(3440.0 * tune, 1.6, 0.5), (7100.0 * tune, 1.6, 1.0)],
        hp,
        noise: 0.12,
        t60,
        snap: (0.35, t60 * 0.25),
        drive: 0.0,
    }
}

// ---------------------------------------------------------------------------
// Eight
// ---------------------------------------------------------------------------

pub fn eight(role: Role) -> Take {
    let tom = |hz: f64, t60: f64, s: u64| {
        let mut x = thump(
            &Thump {
                hz,
                sweep: [(hz * 0.55, 12.0), (hz * 0.12, 60.0)],
                t60,
                drive: 0.9,
                click: (0.10, 1800.0, 9.0),
                ..Thump::default()
            },
            s,
        );
        // Le souffle rose de la peau.
        let w = hiss(
            &Hiss {
                hp: 180.0,
                lp: 900.0,
                t60: t60 * 0.5,
                ..Hiss::default()
            },
            s + 9,
        );
        mix(&mut x, &w, 0.10, 0);
        x
    };
    match role {
        Role::Kick => mono(thump(
            &Thump {
                hz: 50.5,
                sweep: [(95.0, 5.0), (14.0, 32.0)],
                sag: 0.07,
                t60: 1.45,
                hold: 14.0,
                drive: 1.15,
                bias: 0.06,
                click: (0.16, 2100.0, 6.0),
            },
            11,
        )),
        Role::Rim => {
            let mut x = struck(
                &[Mode(1667.0, 0.042, 1.0), Mode(455.0, 0.055, 0.75)],
                0.25,
                0.5,
                12,
            );
            unit_peak(&mut x);
            sat(&mut x, 1.8, 0.2);
            hp(&mut x, 320.0);
            mono(x)
        }
        Role::Snare => mono(snare(
            &Snare {
                modes: &[Mode(182.0, 0.22, 1.0), Mode(334.0, 0.15, 0.55)],
                bend: (1.25, 5.0),
                wires: 0.62,
                hiss: Hiss {
                    hp: 900.0,
                    lp: 8500.0,
                    peak: (2600.0, 0.8, 0.5),
                    t60: 0.26,
                    snap: (0.35, 0.05),
                    ..Hiss::default()
                },
                crack: (0.18, 3200.0, 5.0),
                drive: 0.9,
            },
            13,
        )),
        Role::Clap => wide(0.55, 14, |s| {
            clap(
                &Clap {
                    hz: 1050.0,
                    q: 1.7,
                    bursts: 4,
                    gap_ms: 10.5,
                    burst: 0.030,
                    tail: 0.38,
                    tail_lv: 0.33,
                    air: 0.22,
                    drive: 0.8,
                },
                s,
            )
        }),
        Role::Backbeat => mono(snap(1850.0, 0.10, 1.4, 15)),
        Role::LowTom => mono(tom(82.0, 0.85, 16)),
        Role::MidTom => mono(tom(123.0, 0.68, 17)),
        Role::HighTom => mono(tom(172.0, 0.52, 18)),
        Role::ClosedHat => mono(metal(&box_hat(1.0, 6500.0, 0.085), 19)),
        Role::PedalHat => {
            let mut m = box_hat(0.94, 5200.0, 0.13);
            m.snap = (0.15, 0.03);
            mono(metal(&m, 20))
        }
        Role::OpenHat => wide(0.35, 21, |s| metal(&box_hat(1.0, 6300.0, 0.62), s)),
        Role::Low => mono(thump(
            &Thump {
                hz: 214.0,
                sweep: [(70.0, 6.0), (0.0, 1.0)],
                t60: 0.30,
                drive: 0.7,
                click: (0.12, 1500.0, 5.0),
                ..Thump::default()
            },
            22,
        )),
        Role::Bell => mono(bell((540.0, 800.0), (2640.0, 1.6), 0.42, (0.55, 0.055))),
        Role::Shake => mono(hiss(
            &Hiss {
                hp: 4800.0,
                lp: 13_000.0,
                rise: 9.0,
                t60: 0.075,
                ..Hiss::default()
            },
            24,
        )),
        Role::Crash => wide(0.6, 25, |s| {
            let mut x = metal(
                &Metal {
                    tune: 1.0,
                    cross: 0.45,
                    bands: [(3300.0, 0.9, 0.8), (7600.0, 0.9, 1.0)],
                    hp: 2100.0,
                    noise: 0.5,
                    t60: 2.3,
                    snap: (0.45, 0.35),
                    drive: 0.0,
                },
                s,
            );
            mix(&mut x, &tick(6000.0, 0.6, 30.0, s + 3), 0.35, 0);
            x
        }),
        Role::Ride => wide(0.35, 26, |s| {
            let mut x = metal(
                &Metal {
                    tune: 1.31,
                    cross: 0.15,
                    bands: [(4600.0, 2.2, 1.0), (8800.0, 1.4, 0.55)],
                    hp: 3000.0,
                    noise: 0.06,
                    t60: 1.35,
                    snap: (0.5, 0.12),
                    drive: 0.0,
                },
                s,
            );
            mix(&mut x, &tick(5200.0, 1.2, 12.0, s + 3), 0.5, 0);
            x
        }),
    }
}

/// Un claquement de doigts : une bande etroite, deux chocs serres.
fn snap(hz: f64, t60: f64, drive: f64, seed: u64) -> Vec<f64> {
    let hit = |s: u64, t: f64| {
        hiss(
            &Hiss {
                hp: hz * 0.6,
                lp: 9000.0,
                peak: (hz, 3.2, 3.0),
                t60: t,
                snap: (0.6, t * 0.2),
                ..Hiss::default()
            },
            s,
        )
    };
    let mut x = hit(seed, t60 * 0.25);
    x.iter_mut().for_each(|v| *v *= 0.55);
    mix(&mut x, &hit(seed + 1, t60), 1.0, n(0.0065));
    unit_peak(&mut x);
    sat(&mut x, drive, 0.1);
    x
}

// ---------------------------------------------------------------------------
// Nine
// ---------------------------------------------------------------------------

pub fn nine(role: Role) -> Take {
    let tom = |hz: f64, t60: f64, s: u64| {
        thump(
            &Thump {
                hz,
                sweep: [(hz * 0.9, 9.0), (hz * 0.38, 38.0)],
                t60,
                hold: 12.0,
                drive: 1.7,
                bias: 0.05,
                click: (0.22, 2600.0, 14.0),
                ..Thump::default()
            },
            s,
        )
    };
    // Un vrai plateau, bref, sous un souffle : ni les six carres d'Eight.
    let hat = |t60: f64, hz: f64, s: u64| {
        let mut x = plate(
            &Plate {
                modes: 48,
                lo: 2600.0,
                hi: 16_000.0,
                t60: t60 * 1.5,
                tilt: 0.25,
                slope: 1.5,
                bell: &[],
                stick: (0.05, 2.0),
                wash: (0.8, hz, t60),
            },
            s,
        );
        hp(&mut x, hz * 0.8);
        unit_peak(&mut x);
        sat(&mut x, 1.3, 0.0);
        x
    };
    match role {
        Role::Kick => mono(thump(
            &Thump {
                hz: 51.0,
                sweep: [(210.0, 7.0), (62.0, 30.0)],
                sag: 0.03,
                t60: 0.52,
                hold: 34.0,
                drive: 1.9,
                bias: 0.05,
                click: (0.42, 3400.0, 9.0),
            },
            31,
        )),
        Role::Rim => {
            let mut x = struck(
                &[
                    Mode(222.0, 0.030, 0.7),
                    Mode(498.0, 0.034, 1.0),
                    Mode(1010.0, 0.026, 0.9),
                    Mode(2350.0, 0.012, 0.5),
                ],
                0.18,
                0.8,
                32,
            );
            unit_peak(&mut x);
            sat(&mut x, 3.0, 0.15);
            hp(&mut x, 260.0);
            mono(x)
        }
        Role::Snare => mono(snare(
            &Snare {
                modes: &[Mode(188.0, 0.16, 1.0), Mode(331.0, 0.10, 0.6)],
                bend: (1.7, 7.0),
                wires: 0.95,
                hiss: Hiss {
                    hp: 1500.0,
                    lp: 10_500.0,
                    peak: (4200.0, 0.8, 0.6),
                    t60: 0.21,
                    snap: (0.5, 0.045),
                    ..Hiss::default()
                },
                crack: (0.45, 3800.0, 5.0),
                drive: 1.5,
            },
            33,
        )),
        Role::Clap => wide(0.5, 34, |s| {
            clap(
                &Clap {
                    hz: 1220.0,
                    q: 1.3,
                    bursts: 4,
                    gap_ms: 9.0,
                    burst: 0.022,
                    tail: 0.24,
                    tail_lv: 0.42,
                    air: 0.4,
                    drive: 1.6,
                },
                s,
            )
        }),
        Role::Backbeat => mono(snare(
            &Snare {
                modes: &[Mode(262.0, 0.085, 1.0), Mode(455.0, 0.055, 0.7)],
                bend: (1.5, 5.0),
                wires: 0.8,
                hiss: Hiss {
                    hp: 2600.0,
                    lp: 12_500.0,
                    t60: 0.12,
                    snap: (0.6, 0.025),
                    ..Hiss::default()
                },
                crack: (0.6, 4800.0, 4.0),
                drive: 1.8,
            },
            35,
        )),
        Role::LowTom => mono(tom(84.0, 0.40, 36)),
        Role::MidTom => mono(tom(122.0, 0.33, 37)),
        Role::HighTom => mono(tom(168.0, 0.27, 38)),
        Role::ClosedHat => mono(hat(0.075, 7200.0, 39)),
        Role::PedalHat => mono(hat(0.12, 5600.0, 40)),
        Role::OpenHat => wide(0.4, 41, |s| hat(0.46, 6800.0, s)),
        // Un bongo : court, haut, la paume.
        Role::Low => {
            let mut x = struck(
                &[
                    Mode(338.0, 0.17, 1.0),
                    Mode(541.0, 0.07, 0.4),
                    Mode(724.0, 0.05, 0.25),
                ],
                0.9,
                1.5,
                42,
            );
            unit_peak(&mut x);
            mix(&mut x, &tick(2600.0, 0.9, 7.0, 43), 0.35, 0);
            sat(&mut x, 1.1, 0.05);
            mono(x)
        }
        Role::Bell => {
            let mut x = struck(
                &[Mode(2480.0, 0.075, 1.0), Mode(5230.0, 0.03, 0.25)],
                0.12,
                0.6,
                44,
            );
            unit_peak(&mut x);
            sat(&mut x, 1.4, 0.1);
            mono(x)
        }
        Role::Shake => wide(0.4, 45, |s| tambourine(0.22, 1.0, s)),
        Role::Crash => wide(0.55, 46, |s| {
            let mut x = plate(
                &Plate {
                    modes: 72,
                    lo: 420.0,
                    hi: 15_500.0,
                    t60: 1.9,
                    tilt: 0.28,
                    slope: 1.2,
                    bell: &[],
                    stick: (0.08, 3.0),
                    wash: (0.9, 2600.0, 1.7),
                },
                s,
            );
            hp(&mut x, 500.0);
            unit_peak(&mut x);
            sat(&mut x, 1.2, 0.0);
            x
        }),
        Role::Ride => wide(0.35, 47, |s| {
            let mut x = plate(
                &Plate {
                    modes: 56,
                    lo: 640.0,
                    hi: 14_000.0,
                    t60: 2.3,
                    tilt: 0.35,
                    slope: 0.0,
                    bell: &[
                        Mode(3120.0, 0.7, 1.6),
                        Mode(4730.0, 0.5, 1.4),
                        Mode(6180.0, 0.35, 1.1),
                    ],
                    stick: (0.07, 1.2),
                    wash: (0.28, 5000.0, 0.9),
                },
                s,
            );
            hp(&mut x, 900.0);
            unit_peak(&mut x);
            x
        }),
    }
}

/// Des sonnailles : des paires de disques, chacune ses modes.
fn tambourine(t60: f64, tune: f64, seed: u64) -> Vec<f64> {
    let base = [
        4350.0, 5480.0, 6710.0, 7930.0, 9120.0, 10_640.0, 12_300.0, 14_100.0,
    ];
    let modes: Vec<Mode> = base
        .iter()
        .enumerate()
        .map(|(i, f)| {
            Mode(
                f * tune,
                t60 * (1.0 - 0.06 * i as f64),
                1.0 - 0.07 * i as f64,
            )
        })
        .collect();
    let mut x = grains(
        &Grains {
            count: 16,
            spread: 0.05,
            modes: &modes,
            air: (0.35, 6000.0),
            t60,
        },
        seed,
    );
    hp(&mut x, 2500.0);
    x
}

// ---------------------------------------------------------------------------
// Dust
// ---------------------------------------------------------------------------

/// La poussiere : une piece courte, le filtre, douze bits a 27 kHz, la bande.
fn dusty(mut x: Vec<f64>, wet: f64, top: f64, drive: f64, seed: u64) -> Vec<f64> {
    unit_peak(&mut x);
    if wet > 0.0 {
        let len = x.len() + n(0.12);
        let r = room(&x, 7.3, 0.26, 4200.0, 1.0 + 0.013 * (seed % 5) as f64, len);
        mix(&mut x, &r, wet, 0);
        unit_peak(&mut x);
    }
    lp(&mut x, 11_500.0);
    x.iter_mut().for_each(|v| *v *= 0.8);
    crush(&mut x, 7, 12);
    lp(&mut x, top);
    lp(&mut x, 15_000.0);
    sat(&mut x, drive, 0.12);
    x
}

pub fn dust(role: Role) -> Take {
    // Une peau acoustique : les modes d'une membrane ronde.
    let skin = |hz: f64, t60: f64, contact: f64, s: u64| {
        let mut x = struck(
            &[
                Mode(hz, t60, 1.0),
                Mode(hz * 1.59, t60 * 0.55, 0.45),
                Mode(hz * 2.14, t60 * 0.40, 0.30),
                Mode(hz * 2.30, t60 * 0.35, 0.22),
                Mode(hz * 2.65, t60 * 0.30, 0.18),
                Mode(hz * 2.92, t60 * 0.25, 0.15),
                Mode(hz * 3.50, t60 * 0.20, 0.10),
            ],
            contact,
            0.8,
            s,
        );
        unit_peak(&mut x);
        x
    };
    let hat = |t60: f64, lo: f64, wash: f64, s: u64| {
        let mut x = plate(
            &Plate {
                modes: 56,
                lo,
                hi: 12_500.0,
                t60: t60 * 1.6,
                tilt: 0.3,
                slope: 0.5,
                bell: &[],
                stick: (0.07, 1.5),
                wash: (wash, 4200.0, t60),
            },
            s,
        );
        hp(&mut x, 2600.0);
        x
    };
    match role {
        Role::Kick => {
            let mut x = thump(
                &Thump {
                    hz: 58.0,
                    sweep: [(120.0, 6.0), (30.0, 28.0)],
                    t60: 0.36,
                    hold: 10.0,
                    drive: 1.5,
                    bias: 0.15,
                    click: (0.35, 1900.0, 11.0),
                    ..Thump::default()
                },
                51,
            );
            mix(&mut x, &skin(94.0, 0.13, 1.6, 52), 0.35, 0);
            boost(&mut x, 320.0, 0.9, -3.0);
            mono(dusty(x, 0.10, 9000.0, 1.5, 0))
        }
        Role::Rim => mono(dusty(
            struck(
                &[
                    Mode(412.0, 0.055, 0.8),
                    Mode(836.0, 0.045, 1.0),
                    Mode(1730.0, 0.030, 0.9),
                    Mode(3080.0, 0.014, 0.5),
                ],
                0.22,
                1.2,
                53,
            ),
            0.20,
            10_000.0,
            1.4,
            1,
        )),
        Role::Snare => {
            let x = snare(
                &Snare {
                    modes: &[
                        Mode(196.0, 0.17, 1.0),
                        Mode(312.0, 0.10, 0.5),
                        Mode(430.0, 0.07, 0.35),
                        Mode(586.0, 0.05, 0.2),
                    ],
                    bend: (1.15, 6.0),
                    wires: 0.75,
                    hiss: Hiss {
                        hp: 700.0,
                        lp: 7500.0,
                        peak: (1900.0, 0.7, 0.7),
                        t60: 0.20,
                        snap: (0.45, 0.05),
                        ..Hiss::default()
                    },
                    crack: (0.4, 2600.0, 6.0),
                    drive: 1.0,
                },
                54,
            );
            mono(dusty(x, 0.24, 9500.0, 1.6, 2))
        }
        Role::Clap => wide(0.3, 55, |s| {
            let x = clap(
                &Clap {
                    hz: 960.0,
                    q: 1.1,
                    bursts: 5,
                    gap_ms: 7.5,
                    burst: 0.020,
                    tail: 0.16,
                    tail_lv: 0.35,
                    air: 0.25,
                    drive: 0.8,
                },
                s,
            );
            dusty(x, 0.30, 9000.0, 1.4, s % 2)
        }),
        // Le fantome : les timbres seuls, un balai.
        Role::Backbeat => {
            let x = snare(
                &Snare {
                    modes: &[Mode(228.0, 0.09, 0.6), Mode(363.0, 0.06, 0.35)],
                    bend: (1.0, 5.0),
                    wires: 1.0,
                    hiss: Hiss {
                        hp: 1100.0,
                        lp: 8000.0,
                        peak: (3000.0, 0.7, 0.5),
                        rise: 1.5,
                        t60: 0.15,
                        snap: (0.3, 0.04),
                    },
                    crack: (0.0, 2600.0, 6.0),
                    drive: 0.6,
                },
                56,
            );
            mono(dusty(x, 0.22, 8500.0, 1.2, 3))
        }
        Role::LowTom => mono(dusty(skin(78.0, 0.62, 2.6, 57), 0.15, 8000.0, 1.3, 1)),
        Role::MidTom => mono(dusty(skin(112.0, 0.50, 2.2, 58), 0.15, 8000.0, 1.3, 2)),
        Role::HighTom => mono(dusty(skin(158.0, 0.40, 1.9, 59), 0.15, 8000.0, 1.3, 3)),
        Role::ClosedHat => mono(dusty(hat(0.09, 2300.0, 0.7, 60), 0.0, 10_500.0, 0.9, 0)),
        Role::PedalHat => mono(dusty(hat(0.13, 1500.0, 0.35, 61), 0.08, 8000.0, 0.9, 0)),
        Role::OpenHat => wide(0.25, 62, |s| {
            dusty(hat(0.50, 1900.0, 0.6, s), 0.0, 10_000.0, 0.9, 0)
        }),
        Role::Low => mono(dusty(skin(186.0, 0.26, 1.4, 63), 0.16, 9000.0, 1.3, 4)),
        // Un bloc de bois.
        Role::Bell => mono(dusty(
            struck(
                &[
                    Mode(742.0, 0.075, 1.0),
                    Mode(1190.0, 0.05, 0.5),
                    Mode(2050.0, 0.025, 0.3),
                ],
                0.35,
                0.8,
                64,
            ),
            0.18,
            9000.0,
            1.3,
            1,
        )),
        Role::Shake => mono(dusty(
            hiss(
                &Hiss {
                    hp: 3300.0,
                    lp: 10_000.0,
                    peak: (5200.0, 1.2, 0.6),
                    rise: 16.0,
                    t60: 0.10,
                    ..Hiss::default()
                },
                65,
            ),
            0.06,
            10_000.0,
            0.8,
            0,
        )),
        Role::Crash => wide(0.4, 66, |s| {
            let x = plate(
                &Plate {
                    modes: 72,
                    lo: 330.0,
                    hi: 12_500.0,
                    t60: 1.7,
                    tilt: 0.4,
                    slope: 0.0,
                    bell: &[],
                    stick: (0.12, 2.5),
                    wash: (0.5, 2200.0, 1.1),
                },
                s,
            );
            dusty(x, 0.0, 9500.0, 1.1, 0)
        }),
        Role::Ride => wide(0.25, 67, |s| {
            let x = plate(
                &Plate {
                    modes: 56,
                    lo: 520.0,
                    hi: 11_500.0,
                    t60: 1.5,
                    tilt: 0.4,
                    slope: -0.5,
                    bell: &[Mode(2410.0, 0.7, 1.3), Mode(3680.0, 0.5, 1.2)],
                    stick: (0.10, 1.0),
                    wash: (0.12, 4000.0, 0.6),
                },
                s,
            );
            dusty(x, 0.0, 9000.0, 0.9, 0)
        }),
    }
}

// ---------------------------------------------------------------------------
// Trap
// ---------------------------------------------------------------------------

pub fn trap(role: Role) -> Take {
    let hat = |t60: f64, hp: f64, s: u64| {
        metal(
            &Metal {
                tune: 1.42,
                cross: 0.5,
                bands: [(6200.0, 1.2, 0.55), (10_800.0, 1.1, 1.0)],
                hp,
                noise: 0.55,
                t60,
                snap: (0.55, t60 * 0.22),
                drive: 1.4,
            },
            s,
        )
    };
    let tom = |hz: f64, t60: f64, s: u64| {
        thump(
            &Thump {
                hz,
                sweep: [(hz * 1.4, 8.0), (hz * 0.5, 45.0)],
                sag: 0.05,
                t60,
                hold: 20.0,
                drive: 2.6,
                bias: 0.1,
                click: (0.18, 3000.0, 6.0),
            },
            s,
        )
    };
    match role {
        // Un fa (43,65 Hz) : l'octave du bas d'une basse.
        Role::Kick => {
            let mut x = thump(
                &Thump {
                    hz: 43.65,
                    sweep: [(170.0, 6.0), (38.0, 26.0)],
                    sag: 0.0,
                    t60: 2.3,
                    hold: 60.0,
                    drive: 2.4,
                    bias: 0.18,
                    click: (0.30, 3800.0, 4.0),
                },
                71,
            );
            // Les petits haut-parleurs entendent les harmoniques.
            boost(&mut x, 175.0, 0.8, 3.0);
            mono(x)
        }
        Role::Rim => {
            let mut x = struck(
                &[
                    Mode(1240.0, 0.022, 0.8),
                    Mode(2140.0, 0.018, 1.0),
                    Mode(620.0, 0.030, 0.6),
                ],
                0.10,
                1.0,
                72,
            );
            unit_peak(&mut x);
            sat(&mut x, 2.6, 0.1);
            hp(&mut x, 450.0);
            mono(x)
        }
        Role::Snare => wide(0.35, 73, |s| {
            snare(
                &Snare {
                    modes: &[Mode(218.0, 0.13, 1.0), Mode(402.0, 0.08, 0.5)],
                    bend: (1.9, 6.0),
                    wires: 1.1,
                    hiss: Hiss {
                        hp: 1900.0,
                        lp: 14_000.0,
                        peak: (6500.0, 0.7, 0.6),
                        t60: 0.24,
                        snap: (0.55, 0.05),
                        ..Hiss::default()
                    },
                    crack: (0.55, 5200.0, 4.0),
                    drive: 1.9,
                },
                s,
            )
        }),
        Role::Clap => wide(0.95, 74, |s| {
            clap(
                &Clap {
                    hz: 1450.0,
                    q: 1.0,
                    bursts: 5,
                    gap_ms: 8.0,
                    burst: 0.020,
                    tail: 0.34,
                    tail_lv: 0.40,
                    air: 0.75,
                    drive: 1.8,
                },
                s,
            )
        }),
        Role::Backbeat => wide(0.7, 75, |s| snap(2350.0, 0.16, 1.4, s)),
        Role::LowTom => mono(tom(65.4, 0.95, 76)),
        Role::MidTom => mono(tom(98.0, 0.75, 77)),
        Role::HighTom => mono(tom(146.8, 0.58, 78)),
        Role::ClosedHat => mono(hat(0.042, 8200.0, 79)),
        Role::PedalHat => mono(hat(0.075, 6800.0, 80)),
        Role::OpenHat => wide(0.5, 81, |s| hat(0.34, 7600.0, s)),
        // Le laser : quatre octaves en un quart de seconde.
        Role::Low => {
            let mut x = glide(3400.0, 85.0, 170.0, 0.34, 1.8);
            mix(&mut x, &tick(6000.0, 0.7, 12.0, 82), 0.3, 0);
            mono(x)
        }
        Role::Bell => {
            let mut x = bell((587.3, 879.0), (2900.0, 1.1), 0.36, (0.4, 0.05));
            sat(&mut x, 3.0, 0.1);
            mono(x)
        }
        Role::Shake => mono(hiss(
            &Hiss {
                hp: 7000.0,
                lp: 16_000.0,
                rise: 7.0,
                t60: 0.055,
                ..Hiss::default()
            },
            84,
        )),
        Role::Crash => wide(0.85, 85, |s| {
            let mut x = plate(
                &Plate {
                    modes: 72,
                    lo: 700.0,
                    hi: 17_000.0,
                    t60: 2.4,
                    tilt: 0.22,
                    slope: 2.0,
                    bell: &[],
                    stick: (0.05, 3.0),
                    wash: (1.1, 4200.0, 2.2),
                },
                s,
            );
            hp(&mut x, 900.0);
            x
        }),
        Role::Ride => wide(0.5, 86, |s| {
            let mut x = plate(
                &Plate {
                    modes: 40,
                    lo: 1800.0,
                    hi: 16_000.0,
                    t60: 1.2,
                    tilt: 0.3,
                    slope: 0.5,
                    bell: &[Mode(3960.0, 0.8, 2.6), Mode(5940.0, 0.5, 2.0)],
                    stick: (0.05, 0.8),
                    wash: (0.2, 7000.0, 0.5),
                },
                s,
            );
            hp(&mut x, 1500.0);
            x
        }),
    }
}

// ---------------------------------------------------------------------------
// Industrial
// ---------------------------------------------------------------------------

/// La tole : un pli, une saturation, et ce qui passe d'un haut-parleur use.
fn harsh(mut x: Vec<f64>, fold_d: f64, drive: f64, low: f64, top: f64) -> Vec<f64> {
    unit_peak(&mut x);
    if fold_d > 0.0 {
        fold(&mut x, fold_d);
    }
    sat(&mut x, drive, 0.2);
    hp(&mut x, low);
    lp(&mut x, top);
    x
}

/// Une tole ou un fut : des modes serres et faux, de `hz` a `hz * span`.
fn sheet(hz: f64, spread: f64, t60: f64, count: usize, seed: u64) -> Vec<Mode> {
    let mut r = Rng::new(seed);
    (0..count)
        .map(|i| {
            let u = (i as f64 + 0.7 * r.unit()) / count as f64;
            Mode(
                hz * spread.powf(u),
                t60 * (1.0 - 0.75 * u) * r.range(0.7, 1.2),
                (1.0 - 0.5 * u) * r.range(0.5, 1.0),
            )
        })
        .collect()
}

pub fn industrial(role: Role) -> Take {
    let hat = |t60: f64, hp: f64, s: u64| {
        metal(
            &Metal {
                tune: 0.83,
                cross: 0.9,
                bands: [(4300.0, 2.4, 1.0), (9200.0, 1.8, 0.9)],
                hp,
                noise: 0.35,
                t60,
                snap: (0.45, t60 * 0.2),
                drive: 3.2,
            },
            s,
        )
    };
    // Un baril : la peau d'un tom, les modes d'un fut.
    let drum = |hz: f64, t60: f64, s: u64| {
        let mut x = thump(
            &Thump {
                hz,
                sweep: [(hz * 1.6, 10.0), (0.0, 1.0)],
                t60,
                hold: 15.0,
                drive: 1.0,
                ..Thump::default()
            },
            s,
        );
        let mut m = struck(&sheet(hz * 2.3, 9.0, t60 * 0.8, 14, s + 1), 0.6, 1.0, s + 2);
        unit_peak(&mut m);
        mix(&mut x, &m, 0.55, 0);
        harsh(x, 0.0, 2.6, 45.0, 9000.0)
    };
    match role {
        Role::Kick => {
            let mut x = thump(
                &Thump {
                    hz: 47.0,
                    sweep: [(330.0, 8.0), (70.0, 34.0)],
                    sag: 0.05,
                    t60: 0.62,
                    hold: 45.0,
                    drive: 1.0,
                    click: (0.8, 2600.0, 16.0),
                    ..Thump::default()
                },
                91,
            );
            // Un souffle qui suit le corps, ecrase avec lui.
            let w = hiss(
                &Hiss {
                    hp: 300.0,
                    lp: 3500.0,
                    t60: 0.22,
                    snap: (0.5, 0.05),
                    ..Hiss::default()
                },
                92,
            );
            mix(&mut x, &w, 0.18, 0);
            mono(harsh(x, 0.0, 5.0, 28.0, 7500.0))
        }
        Role::Rim => mono(harsh(
            struck(
                &[
                    Mode(910.0, 0.035, 1.0),
                    Mode(2213.0, 0.05, 0.9),
                    Mode(3894.0, 0.04, 0.7),
                    Mode(6120.0, 0.02, 0.5),
                ],
                0.10,
                1.5,
                93,
            ),
            0.0,
            3.5,
            300.0,
            13_000.0,
        )),
        Role::Snare => {
            let mut x = snare(
                &Snare {
                    modes: &[Mode(168.0, 0.20, 1.0), Mode(287.0, 0.14, 0.7)],
                    bend: (2.1, 9.0),
                    wires: 1.1,
                    hiss: Hiss {
                        hp: 600.0,
                        lp: 11_000.0,
                        peak: (1500.0, 1.0, 0.8),
                        t60: 0.32,
                        snap: (0.4, 0.06),
                        ..Hiss::default()
                    },
                    crack: (0.7, 2400.0, 9.0),
                    drive: 1.0,
                },
                94,
            );
            let mut m = struck(&sheet(640.0, 8.0, 0.28, 12, 95), 0.2, 1.0, 96);
            unit_peak(&mut m);
            mix(&mut x, &m, 0.5, 0);
            mono(harsh(x, 0.0, 4.0, 90.0, 11_500.0))
        }
        Role::Clap => wide(0.6, 97, |s| {
            let x = clap(
                &Clap {
                    hz: 830.0,
                    q: 0.9,
                    bursts: 3,
                    gap_ms: 13.0,
                    burst: 0.035,
                    tail: 0.22,
                    tail_lv: 0.6,
                    air: 0.5,
                    drive: 1.0,
                },
                s,
            );
            harsh(x, 0.0, 4.5, 250.0, 11_000.0)
        }),
        // Une porte de tole.
        Role::Backbeat => wide(0.45, 98, |s| {
            let mut x = struck(&sheet(96.0, 14.0, 0.55, 22, 99), 1.1, 2.0, s);
            unit_peak(&mut x);
            let w = hiss(
                &Hiss {
                    hp: 250.0,
                    lp: 5200.0,
                    t60: 0.40,
                    snap: (0.6, 0.05),
                    ..Hiss::default()
                },
                s + 1,
            );
            mix(&mut x, &w, 0.35, 0);
            harsh(x, 0.0, 3.0, 70.0, 8500.0)
        }),
        Role::LowTom => mono(drum(68.0, 0.62, 100)),
        Role::MidTom => mono(drum(101.0, 0.52, 104)),
        Role::HighTom => mono(drum(149.0, 0.42, 108)),
        Role::ClosedHat => mono(hat(0.055, 5200.0, 112)),
        Role::PedalHat => mono(hat(0.10, 3400.0, 113)),
        Role::OpenHat => wide(0.4, 114, |s| hat(0.42, 4600.0, s)),
        // Un fut de petrole.
        Role::Low => {
            let mut x = struck(&sheet(148.0, 11.0, 0.60, 18, 115), 0.9, 1.0, 116);
            unit_peak(&mut x);
            mono(harsh(x, 0.75, 1.8, 90.0, 9500.0))
        }
        // L'enclume.
        Role::Bell => {
            let x = struck(
                &[
                    Mode(1318.0, 0.75, 0.8),
                    Mode(2794.0, 0.62, 1.0),
                    Mode(4331.0, 0.45, 0.8),
                    Mode(6117.0, 0.30, 0.6),
                    Mode(8450.0, 0.18, 0.4),
                ],
                0.06,
                1.0,
                117,
            );
            mono(harsh(x, 0.0, 1.8, 600.0, 14_000.0))
        }
        // Une chaine qui tombe.
        Role::Shake => wide(0.6, 118, |s| {
            let x = grains(
                &Grains {
                    count: 26,
                    spread: 0.13,
                    modes: &sheet(2300.0, 5.0, 0.07, 14, 119),
                    air: (0.12, 5000.0),
                    t60: 0.08,
                },
                s,
            );
            harsh(x, 0.0, 2.2, 1200.0, 13_500.0)
        }),
        Role::Crash => wide(0.6, 120, |s| {
            let mut x = plate(
                &Plate {
                    modes: 72,
                    lo: 210.0,
                    hi: 13_000.0,
                    t60: 1.7,
                    tilt: 0.3,
                    slope: 0.0,
                    bell: &[],
                    stick: (0.15, 3.0),
                    wash: (0.9, 900.0, 1.3),
                },
                s,
            );
            unit_peak(&mut x);
            harsh(x, 0.0, 3.4, 260.0, 13_000.0)
        }),
        // Un tuyau.
        Role::Ride => wide(0.3, 121, |s| {
            let mut x = struck(
                &[
                    Mode(713.0, 1.1, 0.7),
                    Mode(1966.0, 0.8, 1.0),
                    Mode(3850.0, 0.55, 0.9),
                    Mode(6365.0, 0.35, 0.7),
                    Mode(9508.0, 0.2, 0.5),
                ],
                0.08,
                0.8,
                s,
            );
            unit_peak(&mut x);
            let m = metal(
                &Metal {
                    tune: 0.83,
                    cross: 0.9,
                    bands: [(5200.0, 1.5, 1.0), (9800.0, 1.4, 0.7)],
                    hp: 3500.0,
                    noise: 0.2,
                    t60: 0.8,
                    snap: (0.5, 0.08),
                    drive: 2.0,
                },
                s,
            );
            mix(&mut x, &m, 0.35, 0);
            harsh(x, 0.0, 1.9, 450.0, 13_500.0)
        }),
    }
}

// ---------------------------------------------------------------------------
// Minimal
// ---------------------------------------------------------------------------

pub fn minimal(role: Role) -> Take {
    let blip = |hz: f64, t60: f64, s: u64| {
        let mut x = thump(
            &Thump {
                hz,
                sweep: [(hz * 0.35, 10.0), (0.0, 1.0)],
                t60,
                drive: 0.5,
                click: (0.10, 4200.0, 2.5),
                ..Thump::default()
            },
            s,
        );
        // Une quinte au-dessus, tres breve : du bois plus que du plastique.
        mix(
            &mut x,
            &struck(&[Mode(hz * 2.76, t60 * 0.25, 0.25)], 0.4, 0.0, s),
            1.0,
            0,
        );
        x
    };
    let dust_hat = |hp: f64, lp: f64, t60: f64, s: u64| {
        hiss(
            &Hiss {
                hp,
                lp,
                t60,
                snap: (0.6, t60 * 0.25),
                ..Hiss::default()
            },
            s,
        )
    };
    match role {
        Role::Kick => mono(thump(
            &Thump {
                hz: 54.0,
                sweep: [(75.0, 6.0), (26.0, 22.0)],
                t60: 0.27,
                hold: 22.0,
                drive: 0.9,
                bias: 0.05,
                click: (0.14, 4600.0, 2.2),
                ..Thump::default()
            },
            131,
        )),
        Role::Rim => {
            let mut x = struck(
                &[Mode(1890.0, 0.016, 1.0), Mode(3320.0, 0.010, 0.6)],
                0.08,
                0.6,
                132,
            );
            unit_peak(&mut x);
            mono(x)
        }
        Role::Snare => mono(snare(
            &Snare {
                modes: &[Mode(246.0, 0.065, 1.0)],
                bend: (1.35, 4.0),
                wires: 0.7,
                hiss: Hiss {
                    hp: 2200.0,
                    lp: 11_000.0,
                    peak: (3400.0, 1.6, 1.0),
                    t60: 0.105,
                    snap: (0.4, 0.025),
                    ..Hiss::default()
                },
                crack: (0.3, 5000.0, 2.5),
                drive: 1.7,
            },
            133,
        )),
        Role::Clap => wide(0.7, 134, |s| {
            clap(
                &Clap {
                    hz: 2050.0,
                    q: 2.2,
                    bursts: 3,
                    gap_ms: 12.0,
                    burst: 0.016,
                    tail: 0.095,
                    tail_lv: 0.45,
                    air: 0.2,
                    drive: 1.7,
                },
                s,
            )
        }),
        Role::Backbeat => mono(snap(2900.0, 0.060, 2.6, 135)),
        Role::LowTom => mono(blip(104.0, 0.20, 136)),
        Role::MidTom => mono(blip(156.0, 0.17, 137)),
        Role::HighTom => mono(blip(233.0, 0.14, 138)),
        Role::ClosedHat => mono(dust_hat(8500.0, 15_000.0, 0.028, 139)),
        Role::PedalHat => mono(dust_hat(4300.0, 9000.0, 0.045, 140)),
        Role::OpenHat => wide(0.5, 141, |s| dust_hat(7600.0, 15_000.0, 0.21, s)),
        // Une goutte : la bulle monte.
        Role::Low => {
            let mut x = glide(430.0, 1450.0, 55.0, 0.11, 0.0);
            mix(&mut x, &tick(3000.0, 1.0, 3.0, 142), 0.12, 0);
            mono(x)
        }
        Role::Bell => {
            let mut x = struck(
                &[Mode(2210.0, 0.050, 1.0), Mode(4420.0, 0.020, 0.15)],
                0.15,
                0.2,
                143,
            );
            unit_peak(&mut x);
            mono(x)
        }
        // Du sable : une douzaine de grains.
        Role::Shake => wide(0.8, 144, |s| {
            let mut x = grains(
                &Grains {
                    count: 12,
                    spread: 0.055,
                    modes: &[
                        Mode(5200.0, 0.008, 1.0),
                        Mode(7900.0, 0.006, 1.0),
                        Mode(11_200.0, 0.005, 0.8),
                    ],
                    air: (0.10, 7000.0),
                    t60: 0.02,
                },
                s,
            );
            hp(&mut x, 1500.0);
            x
        }),
        Role::Crash => wide(0.9, 145, |s| {
            let mut x = dust_hat(3800.0, 15_500.0, 1.15, s);
            unit_peak(&mut x);
            let mut g = struck(
                &[
                    Mode(2960.0, 0.9, 0.5),
                    Mode(4430.0, 0.8, 0.5),
                    Mode(6640.0, 0.6, 0.4),
                ],
                0.1,
                0.3,
                s,
            );
            unit_peak(&mut g);
            mix(&mut x, &g, 0.18, 0);
            x
        }),
        // Le verre.
        Role::Ride => wide(0.4, 146, |s| {
            let mut x = struck(
                &[
                    Mode(3136.0, 0.65, 1.0),
                    Mode(4978.0, 0.42, 0.55),
                    Mode(8372.0, 0.22, 0.35),
                ],
                0.10,
                0.5,
                s,
            );
            unit_peak(&mut x);
            mix(&mut x, &dust_hat(8000.0, 15_000.0, 0.05, s + 1), 0.25, 0);
            x
        }),
    }
}
