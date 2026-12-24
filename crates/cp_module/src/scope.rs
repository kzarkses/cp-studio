//! Scope dans REAPER : sa fenetre (arrangement, docker, flottante, plein
//! ecran), ce qu'on y regarde, et ce que le projet garde.
//!
//! - [`feed`] : le son (la maitre, partagee avec d'autres vues ; les pistes ;
//!   l'entree d'EQ 3) et la place dans la mesure.
//! - [`tap`] : la prise posee sur une piste le temps qu'on la regarde.
//! - [`ring`] : le contrat de memoire avec les JSFX.
//! - Ici : la fenetre, sur le modele de `harmony.rs`. L'image ne tourne que
//!   si la vue bouge ou si un son n'est pas retombe.
//!
//! LE PLEIN ECRAN est une seconde fenetre a nous, posee par-dessus l'ecran :
//! la premiere ne bouge pas (son docker, sa taille), et se retrouve telle
//! quelle a la sortie. Une seule des deux montre la vue a la fois
//! ([`ScpPart::front`]).
//!
//! Le dessin est a `cp_scope`.

mod feed;
pub(crate) mod ring;
mod tap;
mod test;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use cp_abi::{
    PLACE_ARRANGE, PLACE_HELD, VIEW_DOCK, VIEW_FLOAT, VIEW_PLACED, WM_CP_ACCEL, WM_CP_FRAME,
};
use cp_gfx::text::Align;
use cp_gfx::{IRect, rgb};
use cp_scope::{Act, Chip, Data, Source, View};
use cp_sys::fxb::MASTER;
use cp_sys::module::{HostRef, key_event};
use cp_sys::reaper::Reaper;
use cp_sys::ui::{self, MenuEntry, MenuItem};
use cp_sys::win::{self, Hwnd, WinMsg};
use cp_ui::handle::{HANDLE_DRAG_PX, Press};
use cp_ui::pop::{KeyRoute, Out, Pop, TrackRow};
use cp_ui::{Button, Ev, Theme, vk};

use crate::gtab::LOOK;
use crate::modkey::mods_of;
use crate::{App, Place, SECTION, WinOp, hi16, lo16, msg};

const TITLE: &str = "Scope";
const IDENT: &str = "cp_studio_scope";
/// La section du projet.
const PROJ: &str = "CP_Scope";
/// La liste des pistes, ouverte par le module : regarder, ou ajouter.
const POP_WATCH: u32 = 0x5C00;
const POP_ADD: u32 = 0x5C01;

/// La prise, installee a cote du Sampler ; ce qu'elle importe a cote d'elle.
const TAP_FILE: &str = "CP_Studio/cp_scope_tap.jsfx";
const TAP_TEXT: &str = include_str!("cp_scope_tap.jsfx");
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Ecrit la prise dans `Effects/CP_Studio/` (si elle a change).
fn install_jsfx(r: &Reaper, host: &HostRef) {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(dir) = r.resource_path().map(|p| p.join("Effects")) else {
        return;
    };
    let inc = format!("CP_Studio/{}", crate::house::SCOPE_INC);
    // Ce qui est importe d'abord : la prise ne se compile jamais sans.
    for (file, text) in [
        (inc.as_str(), crate::house::scope_inc(r)),
        (TAP_FILE, TAP_TEXT.to_string()),
    ] {
        let p = dir.join(file);
        let cur = std::fs::read(&p)
            .map(|b| String::from_utf8_lossy(&b).replace('\r', ""))
            .ok();
        if cur.as_deref() == Some(text.replace('\r', "").as_str()) {
            continue;
        }
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match std::fs::write(&p, text) {
            Ok(()) => host.info(&format!("Scope : {file} ecrit dans Effects")),
            Err(e) => host.error(&format!("Scope : {file} non ecrit ({e})")),
        }
    }
}

/// Une des deux fenetres de la vue.
struct Pane {
    hwnd: Hwnd,
    frame: crate::frame::Frame,
    theme: Theme,
    tracking: bool,
    tip: Option<crate::tip::Tip>,
    hover: (Option<String>, Instant),
}

impl Pane {
    fn new(hwnd: Hwnd, theme: Theme) -> Pane {
        Pane {
            hwnd,
            frame: crate::frame::Frame::default(),
            theme,
            tracking: false,
            tip: None,
            hover: (None, Instant::now()),
        }
    }
}

/// La fenetre qui vit dans REAPER.
pub(crate) struct ScWin {
    pub hwnd: Hwnd,
    pub place: Place,
    pane: Pane,
    theme_key: Vec<Option<(u8, u8, u8)>>,
    closing: bool,
}

/// Le plein ecran ; `top` : par-dessus les autres applications.
struct Full {
    pane: Pane,
    top: bool,
}

pub(crate) struct ScpPart {
    pub view: View,
    pub win: Option<ScWin>,
    pub place: Place,
    full: Option<Full>,
    /// Les cases, et le GUID de chacune (la maitre d'abord).
    chips: Vec<Chip>,
    guids: Vec<String>,
    /// Les pistes pour la liste entiere (sans la maitre).
    rows: Vec<TrackRow>,
    /// Ce qu'il a demande de regarder (GUID), garde dans le projet : une
    /// piste effacee puis rendue par une annulation se regarde de nouveau.
    wish: Vec<String>,
    /// Ce qui se regarde vraiment : (case, GUID).
    watch: Vec<(u32, String)>,
    /// L'etat du projet et les pistes choisies quand les cases se sont lues.
    chips_of: Option<(i32, Vec<String>)>,
    project: Option<(usize, String)>,
    snd: feed::Feeds,
    tap: tap::Taps,
    /// Un appui sur l'onglet de la vue : le glisser part au-dela d'un pas.
    grab: Option<(f32, f32)>,
    last_frame: Instant,
    ticks: u32,
    probe: test::Probe,
}

