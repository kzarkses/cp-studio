//! Une FAUSSE panne, la vraie reparation : relance pour de bon le son de
//! Windows (trois secondes de silence), droits d'administrateur.
//! `guard_heal <journal>` ; jouer un son pendant ce temps.

use cp_check::guard::{Fault, Guard};
use cp_check::journal;

fn watch(g: &mut Guard, file: &std::path::Path, secs: u64) {
    let t = std::time::Instant::now();
    while t.elapsed().as_secs() < secs {
        std::thread::sleep(g.pace());
        let f = g.step();
        journal::add(file, &format!("{:?} {f:?}", g.rates()));
    }
}

fn main() {
    let Some(file) = std::env::args().nth(1).map(std::path::PathBuf::from) else {
        return;
    };
    let mut g = Guard::new(Some(file.clone()));
    watch(&mut g, &file, 9);
    let f = Fault {
        name: "TEST".into(),
        rate: 48000.0,
        want: 44100,
        good: Some(journal::stamp()),
    };
    // REAPER joue : il refuse, on redemande.
    for _ in 0..40 {
        if g.heal(&f) {
            break;
        }
        std::thread::sleep(g.pace());
    }
    watch(&mut g, &file, 14);
    journal::add(&file, "end");
}
