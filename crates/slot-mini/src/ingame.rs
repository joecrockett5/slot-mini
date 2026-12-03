//! slot's in-game MENU, for games slot-mini launches.
//!
//! slot-mini leaves this helper running beside RetroArch (`slot-mini
//! --ingame`). It sets Onion's own `/tmp/disable_menu_button` flag so Onion's
//! key monitor leaves MENU alone (its MENU combinations keep working: keymon
//! tracks those separately), then:
//!
//! - tap MENU: the game freezes behind slot's in-game menu (Resume, Save
//!   State, Load State, Settings, Game Switcher, Exit Game), drawn straight
//!   onto the framebuffer page the game is showing;
//! - hold MENU: eject. RetroArch is asked to quit with SIGTERM, which writes
//!   its auto state on the way out, exactly as Onion's "exit to menu" does.
//!
//! The helper is already loaded and asleep on the button device, so the menu
//! appears within a frame or two. It exits, clearing the flag, when RetroArch
//! does. See docs/DESIGN-PARITY.md and docs/PLATFORM.md.

use std::path::{Path, PathBuf};

use slot_mini_gfx::{Button, Canvas, Draw, Event, Renderer, Sprite, Stage, TexId};
use slot_mini_ui::quick::{
    quick_pointer_face, quick_text_face, DIM_INK, GROUND_SCRIM, LEGEND_Y, MENU_INK, MENU_PAD,
    POINTER_BLEED, POINTER_GAP, QUICK_PITCH, TYPE_DROP,
};
use slot_mini_ui::{hint_face, Millis, UndoFace, FOOTER_Y};

use crate::buttons::{Bind, Binds, Extra};
use crate::paths::Paths;

/// Holding MENU this long ejects (keymon's in-game long press is 700 ms).
pub const HOLD_MS: Millis = 700;
/// Onion's flag that makes keymon ignore MENU (`keymon.c`).
pub const FLAG: &str = "disable_menu_button";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gesture {
    Tap,
    Hold,
}

/// Tells a tap of MENU from a hold, and leaves MENU alone whenever it is
/// part of a combination (Onion's and RetroArch's MENU hotkeys: MENU + R2
/// to save, MENU + L to rewind, ...): any other button down when MENU goes
/// down, or pressed before it comes up, makes it a combination, whichever
/// came first. Both gestures are decided when MENU is released, so holding
/// MENU before pressing the rest of a hotkey never ejects the game.
#[derive(Default, Debug)]
pub struct MenuButton {
    down: Option<Millis>,
    combo: bool,
    /// Other buttons down now.
    others: Vec<Button>,
}

impl MenuButton {
    pub fn feed(&mut self, ev: Event, now: Millis) -> Option<Gesture> {
        match ev {
            Event::Press(Button::Menu) => {
                self.down = Some(now);
                self.combo = !self.others.is_empty();
                None
            }
            Event::Press(b) => {
                if !self.others.contains(&b) {
                    self.others.push(b);
                }
                if self.down.is_some() {
                    self.combo = true;
                }
                None
            }
            Event::Release(Button::Menu) => {
                let gesture = match self.down.take() {
                    Some(_) if self.combo => None,
                    Some(d) if now.saturating_sub(d) >= HOLD_MS => Some(Gesture::Hold),
                    Some(_) => Some(Gesture::Tap),
                    None => None,
                };
                self.combo = false;
                gesture
            }
            Event::Release(b) => {
                self.others.retain(|o| *o != b);
                None
            }
            Event::Quit => None,
        }
    }

    /// Which other buttons are down, from the device itself where it can
    /// say (so a release that went missing cannot make every MENU a
    /// combination).
    pub fn set_others(&mut self, down: Vec<Button>) {
        self.others = down.into_iter().filter(|b| *b != Button::Menu).collect();
    }

    pub fn held(&self) -> bool {
        self.down.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Resume,
    SaveState,
    LoadState,
    Settings,
    GameSwitcher,
    ExitGame,
}

impl Row {
    pub const ALL: [Row; 6] = [
        Row::Resume,
        Row::SaveState,
        Row::LoadState,
        Row::Settings,
        Row::GameSwitcher,
        Row::ExitGame,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Row::Resume => "Resume",
            Row::SaveState => "Save State",
            Row::LoadState => "Load State",
            Row::Settings => "Settings",
            Row::GameSwitcher => "Game Switcher",
            Row::ExitGame => "Exit Game",
        }
    }
}

/// What the player chose.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Resume,
    Save,
    Load,
    /// RetroArch's own menu.
    Settings,
    /// Onion's Game Switcher.
    Switcher,
    Exit,
}

#[derive(Default, Debug)]
pub struct Menu {
    pub row: usize,
}

impl Menu {
    pub fn press(&mut self, b: Button) -> Option<Action> {
        let n = Row::ALL.len();
        match b {
            Button::Up => self.row = (self.row + n - 1) % n,
            Button::Down => self.row = (self.row + 1) % n,
            Button::B | Button::Menu => return Some(Action::Resume),
            Button::A => {
                return Some(match Row::ALL[self.row] {
                    Row::Resume => Action::Resume,
                    Row::SaveState => Action::Save,
                    Row::LoadState => Action::Load,
                    Row::Settings => Action::Settings,
                    Row::GameSwitcher => Action::Switcher,
                    Row::ExitGame => Action::Exit,
                })
            }
            _ => {}
        }
        None
    }
}

