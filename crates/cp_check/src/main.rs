//! « Audio Check.exe » : une fenetre, un bouton. Il demande les droits
//! d'administrateur (la mesure du noyau et le reglage les exigent).
//!
//! `--guard` : le gardien, sans fenetre (ce que lance sa tache).
//! `--guard-on`, `--guard-off` : le poser, le retirer, sans fenetre.
#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use cp_check::judge::{self, Load, Report, Verdict, ms};
use cp_check::saved::{self, Saved};
use cp_check::{guard, install, journal};
use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, Scratch, Surface};
use cp_sys::cores::{self, Cpu};
use cp_sys::font::GdiGlyphs;
use cp_sys::irq::{self, Card, Policy};
use cp_sys::win::{self, Hwnd, WinMsg};
use cp_sys::{ktrace, setup as sys, ui};
use cp_ui::Theme;
use cp_ui::icons::{Icon, IconCache};

const NAME: &str = "Audio Check";
const W: i32 = 480;
const H: i32 = 280;
const M: f32 = 24.0;
const GUARD_W: f32 = 84.0;
const LISTEN: Duration = Duration::from_secs(20);
/// Le haut de l'echelle des barres.
const TOP_US: f32 = 2000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Main,
    Undo,
    Card,
    Guard,
}

type R = (f32, f32, f32, f32);

