//! Le docking a nous, par-dessus les dockers de REAPER.
//!
//! REAPER garde ses dockers : leur place, leur taille, et le docker de
//! chaque fenetre (retenu sous sa cle). Nous prenons ce qui se voit :
//! - les onglets : un docker qui ne tient que des vues CP perd la bande
//!   d'onglets de REAPER (grip.rs la cache, la vue prend sa place) ; chaque
//!   vue dessine la rangee des vues du docker (cp_ui::handle::DockTabs) ; un
//!   clic sur un autre onglet montre sa vue (DockWindowActivate) ;
//! - le glisser : tirer l'onglet de la vue montre des zones de depot (une
//!   image par-dessus la fenetre de REAPER, cp_sys::overlay) ; au lacher, la
//!   vue va dans le docker de la zone (Dock_UpdateDockID, DockWindowRemove,
//!   DockWindowAddEx : mesure du 2026-11-23). Le milieu d'un docker ajoute un
//!   onglet, ses bouts le coupent en deux (docksplit.rs) ;
//! - la croix d'un onglet (ou le bouton du milieu sur lui) : sa vue se ferme
//!   par le chemin de son icone dans CP Transport (`tab_close_op`), qui la
//!   montre fermee et la rouvre d'un clic.
//!
//! Un docker ou une fenetre de REAPER cotoie nos vues garde la bande de
//! REAPER : quand sa fenetre est montree, nous n'avons rien a l'ecran pour y
//! dessiner nos onglets.
//!
//! Rien n'est retenu entre deux battements : les groupes se relisent dans
//! les fenetres (les vues d'un docker sont les enfants de sa boite, une seule
//! montree ; mesure du 2026-11-24).

use cp_gfx::{Canvas, Surface};
use cp_sys::overlay::Overlay;
use cp_sys::ui;
use cp_sys::win::{Hwnd, Rect, WinMsg};
use cp_ui::handle::{Corner, DockTabs};

use crate::App;
use crate::docksplit::{self, Drop, Prefs, Shown, Zone};

/// « Docker: Show in bottom of main window » ; a gauche, en haut et a droite
/// suivent, dans l'ordre des places de REAPER. L'action prend le docker de la
/// fenetre qui a le clavier.
const SHOW_IN: i32 = 41598;

/// Les vues qui ont nos onglets, dans l'ordre des onglets : le nom de
/// l'onglet (celui de son icone dans CP Transport) et sa cle de docker (la
/// meme que l'IDENT de son module : REAPER y retient son docker).
pub(crate) const DOCK_VIEWS: [(&str, &str); 9] = [
    ("Browser", "cp_studio_browser"),
    ("Editor", "cp_studio_editor"),
    ("Guitar Tab", "cp_studio_guitartab"),
    ("Session", "cp_studio_session"),
    ("FX Browser", "cp_studio_fxbrowser"),
    ("WorkStation", "cp_studio_fxconstellation"),
    ("Sampler", "cp_studio_sampler"),
    ("Harmony", "cp_studio_harmony"),
    ("Scope", "cp_studio_scope"),
];

/// Ce que fait la croix de l'onglet `i` d'une rangee qui nomme `names` :
/// fermer cette vue-la par la ligne de son icone dans CP Transport
/// (`tview::VIEW_OPS`), la meme fermeture que le clic sur l'icone d'une vue
/// visible ancree ou flottante. None : pas un onglet, ou une vue sans icone.
pub(crate) fn tab_close_op(names: &[String], i: usize) -> Option<crate::WinOp> {
    let name = names.get(i)?;
    if !DOCK_VIEWS.iter().any(|d| d.0 == name) {
        return None;
    }
    crate::tview::VIEW_OPS
        .iter()
        .find(|v| v.0 == name)
        .map(|v| v.2)
}

/// Une de nos vues : sa fenetre, le nom de son onglet, et sa cle de docker.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ViewRef {
    pub hwnd: Hwnd,
    pub name: &'static str,
    pub ident: &'static str,
}

