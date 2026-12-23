//! « CP Studio Setup.exe » : le paquet est au bout de ce programme. Un
//! double-clic suffit : une fenetre, une barre, puis REAPER s'ouvre.
//!
//! `--into <dossier>` : un essai, tout dans ce dossier, sans lancer REAPER ni
//! rien dire a Windows.
#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Scratch, Surface};
use cp_setup::install::{self, NAME, Places, Progress, Trouble};
use cp_setup::pack::Pack;
use cp_sys::font::GdiGlyphs;
use cp_sys::win::{self, Hwnd, WinMsg};
use cp_sys::{setup as sys, ui};
use cp_ui::Theme;

const W: i32 = 420;
const H: i32 = 132;

struct App {
    at: Places,
    go: Arc<Progress>,
    end: Option<Receiver<Result<PathBuf, Trouble>>>,
    trouble: Option<Trouble>,
    /// La barre montree, qui rejoint la vraie.
    bar: f32,
    text: TextCache,
    scratch: Scratch,
    row: Vec<u32>,
    hot: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

impl App {
    fn new(at: Places) -> App {
        App {
            at,
            go: Arc::default(),
            end: None,
            trouble: None,
            bar: 0.0,
            text: TextCache::new(Box::new(GdiGlyphs::new(&["Segoe UI"]))),
            scratch: Scratch::default(),
            row: Vec::new(),
            hot: false,
        }
    }

    /// Installe, sur un autre fil.
    fn start(&mut self) {
        let (tx, rx) = channel();
        let (at, go) = (self.at.clone(), self.go.clone());
        std::thread::spawn(move || {
            let r = std::env::current_exe()
                .ok()
                .and_then(|e| Pack::open(&e))
                .ok_or(Trouble::Damaged)
                .and_then(|p| install::run(&p, &at, &go));
            let _ = tx.send(r);
        });
        self.end = Some(rx);
        self.trouble = None;
        self.bar = 0.0;
    }

    /// Une image. Rend vrai quand tout est fini.
    fn step(&mut self) -> bool {
        let real = self.go.part();
        self.bar += (real - self.bar).max(0.0) * 0.2;
        match self.end.as_ref().map(Receiver::try_recv) {
            Some(Ok(Ok(exe))) => {
                if !self.at.trial {
                    let _ = std::process::Command::new(&exe)
                        .current_dir(&self.at.app)
                        .spawn();
                }
                return true;
            }
            Some(Ok(Err(t))) => {
                self.trouble = Some(t);
                self.end = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.trouble = Some(Trouble::Damaged);
                self.end = None;
            }
            _ => {}
        }
        false
    }

    fn draw(&mut self, h: Hwnd) {
        let (w, hh) = win::client_size(h);
        let s = self.paint(w, hh, ui::dpi(h) as f32 / 96.0);
        ui::present(h, &s.px, w, hh, &[(0, 0, w, hh)], &mut self.row);
    }

    fn paint(&mut self, w: i32, hh: i32, k: f32) -> Surface {
        let th = Theme::dark(k);
        let mut s = Surface::new(w, hh);
        {
            let mut cv = Canvas::new(&mut s, &mut self.scratch);
            let t = &mut self.text;
            let (x, r) = (24.0 * k, (W as f32 - 24.0) * k);
            let title = Font::new(0, (20.0 * k).round() as u16, 600);
            let small = Font::new(0, (13.0 * k).round() as u16, 400);
            cv.clear(th.bg);
            t.draw_in(
                &mut cv,
                title,
                x,
                22.0 * k,
                r - x,
                28.0 * k,
                NAME,
                th.text,
                Align::Left,
            );
            if let Some(e) = &self.trouble {
                let (bx, by, bw, bh) = retry(k);
                let msg = e.text();
                t.draw_in(
                    &mut cv,
                    small,
                    x,
                    by,
                    bx - x - 8.0 * k,
                    bh,
                    &msg,
                    th.error,
                    Align::Left,
                );
                let c = if self.hot { th.hover } else { th.bar };
                cv.fill_round_rect(bx, by, bw, bh, 5.0 * k, c);
                t.draw_in(
                    &mut cv,
                    small,
                    bx,
                    by,
                    bw,
                    bh,
                    "Retry",
                    th.text,
                    Align::Center,
                );
            } else {
                let (y, bh) = (76.0 * k, 6.0 * k);
                cv.fill_round_rect(x, y, r - x, bh, bh * 0.5, th.bar);
                let part = ((r - x) * self.bar).max(bh);
                cv.fill_round_rect(x, y, part, bh, bh * 0.5, th.accent);
                let ly = 90.0 * k;
                let lh = 20.0 * k;
                t.draw_in(
                    &mut cv,
                    small,
                    x,
                    ly,
                    r - x,
                    lh,
                    "Installing",
                    th.text_dim,
                    Align::Left,
                );
                let pc = format!("{:.0} %", self.bar * 100.0);
                t.draw_in(
                    &mut cv,
                    small,
                    x,
                    ly,
                    r - x,
                    lh,
                    &pc,
                    th.text_dim,
                    Align::Right,
                );
            }
        }
        s
    }

    fn over(&self, m: &WinMsg) -> bool {
        let k = ui::dpi(m.hwnd) as f32 / 96.0;
        let (bx, by, bw, bh) = retry(k);
        let (x, y) = m.mouse_xy();
        let (x, y) = (x as f32, y as f32);
        self.trouble.is_some() && x >= bx && x < bx + bw && y >= by && y < by + bh
    }
}

/// Le bouton, en pixels.
fn retry(k: f32) -> (f32, f32, f32, f32) {
    ((W as f32 - 24.0 - 84.0) * k, 78.0 * k, 84.0 * k, 28.0 * k)
}

fn handler(m: &WinMsg) -> isize {
    // Un message envoye pendant qu'on dessine passe a Windows.
    let done = APP.with(|a| {
        let mut a = a.try_borrow_mut().ok()?;
        let a = a.as_mut()?;
        match m.msg {
            win::WM_TIMER => {
                let end = a.step();
                a.draw(m.hwnd);
                Some(end)
            }
            win::WM_MOUSEMOVE => {
                a.hot = a.over(m);
                Some(false)
            }
            win::WM_LBUTTONDOWN if a.over(m) => {
                a.start();
                Some(false)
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
        (win::WM_DESTROY, _) => {
            sys::quit();
            0
        }
        _ => win::def_window_proc(m),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let at = match &args[..] {
        [o, dir] if o == "--into" => Some(Places::within(&PathBuf::from(dir))),
        _ => Places::here(),
    };
    let Some(at) = at else {
        return ExitCode::FAILURE;
    };
    sys::dpi_aware();
    if win::register_class(sys::instance(), handler).is_err() {
        return ExitCode::FAILURE;
    }
    let mut app = App::new(at);
    app.start();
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

    /// A REGARDER : `%TEMP%\\cp_setup_*.png`.
    #[test]
    fn the_window_draws_its_bar_and_its_trouble() {
        let mut a = App::new(Places::within(&std::env::temp_dir()));
        a.bar = 0.42;
        let k = 1.5;
        let (w, h) = ((W as f32 * k) as i32, (H as f32 * k) as i32);
        let bar = a.paint(w, h, k);
        a.trouble = Some(Trouble::Space(4_200_000_000));
        let err = a.paint(w, h, k);
        assert_ne!(bar.px, err.px);
        for (n, s) in [("bar", bar), ("trouble", err)] {
            let p = std::env::temp_dir().join(format!("cp_setup_{n}.png"));
            std::fs::write(p, cp_gfx::png::encode(&s)).unwrap();
        }
    }
}
