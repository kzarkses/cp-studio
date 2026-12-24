//! Relit des traces deja prises et dit le verdict (sans droits particuliers) :
//! `cargo run -p cp_check --example read_etl -- trace.etl ...`

use cp_check::judge::{self, ms, who};
use cp_sys::{cores, irq, ktrace};

fn main() {
    for c in irq::cards() {
        println!(
            "{} (usb {}, ecran {}) : {:?}, attend {}",
            c.name,
            c.usb,
            c.display,
            irq::policy(&c.controller),
            irq::pending(&c.controller)
        );
    }
    let cpus = cores::all();
    for a in std::env::args_os().skip(1) {
        let t0 = std::time::Instant::now();
        let t = match ktrace::read(std::path::Path::new(&a)) {
            Ok(t) => t,
            Err(e) => {
                println!("{a:?} : erreur {e}");
                continue;
            }
        };
        println!(
            "\n{a:?} : {:.1} s, {} passages, lu en {:.1} s",
            t.secs,
            t.holds.len(),
            t0.elapsed().as_secs_f32()
        );
        for (i, d) in t.drivers.iter().enumerate() {
            let h = || t.holds.iter().filter(|h| h.driver as usize == i);
            let w = h().map(|h| h.us).fold(0.0, f32::max);
            if w > 200.0 {
                let late = h().filter(|h| h.us >= judge::LATE_US).count();
                println!("  {d} ({}) : {}, {late} de plus de 0,5 ms", who(d), ms(w));
            }
        }
        let r = judge::judge(&t, &cpus, true, None);
        println!("  carte sur {} : {:?}", r.card, r.verdict);
        for (i, l) in r.loads.iter().enumerate() {
            println!("  cpu{i} : {} max, {:.2} %", ms(l.worst), l.busy * 100.0);
        }
    }
}