/// Les vues qui partagent un docker.
#[derive(Clone, Debug)]
pub(crate) struct Group {
    /// Nos vues, dans l'ordre des onglets.
    pub views: Vec<Hwnd>,
    /// Rien d'autre dans le docker (pas de fenetre de REAPER).
    pub cp_only: bool,
}

/// Un onglet tire.
pub(crate) struct DockDrag {
    view: Hwnd,
    name: &'static str,
    ident: &'static str,
    from: Option<i32>,
    /// Les dockers a l'ecran au moment de tirer.
    boxes: Vec<Shown>,
    prefs: Prefs,
    zones: Vec<Zone>,
    hot: Option<usize>,
    /// Le coin haut-gauche de l'image (ecran) et sa taille.
    origin: (i32, i32),
    size: (i32, i32),
    scale: f32,
    accent: cp_gfx::Color,
    overlay: Option<Overlay>,
    ghost: Option<Overlay>,
    t0: std::time::Instant,
}

/// Une vue vient de couper une zone : les parts a donner sur son bord.
pub(crate) struct Cut {
    view: Hwnd,
    pos: i32,
    /// Les longueurs d'avant, sans elle ; sa place ; celle qu'elle coupe.
    lens: Vec<i32>,
    at: usize,
    near: usize,
}

/// Un cadre pointille et son fond, dans une image de largeur `w`.
fn paint_box(px: &mut [u32], (w, h): (i32, i32), s: f32, r: &Rect, line: u32, fill: u32) {
    let border = (2.0 * s).round().max(1.0) as i32;
    let dash = (8.0 * s).round().max(2.0) as i32;
    let gap = (6.0 * s).round().max(2.0) as i32;
    let m = (4.0 * s).round() as i32;
    let (l, t) = (r.left.max(0) + m, r.top.max(0) + m);
    let (r, b) = (r.right.min(w) - m, r.bottom.min(h) - m);
    for y in t..b {
        for x in l..r {
            let side = x < l + border || x >= r - border;
            let edge = side || y < t + border || y >= b - border;
            let on = edge && (if side { y } else { x } % (dash + gap)) < dash;
            px[(y * w + x) as usize] = if on { line } else { fill };
        }
    }
}

/// L'image des zones (pixels premultiplies) : ou elles se visent, et par
/// dessus la place que la vue prendra (`hot`).
fn paint_zones(
    w: i32,
    h: i32,
    s: f32,
    zones: &[Zone],
    hot: Option<usize>,
    accent: cp_gfx::Color,
) -> Vec<u32> {
    let mut px = vec![0u32; (w.max(0) * h.max(0)) as usize];
    let c = |a| accent.with_alpha(a).premul();
    for z in zones {
        paint_box(&mut px, (w, h), s, &z.hit, c(110), c(14));
    }
    if let Some(z) = hot.and_then(|i| zones.get(i)) {
        paint_box(&mut px, (w, h), s, &z.show, c(230), c(84));
    }
    px
}

impl App {
    /// Nos vues ouvertes, dans l'ordre des onglets.
    pub(crate) fn view_refs(&self) -> Vec<ViewRef> {
        // Dans l'ordre de DOCK_VIEWS.
        let hwnds = [
            self.view.as_ref().map(|v| v.hwnd),
            self.ed.win.as_ref().map(|w| w.hwnd),
            self.gt.win.as_ref().map(|w| w.hwnd),
            self.ses.win.as_ref().map(|w| w.hwnd),
            self.fxb.win.as_ref().map(|w| w.hwnd),
            self.fxc.win.as_ref().map(|w| w.hwnd),
            self.smp.win.as_ref().map(|w| w.hwnd),
            self.hmy.win.as_ref().map(|w| w.hwnd),
            self.scp.win.as_ref().map(|w| w.hwnd),
        ];
        DOCK_VIEWS
            .iter()
            .zip(hwnds)
            .filter_map(|(&(name, ident), h)| h.map(|hwnd| ViewRef { hwnd, name, ident }))
            .collect()
    }