impl ScpPart {
    pub fn new(r: &Reaper) -> ScpPart {
        let place = Place::from_key(&r.ext_get(SECTION, "scp_place").unwrap_or_default())
            .unwrap_or(Place::Dock);
        ScpPart {
            view: View::new(),
            win: None,
            place,
            full: None,
            chips: vec![master_chip()],
            guids: vec![MASTER.into()],
            rows: Vec::new(),
            wish: Vec::new(),
            watch: vec![(0, MASTER.into())],
            chips_of: None,
            project: None,
            snd: feed::Feeds::new(),
            tap: tap::Taps::default(),
            grab: None,
            last_frame: Instant::now(),
            ticks: 0,
            probe: test::Probe::default(),
        }
    }

    /// La fenetre qui montre la vue.
    fn front(&mut self) -> Option<&mut Pane> {
        match &mut self.full {
            Some(f) => Some(&mut f.pane),
            None => self.win.as_mut().map(|w| &mut w.pane),
        }
    }

    pub(crate) fn front_hwnd(&self) -> Option<Hwnd> {
        match &self.full {
            Some(f) => Some(f.pane.hwnd),
            None => self.win.as_ref().map(|w| w.hwnd),
        }
    }

    fn watches_master(&self) -> bool {
        self.watch.iter().any(|w| w.0 == 0)
    }

    /// Un son regarde n'est pas retombe.
    fn sounding(&self) -> bool {
        self.watch.iter().any(|w| !self.snd.of(&w.1).src.at_rest())
    }
}

fn master_chip() -> Chip {
    Chip {
        id: 0,
        name: "Master".into(),
        ..Chip::default()
    }
}