/// The running game.
pub trait Game {
    fn running(&mut self) -> bool;
    /// Freeze the game (and its picture) for the menu.
    fn pause(&mut self);
    /// Undo `pause`.
    fn resume(&mut self);
    /// A RetroArch network command (`SAVE_STATE`, `LOAD_STATE`, `MENU_TOGGLE`).
    fn send(&mut self, command: &str);
    /// Ask RetroArch to quit; it writes its auto state first.
    fn quit(&mut self);
    /// Unfreeze it but leave it paused, for another program to resume
    /// (Onion's overlay Game Switcher). `pause` is not undone later.
    fn release(&mut self);
}

/// Onion's Game Switcher run over the paused game (`gameSwitcher
/// --overlay`, Onion's development build), as keymon runs it for its own
/// in-game MENU (`action_RA_gameSwitcher`). It resumes or quits the game
/// itself.
pub trait Switcher {
    /// Whether this Onion has one.
    fn available(&self) -> bool;
    /// Start it over the game. False if it could not start.
    fn open(&mut self) -> bool;
    /// Whether it is still up.
    fn up(&mut self) -> bool;
}

/// Stable Onion: no overlay Game Switcher.
pub struct NoSwitcher;

impl Switcher for NoSwitcher {
    fn available(&self) -> bool {
        false
    }
    fn open(&mut self) -> bool {
        false
    }
    fn up(&mut self) -> bool {
        false
    }
}

/// `.tmp_update/bin/gameSwitcher --overlay`, started the way keymon does:
/// `set_gameSwitcher()` first, Onion's runtime environment, and
/// `/tmp/state_changed` touched when it is done.
pub struct OnionSwitcher {
    sysdir: PathBuf,
    sd: PathBuf,
    tmp: PathBuf,
    child: Option<std::process::Child>,
}

impl OnionSwitcher {
    pub fn new(paths: &Paths) -> OnionSwitcher {
        OnionSwitcher {
            sysdir: paths.sysdir(),
            sd: paths.sd.clone(),
            tmp: paths.tmp.clone(),
            child: None,
        }
    }
}

impl Switcher for OnionSwitcher {
    fn available(&self) -> bool {
        true
    }