    /// Les onglets que la vue nommee `name` montre.
    fn shown_tabs(&self, name: &str) -> Option<&DockTabs> {
        Some(match name {
            "Browser" => &self.browser.dock,
            "Editor" => &self.ed.ed.dock,
            "Guitar Tab" => &self.gt.arr.dock,
            "Session" => &self.ses.view.dock,
            "FX Browser" => &self.fxb.view.dock,
            "WorkStation" => &self.fxc.view.dock,
            "Sampler" => &self.smp.view.dock,
            "Harmony" => &self.hmy.view.dock,
            "Scope" => &self.scp.view.dock,
            _ => return None,
        })
    }

    fn shown_tabs_mut(&mut self, name: &str) -> Option<&mut DockTabs> {
        Some(match name {
            "Browser" => &mut self.browser.dock,
            "Editor" => &mut self.ed.ed.dock,
            "Guitar Tab" => &mut self.gt.arr.dock,
            "Session" => &mut self.ses.view.dock,
            "FX Browser" => &mut self.fxb.view.dock,
            "WorkStation" => &mut self.fxc.view.dock,
            "Sampler" => &mut self.smp.view.dock,
            "Harmony" => &mut self.hmy.view.dock,
            "Scope" => &mut self.scp.view.dock,
            _ => return None,
        })
    }

    /// La vue nommee `name` se redessine (ses onglets ont change).
    fn tabs_redraw(&mut self, name: &str) {
        match name {
            "Browser" => {
                self.browser.mark();
                self.want_frames();
            }
            "Editor" => {
                self.ed.ed.mark();
                self.ed_render(true);
            }
            "Guitar Tab" => {
                self.gt.arr.mark();
                self.gtab_render(true);
            }
            "Session" => {
                self.ses.view.mark();
                self.ses_render(true);
            }
            "FX Browser" => {
                self.fxb.view.mark();
                self.fxb_render(true);
            }
            "WorkStation" => {
                self.fxc.view.mark();
                self.fxc_render(true);
            }
            "Sampler" => {
                self.smp.view.mark();
                self.smp_render(true);
            }
            "Harmony" => {
                self.hmy.view.mark();
                self.hmy_render(true);
            }
            "Scope" => {
                self.scp.view.mark();
                self.scp_render(true);
            }
            _ => {}
        }
    }

    /// Les vues du docker de `view` (None : elle n'est pas ancree).
    pub(crate) fn dock_group(&self, view: Hwnd) -> Option<Group> {
        self.r.dock_of(view)?;
        let host = ui::parent(view);
        if host.0 == 0 || ui::class_name(host) != "#32770" {
            return None;
        }
        let kids: Vec<Hwnd> = ui::children(host)
            .into_iter()
            .filter(|&c| ui::class_name(c) != "WDLTabCtrl")
            .collect();
        let refs = self.view_refs();
        let views: Vec<Hwnd> = refs
            .iter()
            .map(|r| r.hwnd)
            .filter(|h| kids.contains(h))
            .collect();
        let cp_only = kids.iter().all(|k| refs.iter().any(|r| r.hwnd == *k));
        Some(Group { views, cp_only })
    }

    /// Le coin des onglets d'une vue : loin du bord qui redimensionne son
    /// docker (en bas a droite dans un docker de droite).
    fn tab_corner(&self, view: Hwnd) -> Corner {
        match self.r.dock_of(view).map(|d| self.r.dock_position(d)) {
            Some(3) => Corner::BottomRight,
            _ => Corner::BottomLeft,
        }
    }

    /// Les onglets que la vue doit montrer (sans le survol).
    fn tabs_for(&self, v: &ViewRef, mode: u8) -> DockTabs {
        let mut t = DockTabs::new(v.name);
        if mode == 2 {
            return t;
        }
        let Some(g) = self.dock_group(v.hwnd) else {
            return t;
        };
        t.corner = self.tab_corner(v.hwnd);
        if g.cp_only {
            let refs = self.view_refs();
            t.names = g
                .views
                .iter()
                .filter_map(|h| refs.iter().find(|r| r.hwnd == *h))
                .map(|r| r.name.to_string())
                .collect();
            t.active = g.views.iter().position(|h| *h == v.hwnd).unwrap_or(0);
            t.shown = true;
        } else if mode == 1 {
            // « always » : son propre onglet, meme a cote d'une fenetre de
            // REAPER (dont la bande reste).
            t.shown = true;
        }
        t
    }