/// Les sources regardees, dans l'ordre.
fn srcs<'a>(watch: &[(u32, String)], snd: &'a feed::Feeds) -> ([(u32, &'a Source); 2], usize) {
    let mut out = [(0, &snd.master.src); 2];
    let n = watch.len().min(2);
    for (o, w) in out.iter_mut().zip(watch) {
        *o = (w.0, &snd.of(&w.1).src);
    }
    (out, n)
}

/// Le numero d'une case : tire du GUID, le meme d'une seance a l'autre et
/// quand les pistes changent d'ordre. 0 est la maitre, le dernier est pris
/// par les listes ([`cp_ui::pop::NEW_TRACK`]) ; deux GUID qui se croisent se
/// separent.
fn ids(guids: &[String]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::with_capacity(guids.len());
    let mut taken = std::collections::HashSet::new();
    for g in guids {
        let mut h = g.bytes().fold(0x811c_9dc5u32, |h, b| {
            (h ^ b as u32).wrapping_mul(0x0100_0193)
        });
        while h == 0 || h == u32::MAX || !taken.insert(h) {
            h = h.wrapping_add(1);
        }
        out.push(h);
    }
    out
}

/// Ce qui se regarde, de ce qu'il a demande : deux au plus, une fois chacune,
/// les pistes qui existent ; sinon la maitre.
fn resolve(wish: &[String], have: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for g in wish {
        if out.len() < 2 && have.contains(g) && !out.contains(g) {
            out.push(g.clone());
        }
    }
    if out.is_empty() {
        out.push(MASTER.into());
    }
    out
}

fn wish_text(wish: &[String]) -> String {
    wish.join(";")
}

fn wish_from(s: &str) -> Vec<String> {
    s.split(';')
        .map(str::trim)
        .filter(|g| !g.is_empty())
        .take(2)
        .map(str::to_string)
        .collect()
}

fn item(id: u32, text: &str, checked: bool, enabled: bool) -> MenuItem<'_> {
    MenuItem {
        id,
        text,
        checked,
        enabled,
    }
}

impl App {
    // -----------------------------------------------------------------------
    // Ce qu'on regarde
    // -----------------------------------------------------------------------

    /// Un autre projet est devant : ses vues, ses pistes.
    fn scp_other_project(&mut self) {
        self.scp.snd.master.src.reset_loudness();
        self.scp.chips_of = None;
        if self.scp.win.is_some() {
            self.scp_load();
        }
    }

    /// Ce que le projet garde ; un projet neuf prend les vues choisies en
    /// dernier.
    fn scp_load(&mut self) {
        let r = self.r;
        let text = r
            .proj_ext_get(PROJ, "view")
            .filter(|t| !t.is_empty())
            .or_else(|| self.ext("scp_view"));
        if let Some(t) = text {
            self.scp.view.set_text(&t);
        }
        self.scp.wish = wish_from(&r.proj_ext_get(PROJ, "watch").unwrap_or_default());
        self.scp.chips_of = None;
        self.scp_chips();
        self.scp.view.mark();
    }

    /// Ce que la vue garde a change. Regarder n'est pas modifier : le projet
    /// ne se dit pas change, cela part avec son prochain enregistrement.
    fn scp_save_view(&mut self) {
        let t = self.scp.view.text();
        self.r.proj_ext_set(PROJ, "view", &t);
        self.keep("scp_view", &t);
    }

    /// Les cases : relues quand le projet change, ou la piste choisie.
    fn scp_chips(&mut self) {
        let r = self.r;
        let of = (r.state_count(), r.selected_track_guids());
        if self.scp.chips_of.as_ref() == Some(&of) {
            return;
        }
        let selected = |g: &String| of.1.contains(g);
        let mut chips = vec![master_chip()];
        let mut guids = vec![MASTER.to_string()];
        let mut rows = Vec::new();
        let mut depth = 0i32;
        for t in r.session_tracks(false) {
            let at = depth.clamp(0, 255) as u8;
            depth = (depth + t.depth).max(0);
            // Cachee partout : pas une piste a lui (la piste des modulations).
            let seen = t.show
                || r.xc_track_index(t.index as usize)
                    .is_some_and(|k| r.xc_track_value(k, "B_SHOWINTCP") != 0.0);
            if !seen && !self.scp.wish.contains(&t.guid) {
                continue;
            }
            let num = t.index as u32 + 1;
            let name = if t.name.is_empty() {
                format!("Track {num}")
            } else {
                t.name
            };
            let color = t.color.map(|c| rgb(c.0, c.1, c.2));
            chips.push(Chip {
                id: 0,
                name: name.clone(),
                color,
                selected: selected(&t.guid),
            });
            rows.push(TrackRow {
                num,
                name,
                color,
                depth: at,
                folder: t.depth > 0,
                armed: t.armed,
                muted: t.mute,
                solo: t.solo,
                ..TrackRow::default()
            });
            guids.push(t.guid);
        }
        for ((id, c), row) in ids(&guids[1..])
            .into_iter()
            .zip(&mut chips[1..])
            .zip(&mut rows)
        {
            c.id = id;
            row.id = id;
        }
        if chips != self.scp.chips {
            self.scp.view.mark();
        }
        self.scp.chips = chips;
        self.scp.guids = guids;
        self.scp.rows = rows;
        self.scp.chips_of = Some(of);
        self.scp_rewatch();
    }

    /// Ce qui se regarde suit ce qui existe.
    fn scp_rewatch(&mut self) {
        let r = self.r;
        let p = &mut self.scp;
        let watch: Vec<(u32, String)> = resolve(&p.wish, &p.guids)
            .into_iter()
            .map(|g| {
                let at = p.guids.iter().position(|x| *x == g).unwrap_or(0);
                (p.chips[at].id, g)
            })
            .collect();
        if watch != p.watch {
            p.watch = watch;
            p.view.mark();
        }
        let want: Vec<_> = p
            .watch
            .iter()
            .filter(|w| w.0 != 0)
            .filter_map(|w| Some((w.1.clone(), r.xc_track(&w.1)?)))
            .collect();
        p.snd.follow(&want, r.xc_gmem(ring::GMEM));
    }

    fn scp_watch(&mut self, want: &[u32]) {
        let p = &mut self.scp;
        let wish: Vec<String> = want
            .iter()
            .filter_map(|id| p.chips.iter().position(|c| c.id == *id))
            .map(|i| p.guids[i].clone())
            .take(2)
            .collect();
        if wish.is_empty() || wish == p.wish {
            return;
        }
        p.wish = wish;
        let t = wish_text(&p.wish);
        self.r.proj_ext_set(PROJ, "watch", &t);
        self.scp_rewatch();
        // La prise se pose maintenant, pas au battement d'apres.
        self.scp_taps_sync();
    }

    /// Les pistes dont le son passe par une prise.
    fn scp_taps_sync(&mut self) {
        let want = match self.scp.win {
            Some(_) => (self.scp.snd.tracks.iter())
                .filter(|t| !t.guid.is_empty())
                .filter_map(|t| t.tk)
                .collect(),
            None => Vec::new(),
        };
        self.scp_taps(want);
    }

    /// Le son neuf de ce qui se regarde.
    fn scp_pull(&mut self) {
        let t0 = Instant::now();
        if self.scp.watches_master() {
            self.scp_master();
        }
        self.scp_pull_tracks();
        if crate::gtab::selftest() {
            self.scp.probe.add(t0.elapsed().as_secs_f64() * 1000.0);
        }
    }

    // -----------------------------------------------------------------------
    // La fenetre
    // -----------------------------------------------------------------------

    pub(crate) fn scp_toggle(&mut self) {
        if self.scp.win.as_ref().is_some_and(|w| ui::is_shown(w.hwnd)) && !self.scp_hidden_in_band()
        {
            self.queue(WinOp::ScpClose);
        } else {
            self.queue(WinOp::ScpOpen);
        }
    }

    /// Un clic sur le son du master en petit : Scope s'ouvre dessus.
    pub(crate) fn scp_show_master(&mut self) {
        if !self.scp.watches_master() {
            self.scp_watch(&[0]);
        }
        self.queue(WinOp::ScpOpen);
    }

    fn scp_hidden_in_band(&self) -> bool {
        self.scp
            .win
            .as_ref()
            .is_some_and(|w| w.place == Place::Arrange)
            && !self.scp_in_band()
    }

    pub(crate) fn scp_in_band(&self) -> bool {
        let Some(w) = &self.scp.win else { return false };
        let (st, h) = self.host.place_state(PLACE_ARRANGE);
        st == PLACE_HELD && h == Some(w.hwnd)
    }

    pub(crate) fn scp_open(&mut self) {
        if let Some(w) = &self.scp.win {
            let h = w.hwnd;
            match w.place {
                Place::Dock => self.r.dock_activate(h),
                Place::Float => win::show(h),
                Place::Arrange => {
                    if !self.scp_in_band() && self.host.place_take(PLACE_ARRANGE, Some(h), true) {
                        self.scp_render(true);
                    }
                }
            }
            ui::set_focus(h);
            self.scp_render(true);
            return;
        }
        let place = self.scp.place;
        let mode = match place {
            Place::Arrange => VIEW_PLACED,
            Place::Dock => VIEW_DOCK,
            Place::Float => VIEW_FLOAT,
        };
        let Some(hwnd) = self.host.create_view(TITLE, IDENT, -1, -1, 1100, 700, mode) else {
            self.host.error("la fenetre de Scope n'a pas pu etre creee");
            return;
        };
        if place == Place::Arrange && !self.host.place_take(PLACE_ARRANGE, Some(hwnd), false) {
            self.host.destroy_window(hwnd);
            self.scp.place = Place::Dock;
            self.scp_open();
            return;
        }
        self.scp_adopt(hwnd);
        if place == Place::Arrange {
            self.host.place_take(PLACE_ARRANGE, Some(hwnd), true);
            self.scp_render(true);
        }
        ui::set_focus(hwnd);
        self.keep("scp_open", "1");
    }

    pub(crate) fn scp_adopt(&mut self, hwnd: Hwnd) {
        let scale = ui::dpi(hwnd) as f32 / 96.0;
        let r = self.r;
        self.scp.win = Some(ScWin {
            hwnd,
            place: self.scp.place,
            pane: Pane::new(hwnd, self.reaper_theme(scale)),
            theme_key: LOOK.iter().map(|k| r.theme_color(k)).collect(),
            closing: false,
        });
        self.scp_load();
        self.scp_taps_sync();
        self.scp_render(true);
    }

    pub(crate) fn scp_shutdown(&mut self) {
        // Le plein ecran ne survit pas a un rechargement : la fenetre qui vit
        // dans REAPER reprend la vue.
        if let Some(f) = self.scp.full.take() {
            self.host.destroy_window(f.pane.hwnd);
        }
        let h = self.scp.win.as_ref().map_or(0, |w| w.hwnd.0);
        if let Some(w) = &self.scp.win {
            self.host.frames(w.hwnd, false);
        }
        self.scp_feeds_stop();
        self.scp_taps_stop();
        self.r.ext_set(SECTION, "scp_hwnd", &h.to_string(), false);
    }

    pub(crate) fn scp_close(&mut self, user: bool) {
        self.scp_full(false);
        let in_band = self.scp_in_band();
        if let Some(w) = &mut self.scp.win {
            w.closing = true;
            let h = w.hwnd;
            if in_band {
                self.host.place_take(PLACE_ARRANGE, None, false);
            }
            self.host.destroy_window(h);
        }
        self.scp_gone();
        if user {
            self.keep("scp_open", "0");
        }
    }

    /// La fenetre n'est plus : plus de prise, plus de lecture des pistes.
    fn scp_gone(&mut self) {
        self.scp.win = None;
        self.scp.grab = None;
        self.scp.snd.follow(&[], self.r.xc_gmem(ring::GMEM));
        self.scp_taps_sync();
    }

    pub(crate) fn scp_set_place(&mut self, p: Place) {
        let reopen = self.scp.win.as_ref().is_some_and(|w| w.place != p);
        self.scp.place = p;
        self.keep("scp_place", p.key());
        if reopen {
            self.scp_close(false);
        }
        self.scp_open();
    }

    /// Entre dans le plein ecran de l'ecran ou est la fenetre, ou en sort.
    pub(crate) fn scp_full(&mut self, on: bool) {
        if on == self.scp.full.is_some() {
            return;
        }
        let Some(base) = self.scp.win.as_ref().map(|w| w.hwnd) else {
            return;
        };
        if on {
            let Some(screen) = ui::screen_of(base) else {
                return;
            };
            // Creee loin des ecrans : son cadre ne se voit pas une image.
            let far = 20_000;
            let Some(h) = self
                .host
                .create_view(TITLE, "", far, far, 640, 480, VIEW_FLOAT)
            else {
                return;
            };
            self.scp_want_frames(false);
            ui::cover(h, screen);
            let scale = ui::dpi(h) as f32 / 96.0;
            self.scp.full = Some(Full {
                pane: Pane::new(h, self.reaper_theme(scale)),
                top: true,
            });
            self.scp.grab = None;
            self.scp.view.set_full(true);
            ui::set_focus(h);
        } else if let Some(f) = self.scp.full.take() {
            self.host.frames(f.pane.hwnd, false);
            self.host.destroy_window(f.pane.hwnd);
            self.scp.view.set_full(false);
            // REAPER reprend la main, la vue garde les touches.
            ui::set_foreground(base);
            ui::set_focus(base);
        }
        self.scp_render(true);
        self.scp_kick();
    }

    /// Les choix de place de la fenetre (et la poignee du docker).
    pub(crate) fn scp_place_entries(&self) -> Vec<MenuEntry> {
        let p = self.scp.place;
        let open = self.scp.win.is_some();
        let hm = self.handle_mode();
        let items = [
            Some(item(1, "Show in arrange view", p == Place::Arrange, true)),
            Some(item(2, "Dock in docker", p == Place::Dock, true)),
            Some(item(3, "Floating window", p == Place::Float, true)),
            None,
            Some(item(20, "Docker handle: auto", hm == 0, true)),
            Some(item(21, "Docker handle: always", hm == 1, true)),
            Some(item(22, "Docker handle: never", hm == 2, true)),
            None,
            Some(item(4, "Close Scope", false, open)),
        ];
        ui::flat_to_tree(&items)
    }

    pub(crate) fn scp_place_pick(&mut self, id: u32) {
        match id {
            k @ 20..=22 => self.set_handle_mode((k - 20) as u8),
            1 => self.queue(WinOp::ScpPlace(Place::Arrange)),
            2 => self.queue(WinOp::ScpPlace(Place::Dock)),
            3 => self.queue(WinOp::ScpPlace(Place::Float)),
            4 => self.queue(WinOp::ScpClose),
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // L'image
    // -----------------------------------------------------------------------

    fn scp_want_frames(&mut self, on: bool) {
        let host = self.host;
        let Some(p) = self.scp.front() else {
            return;
        };
        if on {
            p.frame.wake();
        }
        if p.frame.frames_on != on {
            p.frame.frames_on = on;
            host.frames(p.hwnd, on);
            if on {
                self.scp.last_frame = Instant::now();
            }
        }
    }

    pub(crate) fn scp_kick(&mut self) {
        let on = self.scp.front().is_some_and(|p| p.frame.frames_on);
        if !on {
            self.scp_render(false);
        }
        self.scp_want_frames(true);
    }

    /// Le chargeur ne donne pas la maitre, et c'est elle qu'on regarde.
    fn scp_old_loader(&self) -> bool {
        self.scp.snd.knows == Some(false) && self.scp.watches_master()
    }

    pub(crate) fn scp_render(&mut self, force: bool) {
        let old = self.scp_old_loader();
        let Some(p) = self.scp.front() else {
            return;
        };
        let hwnd = p.hwnd;
        if !win::is_window(hwnd) {
            return;
        }
        let rc = ui::client_rect(hwnd);
        let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
        if cw <= 0 || ch <= 0 {
            return;
        }
        let scale = ui::dpi(hwnd) as f32 / 96.0;
        let was = p.theme.scale;
        if (scale - was).abs() > 0.01 {
            let th = self.reaper_theme(scale);
            if let Some(p) = self.scp.front() {
                p.theme = th;
            }
            self.scp.view.mark();
        }
        let ScpPart {
            view,
            win,
            full,
            chips,
            watch,
            snd,
            ..
        } = &mut self.scp;
        let Some(p) = (match full {
            Some(f) => Some(&mut f.pane),
            None => win.as_mut().map(|w| &mut w.pane),
        }) else {
            return;
        };
        if p.frame.resize(cw, ch) || force {
            view.mark();
        }
        if !view.dirty() {
            p.frame.show(hwnd, &[], &[]);
            return;
        }
        let (w, h) = (cw as f32, ch as f32);
        let damage: Vec<IRect> = view
            .take_damage(w, h)
            .iter()
            .map(|r| {
                let (x0, y0) = (r.x.floor() as i32, r.y.floor() as i32);
                let (x1, y1) = (r.right().ceil() as i32, r.bottom().ceil() as i32);
                IRect::new(x0, y0, x1 - x0, y1 - y0)
            })
            .collect();
        let (s, n) = srcs(watch, snd);
        let d = Data {
            chips,
            srcs: &s[..n],
        };
        let (text, icons, th) = (&mut self.text, &mut self.icons, &p.theme);
        p.frame.paint(&damage, &mut self.scratch, |cv| {
            view.draw(cv, text, icons, th, &d, w, h);
            if old {
                let c = th.text;
                let f = th.font();
                text.draw_in(cv, f, 0.0, 0.0, w, h, "Restart REAPER", c, Align::Center);
            }
        });
        p.frame.show(hwnd, &damage, &[]);
    }

    /// Une image : le son neuf, la vue avance. Vrai si quelque chose bouge.
    fn scp_step(&mut self) -> bool {
        let dt = self.scp.last_frame.elapsed().as_secs_f32();
        self.scp.last_frame = Instant::now();
        self.scp_pull();
        let ScpPart {
            view,
            chips,
            watch,
            snd,
            ..
        } = &mut self.scp;
        let (s, n) = srcs(watch, snd);
        let d = Data {
            chips,
            srcs: &s[..n],
        };
        let moving = view.advance(&d, dt);
        moving || view.holding() || self.scp.sounding()
    }

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    /// Les onglets du docker : ils sont au module, pas a la vue (elle les
    /// dessine). Vrai : l'evenement est a eux.
    fn scp_tabs(&mut self, ev: &Ev) -> bool {
        if self.scp.full.is_some() || self.scp.view.pop.is_some() {
            return false;
        }
        let Some(w) = &self.scp.win else {
            return false;
        };
        let (hwnd, s) = (w.hwnd, w.pane.theme.scale);
        let rc = ui::client_rect(hwnd);
        let (cw, ch) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
        let held = self.scp.view.holding();
        let v = &mut self.scp.view;
        match *ev {
            Ev::Move { x, y, .. } => {
                if let Some((x0, y0)) = self.scp.grab {
                    if (x - x0).hypot(y - y0) > HANDLE_DRAG_PX * s {
                        self.scp.grab = None;
                        self.dock_grab(hwnd);
                    }
                    return true;
                }
                if held {
                    return false;
                }
                if v.dock.track(cw, ch, s, x, y) {
                    v.mark();
                }
                if v.dock.at(cw, ch, s, x, y).is_none() {
                    return false;
                }
                v.mouse = (x, y);
                // Rien de dessous n'est survole.
                self.scp_give(&Ev::Leave);
                true
            }
            Ev::Down { x, y, b, .. } if !held => {
                if v.dock.at(cw, ch, s, x, y).is_none() {
                    return false;
                }
                v.mark();
                if b == Button::Right {
                    self.scp_place_menu(x, y);
                    return true;
                }
                match v.dock.down(b, cw, ch, s, x, y) {
                    Some(Press::Switch(i)) => self.dock_switch(hwnd, i),
                    Some(Press::Grab) => self.scp.grab = Some((x, y)),
                    // Armee : elle se fait au lacher sur la meme cible.
                    Some(Press::Close(_)) | None => {}
                }
                true
            }
            Ev::Up { x, y, b, .. } => {
                if v.dock.armed_by(b) {
                    v.mark();
                    if let Some(i) = v.dock.release(b, cw, ch, s, x, y) {
                        self.dock_close(hwnd, i);
                    }
                    return true;
                }
                b == Button::Left && self.scp.grab.take().is_some()
            }
            Ev::Leave => {
                if v.dock.leave() {
                    v.mark();
                }
                false
            }
            _ => false,
        }
    }

    /// La liste entiere des pistes, ouverte par le module : son choix lui
    /// revient. Vrai : l'evenement etait pour elle.
    fn scp_list(&mut self, ev: &Ev) -> bool {
        let v = &mut self.scp.view;
        let Some(p) = v.pop.as_mut() else {
            return false;
        };
        let ctx = p.ctx;
        if ctx != POP_WATCH && ctx != POP_ADD {
            return false;
        }
        if let Ev::Move { x, y, .. } = *ev {
            v.mouse = (x, y);
        }
        let before = p.stamp();
        let out = p.event(ev);
        if p.stamp() != before || out.is_some() {
            v.mark();
        }
        let v = &mut self.scp.view;
        if out.as_ref().is_some_and(Out::closes) {
            v.pop = None;
        }
        if let Some(Out::Pick(id)) = out {
            let mut want = vec![id];
            if ctx == POP_ADD {
                want.splice(
                    0..0,
                    self.scp.watch.first().map(|w| w.0).filter(|f| *f != id),
                );
            }
            self.scp_watch(&want);
        }
        true
    }

    fn scp_open_list(&mut self, x: f32, y: f32, add: bool) {
        let mut rows = vec![TrackRow {
            name: "Master".into(),
            ..TrackRow::default()
        }];
        rows.extend(self.scp.rows.iter().cloned());
        let cur = self.scp.watch.first().map(|w| w.0);
        let ctx = if add { POP_ADD } else { POP_WATCH };
        self.scp
            .view
            .open_pop(Pop::tracks(ctx, rows, cur, x, y).no_new());
    }

    fn scp_place_menu(&mut self, x: f32, y: f32) {
        let e = self.scp_place_entries();
        let e = e.iter().map(MenuEntry::to_pop).collect();
        self.scp.view.open_place_menu(e, x, y);
    }

    /// Un evenement pour la vue seule ; ce qu'elle demande s'execute.
    fn scp_give(&mut self, ev: &Ev) {
        let th = match self.scp.front() {
            Some(p) => p.theme.clone(),
            None => return,
        };
        let acts = {
            let ScpPart {
                view,
                chips,
                watch,
                snd,
                ..
            } = &mut self.scp;
            let (s, n) = srcs(watch, snd);
            let d = Data {
                chips,
                srcs: &s[..n],
            };
            view.event(&d, &th, ev)
        };
        for a in acts {
            self.scp_act(a);
        }
    }

    pub(crate) fn scp_feed(&mut self, ev: Ev) {
        if !self.scp_tabs(&ev) && !self.scp_list(&ev) {
            self.scp_give(&ev);
        }
        self.scp_kick();
    }

    fn scp_act(&mut self, a: Act) {
        match a {
            Act::Watch(v) => self.scp_watch(&v),
            Act::Tracks { x, y, add } => self.scp_open_list(x, y, add),
            // Au battement : creer une fenetre envoie des messages, jamais
            // pendant celui qu'on traite.
            Act::Full(on) => self.queue(WinOp::ScpFull(on)),
            Act::Keep => self.scp_save_view(),
            Act::PlaceMenu { x, y } => self.scp_place_menu(x, y),
            Act::PlacePick(id) => self.scp_place_pick(id),
            Act::ResetLoudness => {
                let p = &mut self.scp;
                for w in &p.watch {
                    match p.snd.tracks.iter_mut().find(|t| w.0 != 0 && t.guid == w.1) {
                        Some(t) => t.line.src.reset_loudness(),
                        None => p.snd.master.src.reset_loudness(),
                    }
                }
                p.view.mark();
            }
        }
    }

    fn scp_tip(&mut self) {
        let text = {
            let p = &self.scp;
            let (s, n) = srcs(&p.watch, &p.snd);
            p.view.tip(&Data {
                chips: &p.chips,
                srcs: &s[..n],
            })
        };
        let ScpPart { win, full, .. } = &mut self.scp;
        let Some(p) = (match full {
            Some(f) => Some(&mut f.pane),
            None => win.as_mut().map(|w| &mut w.pane),
        }) else {
            return;
        };
        if text != p.hover.0 {
            p.hover = (text, Instant::now());
            if let Some(t) = &mut p.tip {
                t.hide();
            }
            return;
        }
        let shown = p.tip.as_ref().is_some_and(|t| t.is_shown());
        let Some(text) = p.hover.0.clone() else {
            return;
        };
        if shown || p.hover.1.elapsed().as_secs_f64() < 0.6 {
            return;
        }
        let (sx, sy) = ui::cursor_pos();
        if p.tip.is_none() {
            p.tip = crate::tip::Tip::new(p.hwnd);
        }
        if let Some(t) = &mut p.tip {
            t.show(
                &text,
                sx + 12,
                sy + 20,
                &p.theme,
                &mut self.text,
                &mut self.scratch,
            );
        }
    }

    pub(crate) fn scp_tick(&mut self) {
        self.scp.ticks = self.scp.ticks.wrapping_add(1);
        let open = self.scp.win.is_some();
        // Quatre fois par seconde : les cases suivent les pistes.
        if open && self.scp.ticks % 8 == 0 {
            self.scp_chips();
        }
        self.scp_taps_sync();
        let shown = self.scp.front_hwnd().is_some_and(ui::is_shown);
        if shown && self.scp.watches_master() {
            self.scp_master();
        }
        if let Some((g, fx)) = self.scp.probe.eq.clone() {
            self.scp_eq(&g, fx);
        }
        self.scp_feeds_tick(shown);
        if !shown {
            self.scp_want_frames(false);
            return;
        }
        if let Some(f) = &mut self.scp.full {
            // Une autre application est devant : le plein ecran ne la cache
            // pas.
            let ours = ui::foreground_is_ours();
            if ours != f.top {
                f.top = ours;
                ui::set_topmost(f.pane.hwnd, ours);
            }
        }
        if self.scp.ticks % 10 == 0 {
            let key: Vec<_> = LOOK.iter().map(|k| self.r.theme_color(k)).collect();
            if self.scp.win.as_ref().is_some_and(|w| w.theme_key != key) {
                let sc = self.scp.front().map_or(1.0, |p| p.theme.scale);
                let th = self.reaper_theme(sc);
                if let Some(p) = self.scp.front() {
                    p.theme = th;
                }
                if let Some(w) = &mut self.scp.win {
                    w.theme_key = key;
                }
                self.scp.view.mark();
            }
        }
        self.scp_tip();
        let moving = {
            let ScpPart {
                view,
                chips,
                watch,
                snd,
                ..
            } = &mut self.scp;
            let (s, n) = srcs(watch, snd);
            view.advance(
                &Data {
                    chips,
                    srcs: &s[..n],
                },
                0.0,
            )
        };
        if moving || self.scp.view.holding() || self.scp.sounding() {
            self.scp_want_frames(true);
        } else {
            self.scp_render(false);
        }
    }

    pub(crate) fn scp_wnd(&mut self, m: &WinMsg) -> Option<isize> {
        let base = self.scp.win.as_ref()?.hwnd;
        let front = self.scp.front_hwnd()?;
        if m.hwnd != base && m.hwnd != front {
            return None;
        }
        if m.hwnd != front {
            return self.scp_wnd_behind(m);
        }
        let hwnd = front;
        let (x, y) = (lo16(m.lp), hi16(m.lp));
        let md = mods_of(m);
        match m.msg {
            WM_CP_FRAME => {
                let moving = self.scp_step();
                self.scp_render(false);
                let idle = self.scp.front().is_none_or(|p| p.frame.idle());
                if !moving && idle {
                    self.scp_want_frames(false);
                }
                Some(0)
            }
            WM_CP_ACCEL => {
                let Some(k) = key_event(m) else {
                    return Some(0);
                };
                let key = k.wp as u32;
                let route = self.scp.view.key_route(key, md);
                let leave = self.scp.full.is_some() && key == vk::ESCAPE && route == KeyRoute::Pass;
                Some(match k.message {
                    msg::KEYDOWN | msg::SYSKEYDOWN if leave => {
                        self.queue(WinOp::ScpFull(false));
                        1
                    }
                    msg::KEYDOWN | msg::SYSKEYDOWN => match route {
                        KeyRoute::Eat => {
                            self.last_mods = md;
                            self.scp_feed(Ev::Key {
                                vk: key,
                                mods: md,
                                text: None,
                            });
                            1
                        }
                        KeyRoute::Text => -1,
                        KeyRoute::Pass => 0,
                    },
                    msg::CHAR | msg::SYSCHAR => {
                        if self.scp.view.pop.as_ref().is_some_and(|p| p.wants_text()) {
                            -1
                        } else {
                            0
                        }
                    }
                    _ if leave => 1,
                    _ => match route {
                        KeyRoute::Eat => 1,
                        KeyRoute::Text => -1,
                        KeyRoute::Pass => 0,
                    },
                })
            }
            msg::KEYDOWN | msg::SYSKEYDOWN => {
                let key = m.wp as u32;
                if self.scp.full.is_some()
                    && key == vk::ESCAPE
                    && self.scp.view.key_route(key, md) == KeyRoute::Pass
                {
                    self.queue(WinOp::ScpFull(false));
                    return Some(0);
                }
                self.scp_feed(Ev::Key {
                    vk: key,
                    mods: md,
                    text: None,
                });
                Some(0)
            }
            msg::CHAR => {
                if let Some(c) = char::from_u32(m.wp as u32) {
                    self.scp_feed(Ev::Char(c));
                }
                Some(0)
            }
            msg::GETDLGCODE => Some(0x0004 | 0x0080 | 0x0001),
            msg::SIZE => {
                self.scp_render(true);
                Some(0)
            }
            msg::PAINT => {
                drop(win::Paint::begin(hwnd));
                if !(self.scp.front()).is_some_and(|p| p.frame.repaint(hwnd)) {
                    self.scp_render(true);
                }
                Some(0)
            }
            msg::ERASEBKGND => Some(1),
            msg::SETCURSOR if (m.lp & 0xFFFF) == 1 => {
                let (x, y) = Self::mouse_over(hwnd)?;
                ui::set_pointer(self.scp_cursor(x, y));
                Some(1)
            }
            msg::MOUSEMOVE => {
                if let Some(p) = self.scp.front() {
                    if !p.tracking {
                        p.tracking = true;
                        ui::track_leave(hwnd);
                    }
                }
                self.scp_feed(Ev::Move { x, y, mods: md });
                Some(0)
            }
            msg::MOUSELEAVE => {
                if let Some(p) = self.scp.front() {
                    p.tracking = false;
                }
                if !self.scp.view.holding() {
                    self.scp_feed(Ev::Leave);
                }
                Some(0)
            }
            msg::LBUTTONDOWN
            | msg::LBUTTONDBLCLK
            | msg::RBUTTONDOWN
            | msg::RBUTTONDBLCLK
            | msg::MBUTTONDOWN
            | msg::MBUTTONDBLCLK => {
                ui::set_focus(hwnd);
                ui::capture(hwnd);
                let b = match m.msg {
                    msg::LBUTTONDOWN | msg::LBUTTONDBLCLK => Button::Left,
                    msg::RBUTTONDOWN | msg::RBUTTONDBLCLK => Button::Right,
                    _ => Button::Middle,
                };
                self.last_mods = md;
                if let Some(t) = self.scp.front().and_then(|p| p.tip.as_mut()) {
                    t.hide();
                }
                self.scp_feed(Ev::Down {
                    x,
                    y,
                    b,
                    dbl: matches!(
                        m.msg,
                        msg::LBUTTONDBLCLK | msg::RBUTTONDBLCLK | msg::MBUTTONDBLCLK
                    ),
                    mods: md,
                });
                Some(0)
            }
            msg::LBUTTONUP | msg::RBUTTONUP | msg::MBUTTONUP => {
                if ui::has_capture(hwnd) {
                    ui::release_capture();
                }
                let b = match m.msg {
                    msg::LBUTTONUP => Button::Left,
                    msg::RBUTTONUP => Button::Right,
                    _ => Button::Middle,
                };
                self.scp_feed(Ev::Up { x, y, b, mods: md });
                Some(0)
            }
            msg::MOUSEWHEEL | msg::MOUSEHWHEEL => {
                let (cx, cy) = ui::screen_to_client(hwnd, x as i32, y as i32);
                let d = ((m.wp >> 16) & 0xFFFF) as u16 as i16 as f32 / 120.0;
                let (dx, dy) = if m.msg == msg::MOUSEWHEEL {
                    (0.0, d)
                } else {
                    (d, 0.0)
                };
                self.scp_feed(Ev::Wheel {
                    x: cx as f32,
                    y: cy as f32,
                    dx,
                    dy,
                    mods: md,
                });
                Some(0)
            }
            msg::CLOSE => {
                // Alt+F4 en plein ecran en sort, la fenetre reste.
                self.queue(if self.scp.full.is_some() {
                    WinOp::ScpFull(false)
                } else {
                    WinOp::ScpClose
                });
                Some(0)
            }
            msg::DESTROY => {
                if hwnd != base {
                    // Partie sans nous (REAPER se ferme).
                    self.scp.full = None;
                    self.scp.view.set_full(false);
                } else if !self.scp.win.as_ref().is_some_and(|w| w.closing) {
                    self.scp_gone();
                }
                None
            }
            _ => None,
        }
    }

    /// La fenetre qui vit dans REAPER, pendant le plein ecran : elle garde sa
    /// derniere image.
    fn scp_wnd_behind(&mut self, m: &WinMsg) -> Option<isize> {
        match m.msg {
            WM_CP_FRAME => {
                self.host.frames(m.hwnd, false);
                Some(0)
            }
            msg::PAINT => {
                drop(win::Paint::begin(m.hwnd));
                if let Some(w) = &mut self.scp.win {
                    w.pane.frame.repaint(m.hwnd);
                }
                Some(0)
            }
            msg::ERASEBKGND => Some(1),
            msg::CLOSE => {
                self.queue(WinOp::ScpClose);
                Some(0)
            }
            msg::DESTROY => {
                if !self.scp.win.as_ref().is_some_and(|w| w.closing) {
                    // Son docker a disparu : le plein ecran part avec elle.
                    if let Some(f) = self.scp.full.take() {
                        self.host.destroy_window(f.pane.hwnd);
                        self.scp.view.set_full(false);
                    }
                    self.scp_gone();
                }
                None
            }
            _ => None,
        }
    }

    fn scp_cursor(&self, x: f32, y: f32) -> cp_ui::Pointer {
        let p = &self.scp;
        if let (None, None, Some(w)) = (&p.full, &p.view.pop, &p.win) {
            let rc = ui::client_rect(w.hwnd);
            let (cw, ch) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
            let s = w.pane.theme.scale;
            if !p.view.holding() && p.view.dock.at(cw, ch, s, x, y).is_some() {
                return p.view.dock.pointer(cw, ch, s, x, y);
            }
        }
        p.view.cursor()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn le_numero_d_une_piste_ne_suit_pas_son_rang() {
        let a = ids(&g(&["{A}", "{B}", "{C}"]));
        let b = ids(&g(&["{C}", "{A}", "{B}"]));
        assert_eq!((a[0], a[1], a[2]), (b[1], b[2], b[0]));
        // Jamais la maitre, jamais « New track », jamais deux fois le meme.
        let many: Vec<String> = (0..5000).map(|i| format!("{{{i:08X}}}")).collect();
        let v = ids(&many);
        assert!(v.iter().all(|i| *i != 0 && *i != u32::MAX));
        let set: std::collections::HashSet<_> = v.iter().collect();
        assert_eq!(set.len(), v.len());
        // Deux GUID pareils (un projet abime) se separent.
        let d = ids(&g(&["{A}", "{A}"]));
        assert_ne!(d[0], d[1]);
    }

    #[test]
    fn ce_qui_se_regarde_existe_toujours() {
        let have = g(&[MASTER, "{A}", "{B}"]);
        assert_eq!(resolve(&[], &have), g(&[MASTER]));
        assert_eq!(resolve(&g(&["{B}", "{A}"]), &have), g(&["{B}", "{A}"]));
        assert_eq!(resolve(&g(&["{Z}", "{A}"]), &have), g(&["{A}"]));
        assert_eq!(resolve(&g(&["{Z}"]), &have), g(&[MASTER]));
        assert_eq!(resolve(&g(&["{A}", "{A}"]), &have), g(&["{A}"]));
        let three = g(&["{A}", MASTER, "{B}"]);
        assert_eq!(resolve(&three, &have), g(&["{A}", MASTER]));
    }

    #[test]
    fn ce_que_le_projet_garde_se_relit() {
        for w in [g(&[]), g(&[MASTER]), g(&["{A-1}", MASTER])] {
            assert_eq!(wish_from(&wish_text(&w)), w);
        }
        assert_eq!(wish_from(" ;{A}; ;{B};{C}"), g(&["{A}", "{B}"]));
    }

    /// La liste des pistes n'emprunte pas un numero de la vue.
    #[test]
    fn la_prise_et_son_texte_vont_ensemble() {
        assert!(TAP_TEXT.contains(&format!("import {}", crate::house::SCOPE_INC)));
        assert!(cp_sys::fxtap::TAP_ADD.ends_with(TAP_FILE));
        assert!(TAP_TEXT.starts_with(&format!("desc:{}\n", cp_sys::fxtap::TAP)));
    }
}