    fn open(&mut self) -> bool {
        let _ = std::fs::write(self.sysdir.join(".runGameSwitcher"), b"");
        let path = format!(
            "{}:{}",
            self.sysdir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let spawned = std::process::Command::new(self.sysdir.join("bin/gameSwitcher"))
            .arg("--overlay")
            .current_dir(&self.sysdir)
            .env(
                "LD_LIBRARY_PATH",
                crate::sound::onion_library_path(&self.sd),
            )
            .env("PATH", path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .spawn();
        match spawned {
            Ok(c) => {
                self.child = Some(c);
                true
            }
            Err(e) => {
                eprintln!("slot-mini: in-game: Game Switcher: {e}");
                let _ = std::fs::remove_file(self.sysdir.join(".runGameSwitcher"));
                false
            }
        }
    }

    fn up(&mut self) -> bool {
        let Some(c) = self.child.as_mut() else {
            return false;
        };
        if matches!(c.try_wait(), Ok(None)) {
            return true;
        }
        self.child = None;
        let _ = std::fs::write(self.tmp.join("state_changed"), b"");
        false
    }
}

/// Where the menu is drawn.
pub trait Screen {
    /// How many screen-sized pages the framebuffer memory holds, read fresh
    /// (RetroArch may use more than two and set them up after we start).
    fn pages(&mut self) -> u32;
    /// The framebuffer page on screen now.
    fn displayed(&mut self) -> u32;
    fn capture(&mut self, page: u32) -> Canvas;
    fn draw_on(&mut self, page: u32, frame: &Canvas);
}

#[cfg(target_os = "linux")]
impl Screen for slot_mini_gfx::fbdev::Fbdev {
    fn pages(&mut self) -> u32 {
        self.refresh();
        self.mapped_pages()
    }
    fn displayed(&mut self) -> u32 {
        self.displayed_page()
    }
    fn capture(&mut self, page: u32) -> Canvas {
        slot_mini_gfx::fbdev::Fbdev::capture(self, page)
    }
    fn draw_on(&mut self, page: u32, frame: &Canvas) {
        slot_mini_gfx::fbdev::Fbdev::draw_on(self, page, frame)
    }
}

type Face = (TexId, u32, u32);

/// The menu's text, rasterised once when the helper starts so opening the
/// menu costs one frame.
pub struct Faces {
    gfx: Renderer,
    rows: Vec<[Face; 2]>,
    pointer: Face,
    legends: [Face; 2],
    ground: Option<TexId>,
}

fn up(gfx: &mut Renderer, f: UndoFace) -> Face {
    (gfx.upload_rgba(f.w, f.h, &f.rgba), f.w, f.h)
}

impl Faces {
    pub fn new() -> Faces {
        let mut gfx = Renderer::new();
        let rows = Row::ALL
            .iter()
            .map(|r| {
                [
                    up(&mut gfx, quick_text_face(r.label(), DIM_INK)),
                    up(&mut gfx, quick_text_face(r.label(), MENU_INK)),
                ]
            })
            .collect();
        let pointer = up(&mut gfx, quick_pointer_face());
        let legends = [
            up(&mut gfx, hint_face("B", "BACK")),
            up(&mut gfx, hint_face("A", "SELECT")),
        ];
        Faces {
            gfx,
            rows,
            pointer,
            legends,
            ground: None,
        }
    }

    /// The paused game under slot's menu scrim, the rows centred as slot's
    /// in-game page draws them, the pointer beside the selected row.
    pub fn compose(&mut self, game: &Canvas, menu: &Menu) -> Canvas {
        let stage = Stage::MINI;
        let ground = Sprite {
            w: game.w,
            h: game.h,
            px: game.px.clone(),
        };
        let ground = match self.ground {
            Some(t) => {
                self.gfx.replace(t, ground);
                t
            }
            None => {
                let t = self.gfx.upload(ground);
                self.ground = Some(t);
                t
            }
        };
        let mut out = vec![
            Draw::Tex {
                x: 0.0,
                y: 0.0,
                w: stage.w,
                h: 480.0,
                tex: ground,
                alpha: 1.0,
            },
            Draw::Rect {
                x: 0.0,
                y: 0.0,
                w: stage.w,
                h: 480.0,
                colour: [0.0, 0.0, 0.0, GROUND_SCRIM],
            },
        ];
        let pad = MENU_PAD as f32;
        let main_w = self.rows.iter().map(|r| r[1].1).max().unwrap_or(0);
        let x = stage.centred(main_w as f32);
        let top = (LEGEND_Y - QUICK_PITCH * Row::ALL.len() as f32) / 2.0;
        let face = |(tex, w, h): Face, x: f32, y: f32| Draw::Tex {
            x: x.round(),
            y: y.round(),
            w: w as f32,
            h: h as f32,
            tex,
            alpha: 1.0,
        };
        for (i, faces) in self.rows.iter().enumerate() {
            let lit = i == menu.row;
            let y = top + QUICK_PITCH * i as f32 + TYPE_DROP;
            out.push(face(faces[lit as usize], x, y));
            if lit {
                let (_, pw, _) = self.pointer;
                out.push(face(
                    self.pointer,
                    x + pad - POINTER_GAP - pw as f32,
                    y - POINTER_BLEED as f32,
                ));
            }
        }
        let [back, select] = self.legends;
        out.push(face(back, 24.0, FOOTER_Y));
        out.push(face(select, stage.w - 24.0 - select.1 as f32, FOOTER_Y));
        let mut canvas = Canvas::new(game.w, game.h);
        self.gfx.render(&out, &mut canvas);
        canvas
    }
}

impl Default for Faces {
    fn default() -> Self {
        Faces::new()
    }
}

/// The menu on screen: what every page held before, which one the game was
/// showing, and a choice waiting for its button to be let go.
struct Open {
    menu: Menu,
    shown: usize,
    saved: Vec<Canvas>,
    held: Vec<Button>,
    chosen: Option<Action>,
}

/// A screen for a helper that has no menu to draw.
pub struct NoScreen;

impl Screen for NoScreen {
    fn pages(&mut self) -> u32 {
        0
    }
    fn displayed(&mut self) -> u32 {
        0
    }
    fn capture(&mut self, _page: u32) -> Canvas {
        Canvas::new(1, 1)
    }
    fn draw_on(&mut self, _page: u32, _frame: &Canvas) {}
}

impl Screen for Box<dyn Screen> {
    fn pages(&mut self) -> u32 {
        (**self).pages()
    }
    fn displayed(&mut self) -> u32 {
        (**self).displayed()
    }
    fn capture(&mut self, page: u32) -> Canvas {
        (**self).capture(page)
    }
    fn draw_on(&mut self, page: u32, frame: &Canvas) {
        (**self).draw_on(page, frame)
    }
}

/// RetroArch's fast forward toggle. It acts on the command arriving, once
/// per frame, so two sent closer together than this could count as one
/// and leave the game at the wrong speed.
pub const SPEED_GAP_MS: Millis = 100;

/// The helper's state: MENU gestures, the menu, and what they do to the game.
pub struct Overlay<G: Game, S: Screen> {
    pub game: G,
    pub screen: S,
    faces: Faces,
    button: MenuButton,
    open: Option<Open>,
    sysdir: PathBuf,
    /// Set once the game has been asked to quit.
    pub quitting: bool,
    switcher: Box<dyn Switcher>,
    /// Onion's overlay Game Switcher has the game; MENU is left alone until
    /// it is done.
    handed_over: bool,
    /// slot's MENU (tap: menu, hold: eject). Off leaves MENU to Onion.
    menu: bool,
    /// What X, Y, L2 and R2 do (`buttons.rs`).
    binds: Binds,
    /// Buttons whose hold has sped the game up: letting go slows it again.
    engaged: [bool; 4],
    /// Fast forward toggles waiting for [`SPEED_GAP_MS`] to pass.
    speed_queue: u32,
    speed_sent: Option<Millis>,
}

impl<G: Game, S: Screen> Overlay<G, S> {
    pub fn new(game: G, screen: S, sysdir: PathBuf) -> Self {
        Overlay {
            game,
            screen,
            faces: Faces::new(),
            button: MenuButton::default(),
            open: None,
            sysdir,
            quitting: false,
            switcher: Box::new(NoSwitcher),
            handed_over: false,
            menu: true,
            binds: Binds::default(),
            engaged: [false; 4],
            speed_queue: 0,
            speed_sent: None,
        }
    }

    /// Act on X, Y, L2 and R2 as the player set them.
    pub fn with_buttons(mut self, binds: Binds) -> Self {
        self.binds = binds;
        self
    }

    /// Leave MENU to Onion: only the buttons are acted on.
    pub fn without_menu(mut self) -> Self {
        self.menu = false;
        self
    }

    /// Use Onion's overlay Game Switcher for the Game Switcher row.
    pub fn with_switcher(mut self, switcher: Box<dyn Switcher>) -> Self {
        self.switcher = switcher;
        self
    }

    /// Whether Onion's overlay Game Switcher has the game.
    pub fn handed_over(&mut self) -> bool {
        if self.handed_over && !self.switcher.up() {
            self.handed_over = false;
        }
        self.handed_over
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether to wake soon. Gestures are decided on release; only a
    /// speed change held back for [`SPEED_GAP_MS`] waits on the clock.
    pub fn wants_tick(&self) -> bool {
        self.speed_queue > 0
    }

    /// See `MenuButton::set_others`.
    pub fn set_other_buttons(&mut self, down: Vec<Button>) {
        self.button.set_others(down);
    }

    /// While the menu is up the buttons are the menu's alone (the helper
    /// grabs the input device), so nothing pressed in it reaches the game.
    pub fn wants_grab(&self) -> bool {
        self.open.is_some()
    }

    pub fn handle(&mut self, ev: Event, now: Millis) {
        // A held speed up ends when its button is let go, whatever else
        // has happened since.
        if let Event::Release(b) = ev {
            if let Some(e) = Extra::of(b) {
                if std::mem::take(&mut self.engaged[e as usize]) {
                    self.toggle_speed(now);
                }
            }
        }
        if self.quitting || self.handed_over() {
            return;
        }
        if let Some(open) = self.open.as_mut() {
            match ev {
                Event::Press(b) => {
                    open.held.push(b);
                    if open.chosen.is_none() {
                        // POWER cannot reach Onion while the buttons are
                        // grabbed: give the game back and let it through.
                        let action = match b {
                            Button::Power => Some(Action::Resume),
                            _ => open.menu.press(b),
                        };
                        match action {
                            Some(a) => open.chosen = Some(a),
                            None => self.redraw(),
                        }
                    }
                }
                Event::Release(b) => {
                    open.held.retain(|h| *h != b);
                    // Act once everything is let go, so the release of the
                    // button that chose never lands in the game either.
                    if open.held.is_empty() {
                        if let Some(a) = open.chosen {
                            self.close(a);
                        }
                    }
                }
                Event::Quit => {}
            }
            return;
        }
        if let Event::Press(b) = ev {
            // With MENU down the button is one of Onion's or RetroArch's
            // hotkeys (MENU + R2 saves a state): theirs, not ours.
            if let (Some(e), false) = (Extra::of(b), self.button.held()) {
                self.act(e, now);
            }
        }
        match self.button.feed(ev, now) {
            Some(Gesture::Tap) if self.menu => self.open_menu(),
            Some(Gesture::Hold) if self.menu => {
                // slot: hold MENU to eject.
                self.quitting = true;
                self.game.quit();
            }
            _ => {}
        }
    }

    /// Send a speed change that was waiting, once it is due.
    pub fn tick(&mut self, now: Millis) {
        if self.speed_queue > 0 && self.speed_due(now) {
            self.speed_queue -= 1;
            self.speed_sent = Some(now);
            self.game.send("FAST_FORWARD");
        }
    }

    /// What a press of one of the four buttons does.
    fn act(&mut self, e: Extra, now: Millis) {
        match self.binds.get(e) {
            Bind::Game => {}
            Bind::SaveState => self.game.send("SAVE_STATE"),
            Bind::LoadState => self.game.send("LOAD_STATE"),
            Bind::SpeedToggle => self.toggle_speed(now),
            // RetroArch's own hold cannot be held by a command (a command
            // lasts one frame), so a hold is a toggle now and another when
            // the button is let go.
            Bind::SpeedHold if !self.engaged[e as usize] => {
                self.engaged[e as usize] = true;
                self.toggle_speed(now);
            }
            Bind::SpeedHold => {}
        }
    }

    fn speed_due(&self, now: Millis) -> bool {
        self.speed_sent
            .is_none_or(|sent| now.saturating_sub(sent) >= SPEED_GAP_MS)
    }

    fn toggle_speed(&mut self, now: Millis) {
        if self.speed_queue == 0 && self.speed_due(now) {
            self.speed_sent = Some(now);
            self.game.send("FAST_FORWARD");
        } else {
            self.speed_queue += 1;
        }
    }

    fn open_menu(&mut self) {
        self.game.pause();
        let pages = self.screen.pages().max(1);
        let shown = (self.screen.displayed().min(pages - 1)) as usize;
        let saved = (0..pages).map(|p| self.screen.capture(p)).collect();
        self.open = Some(Open {
            menu: Menu::default(),
            shown,
            saved,
            held: Vec::new(),
            chosen: None,
        });
        self.redraw();
    }

    /// Draw the menu on every page, not only the one reported as shown: the
    /// game may page-flip through more buffers than the driver's offset
    /// suggests, and the menu must be on whichever one is on screen.
    fn redraw(&mut self) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let frame = self.faces.compose(&open.saved[open.shown], &open.menu);
        for page in 0..open.saved.len() {
            self.screen.draw_on(page as u32, &frame);
        }
    }

    /// Draw the open menu again: the device may have slept under it.
    pub fn refresh(&mut self) {
        self.redraw();
    }

    /// Put the game's own picture back and do what was chosen.
    fn close(&mut self, action: Action) {
        let Some(open) = self.open.take() else {
            return;
        };
        for (page, saved) in open.saved.iter().enumerate() {
            self.screen.draw_on(page as u32, saved);
        }
        match action {
            Action::Resume => self.game.resume(),
            Action::Save => {
                self.game.resume();
                self.game.send("SAVE_STATE");
            }
            Action::Load => {
                self.game.resume();
                self.game.send("LOAD_STATE");
            }
            Action::Settings => {
                self.game.resume();
                self.game.send("MENU_TOGGLE");
            }
            Action::Switcher => {
                // Onion's development build: its Game Switcher over the
                // paused game, which it resumes or quits itself. The game's
                // own picture is back on screen for it to show.
                if self.switcher.available() {
                    self.game.release();
                    if self.switcher.open() {
                        self.handed_over = true;
                        return;
                    }
                }
                // Onion 4.3's Game Switcher action: set the flag the runtime
                // loop checks after the game, and quit the game.
                let _ = std::fs::write(self.sysdir.join(".runGameSwitcher"), b"");
                self.quitting = true;
                self.game.quit();
            }
            Action::Exit => {
                self.quitting = true;
                self.game.quit();
            }
        }
    }
}

// ---- the flag and the helper process ------------------------------------

fn flag_path(paths: &Paths) -> PathBuf {
    paths.tmp.join(FLAG)
}

/// Where the helper beside a game says which process it is.
const HELPER_PID: &str = "slot-mini-ingame.pid";

/// Where the helper says it is pushing a save after a game.
const PUSH_PID: &str = "slot-mini-push.pid";

/// What the helper beside a game is there for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Helper {
    /// slot's in-game MENU.
    pub menu: bool,
    /// Push this game's save to the paired PC once the game has ended
    /// (app mode: nothing else runs then).
    pub push: Option<(slot_mini_store::Platform, String)>,
    /// What X, Y, L2 and R2 do in this game (`buttons::apply` has made
    /// RetroArch ready for them).
    pub buttons: Binds,
}

impl Helper {
    pub fn wanted(&self) -> bool {
        self.menu || self.push.is_some() || self.buttons.any()
    }