    /// Les onglets de chaque vue suivent leur docker (la souris reste sur
    /// une rangee qui nomme les memes vues : `DockTabs::follow`).
    pub(crate) fn dock_tabs_tick(&mut self) {
        let mode = self.handle_mode();
        for v in self.view_refs() {
            let t = self.tabs_for(&v, mode);
            if self
                .shown_tabs_mut(v.name)
                .is_some_and(|slot| slot.follow(t))
            {
                self.tabs_redraw(v.name);
            }
        }
    }

    /// La croix de l'onglet `i` de la rangee de `view` (ou le bouton du
    /// milieu sur lui) : la vue de cet onglet se ferme comme par son icone
    /// dans CP Transport. Au battement (`queue`), jamais pendant le message
    /// de la fenetre ; elle range son etat comme a toute fermeture, et
    /// l'icone la montre fermee (un clic la rouvre).
    pub(crate) fn dock_close(&mut self, view: Hwnd, i: usize) {
        let Some(v) = self.view_refs().into_iter().find(|r| r.hwnd == view) else {
            return;
        };
        // Les noms que la vue montre (ce que Cedric a vu sous la souris).
        let names = self
            .shown_tabs(v.name)
            .map(|t| t.names.clone())
            .unwrap_or_default();
        let Some(op) = tab_close_op(&names, i) else {
            return;
        };
        self.host.info(&format!(
            "onglet : « {} » ferme par sa croix (depuis « {} »)",
            names[i], v.name
        ));
        self.queue(op);
    }

    /// Un autre onglet du docker de `view` est clique : montrer sa vue.
    pub(crate) fn dock_switch(&mut self, view: Hwnd, i: usize) {
        let Some(target) = self.dock_group(view).and_then(|g| g.views.get(i).copied()) else {
            return;
        };
        self.r.dock_activate(target);
        self.grip_tick();
        self.dock_tabs_tick();
    }

    /// L'onglet de `view` est tire : les zones de depot paraissent, la vue
    /// suivra au lacher.
    pub(crate) fn dock_grab(&mut self, view: Hwnd) {
        self.dock_drag_end(None);
        let Some(v) = self.view_refs().into_iter().find(|r| r.hwnd == view) else {
            return;
        };
        let main = self.r.main_hwnd();
        let cr = ui::client_rect(main);
        let (w, h) = (cr.right - cr.left, cr.bottom - cr.top);
        let origin = ui::client_to_screen(main, 0, 0);
        let s = ui::dpi(main) as f32 / 96.0;
        let from = self.r.dock_of(view);
        let (boxes, used) = self.dock_boxes(view);
        let prefs = Prefs::parse(
            &self
                .r
                .ini_file()
                .and_then(|p| std::fs::read(p).ok())
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default(),
        );
        let zones = docksplit::zones(w, h, s, &boxes, &|pos, at| {
            let at_pos = |d| self.r.dock_position(d);
            docksplit::plan(&boxes, &used, pos, at, &prefs, &at_pos, &[]).is_some()
        });
        let th = self.reaper_theme(s);
        // Le fantome : l'onglet tire, sous la souris.
        let tw = cp_ui::handle::tab_w(v.name, s) as i32;
        let tth = (cp_ui::handle::TAB_H * s).round() as i32;
        let mut surf = Surface::new(tw, tth);
        {
            let mut cv = Canvas::new(&mut surf, &mut self.scratch);
            cp_ui::handle::draw_tab(
                &mut cv,
                &mut self.text,
                &th,
                (0.0, 0.0, tw as f32, tth as f32),
                v.name,
                true,
                true,
                cp_ui::handle::Cross::Rest,
            );
        }
        let (cx, cy) = ui::cursor_pos();
        let mut ghost = Overlay::new(main);
        if let Some(g) = &mut ghost {
            g.show(cx + 14, cy + 10, tw, tth, &surf.px);
        }
        let mut overlay = Overlay::new(main);
        if let Some(o) = &mut overlay {
            o.show(
                origin.0,
                origin.1,
                w,
                h,
                &paint_zones(w, h, s, &zones, None, th.accent),
            );
        }
        ui::capture(view);
        if crate::gtab::selftest() {
            self.r.ext_set(
                crate::SECTION,
                "selftest_drag",
                &format!("zones={} from={from:?}", zones.len()),
                false,
            );
        }
        self.host.info(&format!(
            "onglet : « {} » tire ({} zone(s) de depot, docker {:?})",
            v.name,
            zones.len(),
            from
        ));
        self.ddrag = Some(DockDrag {
            view,
            name: v.name,
            ident: v.ident,
            from,
            boxes,
            prefs,
            zones,
            hot: None,
            origin,
            size: (w, h),
            scale: s,
            accent: th.accent,
            overlay,
            ghost,
            t0: std::time::Instant::now(),
        });
        self.dock_drag_move(cx, cy);
    }

