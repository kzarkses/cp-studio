//! Le gardien qui se regarde : il mesure et ecrit, sans jamais reparer.
//! `cargo run -p cp_check --example guard_watch -- 30`

use cp_check::guard::Guard;

fn main() {
    let secs: u64 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(20);
    let t = std::time::Instant::now();
    let mut g = Guard::new(None);
    while t.elapsed().as_secs() < secs {
        std::thread::sleep(g.pace());
        let f = g.step();
        println!(
            "{:5.1} s  {:?}  {:?}  {f:?}",
            t.elapsed().as_secs_f32(),
            g.rates(),
            g.mic()
        );
    }
}