    /// `GBA/Golden Sun`, as `--push` carries it.
    pub fn parse_push(arg: &str) -> Option<(slot_mini_store::Platform, String)> {
        let (dir, stem) = arg.split_once('/')?;
        let platform = slot_mini_store::Platform::ALL
            .into_iter()
            .find(|p| p.dir_name() == dir)?;
        (!stem.is_empty()).then(|| (platform, stem.to_string()))
    }
}

fn read_pid(p: &Path) -> Option<i32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

fn alive(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// Called when slot-mini starts: no game is running, so a helper left from
/// the last one (or its flag) must go, or MENU would stay dead in Onion.
pub fn clear_leftovers(paths: &Paths) {
    crate::doze::clear_leftover(&paths.tmp);
    let flag = flag_path(paths);
    if let Some(pid) = read_pid(&flag) {
        if pid != std::process::id() as i32 && alive(pid) && is_helper(pid) {
            // SAFETY: signalling a process we started.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        let _ = std::fs::remove_file(&flag);
    }
    // A helper that holds no flag (the in-game menu is off, or the game
    // never started) goes too, and is waited for: it takes the buttons'
    // changes to RetroArch back as it leaves, and must not do that to the
    // next game's.
    let helper = paths.tmp.join(HELPER_PID);
    if let Some(pid) = read_pid(&helper) {
        if pid != std::process::id() as i32 && alive(pid) && is_helper(pid) {
            // SAFETY: signalling a process we started.
            unsafe { libc::kill(pid, libc::SIGTERM) };
            for _ in 0..50 {
                if !alive(pid) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let _ = std::fs::remove_file(&helper);
    }
    // Whatever the buttons changed in RetroArch for the last game, if its
    // helper did not get to take it back (a power cut).
    crate::buttons::undo(paths);
    // A push still on its way gives way to slot-mini's own sync: it stops
    // at its next safe point, and is waited for a moment so that two
    // syncs do not write the card's records at once.
    let push = paths.tmp.join(PUSH_PID);
    if let Some(pid) = read_pid(&push) {
        if pid != std::process::id() as i32 && alive(pid) && is_helper(pid) {
            // SAFETY: signalling a process we started.
            unsafe { libc::kill(pid, libc::SIGTERM) };
            for _ in 0..50 {
                if !alive(pid) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let _ = std::fs::remove_file(&push);
    }
}

fn is_helper(pid: i32) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|c| c.split(|b| *b == 0).any(|a| a == b"--ingame"))
        .unwrap_or(false)
}

/// Start the helper beside the game about to run: a separate session, so
/// it outlives slot-mini and the boot shim.
pub fn spawn(paths: &Paths, helper: &Helper) {
    use std::os::unix::process::CommandExt;
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["--ingame", "--sd"])
        .arg(&paths.sd)
        .arg("--tmp")
        .arg(&paths.tmp);
    if !helper.menu {
        cmd.arg("--no-menu");
    }
    if let Some((platform, stem)) = &helper.push {
        cmd.arg("--push")
            .arg(format!("{}/{stem}", platform.dir_name()));
    }
    if helper.buttons.any() {
        cmd.arg("--buttons").arg(helper.buttons.spec());
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // SAFETY: setsid in the child before exec only detaches it.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if let Err(e) = cmd.spawn() {
        eprintln!("slot-mini: in-game menu: {e}");
    }
}

/// The game RetroArch, paused with its network commands and frozen with
/// SIGSTOP so it cannot draw over the menu.
#[cfg(target_os = "linux")]
pub struct RetroArch {
    pub pid: i32,
    sock: Option<std::net::UdpSocket>,
    toggled: bool,
    stopped: bool,
}

#[cfg(target_os = "linux")]
static FROZEN: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

#[cfg(target_os = "linux")]
impl RetroArch {
    /// RetroArch's process, as Onion's keymon finds it (`retroarch` or `ra32`).
    pub fn find() -> Option<i32> {
        let me = std::process::id() as i32;
        std::fs::read_dir("/proc").ok()?.flatten().find_map(|e| {
            let pid: i32 = e.file_name().to_str()?.parse().ok()?;
            let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
            let comm = comm.trim();
            (pid != me && (comm == "retroarch" || comm == "ra32")).then_some(pid)
        })
    }

    pub fn attach(pid: i32) -> RetroArch {
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").ok();
        if let Some(s) = &sock {
            let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(120)));
        }
        RetroArch {
            pid,
            sock,
            toggled: false,
            stopped: false,
        }
    }

    fn command(&self, cmd: &str) {
        if let Some(s) = &self.sock {
            let _ = s.send_to(cmd.as_bytes(), "127.0.0.1:55355");
        }
    }

    /// `GET_STATUS` answers `GET_STATUS PLAYING ...` or `GET_STATUS PAUSED ...`.
    fn status(&self) -> Option<String> {
        let s = self.sock.as_ref()?;
        let mut buf = [0u8; 512];
        while s.recv(&mut buf).is_ok() {} // drop stale replies
        let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(120)));
        s.send_to(b"GET_STATUS", "127.0.0.1:55355").ok()?;
        let n = s.recv(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf[..n]).into_owned())
    }

    fn signal(&self, sig: i32) {
        // SAFETY: signalling RetroArch, which we found by name.
        unsafe { libc::kill(self.pid, sig) };
    }
}