    /// La souris bouge pendant le glisser (en `cx`, `cy` sur l'ecran) : le
    /// fantome la suit, la zone sous elle s'eclaire.
    fn dock_drag_move(&mut self, cx: i32, cy: i32) {
        let Some(d) = &mut self.ddrag else { return };
        if let Some(g) = &d.ghost {
            g.move_to(cx + 14, cy + 10);
        }
        let (x, y) = (cx - d.origin.0, cy - d.origin.1);
        let hot = docksplit::zone_at(&d.zones, x, y);
        if hot != d.hot {
            d.hot = hot;
            let px = paint_zones(d.size.0, d.size.1, d.scale, &d.zones, hot, d.accent);
            if let Some(o) = &mut d.overlay {
                o.show(d.origin.0, d.origin.1, d.size.0, d.size.1, &px);
            }
        }
        ui::set_pointer(cp_ui::Pointer::ItemMove);
    }

    /// Fin du glisser : `drop` en (`x`, `y`) sur l'ecran, la vue va dans le
    /// docker de la zone sous ce point (s'il y en a une) ; sinon rien ne
    /// bouge.
    fn dock_drag_end(&mut self, drop: Option<(i32, i32)>) {
        if let Some((x, y)) = drop {
            self.dock_drag_move(x, y);
        }
        let Some(mut d) = self.ddrag.take() else {
            return;
        };
        if ui::capture_window() == d.view {
            ui::release_capture();
        }
        let target = drop.and(d.hot).and_then(|i| d.zones.get(i)).map(|z| z.drop);
        drop_overlays(d.overlay.take(), d.ghost.take());
        match target {
            Some(Drop::Join(t)) if Some(t) != d.from => {
                self.dock_move(d.view, d.ident, t);
                self.r.dock_activate(d.view);
                self.host.info(&format!(
                    "onglet : « {} » va du docker {:?} au docker {t} (place {})",
                    d.name,
                    d.from,
                    self.r.dock_position(t)
                ));
            }
            Some(Drop::Place { pos, at, near }) => self.dock_place(&d, pos, at, near),
            _ => self
                .host
                .info(&format!("onglet : « {} » lache sans depot", d.name)),
        }
        self.grip_tick();
        self.dock_tabs_tick();
    }

    /// Les dockers a l'ecran (dans la fenetre de REAPER, celui des barres
    /// d'outils a part), et tous ceux qui tiennent une fenetre. `view` : la
    /// vue tiree.
    fn dock_boxes(&self, view: Hwnd) -> (Vec<Shown>, Vec<i32>) {
        let main = self.r.main_hwnd();
        let refs = self.view_refs();
        let (mut out, mut used): (Vec<Shown>, Vec<i32>) = (Vec::new(), Vec::new());
        let mut seen: Vec<i32> = Vec::new();
        for host in self.docked_windows() {
            // La boite d'un docker : elle tient sa bande d'onglets. REAPER
            // cree d'avance celles des dockers vides (mesure du 2026-12-25).
            let kids = ui::children(host);
            let tabs = |h: &Hwnd| ui::class_name(*h) == "WDLTabCtrl";
            let Some(dock) = self.r.dock_of(host) else {
                continue;
            };
            if seen.contains(&dock) || !kids.iter().any(tabs) {
                continue;
            }
            seen.push(dock);
            let kids: Vec<Hwnd> = kids.into_iter().filter(|h| !tabs(h)).collect();
            if kids.is_empty() {
                continue;
            }
            used.push(dock);
            let pos = self.r.dock_position(dock);
            if ui::parent(host) != main
                || dock == docksplit::TOOLBARS
                || !(0..=3).contains(&pos)
                || !ui::is_visible(host)
            {
                continue;
            }
            out.push(Shown {
                host,
                dock,
                pos,
                r: ui::rect_in(host, main),
                ours: kids.iter().all(|k| refs.iter().any(|r| r.hwnd == *k)),
                own: kids.contains(&view),
                alone: kids.len() == 1,
            });
        }
        (out, used)
    }

