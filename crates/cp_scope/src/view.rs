//! La fenetre de Scope. Les memes noms que `cp_harmonyview::View` : le module
//! la conduit de la meme facon.

use cp_gfx::Canvas;
use cp_gfx::text::TextCache;
use cp_ui::handle::DockTabs;
use cp_ui::pop::{Entry, KeyRoute, Pop, R};
use cp_ui::{Ev, IconCache, Mods, Pointer, Theme};

use crate::{Act, Data};

pub struct View {
    pub pop: Option<Pop>,
    pub mouse: (f32, f32),
    /// Les onglets du docker de la vue ancree (le module les pose).
    pub dock: DockTabs,
    dirty: bool,
}

impl Default for View {
    fn default() -> View {
        View::new()
    }
}

impl View {
    pub fn new() -> View {
        View {
            pop: None,
            mouse: (0.0, 0.0),
            dock: DockTabs::new("Scope"),
            dirty: true,
        }
    }

    pub fn mark(&mut self) {
        self.dirty = true;
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// Ce que la vue garde d'une seance a l'autre (les vues choisies, leurs
    /// parts, la couleur par note), en une ligne ; une ligne inconnue ou
    /// abimee rend les valeurs d'origine.
    pub fn text(&self) -> String {
        String::new()
    }

    pub fn set_text(&mut self, s: &str) {
        let _ = s;
    }

    /// Ce qu'il faut redessiner (px), puis plus rien.
    pub fn take_damage(&mut self, w: f32, h: f32) -> Vec<R> {
        self.dirty = false;
        vec![R::new(0.0, 0.0, w, h)]
    }

    /// Avance de `dt` secondes (les traces, les chutes, les figures) ; vrai
    /// tant que quelque chose bouge. Figee, ou au silence retombe : faux.
    pub fn advance(&mut self, d: &Data, dt: f32) -> bool {
        let _ = (d, dt);
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        d: &Data,
        w: f32,
        h: f32,
    ) {
        let _ = (cv, text, icons, th, d, w, h);
    }

    pub fn event(&mut self, d: &Data, th: &Theme, ev: &Ev) -> Vec<Act> {
        let _ = (d, th, ev);
        Vec::new()
    }

    /// Le plein ecran est entre ou sorti (le module le dit).
    pub fn set_full(&mut self, on: bool) {
        let _ = on;
        self.dirty = true;
    }

    pub fn holding(&self) -> bool {
        false
    }

    pub fn open_pop(&mut self, p: Pop) {
        self.pop = Some(p);
        self.dirty = true;
    }

    /// Le menu de la fenetre (ou elle vit) : le choix revient en
    /// [`Act::PlacePick`].
    pub fn open_place_menu(&mut self, items: Vec<Entry>, x: f32, y: f32) {
        self.open_pop(Pop::menu(1, items, x, y));
    }

    pub fn key_route(&self, vk: u32, m: Mods) -> KeyRoute {
        match &self.pop {
            Some(p) => p.key_route(vk, m),
            None => KeyRoute::Pass,
        }
    }

    /// Le point est-il sur les onglets du docker ?
    pub fn on_tab(&self, x: f32, y: f32) -> bool {
        let _ = (x, y);
        false
    }

    pub fn tab_rect(&self) -> (f32, f32, f32, f32) {
        (0.0, 0.0, 0.0, 0.0)
    }

    pub fn tip(&self, d: &Data) -> Option<String> {
        let _ = d;
        None
    }

    pub fn cursor(&self) -> Pointer {
        Pointer::Arrow
    }
}