#[cfg(target_os = "linux")]
impl Game for RetroArch {
    fn running(&mut self) -> bool {
        match std::fs::read_to_string(format!("/proc/{}/stat", self.pid)) {
            Ok(stat) => stat.split_whitespace().nth(2).is_none_or(|s| s != "Z"),
            Err(_) => false,
        }
    }

    fn pause(&mut self) {
        // Pause properly first (RetroArch stops its audio), then freeze it so
        // it cannot redraw over the menu, as Onion does for its screenshots.
        if self.status().is_some_and(|s| s.contains("PLAYING")) {
            self.command("PAUSE_TOGGLE");
            self.toggled = true;
            for _ in 0..4 {
                if self.status().is_none_or(|s| s.contains("PAUSED")) {
                    break;
                }
            }
        }
        self.signal(libc::SIGSTOP);
        self.stopped = true;
        FROZEN.store(self.pid, std::sync::atomic::Ordering::SeqCst);
    }

    fn resume(&mut self) {
        if self.stopped {
            self.signal(libc::SIGCONT);
            self.stopped = false;
            FROZEN.store(0, std::sync::atomic::Ordering::SeqCst);
        }
        if self.toggled {
            self.command("PAUSE_TOGGLE");
            self.toggled = false;
        }
    }

    fn send(&mut self, command: &str) {
        self.command(command);
    }

