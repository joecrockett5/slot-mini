//! The launcher: slot's shelves, driven by buttons, drawn through slot's
//! layout code into a software canvas.
//!
//! The flow follows slot's `crates/slot/src/app.rs` (shelf switching,
//! favourites, tap and hold A, the insert and eject), cut down to what a
//! launcher needs. Timings and draw order are slot's.

use std::time::Duration;

use slot_mini_gfx::{Button, Canvas, Draw, Event, Renderer, Sprite, Stage, TexId, OUT_H};
use slot_mini_store::{Cart, Platform};
use slot_mini_ui::power::{Battery, Charge};
use slot_mini_ui::{
    cart_backing, cart_shadow, draw_footer, draw_ground, draw_slot_title, draw_wifi_icon, ease,
    gb_cart_shadow, heart_face, title_line_face, word_ink, GbShell, Grid, Millis, Printed, Shelf,
    SlotChrome, Step, UndoFace, HEART_SCALE,
};

use crate::faces::{CartFaces, FaceWant};
use crate::library::{self, ShelfKind};
use crate::paths::Paths;
use crate::settings::{Favourites, Recents, Settings, State, Views};
use crate::status::{clock_text, Status};
use crate::theme::Theme;

/// slot: `PLAY_HOLD_MS`. Holding A this long starts the game fresh.
pub const PLAY_HOLD_MS: Millis = 500;
/// slot: `INSERT_S`, `INSERT_HOLD_S`. The cart travels into the slot, then
/// the frame holds before the game starts.
pub const INSERT_S: f32 = 0.73;
const INSERT_HOLD_S: f32 = 0.28;
pub const SEATED_AT: f32 = INSERT_S - INSERT_HOLD_S;
/// slot: `EJECT_S`.
pub const EJECT_S: f32 = SEATED_AT;
/// slot: the platform name fades in, holds, and fades out.
const SLOT_NAME_IN_MS: Millis = 200;
const SLOT_NAME_HOLD_MS: Millis = 1200;
const SLOT_NAME_OUT_MS: Millis = 800;
/// slot: `BATTERY_POLL_MS`.
/// Battery, charging and Wi-Fi are tiny files in memory; every two seconds
/// keeps the charging bolt prompt.
const STATUS_POLL_MS: Millis = 2_000;
/// How often MENU looks for Wi-Fi after its prompt turned it on.
const WIFI_LOOK_MS: Millis = 500;
/// Shown when no GBA, GB or GBC games were found.
const EMPTY_TEXT: &str = "No games in Roms/GBA, GBC or GB";
/// The grid view: how long a cart takes between its cell and the place the
/// shelf holds it over the slot, before an insert and after an eject.
pub const GRID_LIFT_MS: Millis = 180;
/// An animation that starts with the next frame shown.
#[cfg(feature = "pc")]
#[path = "app_pc.rs"]
mod pc;
#[cfg(feature = "pc")]
pub use pc::Pointer;
#[cfg(feature = "pc")]
#[path = "app_bar.rs"]
pub mod bar;

const NOT_STARTED: Millis = Millis::MAX;
/// How long a frame waits for the faces it is about to show.
pub const FACE_WAIT: Duration = Duration::from_millis(500);
/// The Miyoo's grid (DECISIONS #68): a second row of faces built ahead of
/// the view, and a held Up or Down kept to one row in this long.
const GRID_AHEAD: u8 = 1;
const GRID_ROW_GAP_MS: Millis = 110;
/// Faces kept decoded either side of the selected cart.
const NEAR: i32 = 4;
/// The longest note MENU shows on its one line.
const NOTE_CHARS: usize = 64;

/// `s` cut to `n` characters, with an ellipsis if cut.
fn short(s: &str, n: usize) -> String {
    match s.chars().count() > n {
        true => format!("{}...", s.chars().take(n - 3).collect::<String>()),
        false => s.to_string(),
    }
}

/// How long "Updated. Restarting..." shows before the restart.
const RESTART_MS: Millis = 1500;

/// Why the app stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exit {
    /// Start this game. `fresh` skips loading the auto save state.
    Launch { cart: Cart, fresh: bool },
    /// Back to Onion's own menu.
    ToOnion,
    /// The process was asked to stop.
    Quit,
    /// An update was installed: start the new binary.
    Restart,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Shelf,
    /// The selected cart travels into the slot.
    Inserting {
        at: Millis,
        stem: String,
        fresh: bool,
    },
    /// The cart comes back out after a game.
    Ejecting {
        at: Millis,
        stem: String,
    },
    /// SELECT: the cart studio for the selected cart.
    Studio,
    /// MENU: about slot-mini, its settings, and the way back to Onion.
    About,
}

pub struct Options {
    /// Where the insert and eject clips go. `None` picks Onion's player when
    /// `sounds = on`, silence otherwise.
    pub sound: Option<Box<dyn crate::sound::Sound>>,
    /// How long a frame may wait for on-screen cart faces, as slot waits
    /// (`FACES_WAIT_MS`). Every frame waits, so a jump far along the shelf or
    /// to another shelf pauses briefly instead of flashing label-colour
    /// placeholders. Only past the deadline does a cart show its label colour
    /// until its face lands. `None` waits as long as it takes (tests).
    pub face_wait: Option<Duration>,
    /// Picks the random wallpaper.
    pub seed: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            sound: None,
            face_wait: Some(FACE_WAIT),
            seed: 0,
        }
    }
}

struct Faces {
    heart: Option<(TexId, u32, u32)>,
    /// Shadows (GBA, notched, rounded) and see-through backings, shared by
    /// every shelf.
    shadows: [TexId; 3],
    backings: [TexId; 3],
    empty: (TexId, u32, u32),
    slot: [(TexId, TexId); 2],
    ground: Option<(TexId, u32)>,
    wifi: Option<(TexId, u32, u32)>,
    /// slot's charging bolt, shown left of the battery while charging.
    bolt: Option<TexId>,
    /// The PC's view button, as it shows on the shelf and on the grid.
    #[cfg(feature = "pc")]
    view: Option<[(TexId, u32, u32); 2]>,
}

#[derive(Default)]
struct Printing {
    text: String,
    printed: Printed,
}

