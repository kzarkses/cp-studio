//! L'oreille hors ligne des essais d'effets : le vrai compilateur EEL2
//! (`eelrun`, `tools/eel_real`) et le passe-haut qui cherche les clics.

use std::path::PathBuf;

/// `%TEMP%\cp_eel_real\eelrun.exe`, ou la variable EELRUN ; absent, l'essai
/// le dit et ne juge rien.
pub fn eelrun() -> Option<PathBuf> {
    let p = match std::env::var_os("EELRUN") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join("cp_eel_real").join("eelrun.exe"),
    };
    let there = p.is_file();
    if !there {
        println!("eelrun absent (tools/eel_real/build.cmd) : cet essai ne juge rien");
    }
    there.then_some(p)
}

/// Un passe-haut de Butterworth d'ordre 8 a 10 kHz : 56 dB a 5 kHz.
pub struct Hp {
    c: [[f64; 5]; 4],
    z: [[f64; 2]; 4],
}

impl Hp {
    pub fn new(sr: f64) -> Hp {
        let w = std::f64::consts::TAU * 10000.0 / sr;
        let mut c = [[0.0; 5]; 4];
        for (i, c) in c.iter_mut().enumerate() {
            let q = 1.0 / (2.0 * (std::f64::consts::PI * (2 * i + 1) as f64 / 16.0).cos());
            let (sn, cs) = w.sin_cos();
            let al = sn / (2.0 * q);
            let a0 = 1.0 + al;
            *c = [
                (1.0 + cs) / 2.0 / a0,
                -(1.0 + cs) / a0,
                (1.0 + cs) / 2.0 / a0,
                -2.0 * cs / a0,
                (1.0 - al) / a0,
            ];
        }
        Hp {
            c,
            z: [[0.0; 2]; 4],
        }
    }

    pub fn step(&mut self, mut x: f64) -> f64 {
        for (c, z) in self.c.iter().zip(self.z.iter_mut()) {
            let y = c[0] * x + z[0];
            z[0] = c[1] * x - c[3] * y + z[1];
            z[1] = c[2] * x - c[4] * y;
            x = y;
        }
        x
    }
}
