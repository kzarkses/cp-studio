//! Une vraie mesure, sans fenetre (droits d'administrateur) : le rapport va
//! dans un fichier. `record_etl <secondes> <rapport.txt>`

use std::fmt::Write;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use cp_check::judge::{self, ms};
use cp_sys::{cores, irq, ktrace};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [secs, out] = &a[..] else { return };
    let etl = std::env::temp_dir().join("audio_check_example.etl");
    let len = Duration::from_secs(secs.parse().unwrap_or(5));
    let mut s = format!("admin {}\n", irq::elevated());
    let r = ktrace::record(&etl, len, &AtomicBool::new(false));
    let _ = writeln!(s, "enregistre : {r:?}");
    match ktrace::read(&etl) {
        Ok(t) => {
            let _ = writeln!(s, "{:.1} s, {} passages", t.secs, t.holds.len());
            let _ = writeln!(s, "pilotes : {}", t.drivers.join(", "));
            let lost = t.holds.iter().filter(|h| h.driver == 0).count();
            let _ = writeln!(s, "sans nom : {lost}");
            let card = irq::cards().into_iter().next();
            let on = card.as_ref().and_then(|c| irq::policy(&c.controller).cpu());
            for card_cpu in [on, None] {
                let r = judge::judge(&t, &cores::all(), true, card_cpu);
                let _ = writeln!(
                    s,
                    "reglage {card_cpu:?} : carte sur {}, pire {}, {:?}",
                    r.card,
                    ms(r.worst),
                    r.verdict
                );
                let l: Vec<String> = r.loads.iter().map(|l| ms(l.worst)).collect();
                let _ = writeln!(s, "  {}", l.join(" | "));
            }
        }
        Err(e) => {
            let _ = writeln!(s, "lecture : erreur {e}");
        }
    }
    let _ = std::fs::remove_file(&etl);
    let _ = std::fs::write(out, s);
}