struct Job {
    since: Instant,
    halt: Arc<AtomicBool>,
    end: Receiver<Result<Report, u32>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct App {
    admin: bool,
    cpus: Vec<Cpu>,
    cards: Vec<Card>,
    card: usize,
    /// Le reglage en place pour la carte montree, et s'il attend Windows.
    policy: Policy,
    pending: bool,
    saved: Option<Saved>,
    job: Option<Job>,
    report: Option<Report>,
    trouble: Option<u32>,
    /// Le gardien est pose ; combien de reparations, et la derniere.
    guard: bool,
    repairs: Option<(usize, String)>,
    /// Les barres montrees, qui rejoignent la mesure.
    bars: Vec<f32>,
    hot: Option<Hit>,
    dirty: bool,
    text: TextCache,
    icons: IconCache,
    scratch: Scratch,
    row: Vec<u32>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

impl App {
    fn new(admin: bool, cpus: Vec<Cpu>, cards: Vec<Card>) -> App {
        let n = cpus.iter().filter(|c| c.group == 0).count().clamp(1, 64);
        App {
            admin,
            cpus,
            cards,
            card: 0,
            policy: Policy::default(),
            pending: false,
            saved: None,
            job: None,
            report: None,
            trouble: None,
            guard: false,
            repairs: None,
            bars: vec![0.0; n],
            hot: None,
            dirty: true,
            text: TextCache::new(Box::new(GdiGlyphs::new(&["Segoe UI"]))),
            icons: IconCache::default(),
            scratch: Scratch::default(),
            row: Vec::new(),
        }
    }

    /// Relit le reglage de la carte montree.
    fn refresh(&mut self) {
        self.dirty = true;
        let Some(c) = self.cards.get(self.card) else {
            return;
        };
        self.policy = irq::policy(&c.controller);
        self.pending = irq::pending(&c.controller);
        self.saved = saved::load(&saved::dir(), &c.controller);
    }

    /// Relit l'etat du gardien.
    fn look_guard(&mut self) {
        self.dirty = true;
        self.guard = install::is_on();
        self.repairs = std::fs::read_to_string(journal::file(&install::dir()))
            .ok()
            .and_then(|t| journal::repairs(&t));
    }

    fn listen(&mut self) {
        let Some(c) = self.cards.get(self.card) else {
            return;
        };
        let (tx, end) = channel();
        let halt = Arc::new(AtomicBool::new(false));
        let (stop, cpus, usb) = (halt.clone(), self.cpus.clone(), c.usb);
        // Un reglage qui attend le redemarrage ne dit rien d'aujourd'hui.
        let on = self.policy.cpu().filter(|_| !self.pending);
        let thread = std::thread::spawn(move || {
            let file = std::env::temp_dir().join("audio_check.etl");
            let r = ktrace::record(&file, LISTEN, &stop)
                .and_then(|()| ktrace::read(&file))
                .map(|t| judge::judge(&t, &cpus, usb, on));
            let _ = std::fs::remove_file(&file);
            let _ = tx.send(r);
        });
        self.job = Some(Job {
            since: Instant::now(),
            halt,
            end,
            thread: Some(thread),
        });
        self.report = None;
        self.trouble = None;
    }

    /// Met la carte a l'abri sur `to`, le reglage d'avant garde.
    fn fix(&mut self, to: u8, us: f32) {
        let Some(id) = self.cards.get(self.card).map(|c| c.controller.clone()) else {
            return;
        };
        let was = self.saved.map_or(self.policy, |s| s.was);
        let keep = Saved { was, before: us };
        self.trouble = saved::save(&saved::dir(), &id, &keep)
            .map_err(|e| e.raw_os_error().unwrap_or(5) as u32)
            .and_then(|()| irq::set_policy(&id, Policy::on(to)))
            .err();
        self.refresh();
    }

    /// Rend le reglage d'avant (celui de Windows, si on n'en a pas garde).
    fn undo(&mut self) {
        let Some(id) = self.cards.get(self.card).map(|c| c.controller.clone()) else {
            return;
        };
        let was = self.saved.map_or(Policy::default(), |s| s.was);
        self.trouble = irq::set_policy(&id, was).err();
        if self.trouble.is_none() {
            saved::forget(&saved::dir(), &id);
        }
        self.report = None;
        self.refresh();
    }

    fn click(&mut self, h: Hit) -> bool {
        self.dirty = true;
        match h {
            Hit::Main if !self.admin => return irq::elevate(""),
            Hit::Main => {
                if let Some(j) = &self.job {
                    j.halt.store(true, Ordering::Relaxed);
                } else if let (Some(Verdict::Blocked { to, us, .. }), false) = (
                    self.report.as_ref().map(|r| r.verdict.clone()),
                    self.pending,
                ) {
                    self.fix(to, us);
                } else {
                    self.listen();
                }
            }
            Hit::Undo => self.undo(),
            Hit::Guard => {
                let _ = if self.guard {
                    install::off()
                } else {
                    install::on()
                };
                self.look_guard();
            }
            Hit::Card => {
                self.card = (self.card + 1) % self.cards.len().max(1);
                self.report = None;
                self.trouble = None;
                self.refresh();
            }
        }
        false
    }

    /// Une image : ce que le fil de mesure a rendu, les barres qui montent.
    fn step(&mut self) {
        if let Some(j) = &mut self.job {
            self.dirty = true;
            let r = match j.end.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Disconnected) => Some(Err(0)),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(r) = r {
                if let Some(t) = j.thread.take() {
                    let _ = t.join();
                }
                self.job = None;
                match r {
                    Ok(r) => self.report = Some(r),
                    Err(e) => self.trouble = Some(e),
                }
            }
        }
        let loads = self.report.as_ref().map(|r| &r.loads[..]).unwrap_or(&[]);
        for (i, b) in self.bars.iter_mut().enumerate() {
            let to = loads.get(i).map_or(0.0, height);
            if (to - *b).abs() > 0.001 {
                *b += (to - *b) * 0.18;
                self.dirty = true;
            } else {
                *b = to;
            }
        }
    }

    /// Arrete la mesure en cours, et l'attend : la session de Windows ne doit
    /// pas nous survivre.
    fn close(&mut self) {
        if let Some(mut j) = self.job.take() {
            j.halt.store(true, Ordering::Relaxed);
            if let Some(t) = j.thread.take() {
                let _ = t.join();
            }
        }
    }

    // -----------------------------------------------------------------------
    // Ce qu'on lit
    // -----------------------------------------------------------------------

    /// (la phrase, le detail).
    fn words(&self) -> (String, String) {
        if !self.admin {
            return (
                "Needs administrator rights".into(),
                "To measure drivers".into(),
            );
        }
        if self.cards.is_empty() {
            return ("No sound card found".into(), String::new());
        }
        if let Some(e) = self.trouble {
            return ("Windows refused".into(), format!("Error {e}"));
        }
        if self.job.is_some() {
            return ("Listening".into(), "Keep the music playing".into());
        }
        if self.pending {
            let d = match self.policy.cpu() {
                Some(c) => format!("Moves to CPU {c}"),
                None => "Back to the Windows default".into(),
            };
            return ("Restart Windows to finish".into(), d);
        }
        match self.report.as_ref().map(|r| (&r.verdict, r.worst)) {
            Some((Verdict::Clear, w)) => {
                let was = self
                    .saved
                    .filter(|s| s.before > w)
                    .map_or(String::new(), |s| format!(", was {}", ms(s.before)));
                (
                    "Nothing blocks it".into(),
                    format!("Longest wait {}{was}", ms(w)),
                )
            }
            Some((Verdict::Blocked { who, us, to }, _)) => (
                format!("{who} blocks it for {}", ms(*us)),
                format!("CPU {to} is quiet"),
            ),
            Some((Verdict::Stuck { who, us }, _)) => (
                format!("{who} blocks it for {}", ms(*us)),
                "No quieter CPU: update that driver".into(),
            ),
            None => (
                "Play music, then Check".into(),
                match (&self.repairs, self.policy.cpu()) {
                    (Some((n, at)), _) => format!("Guard: {n} repaired, last {at}"),
                    (None, Some(c)) => format!("On CPU {c}"),
                    (None, None) => "20 seconds".into(),
                },
            ),
        }
    }

    fn main_label(&self) -> Option<(&'static str, bool)> {
        if !self.admin {
            return Some(("Allow", true));
        }
        if self.cards.is_empty() {
            return None;
        }
        if self.job.is_some() {
            return Some(("Stop", false));
        }
        if self.pending {
            return None;
        }
        match self.report.as_ref().map(|r| &r.verdict) {
            Some(Verdict::Blocked { .. }) => Some(("Fix", true)),
            Some(_) => Some(("Check", false)),
            None => Some(("Check", true)),
        }
    }

    fn can_undo(&self) -> bool {
        self.admin && self.job.is_none() && self.policy.policy.is_some()
    }

    /// Les zones cliquables, en pixels.
    fn zones(&self, k: f32) -> Vec<(Hit, R)> {
        let mut v = Vec::new();
        let (y, h) = ((H as f32 - M - 30.0) * k, 30.0 * k);
        let mut r = (W as f32 - M) * k;
        if self.main_label().is_some() {
            v.push((Hit::Main, (r - 88.0 * k, y, 88.0 * k, h)));
            r -= 96.0 * k;
        }
        if self.can_undo() {
            v.push((Hit::Undo, (r - 64.0 * k, y, 64.0 * k, h)));
        }
        if self.cards.len() > 1 && self.job.is_none() {
            v.push((
                Hit::Card,
                (
                    M * k,
                    18.0 * k,
                    (W as f32 - 2.0 * M - GUARD_W - 12.0) * k,
                    32.0 * k,
                ),
            ));
        }
        if self.admin {
            v.push((
                Hit::Guard,
                (
                    (W as f32 - M - GUARD_W) * k,
                    20.0 * k,
                    GUARD_W * k,
                    28.0 * k,
                ),
            ));
        }
        v
    }

    fn over(&self, m: &WinMsg) -> Option<Hit> {
        let (x, y) = m.mouse_xy();
        let (x, y) = (x as f32, y as f32);
        self.zones(ui::dpi(m.hwnd) as f32 / 96.0)
            .into_iter()
            .find(|(_, (zx, zy, w, h))| x >= *zx && x < zx + w && y >= *zy && y < zy + h)
            .map(|(h, _)| h)
    }

    // -----------------------------------------------------------------------
    // Le dessin
    // -----------------------------------------------------------------------

    fn draw(&mut self, h: Hwnd) {
        self.dirty = false;
        let (w, hh) = win::client_size(h);
        if w <= 0 || hh <= 0 {
            return;
        }
        let s = self.paint(w, hh, ui::dpi(h) as f32 / 96.0);
        ui::present(h, &s.px, w, hh, &[(0, 0, w, hh)], &mut self.row);
    }

    fn paint(&mut self, w: i32, hh: i32, k: f32) -> Surface {
        let th = Theme::dark(k);
        let zones = self.zones(k);
        let (say, more) = self.words();
        let main = self.main_label();
        // Le processeur de la carte, et celui ou elle ira.
        let (now, next) = match (&self.report, self.policy.cpu()) {
            (r, Some(c)) if self.pending => (r.as_ref().map(|r| r.card), Some(c)),
            (Some(r), _) => (
                Some(r.card),
                match r.verdict {
                    Verdict::Blocked { to, .. } => Some(to),
                    _ => None,
                },
            ),
            (None, c) => (c, None),
        };
        let part = self
            .job
            .as_ref()
            .map(|j| (j.since.elapsed().as_secs_f32() / LISTEN.as_secs_f32()).min(1.0));

        let mut s = Surface::new(w, hh);
        let mut cv = Canvas::new(&mut s, &mut self.scratch);
        let t = &mut self.text;
        let font = |px: f32, weight: u16| Font::new(0, (px * k).round() as u16, weight);
        let (x, r) = (M * k, (W as f32 - M) * k);
        // Le nom de la carte s'arrete avant le gardien.
        let nr = r - (GUARD_W + 12.0) * k;
        cv.clear(th.bg);

        // La carte son.
        let name = self.cards.get(self.card).map_or(NAME, |c| c.name.as_str());
        t.draw_in(
            &mut cv,
            font(20.0, 600),
            x,
            20.0 * k,
            nr - x - 28.0 * k,
            28.0 * k,
            name,
            th.text,
            Align::Left,
        );
        if zones.iter().any(|z| z.0 == Hit::Card) {
            let c = if self.hot == Some(Hit::Card) {
                th.text
            } else {
                th.text_dim
            };
            let n = (18.0 * k).round();
            self.icons.draw(
                &mut cv,
                Icon::ChevronRight,
                nr - n,
                25.0 * k,
                n as u16,
                c,
                false,
            );
        }

        // Les processeurs : une barre chacun, le plus long passage d'un pilote.
        let n = self.bars.len() as f32;
        let (top, tall) = (68.0 * k, 92.0 * k);
        let col = (r - x) / n;
        let bw = (col * 0.64).clamp(2.0, 34.0 * k);
        // De la marge a la marge ; peu de processeurs restent groupes.
        let step = ((r - x - bw) / (n - 1.0).max(1.0)).min(84.0 * k);
        let small = font(11.0, 400);
        let every = if col >= 18.0 * k { 1 } else { 4 };
        for (i, &b) in self.bars.iter().enumerate() {
            let cx = x + bw * 0.5 + step * i as f32;
            let bx = (cx - bw * 0.5).round();
            let rad = (3.0 * k).min(bw * 0.5);
            cv.fill_round_rect(bx, top, bw, tall, rad, th.field);
            let us = self
                .report
                .as_ref()
                .and_then(|r| r.loads.get(i))
                .map_or(0.0, |l| l.worst);
            if b > 0.004 {
                let h = (tall * b).max(rad * 2.0);
                cv.fill_round_rect(bx, top + tall - h, bw, h, rad, tint(&th, us));
            }
            if i % every == 0 {
                let lit = now == Some(i as u8) || next == Some(i as u8);
                t.draw_in(
                    &mut cv,
                    small,
                    cx - 20.0 * k,
                    top + tall + 5.0 * k,
                    40.0 * k,
                    14.0 * k,
                    &i.to_string(),
                    if lit { th.text } else { th.text_faint },
                    Align::Center,
                );
            }
            // Ou est la carte son ; estompee, ou elle ira.
            let mark = if next == Some(i as u8) {
                Some(th.text_faint)
            } else if now == Some(i as u8) {
                Some(th.text)
            } else {
                None
            };
            if let Some(c) = mark {
                let z = (15.0 * k).round();
                self.icons.draw(
                    &mut cv,
                    Icon::Volume,
                    cx - z * 0.5,
                    top + tall + 21.0 * k,
                    z as u16,
                    c,
                    false,
                );
            }
        }

        // La mesure avance.
        let base = H as f32 - M - 30.0;
        if let Some(p) = part {
            let (py, ph) = ((base - 14.0) * k, 3.0 * k);
            cv.fill_round_rect(x, py, r - x, ph, ph * 0.5, th.bar);
            cv.fill_round_rect(x, py, ((r - x) * p).max(ph), ph, ph * 0.5, th.accent);
        }

        // Ce qu'il en dit.
        let room = zones
            .iter()
            .filter(|z| !matches!(z.0, Hit::Card | Hit::Guard))
            .map(|z| z.1.0)
            .fold(r, f32::min)
            - x
            - 12.0 * k;
        t.draw_in(
            &mut cv,
            font(14.0, 600),
            x,
            (base - 4.0) * k,
            room,
            20.0 * k,
            &say,
            th.text,
            Align::Left,
        );
        t.draw_in(
            &mut cv,
            font(12.0, 400),
            x,
            (base + 16.0) * k,
            room,
            18.0 * k,
            &more,
            th.text_dim,
            Align::Left,
        );

        for (hit, (zx, zy, zw, zh)) in zones {
            let hot = self.hot == Some(hit);
            let (label, strong) = match hit {
                Hit::Main => main.unwrap_or(("", false)),
                Hit::Undo => ("Undo", false),
                Hit::Guard => ("Guard", self.guard),
                Hit::Card => continue,
            };
            let (fill, ink) = match (strong, hot) {
                (true, false) => (th.accent, th.field),
                (true, true) => (lighter(th.accent), th.field),
                (false, true) => (th.sel_dim, th.text),
                (false, false) => (th.bar, th.text),
            };
            cv.fill_round_rect(zx, zy, zw, zh, 5.0 * k, fill);
            t.draw_in(
                &mut cv,
                font(13.0, 600),
                zx,
                zy,
                zw,
                zh,
                label,
                ink,
                Align::Center,
            );
        }
        s
    }
}

/// La hauteur d'une barre (0..1) : la racine, pour que 0,1 ms se voie encore
/// a cote de 2 ms.
fn height(l: &Load) -> f32 {
    (l.worst / TOP_US).clamp(0.0, 1.0).sqrt()
}

fn tint(th: &Theme, us: f32) -> Color {
    if us >= judge::BAD_US {
        th.error
    } else if us >= judge::LATE_US {
        th.star
    } else {
        th.accent
    }
}

fn lighter(c: Color) -> Color {
    let f = |v: u8| v.saturating_add(22);
    cp_gfx::rgb(f(c.r), f(c.g), f(c.b))
}

fn handler(m: &WinMsg) -> isize {
    // Un message envoye pendant qu'on dessine passe a Windows.
    let done = APP.with(|a| {
        let mut a = a.try_borrow_mut().ok()?;
        let a = a.as_mut()?;
        match m.msg {
            win::WM_TIMER => {
                a.step();
                if a.dirty {
                    a.draw(m.hwnd);
                }
                Some(false)
            }
            win::WM_MOUSEMOVE => {
                let h = a.over(m);
                a.dirty |= h != a.hot;
                a.hot = h;
                Some(false)
            }
            win::WM_LBUTTONDOWN => Some(a.over(m).is_some_and(|h| a.click(h))),
            win::WM_DESTROY => {
                a.close();
                None
            }
            _ => None,
        }
    });
    match (m.msg, done) {
        (_, Some(end)) => {
            if end {
                win::destroy_window(m.hwnd);
            }
            0
        }
        (win::WM_ERASEBKGND, _) => 1,
        (win::WM_PAINT, _) => {
            // Le prochain battement repeint tout.
            APP.with(|a| {
                if let Ok(mut a) = a.try_borrow_mut() {
                    if let Some(a) = a.as_mut() {
                        a.dirty = true;
                    }
                }
            });
            win::def_window_proc(m)
        }
        (win::WM_DESTROY, _) => {
            sys::quit();
            0
        }
        _ => win::def_window_proc(m),
    }
}

fn main() -> ExitCode {
    // Windows demande tout de suite : sans ces droits, rien n'est possible.
    let admin = irq::elevated();
    let what = std::env::args().nth(1).unwrap_or_default();
    match what.as_str() {
        "--guard" if admin => guard::run(journal::file(&install::dir())),
        "--guard" => return ExitCode::FAILURE,
        "--guard-on" | "--guard-off" => {
            let ok = if !admin {
                irq::elevate(&what)
            } else if what == "--guard-on" {
                install::on().is_ok()
            } else {
                install::off().is_ok()
            };
            return if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        _ => {}
    }
    if !admin && irq::elevate("") {
        return ExitCode::SUCCESS;
    }
    sys::dpi_aware();
    if win::register_class(sys::instance(), handler).is_err() {
        return ExitCode::FAILURE;
    }
    let mut app = App::new(admin, cores::all(), irq::cards());
    app.refresh();
    app.look_guard();
    APP.with(|a| *a.borrow_mut() = Some(app));
    let Some(h) = sys::open_window(NAME, W, H) else {
        return ExitCode::FAILURE;
    };
    sys::tick(h, 16);
    sys::run_messages();
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(n: u8) -> App {
        let cpus = (0..n)
            .map(|i| Cpu {
                id: i as u32,
                group: 0,
                index: i,
                core: i,
                class: 0,
            })
            .collect();
        let card = Card {
            name: "RME Fireface UCX II".into(),
            usb: true,
            display: false,
            controller: r"PCI\TEST".into(),
        };
        App::new(true, cpus, vec![card])
    }

    fn report(n: usize, card: u8, verdict: Verdict) -> Report {
        let mut loads = vec![
            Load {
                worst: 60.0,
                busy: 0.001
            };
            n
        ];
        loads[0].worst = 2008.0;
        loads[1].worst = 640.0;
        Report {
            loads,
            card,
            worst: if card == 0 { 2008.0 } else { 34.0 },
            verdict,
        }
    }

    fn blocked() -> Verdict {
        Verdict::Blocked {
            who: "NVIDIA".into(),
            us: 2008.0,
            to: 2,
        }
    }

    fn settle(a: &mut App) {
        for _ in 0..80 {
            a.step();
        }
    }

    /// A REGARDER : `%TEMP%\\audio_check_*.png`.
    #[test]
    fn every_state_is_drawn() {
        let k = 1.5;
        let (w, h) = ((W as f32 * k) as i32, (H as f32 * k) as i32);
        let mut shots: Vec<(&str, App)> = Vec::new();
        shots.push(("1_idle", app(6)));
        let mut a = app(6);
        a.report = Some(report(6, 0, blocked()));
        shots.push(("2_blocked", a));
        let mut a = app(6);
        a.report = Some(report(6, 0, blocked()));
        a.policy = Policy::on(2);
        a.pending = true;
        shots.push(("3_restart", a));
        let mut a = app(6);
        a.report = Some(report(6, 2, Verdict::Clear));
        a.policy = Policy::on(2);
        a.saved = Some(Saved {
            was: Policy::default(),
            before: 2008.0,
        });
        shots.push(("4_clear", a));
        let mut a = app(32);
        a.cards.push(a.cards[0].clone());
        a.report = Some(report(
            32,
            0,
            Verdict::Stuck {
                who: "Network".into(),
                us: 1400.0,
            },
        ));
        shots.push(("5_many", a));
        let mut a = app(6);
        a.admin = false;
        shots.push(("6_rights", a));
        let mut a = app(12);
        a.guard = true;
        a.repairs = Some((2, "2026-12-31 14:02".into()));
        shots.push(("7_guard", a));
        let mut seen = Vec::new();
        for (n, mut a) in shots {
            settle(&mut a);
            let s = a.paint(w, h, k);
            assert!(!seen.contains(&s.px), "{n} ressemble a un autre etat");
            let p = std::env::temp_dir().join(format!("audio_check_{n}.png"));
            std::fs::write(p, cp_gfx::png::encode(&s)).unwrap();
            seen.push(s.px);
        }
    }

    #[test]
    fn the_button_says_what_it_does() {
        let mut a = app(6);
        assert_eq!(a.main_label(), Some(("Check", true)));
        assert!(!a.can_undo());
        a.report = Some(report(6, 0, blocked()));
        assert_eq!(a.main_label(), Some(("Fix", true)));
        a.policy = Policy::on(2);
        a.pending = true;
        assert_eq!(a.main_label(), None);
        assert!(a.can_undo());
        a.cards.clear();
        a.pending = false;
        assert_eq!(a.main_label(), None);
    }

    #[test]
    fn zones_never_overlap() {
        let mut a = app(6);
        a.cards.push(a.cards[0].clone());
        a.policy = Policy::on(2);
        let z = a.zones(1.0);
        assert_eq!(z.len(), 4);
        for (i, (_, a)) in z.iter().enumerate() {
            for (_, b) in &z[i + 1..] {
                let apart =
                    a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1;
                assert!(apart);
            }
        }
    }
}