    /// Une vue change de docker.
    fn dock_move(&self, view: Hwnd, ident: &str, to: i32) {
        let title = ui::window_text(view);
        self.r.dock_set_target(ident, to);
        self.r.dock_remove(view);
        self.r.dock_add(view, &title, ident);
    }

    /// Le docker de `view` va sur le bord `pos`.
    fn dock_side(&self, view: Hwnd, pos: i32) {
        if self.r.dock_of(view).map(|d| self.r.dock_position(d)) == Some(pos) {
            return;
        }
        let before = ui::focus();
        ui::set_focus(view);
        self.r.main_on_command(SHOW_IN + pos);
        if before.0 != 0 && before != view {
            ui::set_focus(before);
        }
    }

    /// La vue tiree prend un docker a elle sur le bord `pos`, a la place
    /// `at`, sur la moitie de la voisine `near`.
    fn dock_place(&mut self, d: &DockDrag, pos: i32, at: usize, near: usize) {
        let at_pos = |d| self.r.dock_position(d);
        let was = docksplit::side(&d.boxes, pos);
        let mut banned: Vec<i32> = Vec::new();
        // L'ordre de REAPER ne se lit que de reaper.ini, ecrit a sa sortie :
        // s'il a change depuis, le docker choisi tombe a cote ; un autre,
        // alors.
        for _ in 0..4 {
            // (Ce qui a bouge au tour d'avant.)
            let (boxes, used) = self.dock_boxes(d.view);
            let Some(plan) = docksplit::plan(&boxes, &used, pos, at, &d.prefs, &at_pos, &banned)
            else {
                break;
            };
            let refs = self.view_refs();
            // La vue tiree d'abord : elle laisse son docker.
            let mut mine = 0;
            for (from, to) in &plan {
                if from.is_none() {
                    mine = *to;
                    if self.r.dock_of(d.view) != Some(*to) {
                        self.dock_move(d.view, d.ident, *to);
                    }
                    self.dock_side(d.view, pos);
                    self.r.dock_activate(d.view);
                }
            }
            for (from, to) in &plan {
                if from.is_none() || *from == Some(*to) {
                    continue;
                }
                let group: Vec<ViewRef> = refs
                    .iter()
                    .filter(|r| r.hwnd != d.view && self.r.dock_of(r.hwnd) == *from)
                    .copied()
                    .collect();
                let shown = group.iter().find(|r| ui::is_visible(r.hwnd)).copied();
                for v in &group {
                    self.dock_move(v.hwnd, v.ident, *to);
                }
                if let Some(v) = shown.or(group.first().copied()) {
                    self.dock_side(v.hwnd, pos);
                    self.r.dock_activate(v.hwnd);
                }
            }
            let order: Vec<i32> = plan.iter().map(|p| p.1).collect();
            let now = self.dock_line(d.view, pos);
            let ok = now.iter().map(|b| b.dock).eq(order.iter().copied());
            self.host.info(&format!(
                "onglet : « {} » va du docker {:?} au docker {mine}, place {pos}, rang {at} : {}",
                d.name,
                d.from,
                if ok {
                    format!("{order:?}")
                } else {
                    let now: Vec<i32> = now.iter().map(|b| b.dock).collect();
                    format!("{order:?} attendu, {now:?} a l'ecran")
                }
            ));
            if ok {
                break;
            }
            banned.push(mine);
        }
        let lens: Vec<i32> = was.iter().map(|b| b.span().1 - b.span().0).collect();
        let cut = Cut {
            view: d.view,
            pos,
            lens,
            at,
            near,
        };
        self.dock_share(&cut);
        self.dcut = Some(cut);
    }