    fn quit(&mut self) {
        if self.stopped {
            self.signal(libc::SIGCONT);
            self.stopped = false;
            FROZEN.store(0, std::sync::atomic::Ordering::SeqCst);
        }
        self.signal(libc::SIGTERM);
    }

    fn release(&mut self) {
        if self.stopped {
            self.signal(libc::SIGCONT);
            self.stopped = false;
            FROZEN.store(0, std::sync::atomic::Ordering::SeqCst);
        }
        // Still paused: whoever takes it over unpauses it.
        self.toggled = false;
    }
}

/// How long after the last button an open menu is still polled quickly.
#[cfg(target_os = "linux")]
const MENU_SETTLE_MS: Millis = 2000;

#[cfg(target_os = "linux")]
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "linux")]
extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// The helper's main loop (`slot-mini --ingame`). Returns when the game ends.
#[cfg(target_os = "linux")]
pub fn run(paths: &Paths, fb: &Path, input: &Path, helper: &Helper) {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    let flag = flag_path(paths);
    if helper.menu {
        let _ = std::fs::write(&flag, std::process::id().to_string());
    }
    let own = paths.tmp.join(HELPER_PID);
    let _ = std::fs::write(&own, std::process::id().to_string());
    let cleanup = |flag: &Path| {
        // A frozen game must never be left behind.
        let pid = FROZEN.swap(0, Ordering::SeqCst);
        if pid > 0 {
            // SAFETY: resuming the RetroArch we froze.
            unsafe { libc::kill(pid, libc::SIGCONT) };
        }
        if read_pid(flag) == Some(std::process::id() as i32) {
            let _ = std::fs::remove_file(flag);
        }
        // The game is over (or never came): RetroArch's files go back to
        // how they were.
        if helper.buttons.any() {
            crate::buttons::undo(paths);
        }
        if read_pid(&own) == Some(std::process::id() as i32) {
            let _ = std::fs::remove_file(&own);
        }
    };
    // Onion's `stay_awake`, held while the buttons are ours (doze.rs). It
    // goes when this function returns, however it returns.
    let mut awake = crate::doze::Awake::new(&paths.tmp);
    {
        let flag = flag.clone();
        let sleep_again = awake.remover();
        std::panic::set_hook(Box::new(move |info| {
            let pid = FROZEN.load(Ordering::SeqCst);
            if pid > 0 {
                // SAFETY: as above.
                unsafe { libc::kill(pid, libc::SIGCONT) };
            }
            let _ = std::fs::remove_file(&flag);
            sleep_again();
            eprintln!("slot-mini: in-game menu: {info}");
        }));
    }
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
    }
    // The runtime starts the game after slot-mini exits; wait for it.
    let started = Instant::now();
    let pid = loop {
        if let Some(pid) = RetroArch::find() {
            break Some(pid);
        }
        if STOP.load(Ordering::SeqCst) || started.elapsed() > Duration::from_secs(30) {
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let Some(pid) = pid else {
        return cleanup(&flag);
    };
    // The menu needs the screen and the buttons; X, Y, L2 and R2 only the
    // buttons.
    let screen = match helper.menu {
        true => slot_mini_gfx::fbdev::Fbdev::open_any(fb).ok(),
        false => None,
    };
    let input = match screen.is_some() || helper.buttons.any() {
        true => slot_mini_gfx::evdev::Evdev::open(input).ok(),
        false => None,
    };
    let Some(mut buttons) = input else {
        // Nothing to act on: only wait for the game to end, for the push
        // and to put RetroArch's files back.
        if read_pid(&flag) == Some(std::process::id() as i32) {
            let _ = std::fs::remove_file(&flag);
        }
        if helper.push.is_some() || helper.buttons.any() {
            let mut game = RetroArch::attach(pid);
            while !STOP.load(Ordering::SeqCst) && game.running() {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        cleanup(&flag);
        push_after(paths, helper);
        return;
    };
    let onion = crate::onion::Onion::detect(paths);
    let with_menu = screen.is_some();
    let screen: Box<dyn Screen> = match screen {
        Some(fb) => Box::new(fb),
        None => Box::new(NoScreen),
    };
    let mut overlay =
        Overlay::new(RetroArch::attach(pid), screen, paths.sysdir()).with_buttons(helper.buttons);
    if !with_menu {
        // MENU stays Onion's.
        if read_pid(&flag) == Some(std::process::id() as i32) {
            let _ = std::fs::remove_file(&flag);
        }
        overlay = overlay.without_menu();
    }
    if onion.switcher_overlay && with_menu {
        overlay = overlay.with_switcher(Box::new(OnionSwitcher::new(paths)));
    }
    let mut doze = crate::doze::Doze::new(crate::doze::sleep_after(&paths.sd.join("system.json")));
    // The menu was given up for the device to sleep: drawn again when it
    // is ours once more.
    let mut slept = false;
    let clock = Instant::now();
    while !STOP.load(Ordering::SeqCst) && overlay.game.running() {
        let now = clock.elapsed().as_millis() as Millis;
        // A menu nobody is using is looked at four times a second, as the
        // game is; one in use (or coming back) fifty times.
        let busy = overlay.is_open() && !doze.let_go() && doze.quiet_for(now) < MENU_SETTLE_MS;
        let wait = if overlay.wants_tick() || busy {
            20
        } else {
            250
        };
        let events = buttons.wait(wait);
        let power_only = events.iter().all(|e| {
            matches!(
                e,
                Event::Press(Button::Power) | Event::Release(Button::Power)
            )
        });
        let input = match (events.is_empty(), power_only) {
            (true, _) => crate::doze::Input::None,
            (false, true) => crate::doze::Input::Power,
            (false, false) => crate::doze::Input::Buttons,
        };
        // While the menu is let go for the device to sleep, the buttons
        // are Onion's: nothing is acted on here.
        let listening = doze.listening();
        if listening {
            if !events.is_empty() {
                // What is down now, from the kernel (it already includes
                // this batch); the batch is then applied on top, in order.
                if let Some(down) = buttons.down_buttons() {
                    overlay.set_other_buttons(down);
                }
            }
            for ev in events {
                overlay.handle(ev, clock.elapsed().as_millis() as Millis);
            }
        }
        let now = clock.elapsed().as_millis() as Millis;
        overlay.tick(now);
        let any_down = !listening && buttons.any_down().unwrap_or(false);
        let hold = doze.step(overlay.wants_grab(), input, any_down, now);
        // Give the buttons back before the flag goes, and set the flag
        // before taking them: keymon must never start a sleep that waits
        // on us. A grab that fails (keymon has them: the device is going
        // to sleep) is tried again next time round.
        slept |= doze.let_go();
        if hold.grab {
            awake.set(hold.awake);
            if !buttons.grabbed() && buttons.grab(true) && std::mem::take(&mut slept) {
                overlay.refresh();
            }
        } else {
            buttons.grab(false);
            awake.set(hold.awake);
        }
    }
    buttons.grab(false);
    awake.set(false);
    if overlay.is_open() {
        overlay.game.resume();
    }
    cleanup(&flag);
    push_after(paths, helper);
}

/// The game has ended: push its save to the paired PC, beside whatever
/// Onion shows next. Stopped by SIGTERM (slot-mini starting, which syncs
/// for itself) and by a power-off, at the sync's next safe point.
#[cfg(target_os = "linux")]
fn push_after(paths: &Paths, helper: &Helper) {
    use std::sync::atomic::Ordering;
    let Some((platform, stem)) = helper.push.clone() else {
        return;
    };
    // Onion's power-off is under way: about a second is left.
    let off = paths.tmp.join(".offOrder");
    if STOP.load(Ordering::SeqCst) || off.exists() {
        return;
    }
    let pid_file = paths.tmp.join(PUSH_PID);
    let _ = std::fs::write(&pid_file, std::process::id().to_string());
    let cancel = slot_mini_sync::Cancel::new();
    let worker = {
        let (paths, cancel) = (paths.clone(), cancel.clone());
        std::thread::spawn(move || {
            let game = slot_mini_sync::GameId::new(platform, &stem);
            crate::sync::after_game(&paths, game, crate::sync::AFTER_GAME_CAP, &cancel)
        })
    };
    while !worker.is_finished() {
        if STOP.load(Ordering::SeqCst) || off.exists() {
            cancel.cancel();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = worker.join();
    if read_pid(&pid_file) == Some(std::process::id() as i32) {
        let _ = std::fs::remove_file(&pid_file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_hold_and_combinations() {
        let mut b = MenuButton::default();
        let press = |b: &mut MenuButton, k, t| b.feed(Event::Press(k), t);
        let release = |b: &mut MenuButton, k, t| b.feed(Event::Release(k), t);
        assert_eq!(press(&mut b, Button::Menu, 0), None);
        assert_eq!(release(&mut b, Button::Menu, 350), Some(Gesture::Tap));

        // A hold is told on release, once.
        press(&mut b, Button::Menu, 1000);
        assert_eq!(release(&mut b, Button::Menu, 1700), Some(Gesture::Hold));

        // MENU + R2 (save state) is neither, held short or long.
        press(&mut b, Button::Menu, 3000);
        press(&mut b, Button::R2, 3050);
        release(&mut b, Button::R2, 3100);
        assert_eq!(release(&mut b, Button::Menu, 3150), None);
        press(&mut b, Button::Menu, 4000);
        press(&mut b, Button::R2, 5500);
        assert_eq!(release(&mut b, Button::Menu, 5600), None, "no eject");
        release(&mut b, Button::R2, 5700);

        // The other button first (pressed together, a little early).
        press(&mut b, Button::L1, 6000);
        press(&mut b, Button::Menu, 6010);
        release(&mut b, Button::L1, 6100);
        assert_eq!(release(&mut b, Button::Menu, 6120), None);

        // Volume keys count too.
        press(&mut b, Button::Menu, 7000);
        press(&mut b, Button::VolumeUp, 7050);
        assert_eq!(release(&mut b, Button::Menu, 7100), None);
        release(&mut b, Button::VolumeUp, 7150);

        // And afterwards a plain tap is a tap again.
        press(&mut b, Button::Menu, 8000);
        assert_eq!(release(&mut b, Button::Menu, 8100), Some(Gesture::Tap));

        // A release that went missing: the device's own key state wins.
        press(&mut b, Button::X, 9000);
        b.set_others(vec![Button::Menu]);
        press(&mut b, Button::Menu, 9100);
        assert_eq!(release(&mut b, Button::Menu, 9200), Some(Gesture::Tap));
    }

    #[test]
    fn menu_moves_and_chooses() {
        let mut m = Menu::default();
        assert_eq!(m.press(Button::Up), None);
        assert_eq!(Row::ALL[m.row], Row::ExitGame, "wraps");
        assert_eq!(m.press(Button::A), Some(Action::Exit));
        m.press(Button::Down);
        m.press(Button::Down);
        assert_eq!(m.press(Button::A), Some(Action::Save));
        assert_eq!(m.press(Button::B), Some(Action::Resume));
        assert_eq!(m.press(Button::Menu), Some(Action::Resume));
    }
}