pub struct App {
    pub paths: Paths,
    pub settings: Settings,
    pub theme: Theme,
    pub favourites: Favourites,
    /// The games last launched from slot-mini, newest first.
    pub recents: Recents,
    /// Wallpapers named after a shelf (`Wallpapers/GBA.png`), by shelf key.
    /// They load in the background; until one lands its shelf shows the
    /// random wallpaper.
    shelf_grounds: Vec<(&'static str, (TexId, u32))>,
    shelf_grounds_due: Vec<(&'static str, String)>,
    wallpapers: crate::wallpaper::WallpaperLoader,
    carts: Vec<Cart>,
    shelves: Vec<(ShelfKind, Shelf)>,
    at: usize,
    pub gfx: Renderer,
    faces: CartFaces,
    face_wait: Option<Duration>,
    stage: Stage,
    statics: Faces,
    title: Printing,
    clock: Printing,
    percent: Printing,
    shelf_named: Option<Millis>,
    /// A message shown where the platform name goes, e.g. why a cart
    /// cannot be launched.
    notice: Option<String>,
    /// The PC's first-run screen (no games yet): its lines, and what they
    /// were printed for.
    #[cfg(feature = "pc")]
    welcome: (Vec<(TexId, u32, u32)>, Vec<String>),

    pub phase: Phase,
    a_held: Option<Millis>,
    status: Box<dyn Status>,
    battery: Option<u8>,
    charging: bool,
    /// The CPU's governor and clock and slot-mini's CPU use (MENU shows it).
    cpu: Option<String>,
    wifi: bool,
    /// When MENU last looked for Wi-Fi coming up.
    wifi_looked: Option<Millis>,
    polled: Option<Millis>,
    now: Millis,
    /// The last frame's draw list, the buffer the next one is built in, and
    /// which canvas (its pixels' address and size) was last drawn with which
    /// texture generation: together they tell an unchanged frame.
    draws: Vec<Draw>,
    spare: Vec<Draw>,
    drawn: Option<((usize, u32, u32), u64)>,
    pub studio: Option<crate::studio_ui::StudioUi>,
    pub about: Option<crate::about::About>,
    sound: Box<dyn crate::sound::Sound>,
    /// A sound sink handed in (tests) plays whatever the setting says.
    sound_given: bool,
    /// A sound test is running from MENU; its outcome goes on MENU's note.
    sound_test: bool,
    /// The insert's sound has played for the insert under way.
    insert_sounded: bool,
    /// Labels arriving from slot's art service, when it is switched on.
    fetched: Option<std::sync::mpsc::Receiver<(Cart, std::path::PathBuf)>>,
    fetch_started: bool,
    restock_pending: bool,
    /// MENU -> "Check for updates". Lives here, not in About, so an
    /// install carries on if About is closed.
    pub updater: crate::update::Updater,
    /// slot's core picker on the selected GBA cart (START), and the
    /// textures every picker shares.
    pub core: Option<crate::core_scene::CoreScene>,
    core_statics: Option<crate::core_scene::Statics>,
    restart_at: Option<Millis>,
    /// The grid view (the PC only, until the Miyoo adopts it): which shelves
    /// use it, whether the one on screen does, its rows and lift, and when a
    /// cart ejected into it began flying back to its cell.
    views: Views,
    /// The Miyoo's footer legend on the grid (`R2 ROW`), and whether the
    /// shared faces have their copy at the grid's scale: both made the
    /// first time a shelf shows as a grid, so a Miyoo that never does
    /// pays nothing for it.
    view_hint: Option<(TexId, u32, u32)>,
    grid_ready: bool,
    grid_mode: bool,
    grid: Grid,
    grid_settle: Option<Millis>,
    l2_held: bool,
    /// A small icon left of the clock that the host owns (the PC's sync
    /// status, when it has one).
    #[cfg(feature = "pc")]
    status_icon: Option<(TexId, u32, u32)>,
    /// Which carts the host marks (a save conflict to settle).
    #[cfg(feature = "pc")]
    marked: Option<Box<dyn Fn(&Cart) -> bool>>,
    /// The badge a marked cart wears.
    #[cfg(feature = "pc")]
    mark_face: Option<TexId>,
    /// What the PC app's rows on MENU show, and the one last chosen.
    #[cfg(feature = "pc")]
    host: crate::about::Host,
    #[cfg(feature = "pc")]
    host_action: Option<crate::about::HostRow>,
    /// The PC's shortcut bar over the shelf.
    #[cfg(feature = "pc")]
    bar: bar::Bar,
    /// The buttons the legends name.
    glyphs: crate::legend::Glyphs,
    /// Sync with slot-mini PC. Inert until the player pairs.
    pub sync: crate::sync::Sync,
    /// The footer's sync marks, made the first time one is shown.
    sync_marks: Option<[(TexId, u32, u32); 4]>,
    /// What the footer shows of sync, read once a tick.
    sync_mark: Option<crate::sync::Icon>,
    /// The sync that follows the first frame (and Wi-Fi coming up) is
    /// still owed.
    start_sync_due: bool,
    rendered: bool,
    pub exit: Option<Exit>,
}

fn upload(gfx: &mut Renderer, f: &UndoFace) -> TexId {
    gfx.upload_rgba(f.w, f.h, &f.rgba)
}

impl App {
    pub fn new(paths: Paths, status: Box<dyn Status>, opts: Options, now: Millis) -> App {
        let settings = Settings::read(&paths);
        let theme = Theme::read(&paths);
        let favourites = Favourites::read(&crate::settings::favourites_file(&paths));
        let recents = Recents::read(&paths);
        let state = State::read(&paths);
        let mut gfx = Renderer::new();
        let stage = Stage::MINI;
        let statics = Faces::new(&mut gfx, &paths, &theme, stage, opts.seed);
        let faces = CartFaces::spawn(paths.sd.clone());
        let carts = library::scan(&paths);
        // The PC app always hands its speakers in, and the setting rules.
        let sound_given = opts.sound.is_some() && !paths.is_pc();
        let sound: Box<dyn crate::sound::Sound> = match opts.sound {
            Some(s) => s,
            None if paths.is_pc() => Box::new(crate::sound::Silent),
            #[cfg(unix)]
            None => Box::new(
                crate::sound::Player::onion(&paths.sd, paths.cache().join("sounds"))
                    .warm(paths.tmp.join("slot-mini-sfx")),
            ),
            // Only Onion has its player; other hosts hand a sink in.
            #[cfg(not(unix))]
            None => Box::new(crate::sound::Silent),
        };
        let paths_for_sync = paths.clone();
        let mut app = App {
            paths,
            settings,
            theme,
            favourites,
            recents,
            shelf_grounds: Vec::new(),
            shelf_grounds_due: Vec::new(),
            wallpapers: crate::wallpaper::WallpaperLoader::spawn(),
            carts,
            shelves: Vec::new(),
            at: 0,
            gfx,
            faces,
            face_wait: opts.face_wait,
            stage,
            statics,
            title: Printing::default(),
            clock: Printing::default(),
            percent: Printing::default(),
            shelf_named: None,
            notice: None,
            #[cfg(feature = "pc")]
            welcome: Default::default(),

            phase: Phase::Shelf,
            a_held: None,
            status,
            battery: None,
            charging: false,
            cpu: None,
            wifi: false,
            wifi_looked: None,
            polled: None,
            now,
            draws: Vec::new(),
            spare: Vec::new(),
            drawn: None,
            studio: None,
            about: None,
            sound,
            sound_given,
            sound_test: false,
            insert_sounded: false,
            fetched: None,
            fetch_started: false,
            restock_pending: false,
            updater: crate::update::Updater::default(),
            core: None,
            core_statics: None,
            restart_at: None,
            views: Views::default(),
            view_hint: None,
            grid_ready: false,
            grid_mode: false,
            grid: Grid::new(),
            grid_settle: None,
            l2_held: false,
            #[cfg(feature = "pc")]
            status_icon: None,
            #[cfg(feature = "pc")]
            marked: None,
            #[cfg(feature = "pc")]
            mark_face: None,
            #[cfg(feature = "pc")]
            host: crate::about::Host::default(),
            #[cfg(feature = "pc")]
            host_action: None,
            #[cfg(feature = "pc")]
            bar: bar::Bar::default(),
            glyphs: crate::legend::Glyphs::default(),
            sync: crate::sync::Sync::new(&paths_for_sync, crate::sync::Options::default()),
            sync_marks: None,
            sync_mark: None,
            start_sync_due: true,
            rendered: false,
            exit: None,
        };
        app.views = Views::read(&app.paths);
        app.restock();
        app.restore(&state);
        app.refresh_view();
        app.load_shelf_grounds();
        // Ready a player now, while the eject (if any) has not started.
        if app.settings.sounds {
            app.sound.prepare();
        }
        app
    }

    /// Look for hubs and listen for pokes somewhere other than the
    /// network's defaults (tests).
    pub fn with_sync(mut self, opts: crate::sync::Options) -> App {
        self.sync = crate::sync::Sync::new(&self.paths, opts);
        self
    }

    // ---- sync ----------------------------------------------------------

    /// Every cart in the library (tests).
    pub fn carts(&self) -> &[Cart] {
        &self.carts
    }

    /// Whether a game is hearted (tests).
    pub fn is_favourite(&self, platform: Platform, stem: &str) -> bool {
        self.favourites.contains(platform, stem)
    }

    /// Whether nothing is open or moving over the shelf.
    fn resting(&self) -> bool {
        self.phase == Phase::Shelf
            && self.studio.is_none()
            && self.about.is_none()
            && self.core.is_none()
    }

    /// Whether syncs may start by themselves.
    fn auto_sync(&self) -> bool {
        self.settings.auto_sync && self.wifi && self.sync.paired()
    }

    /// Sync's share of a tick: nothing while unpaired.
    fn sync_tick(&mut self) {
        if self.paths.is_pc() {
            return;
        }
        self.sync_mark = self.sync.icon();
        if self.sync_mark.is_none() {
            return;
        }
        if self.sync_marks.is_none() {
            let ink = self.theme.footer_ink;
            self.sync_marks = Some(slot_mini_ui::SyncMark::ALL.map(|m| {
                let f = slot_mini_ui::sync_face(m, ink);
                (upload(&mut self.gfx, &f), f.w, f.h)
            }));
        }
        if !self.resting() || !self.rendered {
            return;
        }
        // A sync changed the library: show it, between frames of a shelf
        // that is standing still.
        if let Some(fresh) = self.sync.take_fresh() {
            self.carts = fresh.carts;
            self.favourites = fresh.favourites;
            self.restock();
            self.refresh_view();
        }
        if !self.auto_sync() {
            return;
        }
        self.sync.listen();
        if self.start_sync_due {
            self.start_sync_due = false;
            self.sync.auto();
        } else if self.sync.has_poke() {
            self.sync.poked();
        }
    }

    // ---- wallpapers ----------------------------------------------------

    /// Find the shelves' own wallpapers. The one for the shelf on screen is
    /// loaded now, so the first frame has it; the rest load on a thread.
    fn load_shelf_grounds(&mut self) {
        let size = (self.stage.w as u32, OUT_H);
        let first = self.current_shelf_key();
        for key in crate::wallpaper::SHELF_KEYS {
            let Some(file) = crate::wallpaper::of_shelf(&self.paths.sd, key) else {
                continue;
            };
            if first
                .as_deref()
                .is_some_and(|f| f.eq_ignore_ascii_case(key))
            {
                let path = self.paths.sd.join("Wallpapers").join(&file);
                if let Some(rgba) = slot_mini_ui::wallpaper_face(&path, size.0, size.1) {
                    let tex = self.gfx.upload(Sprite::from_rgba(size.0, size.1, &rgba));
                    self.shelf_grounds.push((key, (tex, size.0)));
                }
                continue;
            }
            self.wallpapers.request(&self.paths.sd, &file, size);
            self.shelf_grounds_due.push((key, file));
        }
    }

    fn take_shelf_grounds(&mut self) {
        while let Some(done) = self.wallpapers.take() {
            let Some(at) = self
                .shelf_grounds_due
                .iter()
                .position(|(_, file)| *file == done.name)
            else {
                continue;
            };
            let (key, _) = self.shelf_grounds_due.remove(at);
            let (w, h) = done.size;
            let tex = self.gfx.upload(Sprite::from_rgba(w, h, &done.rgba));
            self.shelf_grounds.push((key, (tex, w)));
        }
    }

    /// Whether every shelf wallpaper that will load has (tests wait on it).
    /// A file that cannot be read never lands and is not waited for.
    pub fn shelf_wallpapers(&self) -> usize {
        self.shelf_grounds.len()
    }

    fn current_shelf_key(&self) -> Option<String> {
        self.shelves.get(self.at).map(|(k, _)| k.key())
    }

    // ---- the grid view -------------------------------------------------

    /// Whether the shelf on screen shows as a grid.
    #[inline]
    pub fn grid_on(&self) -> bool {
        self.grid_mode
    }

    /// Take up the view the shelf on screen was left in: the PC opens a
    /// shelf as a grid, the Miyoo as slot's scrolling shelf.
    fn refresh_view(&mut self) {
        let was = self.grid_mode;
        let default = self.paths.is_pc();
        self.grid_mode = self
            .current_shelf_key()
            .is_some_and(|k| self.views.is_grid(&k, default));
        if self.grid_mode {
            self.ready_grid();
        }
        self.grid_settle = None;
        if let Some((_, shelf)) = self.shelves.get(self.at) {
            self.grid.snap(shelf);
        }
        if was != self.grid_mode {
            // Faces are pre-scaled for the view they were built for.
            self.drop_faces();
        }
    }

    /// What the grid needs of the Miyoo beyond the shelf's: the shared
    /// shadows and backings at the grid's scale, and its footer legend.
    /// (The PC makes its own at start.)
    fn ready_grid(&mut self) {
        if self.grid_ready || self.paths.is_pc() {
            return;
        }
        self.grid_ready = true;
        self.grid.paced(GRID_AHEAD, GRID_ROW_GAP_MS);
        let faces = [
            cart_shadow(),
            gb_cart_shadow(GbShell::Notched),
            gb_cart_shadow(GbShell::Rounded),
            cart_backing(None),
            cart_backing(Some(GbShell::Notched)),
            cart_backing(Some(GbShell::Rounded)),
        ];
        let texes = self
            .statics
            .shadows
            .into_iter()
            .chain(self.statics.backings);
        for (tex, f) in texes.zip(faces) {
            let cell = Sprite::from_rgba(f.w, f.h, &f.rgba).resized(
                (f.w as f32 * slot_mini_ui::GRID_SCALE).round() as u32,
                (f.h as f32 * slot_mini_ui::GRID_SCALE).round() as u32,
            );
            self.gfx.pin_scaled(tex, cell);
        }
        let hint = slot_mini_ui::footer_hint_face("R2", "ROW", self.theme.footer_ink);
        self.view_hint = Some((upload(&mut self.gfx, &hint), hint.w, hint.h));
    }

    fn drop_faces(&mut self) {
        self.faces.reset();
        for (_, shelf) in &mut self.shelves {
            for i in 0..shelf.carts.len() {
                for t in [shelf.take_face(i), shelf.take_interior(i)]
                    .into_iter()
                    .flatten()
                {
                    self.gfx.free(t);
                }
            }
        }
    }

    /// Switch the shelf on screen between the scrolling shelf and the grid,
    /// and remember it for that shelf.
    pub fn toggle_view(&mut self) {
        // From the shelf (R2, the PC's button) or from MENU's Settings row.
        if !matches!(self.phase, Phase::Shelf | Phase::About) || self.core.is_some() {
            return;
        }
        let Some(key) = self.current_shelf_key() else {
            return;
        };
        self.views.set(&key, !self.grid_mode);
        if let Err(e) = self.views.write(&self.paths) {
            eprintln!("slot-mini: views: {e}");
        }
        if let Some(s) = self.shelf_mut() {
            s.release_hold();
            let i = s.index;
            s.select(i);
        }
        self.refresh_view();
    }

    /// The D-pad in the grid: cells, or letters while L2 is held.
    fn grid_press(&mut self, b: Button) -> bool {
        let step = match b {
            Button::Left => Step::Left,
            Button::Right => Step::Right,
            Button::Up => Step::Up,
            Button::Down => Step::Down,
            _ => return false,
        };
        self.grid_settle = None;
        let now = self.now;
        let Some((_, shelf)) = self.shelves.get_mut(self.at) else {
            return true;
        };
        match self.l2_held {
            true => {
                match step {
                    Step::Left | Step::Up => shelf.jump_prev_letter(),
                    Step::Right | Step::Down => shelf.jump_next_letter(),
                }
                let i = shelf.index;
                shelf.select(i);
            }
            false => self.grid.hold(shelf, step, now),
        }
        true
    }

    /// Where the shelf holds the selected cart over the slot.
    fn rest_rect(&self, shelf: &Shelf) -> [f32; 4] {
        let (x, scale) = shelf.selected_at(self.stage);
        let (w, h) = shelf
            .carts
            .get(shelf.index)
            .map_or((0, 0), |c| slot_mini_ui::cart_box(c.platform));
        let (w, h) = (w as f32 * scale, h as f32 * scale);
        [x, slot_mini_ui::foot_y(h / scale) - h, w, h]
    }

    /// The selected cart `t` of the way from its cell to the shelf's rest.
    fn draw_flying(&self, shelf: &Shelf, t: f32, out: &mut Vec<Draw>) {
        let from = self.grid.selected_rect(shelf, self.stage);
        let rect = slot_mini_ui::between(from, self.rest_rect(shelf), t);
        shelf.draw_cart_at(shelf.index, rect, out);
    }

    fn draw_grid(&self, shelf: &Shelf, out: &mut Vec<Draw>) {
        let (stage, light) = (self.stage, self.theme.light);
        match &self.phase {
            Phase::Shelf => {
                let scene = self.core.as_ref().filter(|s| s.shown());
                if let (Some(scene), Some(statics)) = (scene, &self.core_statics) {
                    // The case fades as the picker's cart opens over the slot.
                    let open = scene.open_eased(self.now);
                    self.grid
                        .draw(shelf, stage, light, Some(&scene.stem), 1.0 - open, out);
                    slot_mini_ui::draw_empty_slot(stage, self.slot_faces(), out);
                    scene.draw_plugged(stage, statics, light, self.now, out);
                    scene.draw(stage, shelf, statics, self.now, out);
                    return;
                }
                let settle = self
                    .grid_settle
                    .map(|at| self.now.saturating_sub(at) as f32 / GRID_LIFT_MS as f32)
                    .filter(|t| *t < 1.0);
                match (settle, shelf.carts.get(shelf.index)) {
                    (Some(t), Some(cart)) => {
                        self.grid
                            .draw(shelf, stage, light, Some(&cart.stem), t, out);
                        self.draw_flying(shelf, 1.0 - t, out);
                    }
                    _ => self.grid.draw(shelf, stage, light, None, 1.0, out),
                }
                #[cfg(feature = "pc")]
                self.draw_marks(shelf, true, out);
                slot_mini_ui::draw_empty_slot(stage, self.slot_faces(), out);
                #[cfg(feature = "pc")]
                self.draw_bar(out);
                draw_slot_title(stage, self.title.printed, self.title_alpha(), out);
                self.draw_footer(out);
            }
            Phase::Inserting { at, stem, .. } if self.now < *at => {
                let t = 1.0 - (*at - self.now) as f32 / GRID_LIFT_MS as f32;
                self.grid
                    .draw(shelf, stage, light, Some(stem), 1.0 - t, out);
                self.draw_flying(shelf, t, out);
                slot_mini_ui::draw_empty_slot(stage, self.slot_faces(), out);
            }
            Phase::Inserting { stem, .. } | Phase::Ejecting { stem, .. } => {
                self.chrome(shelf, stem, out)
            }
            Phase::Studio | Phase::About => {}
        }
    }

    /// The wallpaper behind the shelf on screen: its own, else the random
    /// one (slot's `wallpaper_of_rack`).
    fn ground(&self) -> Option<(TexId, u32)> {
        let key = self.current_shelf_key();
        self.shelf_grounds
            .iter()
            .find(|(k, _)| {
                key.as_deref()
                    .is_some_and(|key| key.eq_ignore_ascii_case(k))
            })
            .map(|(_, g)| *g)
            .or(self.statics.ground)
    }

    // ---- shelves -------------------------------------------------------

    fn restock(&mut self) {
        let keep = self.current().map(|(k, c)| (k, c.platform, c.stem.clone()));
        for (_, shelf) in self.shelves.drain(..) {
            let mut shelf = shelf;
            for i in 0..shelf.carts.len() {
                if let Some(t) = shelf.take_face(i) {
                    self.gfx.free(t);
                }
                if let Some(t) = shelf.take_interior(i) {
                    self.gfx.free(t);
                }
            }
        }
        self.faces.reset();
        // MENU's "Recents: Off" hides the shelf; the list is kept.
        let recents: &[(Platform, String)] = match self.settings.recents {
            true => &self.recents.list,
            false => &[],
        };
        self.shelves = library::shelves(&self.carts, &self.favourites, recents)
            .into_iter()
            .map(|(kind, carts)| {
                let mut shelf = Shelf::new(carts);
                self.statics.dress(&mut shelf, &mut self.gfx, &self.theme);
                (kind, shelf)
            })
            .collect();
        self.mark_hearts();
        if let Some((kind, platform, stem)) = keep {
            // A shelf that went away (Recents switched off) leaves its cart
            // selected on its own system's shelf.
            let gone = !self.shelves.iter().any(|(k, _)| *k == kind);
            if !self.select(kind, platform, &stem) && gone {
                self.select(ShelfKind::System(platform), platform, &stem);
                self.shelf_named = Some(self.now);
            }
        }
        self.at = self.at.min(self.shelves.len().saturating_sub(1));
    }

    fn mark_hearts(&mut self) {
        for (_, shelf) in &mut self.shelves {
            let f = &self.favourites;
            shelf.mark_hearted(|c| f.contains(c.platform, &c.stem));
        }
    }

    /// Put the shelf of `kind` up with this cart selected, if both exist.
    fn select(&mut self, kind: ShelfKind, platform: Platform, stem: &str) -> bool {
        let Some(at) = self.shelves.iter().position(|(k, _)| *k == kind) else {
            return false;
        };
        self.at = at;
        let shelf = &mut self.shelves[at].1;
        if let Some(i) = shelf
            .carts
            .iter()
            .position(|c| c.platform == platform && c.stem == stem)
        {
            shelf.select(i);
            return true;
        }
        false
    }

    fn restore(&mut self, state: &State) {
        let kind = state.shelf.as_deref().and_then(|key| {
            self.shelves
                .iter()
                .map(|(k, _)| *k)
                .find(|k| k.key().eq_ignore_ascii_case(key))
        });
        if let Some((platform, stem)) = &state.cart {
            let found = kind.is_some_and(|k| self.select(k, *platform, stem))
                || self.select(ShelfKind::System(*platform), *platform, stem);
            if found && state.launched {
                // The eject starts with the first frame shown (`render`):
                // starting up can take longer than the whole animation.
                self.phase = Phase::Ejecting {
                    at: NOT_STARTED,
                    stem: stem.clone(),
                };
            }
        } else if let Some(k) = kind {
            if let Some(at) = self.shelves.iter().position(|(s, _)| *s == k) {
                self.at = at;
            }
        }
        if state.launched {
            // Clear the flag now: the eject plays once.
            let mut s = state.clone();
            s.launched = false;
            let _ = s.write(&self.paths);
        }
        self.shelf_named = Some(self.now);
        #[cfg(feature = "pc")]
        if self.paths.is_pc() {
            self.name_missing_core();
        }
    }

    pub fn state(&self) -> State {
        State {
            shelf: self.shelves.get(self.at).map(|(k, _)| k.key()),
            cart: self.current().map(|(_, c)| (c.platform, c.stem.clone())),
            launched: false,
        }
    }

    fn shelf(&self) -> Option<&Shelf> {
        self.shelves.get(self.at).map(|(_, s)| s)
    }

    fn shelf_mut(&mut self) -> Option<&mut Shelf> {
        self.shelves.get_mut(self.at).map(|(_, s)| s)
    }

    /// The selected cart and the shelf it is on.
    pub fn current(&self) -> Option<(ShelfKind, &Cart)> {
        let (kind, shelf) = self.shelves.get(self.at)?;
        Some((*kind, shelf.carts.get(shelf.index)?))
    }

    /// The key of the shelf on screen, for `state.txt`.
    pub fn shelf_key(&self) -> String {
        self.shelves
            .get(self.at)
            .map(|(k, _)| k.key())
            .unwrap_or_default()
    }

    /// Show a message where the shelf's name goes.
    pub fn set_notice(&mut self, text: String) {
        self.notice = Some(text);
        self.shelf_named = Some(self.now);
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn shelf_kinds(&self) -> Vec<ShelfKind> {
        self.shelves.iter().map(|(k, _)| *k).collect()
    }

    fn switch_shelf(&mut self, by: i32) {
        let n = self.shelves.len() as i32;
        if n < 2 {
            return;
        }
        if let Some(s) = self.shelf_mut() {
            s.release_hold();
        }
        self.at = (self.at as i32 + by).rem_euclid(n) as usize;
        self.shelf_named = Some(self.now);
        self.notice = None;
        #[cfg(feature = "pc")]
        if self.paths.is_pc() {
            self.name_missing_core();
        }
        self.refresh_view();
    }

    fn toggle_favourite(&mut self) {
        let Some((kind, cart)) = self.current() else {
            return;
        };
        let (platform, stem) = (cart.platform, cart.stem.clone());
        self.favourites.toggle(platform, &stem);
        if let Err(e) = self
            .favourites
            .write(&crate::settings::favourites_file(&self.paths))
        {
            eprintln!("slot-mini: favourites: {e}");
        }
        let fav_index = self.shelf().map(|s| s.index).unwrap_or(0);
        self.restock();
        match kind {
            // Un-hearting on the Favorites shelf: stay there on the next cart
            // if any are left, as slot does.
            ShelfKind::Favourites => {
                if let Some(at) = self
                    .shelves
                    .iter()
                    .position(|(k, _)| *k == ShelfKind::Favourites)
                {
                    self.at = at;
                    let shelf = &mut self.shelves[at].1;
                    shelf.select(fav_index.min(shelf.carts.len() - 1));
                } else {
                    self.select(ShelfKind::System(platform), platform, &stem);
                    self.shelf_named = Some(self.now);
                }
            }
            _ => {
                self.select(kind, platform, &stem);
            }
        }
    }

    /// slot's `forget_recent`: X on the Recents shelf takes the cart off it.
    /// The game itself is untouched.
    fn forget_recent(&mut self) {
        let Some((ShelfKind::Recents, cart)) = self.current() else {
            return;
        };
        let (platform, stem) = (cart.platform, cart.stem.clone());
        self.recents.forget(platform, &stem);
        if let Err(e) = self.recents.write(&self.paths) {
            eprintln!("slot-mini: recents: {e}");
        }
        let index = self.shelf().map(|s| s.index).unwrap_or(0);
        self.restock();
        // Stay on Recents at the next cart while any are left; the last one
        // gone, restock has put its system's shelf up.
        if let Some(at) = self
            .shelves
            .iter()
            .position(|(k, _)| *k == ShelfKind::Recents)
        {
            self.at = at;
            let shelf = &mut self.shelves[at].1;
            shelf.select(index.min(shelf.carts.len() - 1));
        }
    }

    // ---- input and time ------------------------------------------------

    pub fn handle(&mut self, ev: Event) {
        match ev {
            Event::Quit => self.exit = Some(Exit::Quit),
            Event::Press(b) => self.press(b),
            Event::Release(b) => self.release(b),
        }
    }

    fn press(&mut self, b: Button) {
        if self.phase == Phase::Studio {
            return self.studio_press(b);
        }
        if self.phase == Phase::About {
            return self.about_press(b);
        }
        if self.phase != Phase::Shelf {
            return;
        }
        if self.core.is_some() {
            return self.core_press(b);
        }
        let now = self.now;
        #[cfg(feature = "pc")]
        if self.paths.is_pc() && self.shelves.is_empty() {
            // The first-run screen's offer: pairing where the host
            // syncs, with the import beside it; else the import.
            use crate::about::HostRow;
            match (b, self.host.offer.is_some()) {
                (Button::A, true) => self.host_action = Some(HostRow::Pair),
                (Button::A, false) | (Button::Start, true) => {
                    self.host_action = Some(HostRow::Import)
                }
                _ => {}
            }
            if matches!(b, Button::A | Button::Start) {
                return;
            }
        }
        if self.grid_on() && self.grid_press(b) {
            return;
        }
        match b {
            Button::L2 => self.l2_held = true,
            Button::R2 => self.toggle_view(),
            Button::Left => self.shelf_mut().map_or((), |s| s.hold_left(now)),
            Button::Right => self.shelf_mut().map_or((), |s| s.hold_right(now)),
            Button::Up => self.shelf_mut().map_or((), |s| s.jump_prev_letter()),
            Button::Down => self.shelf_mut().map_or((), |s| s.jump_next_letter()),
            Button::L1 => self.switch_shelf(-1),
            Button::R1 => self.switch_shelf(1),
            Button::Y => self.toggle_favourite(),
            Button::X => self.forget_recent(),
            Button::A => self.a_held = Some(now),
            Button::Select => self.open_studio(),
            Button::Menu => self.open_about(),
            Button::Start => self.open_core_picker(),
            _ => {}
        }
    }

    fn release(&mut self, b: Button) {
        if self.grid_on() {
            match b {
                Button::Left => self.grid.release(Step::Left),
                Button::Right => self.grid.release(Step::Right),
                Button::Up => self.grid.release(Step::Up),
                Button::Down => self.grid.release(Step::Down),
                _ => {}
            }
        }
        match b {
            Button::L2 => self.l2_held = false,
            Button::Left => self.shelf_mut().map_or((), |s| s.release_left()),
            Button::Right => self.shelf_mut().map_or((), |s| s.release_right()),
            Button::A if self.a_held.take().is_some() && self.phase == Phase::Shelf => {
                self.insert(false);
            }
            _ => {}
        }
    }

    fn open_studio(&mut self) {
        let Some((_, shelf)) = self.shelves.get(self.at) else {
            return;
        };
        let Some(cart) = shelf.carts.get(shelf.index).cloned() else {
            return;
        };
        let (at, index) = (self.at, shelf.index);
        if let Some(s) = self.shelf_mut() {
            s.release_hold();
        }
        self.a_held = None;
        let mut ui = crate::studio_ui::StudioUi::open(cart, at, index);
        ui.glyphs = self.glyphs;
        self.studio = Some(ui);
        self.phase = Phase::Studio;
    }

    /// slot's `open_core_picker`: START on a GBA cart opens it to choose
    /// mGBA or gpSP. Both cores must be on the card.
    fn open_core_picker(&mut self) {
        let Some((_, cart)) = self.current() else {
            return;
        };
        if !crate::core_scene::offers(cart) {
            return;
        }
        let cart = cart.clone();
        let missing = slot_mini_store::Core::pair(cart.platform)
            .into_iter()
            .find(|c| !crate::cores::installed(&self.paths, c.libretro()));
        if let Some(c) = missing {
            self.notice = Some(format!("{} is not installed", c.text()));
            self.shelf_named = Some(self.now);
            return;
        }
        if let Some(s) = self.shelf_mut() {
            s.release_hold();
        }
        self.a_held = None;
        match self.core_statics.as_mut() {
            Some(statics) => statics.set_glyphs(&mut self.gfx, self.glyphs),
            None => {
                self.core_statics =
                    Some(crate::core_scene::Statics::new(&mut self.gfx, self.glyphs))
            }
        }
        self.core = Some(crate::core_scene::CoreScene::open(
            &self.paths,
            &cart,
            self.now,
        ));
    }

    /// slot's `core_picker_input` and `write_core`: A keeps the seated core
    /// in Onion's per-game core file.
    fn core_press(&mut self, b: Button) {
        let now = self.now;
        let Some(scene) = self.core.as_mut() else {
            return;
        };
        let Some(core) = scene.press(b, now) else {
            return;
        };
        let cart = scene.cart().clone();
        let before = crate::cores::chosen(&self.paths, &cart);
        if core == before {
            // Written anyway: a stray per-game file for the default goes.
            if let Err(e) = crate::cores::choose(&self.paths, &cart, core) {
                eprintln!("slot-mini: core: {e}");
            }
            return;
        }
        // The save first: if it cannot be carried, the core stays as it was.
        use crate::cores::Carried;
        let notice = match crate::cores::carry_save(&self.paths, &cart, before, core) {
            Err(e) => {
                eprintln!("slot-mini: core: carrying the save: {e}");
                "Save not carried over: core unchanged".to_string()
            }
            Ok(carried) => match crate::cores::choose(&self.paths, &cart, core) {
                Err(e) => {
                    eprintln!("slot-mini: core: {e}");
                    "Could not save the core".to_string()
                }
                Ok(()) if carried == Carried::Copied => {
                    format!("Save carried over to {}", core.text())
                }
                Ok(()) => format!("Now runs on {}", core.text()),
            },
        };
        self.notice = Some(notice);
        self.shelf_named = Some(now);
    }

    fn open_about(&mut self) {
        if let Some(s) = self.shelf_mut() {
            s.release_hold();
        }
        self.a_held = None;
        let mut about = crate::about::About::new(&self.paths);
        about.diag = self.cpu.clone();
        about.glyphs = self.glyphs;
        // The Miyoo's Settings has a row for the view of the shelf on
        // screen; the PC has its button in the footer.
        if !self.paths.is_pc() && self.current_shelf_key().is_some() {
            about.grid = Some(self.grid_on());
        }
        #[cfg(feature = "pc")]
        if self.paths.is_pc() {
            about.for_host(self.host.clone());
        }
        // Onion's Wi-Fi switch, where there is one.
        if !self.paths.is_pc() {
            about.set_wifi_switch(self.status.wifi_switch());
        }
        self.about = Some(about);
        self.phase = Phase::About;
    }

    fn about_press(&mut self, b: Button) {
        let Some(about) = self.about.as_mut() else {
            self.phase = Phase::Shelf;
            return;
        };
        let (sounds, recents) = (self.settings.sounds, self.settings.recents);
        let outcome = about.press(
            b,
            &mut self.settings,
            &self.paths,
            &mut self.updater,
            &mut self.sync,
            self.wifi,
        );
        if recents != self.settings.recents {
            self.restock();
        }
        if sounds && !self.settings.sounds {
            self.sound.close();
        }
        // Turning sounds on plays one at once: a quick test on the device,
        // whose outcome MENU then shows.
        if self.settings.sounds && !sounds {
            self.play(crate::sound::Clip::Insert);
            self.sound_test = true;
            if let Some(a) = self.about.as_mut() {
                a.note = Some("Sound test: playing...".into());
            }
        }
        match outcome {
            crate::about::Outcome::Stay => {}
            crate::about::Outcome::Close => {
                if let Some(a) = self.about.take() {
                    a.close(&mut self.gfx);
                }
                self.phase = Phase::Shelf;
            }
            crate::about::Outcome::ExitToOnion => self.exit = Some(Exit::ToOnion),
            crate::about::Outcome::ToggleView => self.toggle_view(),
            crate::about::Outcome::Wifi(on) => self.turn_wifi(on),
            #[cfg(feature = "pc")]
            crate::about::Outcome::Host(row) => self.host_action = Some(row),
        }
    }

    /// MENU's Wi-Fi row, or its prompt, turns Onion's switch.
    fn turn_wifi(&mut self, on: bool) {
        let turned = self.status.set_wifi(on);
        let switch = self.status.wifi_switch();
        self.wifi = self.status.wifi();
        let Some(a) = self.about.as_mut() else {
            return;
        };
        a.set_wifi_switch(switch);
        match turned {
            Err(e) => a.wifi_failed(&format!("Wi-Fi not changed: {e}")),
            // Nothing here brings the radio up, so there is nothing to
            // wait for.
            Ok(false) if a.waiting_for_wifi() => {
                a.wifi_failed("Saved. Onion turns Wi-Fi on when slot-mini closes.")
            }
            Ok(false) => a.note = Some("Saved. Onion applies it when slot-mini closes.".into()),
            Ok(true) => {}
        }
    }

    /// The prompt turned Wi-Fi on: once it has connected, do what was
    /// chosen.
    fn wifi_wait(&mut self, now: Millis) {
        if !self.about.as_ref().is_some_and(|a| a.waiting_for_wifi()) {
            self.wifi_looked = None;
            return;
        }
        if self
            .wifi_looked
            .is_some_and(|t| now.saturating_sub(t) < WIFI_LOOK_MS)
        {
            return;
        }
        self.wifi_looked = Some(now);
        let online = self.status.online();
        let Some(what) = self.about.as_mut().and_then(|a| a.wifi_wait(now, online)) else {
            return;
        };
        self.wifi = true;
        match what {
            crate::about::Needs::Sync => self.sync.sync_now(true),
            crate::about::Needs::Pair => self.sync.search(true),
            crate::about::Needs::Update => {
                self.updater.press(&self.paths, &self.settings.update_repo)
            }
        }
    }

    fn studio_press(&mut self, b: Button) {
        let Some(ui) = self.studio.as_mut() else {
            self.phase = Phase::Shelf;
            return;
        };
        let service = (self.settings.label_service, self.settings.art_host.as_str());
        if !ui.press(b, &self.paths, service, self.wifi, &mut self.gfx) {
            return;
        }
        // Closing: keep what changed, in slot's files.
        let mut ui = self.studio.take().unwrap();
        ui.save(&self.paths);
        let cart = ui.dressed();
        let before = self.carts.iter().find(|c| c.rom == cart.rom).cloned();
        let shell_changed = before.as_ref().is_some_and(|b| b.shell != cart.shell);
        if shell_changed {
            if let Err(e) = slot_mini_store::cart_shell::write_choice(
                &self.paths.sd,
                &cart.stem,
                cart.shell.as_ref(),
            ) {
                eprintln!("slot-mini: cart_shell.txt: {e}");
            }
        }
        let changed = shell_changed || ui.relabelled;
        ui.close(&mut self.gfx);
        self.phase = Phase::Shelf;
        if changed {
            for c in self
                .carts
                .iter_mut()
                .filter(|c| c.platform == cart.platform && c.stem == cart.stem)
            {
                c.shell = cart.shell;
                c.label = cart.label.clone();
            }
            self.restock();
        }
    }

    fn insert(&mut self, fresh: bool) {
        self.a_held = None;
        let Some((_, cart)) = self.current() else {
            return;
        };
        if self.paths.is_pc() {
            // The PC runs RetroArch itself: all it needs is the core.
            let core = crate::cores::chosen(&self.paths, cart);
            if !crate::cores::installed(&self.paths, core.libretro()) {
                self.notice = Some(match self.paths.pc_cores() {
                    Some(_) => format!("{} is not installed", core.text()),
                    None => "RetroArch was not found".into(),
                });
                self.shelf_named = Some(self.now);
                return;
            }
        } else if let Err(e) =
            // Refuse before the cart goes in if Onion could not run it.
            crate::launch::record(&self.paths, cart)
                .and_then(|r| crate::launch::command(&r))
        {
            eprintln!("slot-mini: {e}");
            self.notice = Some(match e {
                crate::launch::LaunchError::UnsafePath(_) => "Rename this file to launch it".into(),
                _ => "This game cannot be launched".into(),
            });
            self.shelf_named = Some(self.now);
            return;
        }
        let stem = cart.stem.clone();
        let game = slot_mini_sync::GameId::new(cart.platform, &cart.stem);
        if let Some(s) = self.shelf_mut() {
            s.release_hold();
        }
        // The PC may hold a newer save: fetch it while the cart goes in.
        if !self.paths.is_pc() && self.auto_sync() {
            self.sync.launching(game);
        }
        // From the grid the cart first flies to where the shelf holds it.
        let lift = match self.grid_on() {
            true => {
                self.grid.release_hold();
                self.grid_settle = None;
                GRID_LIFT_MS
            }
            false => 0,
        };
        // The sound comes later, as the cart seats (see `tick`).
        self.insert_sounded = false;
        self.phase = Phase::Inserting {
            at: self.now + lift,
            stem,
            fresh,
        };
    }

    /// Advance to `now` (milliseconds since start).
    pub fn tick(&mut self, now: Millis) {
        let dt = (now.saturating_sub(self.now)) as f32 / 1000.0;
        self.now = now;
        if let Some(at) = self.a_held {
            if self.phase == Phase::Shelf && now.saturating_sub(at) >= PLAY_HOLD_MS {
                self.insert(true);
            }
        }
        if let Some(s) = self.shelf_mut() {
            s.tick(now);
            s.update(dt.min(0.1));
        }
        if self.grid_on() {
            if let Some((_, shelf)) = self.shelves.get_mut(self.at) {
                if self.phase == Phase::Shelf {
                    self.grid.tick(shelf, now);
                }
                self.grid.update(shelf, dt.min(0.1));
            }
            if self
                .grid_settle
                .is_some_and(|at| now.saturating_sub(at) >= GRID_LIFT_MS)
            {
                self.grid_settle = None;
            }
        }
        self.take_shelf_grounds();
        if let Some(ui) = self.studio.as_mut() {
            ui.poll(&mut self.gfx);
            ui.tick(now, self.stage);
        }
        if self.sound_test {
            if let Some(report) = self.sound.report() {
                self.sound_test = false;
                if let Some(a) = self.about.as_mut() {
                    a.note = Some(short(&format!("Sound test: {report}"), NOTE_CHARS));
                }
            }
        }
        if let Some(scene) = self.core.as_mut() {
            scene.tick(&mut self.gfx, now);
            if scene.finished(now) {
                if let Some(scene) = self.core.take() {
                    scene.close(&mut self.gfx);
                }
            }
        }
        self.sync_fetched();
        self.sync_tick();
        // An installed update: let "Restarting" show, then start it.
        if let crate::update::Status::Installed(_) = self.updater.status() {
            let at = *self.restart_at.get_or_insert(now);
            if now.saturating_sub(at) >= RESTART_MS && self.exit.is_none() {
                self.exit = Some(Exit::Restart);
            }
        }
        // A player kept ready makes the next sound prompt. Only while
        // nothing is moving, so starting one never competes with an insert.
        if self.settings.sounds && matches!(self.phase, Phase::Shelf | Phase::About | Phase::Studio)
        {
            self.sound.prepare();
        }
        // slot: the insert's click lands as the cart seats.
        let insert_due = match &self.phase {
            Phase::Inserting { at, .. } => {
                !self.insert_sounded
                    && self.secs_since(*at) >= SEATED_AT - crate::sound::Clip::Insert.lead()
            }
            _ => false,
        };
        if insert_due {
            self.insert_sounded = true;
            self.play(crate::sound::Clip::Insert);
        }
        // The pull of this game's save may take a little longer than the
        // cart does (`sync::LAUNCH_CAP`); the launch waits no longer.
        let seated = match &self.phase {
            Phase::Inserting { at, fresh, .. } if self.secs_since(*at) >= INSERT_S => Some(*fresh),
            _ => None,
        };
        match seated {
            Some(_) if self.exit.is_none() && self.sync.launch_waits() => {}
            Some(fresh) if self.exit.is_none() => {
                // Nothing may be half written when the game starts.
                self.sync.close();
                if let Some((_, cart)) = self.current() {
                    self.exit = Some(Exit::Launch {
                        cart: cart.clone(),
                        fresh,
                    });
                }
            }
            _ => {}
        }
        match &self.phase {
            Phase::Ejecting { at, .. } if self.secs_since(*at) >= EJECT_S => {
                self.phase = Phase::Shelf;
                if self.grid_on() {
                    self.grid_settle = Some(now);
                }
            }
            _ => {}
        }
        if self
            .polled
            .is_none_or(|p| now.saturating_sub(p) >= STATUS_POLL_MS)
        {
            self.polled = Some(now);
            self.battery = self.status.battery();
            self.charging = self.status.charging();
            self.cpu = self.status.cpu();
            if let Some(a) = self.about.as_mut() {
                a.diag = self.cpu.clone();
            }
            self.wifi = self.status.wifi();
        }
        self.wifi_wait(now);
    }

    /// slot's label service, when switched on and online: fetch labels for
    /// carts without one in the background. Local files always win.
    fn sync_fetched(&mut self) {
        if !self.fetch_started && self.settings.label_service && self.wifi {
            self.fetch_started = true;
            let (tx, rx) = std::sync::mpsc::channel();
            let root = self.paths.sd.clone();
            let base = crate::art::jobs::base_url(&self.settings.art_host);
            let carts: Vec<Cart> = self
                .carts
                .iter()
                .filter(|c| c.label.is_none())
                .cloned()
                .collect();
            let spawned = std::thread::Builder::new()
                .name("slot-mini-labels".into())
                .spawn(move || {
                    if let Err(e) = crate::art::jobs::fetch_missing(&root, &base, carts, &tx) {
                        eprintln!("slot-mini: label service: {e:?}");
                    }
                });
            if spawned.is_ok() {
                self.fetched = Some(rx);
            }
        }
        let Some(rx) = &self.fetched else {
            return;
        };
        let mut landed = Vec::new();
        while let Ok(got) = rx.try_recv() {
            landed.push(got);
        }
        let any = !landed.is_empty();
        for (cart, path) in landed {
            self.label_landed(&cart, path);
        }
        self.restock_pending |= any;
        // Rebuild faces only on the shelf, so an insert, eject or the studio
        // is never interrupted.
        if self.restock_pending && self.phase == Phase::Shelf {
            self.restock_pending = false;
            self.restock();
        }
    }

    fn label_landed(&mut self, cart: &Cart, path: std::path::PathBuf) {
        for c in self.carts.iter_mut().filter(|c| c.rom == cart.rom) {
            c.label = Some(path.clone());
        }
    }

    /// Let go of a player kept ready (before exiting).
    pub fn close_sound(&mut self) {
        self.sound.close();
    }

    fn play(&mut self, clip: crate::sound::Clip) {
        if self.settings.sounds || self.sound_given {
            self.sound.play(clip);
        }
    }

    fn secs_since(&self, at: Millis) -> f32 {
        self.now.saturating_sub(at) as f32 / 1000.0
    }

    /// slot's `seat()`: how far the cart is into the slot.
    fn seat(&self) -> f32 {
        match &self.phase {
            Phase::Shelf => 0.0,
            Phase::Inserting { at, .. } => (self.secs_since(*at) / SEATED_AT).clamp(0.0, 1.0),
            Phase::Ejecting { at, .. } => 1.0 - (self.secs_since(*at) / EJECT_S).clamp(0.0, 1.0),
            Phase::Studio | Phase::About => 0.0,
        }
    }

    pub fn now(&self) -> Millis {
        self.now
    }

    /// How many carts in view are still drawn as their label colour.
    pub fn placeholders_on_screen(&self) -> usize {
        self.shelf()
            .map(|s| {
                match self.grid_on() {
                    true => self.grid.on_screen(s, self.stage),
                    false => s.on_screen(),
                }
                .into_iter()
                .filter(|&i| s.face(i).is_none())
                .count()
            })
            .unwrap_or(0)
    }

    // ---- faces ---------------------------------------------------------

    /// Ask for the faces near the selection, upload the finished ones, and
    /// drop the ones far away.
    fn sync_faces(&mut self) {
        let Some((_, shelf)) = self.shelves.get(self.at) else {
            return;
        };
        let grid = self.grid_on();
        let (on_screen, near) = match grid {
            true => (
                self.grid.on_screen(shelf, self.stage),
                self.grid.near(shelf, self.stage),
            ),
            false => (shelf.on_screen(), shelf.around(NEAR)),
        };
        // The Miyoo's grid keeps one face whole, the selected cart's (it
        // lifts, flies and goes into the slot); the rest hold only their
        // cell-sized copy, a seventh of the memory. A cart newly selected
        // is built again, as a step along the shelf builds one.
        let lean = grid && !self.paths.is_pc();
        let selected = shelf.index;
        let wants: Vec<FaceWant> = near
            .into_iter()
            .filter(|&i| match shelf.face(i) {
                None => true,
                Some(tex) => lean && i == selected && !self.gfx.is_pinned(tex),
            })
            .map(|i| FaceWant {
                shelf: self.at,
                index: i,
                // A frame does not wait for the whole face of a cart that
                // has its small one: it starts its lift at that size, and
                // the whole one is there before it has grown. (Tests wait
                // for everything, so their pictures do not depend on it.)
                on_screen: on_screen.contains(&i)
                    && (shelf.face(i).is_none() || self.face_wait.is_none()),
                grid,
            })
            .collect();
        let shelves = &self.shelves;
        let ready = self.faces.sync(
            wants,
            |s, i| shelves.get(s).and_then(|(_, sh)| sh.carts.get(i)),
            self.face_wait,
        );
        for r in ready {
            let whole = !lean || (r.shelf == self.at && r.index == selected);
            let mut put = |f: crate::faces::Prepared| match whole {
                true => {
                    let t = self.gfx.upload(f.full);
                    self.gfx.pin_scaled(t, f.side);
                    t
                }
                false => self.gfx.upload(f.side),
            };
            let tex = put(r.face);
            let interior = r.interior.map(&mut put);
            let Some((_, shelf)) = self.shelves.get_mut(r.shelf) else {
                self.gfx.free(tex);
                continue;
            };
            if let Some(old) = shelf.set_face(r.index, tex) {
                self.gfx.free(old);
            }
            if let Some(t) = interior {
                if let Some(old) = shelf.set_interior(r.index, t) {
                    self.gfx.free(old);
                }
            }
        }
        if let (true, Some((_, shelf))) = (lean, self.shelves.get(self.at)) {
            // The cart the selection left goes back to its small copy.
            for i in (0..shelf.carts.len()).filter(|&i| i != selected) {
                for tex in [shelf.face(i), shelf.interior(i)].into_iter().flatten() {
                    self.gfx.keep_pinned(tex);
                }
            }
        }
        // Keep memory flat: faces only near the selection on this shelf.
        for (s, (_, shelf)) in self.shelves.iter_mut().enumerate() {
            let near = match (s == self.at, grid) {
                (false, _) => Vec::new(),
                (true, true) => self.grid.near(shelf, self.stage),
                (true, false) => shelf.around(NEAR + 1),
            };
            for i in 0..shelf.carts.len() {
                if near.contains(&i) {
                    continue;
                }
                if let Some(t) = shelf.take_face(i) {
                    self.gfx.free(t);
                }
                if let Some(t) = shelf.take_interior(i) {
                    self.gfx.free(t);
                }
            }
        }
    }

    /// Re-print text faces whose words changed.
    fn sync_text(&mut self) {
        #[cfg(feature = "pc")]
        self.print_welcome();
        let title = match &self.notice {
            Some(n) => n.clone(),
            None => self
                .shelves
                .get(self.at)
                .map(|(k, _)| k.title().to_string())
                .unwrap_or_default(),
        };
        reprint(&mut self.gfx, &mut self.title, &title, |t| {
            title_line_face(t)
        });
        let clock = clock_text(self.status.clock(), self.settings.clock_24h);
        let ink = self.theme.footer_ink;
        reprint(&mut self.gfx, &mut self.clock, &clock, |t| word_ink(t, ink));
        let pct = self.battery.map(|b| format!("{b}%")).unwrap_or_default();
        reprint(&mut self.gfx, &mut self.percent, &pct, |t| word_ink(t, ink));
    }

    /// slot's `slot_name_alpha`.
    fn title_alpha(&self) -> f32 {
        let Some(at) = self.shelf_named else {
            return 0.0;
        };
        let t = self.now.saturating_sub(at);
        let level = if t < SLOT_NAME_IN_MS {
            t as f32 / SLOT_NAME_IN_MS as f32
        } else if t < SLOT_NAME_IN_MS + SLOT_NAME_HOLD_MS {
            1.0
        } else {
            let out = t - SLOT_NAME_IN_MS - SLOT_NAME_HOLD_MS;
            1.0 - (out as f32 / SLOT_NAME_OUT_MS as f32).min(1.0)
        };
        ease(level)
    }

    // ---- drawing -------------------------------------------------------

    /// Bring faces and text up to date and draw the frame.
    /// Build this frame's draw list and draw it into `canvas`. Returns
    /// whether the canvas changed: a frame whose draw list and textures are
    /// the same as the last one drawn into this canvas is not drawn again,
    /// so an idle shelf costs almost nothing (and the caller need not show
    /// it).
    pub fn render(&mut self, canvas: &mut Canvas) -> bool {
        self.rendered = true;
        self.sync_faces();
        self.sync_text();
        #[cfg(feature = "pc")]
        self.sync_bar();
        let mut out = std::mem::take(&mut self.spare);
        out.clear();
        let ground = self.ground();
        match (self.studio.as_mut(), self.about.as_mut()) {
            (Some(ui), _) if self.phase == Phase::Studio => {
                ui.draw(&self.paths, self.stage, &mut self.gfx, &mut out)
            }
            (_, Some(about)) if self.phase == Phase::About => about.draw(
                self.stage,
                self.now,
                self.battery,
                ground,
                &self.settings,
                &self.updater.status(),
                &self.sync.view(),
                &mut self.gfx,
                &mut out,
            ),
            _ => self.draw(&mut out),
        }
        let target = (canvas.px.as_ptr() as usize, canvas.w, canvas.h);
        let same = out == self.draws && self.drawn == Some((target, self.gfx.generation()));
        if !same {
            canvas.clear(0);
            // The PC hands in a canvas a whole multiple of the stage when
            // its window is that large; the device's is always the stage.
            #[cfg(feature = "pc")]
            self.gfx
                .render_scaled(&out, canvas, canvas.w / (self.stage.w as u32).max(1));
            #[cfg(not(feature = "pc"))]
            self.gfx.render(&out, canvas);
            self.drawn = Some((target, self.gfx.generation()));
        }
        self.spare = std::mem::replace(&mut self.draws, out);
        if let Phase::Ejecting { at, .. } = &mut self.phase {
            if *at == NOT_STARTED {
                *at = self.now;
                self.play(crate::sound::Clip::Eject);
            }
        }
        !same
    }

    fn draw_background(&self, out: &mut Vec<Draw>) {
        draw_ground(self.stage, self.ground(), out);
        if self.theme.wallpaper_tint > 0.0 {
            out.push(Draw::Rect {
                x: 0.0,
                y: 0.0,
                w: self.stage.w,
                h: OUT_H as f32,
                colour: [0.0, 0.0, 0.0, self.theme.wallpaper_tint],
            });
        }
    }

    fn slot_faces(&self) -> Option<(TexId, TexId)> {
        Some(self.statics.slot[usize::from(self.theme.light)])
    }

    pub fn draw(&self, out: &mut Vec<Draw>) {
        let stage = self.stage;
        self.draw_background(out);
        let Some(shelf) = self.shelf() else {
            #[cfg(feature = "pc")]
            if self.paths.is_pc() {
                self.draw_welcome(out);
                slot_mini_ui::draw_empty_slot(stage, self.slot_faces(), out);
                self.draw_bar(out);
                self.draw_footer(out);
                return;
            }
            let (tex, w, h) = self.statics.empty;
            out.push(Draw::Tex {
                x: ((stage.w - w as f32) / 2.0).round(),
                y: ((slot_mini_ui::slot_name_y() - h as f32) / 2.0).round(),
                w: w as f32,
                h: h as f32,
                tex,
                alpha: 1.0,
            });
            slot_mini_ui::draw_empty_slot(stage, self.slot_faces(), out);
            self.draw_footer(out);
            return;
        };
        if self.grid_on() {
            return self.draw_grid(shelf, out);
        }
        match &self.phase {
            Phase::Shelf => {
                let scene = self.core.as_ref().filter(|s| s.shown());
                if let (Some(scene), Some(statics)) = (scene, &self.core_statics) {
                    // slot: the other carts recede and dim, the cart opens
                    // over the plugged slot, and its legends replace the
                    // footer.
                    let open = scene.open_eased(self.now);
                    let dim = 1.0 + (crate::core_scene::DIM - 1.0) * open;
                    let recede = crate::core_scene::RECEDE * open;
                    shelf.draw_row(stage, Some(&scene.stem), 0.0, recede, dim, out);
                    slot_mini_ui::draw_empty_slot(stage, self.slot_faces(), out);
                    scene.draw_plugged(stage, statics, self.theme.light, self.now, out);
                    scene.draw(stage, shelf, statics, self.now, out);
                    return;
                }
                shelf.draw(stage, 0.0, self.slot_faces(), out);
                #[cfg(feature = "pc")]
                self.draw_marks(shelf, false, out);
                #[cfg(feature = "pc")]
                self.draw_bar(out);
                draw_slot_title(stage, self.title.printed, self.title_alpha(), out);
            }
            // slot draws no footer while a cart goes in or comes out.
            Phase::Studio | Phase::About => {}
            Phase::Inserting { stem, .. } | Phase::Ejecting { stem, .. } => {
                shelf.draw_row(stage, Some(stem), 0.0, self.seat(), 1.0, out);
                return self.chrome(shelf, stem, out);
            }
        }
        self.draw_footer(out);
    }

    fn chrome(&self, shelf: &Shelf, stem: &str, out: &mut Vec<Draw>) {
        let Some((cart, face)) = shelf.find(stem) else {
            return;
        };
        let (rest, scale) = shelf.selected_at(self.stage);
        SlotChrome {
            cart,
            face,
            rest,
            scale,
            seat: self.seat(),
            alert: None,
            dim: 0.0,
            screen: 0.0,
            game: false,
            over: !matches!(self.phase, Phase::Ejecting { .. }),
            behind: shelf.behind(stem),
            slot: self.slot_faces(),
            canvas: self.stage,
        }
        .draw(out);
    }

    fn draw_footer(&self, out: &mut Vec<Draw>) {
        let battery = self.battery.map(|percent| Battery {
            percent,
            charge: match self.charging {
                true => Charge::Charging,
                false => Charge::Unknown,
            },
        });
        draw_footer(
            self.stage,
            battery,
            self.percent.printed,
            self.statics.bolt,
            self.clock.printed,
            self.theme.footer_ink,
            out,
        );
        if self.wifi {
            draw_wifi_icon(self.percent.printed, self.statics.wifi, out);
        }
        if let (Some(mark), Some(marks)) = (self.sync_mark, &self.sync_marks) {
            let mark = match mark {
                crate::sync::Icon::Synced => slot_mini_ui::SyncMark::Synced,
                crate::sync::Icon::Syncing => slot_mini_ui::SyncMark::Syncing,
                crate::sync::Icon::Unreachable => slot_mini_ui::SyncMark::Unreachable,
                crate::sync::Icon::Conflict => slot_mini_ui::SyncMark::Conflict,
            };
            let wifi_w = self.statics.wifi.filter(|_| self.wifi).map(|(_, w, _)| w);
            slot_mini_ui::draw_sync_icon(self.percent.printed, wifi_w, marks[mark.index()], out);
        }
        // The Miyoo's grid names the button that leads back to the shelf.
        if let (true, Some((tex, w, h))) = (self.grid_on(), self.view_hint) {
            let x = self.stage.w - VIEW_HINT_EDGE - self.clock.printed.w as f32 - w as f32;
            out.push(Draw::Tex {
                x: x.round(),
                y: slot_mini_ui::FOOTER_Y,
                w: w as f32,
                h: h as f32,
                tex,
                alpha: 1.0,
            });
        }
        #[cfg(feature = "pc")]
        self.draw_pc_footer(out);
    }
}

/// The footer's margin and the gap between the clock and the grid's legend.
const VIEW_HINT_EDGE: f32 = 24.0 + 16.0;

fn reprint(gfx: &mut Renderer, p: &mut Printing, text: &str, face: impl Fn(&str) -> UndoFace) {
    if p.text == text {
        return;
    }
    if let Some(t) = p.printed.face.take() {
        gfx.free(t);
    }
    p.text = text.to_string();
    p.printed = match text.is_empty() {
        true => Printed::default(),
        false => {
            let f = face(text);
            Printed::new(upload(gfx, &f), f.w)
        }
    };
}

impl Faces {
    fn new(gfx: &mut Renderer, paths: &Paths, theme: &Theme, stage: Stage, seed: u64) -> Faces {
        let heart = heart_face(HEART_SCALE, theme.heart_ink);
        let heart = Some((
            gfx.upload_rgba(heart.w, heart.h, &heart.rgba),
            heart.w,
            heart.h,
        ));
        let mut slot_pair = |back: &[u8], front: &[u8]| {
            (
                gfx.upload_rgba(slot_mini_ui::SLOT_W, slot_mini_ui::SLOT_H, back),
                gfx.upload_rgba(slot_mini_ui::SLOT_W, slot_mini_ui::SLOT_H, front),
            )
        };
        let slot = [
            slot_pair(slot_mini_ui::slot_back(), slot_mini_ui::slot_front()),
            slot_pair(
                slot_mini_ui::slot_back_light(),
                slot_mini_ui::slot_front_light(),
            ),
        ];
        // The PC's grid rests carts at its own scale.
        let grid = paths.is_pc();
        let shadows = [
            upload_pinned(gfx, cart_shadow(), grid),
            upload_pinned(gfx, gb_cart_shadow(GbShell::Notched), grid),
            upload_pinned(gfx, gb_cart_shadow(GbShell::Rounded), grid),
        ];
        let backings = [
            upload_pinned(gfx, cart_backing(None), grid),
            upload_pinned(gfx, cart_backing(Some(GbShell::Notched)), grid),
            upload_pinned(gfx, cart_backing(Some(GbShell::Rounded)), grid),
        ];
        let empty = title_line_face(EMPTY_TEXT);
        let empty = (upload(gfx, &empty), empty.w, empty.h);
        let wifi = slot_mini_ui::wifi_face(3, theme.footer_ink);
        let wifi = Some((upload(gfx, &wifi), wifi.w, wifi.h));
        // slot's charging bolt, in the footer's ink (slot: frontend.rs).
        let bolt = slot_mini_ui::icon_face(
            slot_mini_ui::Icon::Charging,
            slot_mini_ui::BOLT_PX,
            theme.footer_ink,
        );
        let bolt = Some(gfx.upload_rgba(bolt.w, bolt.h, &bolt.rgba));
        let ground = ground(paths, stage, seed).map(|s| {
            let w = s.w;
            (gfx.upload(s), w)
        });
        #[cfg(feature = "pc")]
        let view = paths
            .is_pc()
            .then(|| pc::view_faces(theme.footer_ink).map(|f| (upload(gfx, &f), f.w, f.h)));
        Faces {
            heart,
            shadows,
            backings,
            empty,
            slot,
            ground,
            wifi,
            bolt,
            #[cfg(feature = "pc")]
            view,
        }
    }

    /// The textures every shelf shares: heart, shadows and see-through backings.
    fn dress(&self, shelf: &mut Shelf, _gfx: &mut Renderer, _theme: &Theme) {
        if let Some((t, w, h)) = self.heart {
            shelf.set_heart(t, w, h);
        }
        shelf.set_shadow(self.shadows[0]);
        shelf.set_gb_shadow(GbShell::Notched, self.shadows[1]);
        shelf.set_gb_shadow(GbShell::Rounded, self.shadows[2]);
        shelf.set_backing(self.backings[0]);
        shelf.set_gb_backing(GbShell::Notched, self.backings[1]);
        shelf.set_gb_backing(GbShell::Rounded, self.backings[2]);
    }
}

/// Upload a face with a copy pre-scaled to slot's side scale, and to the
/// grid's where there is one.
fn upload_pinned(gfx: &mut Renderer, f: slot_mini_ui::CartFace, grid: bool) -> TexId {
    let full = Sprite::from_rgba(f.w, f.h, &f.rgba);
    let at = |scale: f32| {
        full.resized(
            (f.w as f32 * scale).round() as u32,
            (f.h as f32 * scale).round() as u32,
        )
    };
    let side = at(slot_mini_ui::SIDE_SCALE);
    let cell = grid.then(|| at(slot_mini_ui::GRID_SCALE));
    let t = gfx.upload(full);
    gfx.pin_scaled(t, side);
    if let Some(cell) = cell {
        gfx.pin_scaled(t, cell);
    }
    t
}

/// The wallpaper: a random PNG from `Wallpapers/` on the SD root, else
/// slot's default ground. Cropped to the screen once, here, so frames copy
/// it straight.
fn ground(paths: &Paths, stage: Stage, seed: u64) -> Option<Sprite> {
    let (w, h) = (stage.w as u32, OUT_H);
    let rgba = crate::wallpaper::pick(&paths.sd, seed)
        .and_then(|p| slot_mini_ui::wallpaper_face(&p, w, h))
        .or_else(|| {
            let full = slot_mini_ui::default_background_owned()?;
            Some(crop_centre(&full, slot_mini_gfx::OUT_W, OUT_H, w))
        })?;
    Some(Sprite::from_rgba(w, h, &rgba))
}

fn crop_centre(rgba: &[u8], sw: u32, sh: u32, w: u32) -> Vec<u8> {
    let x0 = ((sw - w) / 2) as usize;
    let mut out = Vec::with_capacity((w * sh * 4) as usize);
    for y in 0..sh as usize {
        let row = &rgba[(y * sw as usize + x0) * 4..][..(w * 4) as usize];
        out.extend_from_slice(row);
    }
    out
}