    /// Les dockers du bord `pos`, dans l'ordre de l'ecran.
    fn dock_line(&self, view: Hwnd, pos: i32) -> Vec<Shown> {
        let mut v = self.dock_boxes(view).0;
        v.retain(|b| b.pos == pos);
        v.sort_by_key(Shown::span);
        v
    }

    /// Chaque docker du bord prend sa part (`docksplit::shares`) : la
    /// separation se tire comme a la souris, REAPER la retient.
    fn dock_share(&self, cut: &Cut) {
        let Cut { view, pos, .. } = *cut;
        let n = cut.lens.len() + 1;
        for _ in 0..2 {
            for k in 0..n - 1 {
                // Le bord de la boite se prend a quelques pixels de sa fin.
                for grab in [3, 5, 2, 7] {
                    let line = self.dock_line(view, pos);
                    if line.len() != n {
                        return;
                    }
                    let start = line[0].span().0;
                    let total = line[n - 1].span().1 - start;
                    let want: i32 = docksplit::shares(&cut.lens, cut.at, cut.near, total)[..=k]
                        .iter()
                        .sum();
                    let (a, z) = line[k].span();
                    let by = start + want - z;
                    if by.abs() <= 3 {
                        break;
                    }
                    let r = line[k].r;
                    let (w, h) = (r.right - r.left, r.bottom - r.top);
                    let at = z - a - grab;
                    let (p, q) = if docksplit::stacks(pos) {
                        ((w / 2, at), (w / 2, at + by))
                    } else {
                        ((at, h / 2), (at + by, h / 2))
                    };
                    ui::drag_in(line[k].host, p, q);
                }
            }
        }
    }

    /// Les messages de la vue tiree, pendant le glisser (la souris est a
    /// elle) : rien ne va a la vue.
    pub(crate) fn dock_drag_wnd(&mut self, m: &WinMsg) -> Option<isize> {
        const WM_KEYDOWN: u32 = 0x0100;
        const WM_MOUSEMOVE: u32 = 0x0200;
        const WM_LBUTTONUP: u32 = 0x0202;
        const WM_RBUTTONDOWN: u32 = 0x0204;
        const WM_CAPTURECHANGED: u32 = 0x0215;
        const VK_ESCAPE: usize = 0x1B;
        let view = self.ddrag.as_ref()?.view;
        if m.hwnd != view {
            return None;
        }
        // Le point du message (ses coordonnees dans la vue, signees), pas le
        // curseur : l'auto-test glisse par messages, sans vraie souris.
        let (mx, my) = m.mouse_xy();
        let at = ui::client_to_screen(view, mx, my);
        match m.msg {
            WM_MOUSEMOVE => self.dock_drag_move(at.0, at.1),
            WM_LBUTTONUP => self.dock_drag_end(Some(at)),
            WM_RBUTTONDOWN => self.dock_drag_end(None),
            WM_KEYDOWN if m.wp == VK_ESCAPE => self.dock_drag_end(None),
            WM_CAPTURECHANGED if m.lp != view.0 => self.dock_drag_end(None),
            _ => return None,
        }
        Some(0)
    }

    /// A chaque battement : un lacher que la vue n'a pas recu (le bouton
    /// n'est plus tenu) finit le glisser la ou est la souris. L'auto-test
    /// n'a pas de vraie souris : il lache par message (10 s au plus).
    pub(crate) fn dock_drag_tick(&mut self) {
        // Les parts d'une coupe, une fois encore quand REAPER a fini sa mise
        // en page (rien ne bouge si elles sont deja la).
        if self.ddrag.is_none() && !ui::mouse_held() {
            if let Some(cut) = self.dcut.take() {
                self.dock_share(&cut);
            }
        }
        let Some(d) = &self.ddrag else { return };
        let stale = d.t0.elapsed().as_secs() >= 10;
        if crate::gtab::selftest() {
            if stale {
                self.dock_drag_end(None);
            }
        } else if !ui::mouse_held() {
            let (x, y) = ui::cursor_pos();
            self.dock_drag_end(Some((x, y)));
        }
    }

    /// Un glisser d'onglet est en cours.
    pub(crate) fn dock_dragging(&self) -> bool {
        self.ddrag.is_some()
    }
}

fn drop_overlays(a: Option<Overlay>, b: Option<Overlay>) {
    drop(a);
    drop(b);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WinOp;
    use crate::tview::{VIEW_OPS, click_op};
    use cp_transport::{Placed, Side};

    /// La croix d'un onglet ferme la vue de CET onglet, par la meme
    /// operation que le clic sur l'icone de CP Transport d'une vue visible,
    /// ancree ou flottante ; ce que la rangee ne nomme pas ne ferme rien.
    #[test]
    fn la_croix_ferme_comme_l_icone_du_transport() {
        let names: Vec<String> = DOCK_VIEWS.iter().map(|d| d.0.to_string()).collect();
        for (i, name) in names.iter().enumerate() {
            let op = tab_close_op(&names, i).unwrap_or_else(|| panic!("{name}"));
            let k = VIEW_OPS
                .iter()
                .position(|v| v.0 == name)
                .unwrap_or_else(|| panic!("{name} sans icone"));
            for p in [
                Placed::Dock {
                    side: Side::Bottom,
                    shown: true,
                },
                Placed::Dock {
                    side: Side::Right,
                    shown: true,
                },
                Placed::Float { shown: true },
            ] {
                assert_eq!(click_op(k, p), op, "{name} {p:?}");
            }
            // Fermee, l'icone la rouvre.
            assert_ne!(click_op(k, Placed::Closed), op);
        }
        assert_eq!(tab_close_op(&names, 0), Some(WinOp::Close), "le navigateur");
        assert_eq!(tab_close_op(&names, 5), Some(WinOp::FxcClose));
        assert_eq!(tab_close_op(&names, 6), Some(WinOp::SmpClose));
        assert_eq!(tab_close_op(&names, 7), Some(WinOp::HmyClose));
        assert_eq!(tab_close_op(&names, 8), Some(WinOp::ScpClose));
        // Toutes les vues de CP Transport (sauf l'Arrange, qui n'en est
        // pas une) ont nos onglets, donc leur croix.
        for v in VIEW_OPS.iter().skip(1) {
            assert!(names.iter().any(|n| n == v.0), "{} sans onglet", v.0);
        }
        // Deux vues dans un docker : chaque croix ferme la sienne.
        let pair = vec!["Session".to_string(), "Editor".to_string()];
        assert_eq!(tab_close_op(&pair, 0), Some(WinOp::SesClose));
        assert_eq!(tab_close_op(&pair, 1), Some(WinOp::EdClose));
        assert_eq!(tab_close_op(&pair, 2), None);
        assert_eq!(tab_close_op(&["Arrange".to_string()], 0), None);
    }

    #[test]
    fn la_place_a_prendre_s_eclaire() {
        let b = [Shown {
            host: Hwnd(0),
            dock: 2,
            pos: 3,
            r: Rect {
                left: 1600,
                top: 0,
                right: 2000,
                bottom: 1000,
            },
            ours: true,
            own: false,
            alone: true,
        }];
        let z = docksplit::zones(2000, 1000, 1.0, &b, &|_, _| true);
        let hot = docksplit::zone_at(&z, 1800, 950);
        let px = paint_zones(2000, 1000, 1.0, &z, hot, cp_gfx::Color::WHITE);
        let a = |x: i32, y: i32| px[(y * 2000 + x) as usize] >> 24;
        // La moitie du bas, entiere ; le haut reste discret.
        assert!(a(1800, 520) > 60 && a(1800, 980) > 60);
        assert!(a(1800, 100) > 0 && a(1800, 100) < 30);
        assert_eq!(a(800, 500), 0);
    }
}
