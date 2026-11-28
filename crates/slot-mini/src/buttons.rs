//! The Miyoo's buttons a Game Boy never had: X, Y, L2 and R2, and what
//! each does in a game slot-mini launches (MENU -> Settings -> Buttons).
//!
//! Onion's RetroArch only acts on a hotkey while MENU is held
//! (`input_enable_hotkey_btn`), so a button by itself cannot be a RetroArch
//! hotkey. slot's in-game helper does it instead: it reads the buttons and
//! sends RetroArch's network commands (`ingame.rs`). Two things have to be
//! true in RetroArch for that to work, and both are per game files written
//! just before the launch and taken back after it (docs/PLATFORM.md,
//! "Extra buttons"):
//!
//! - the cores use these buttons themselves (turbo A and B, their own fast
//!   forward), so a button slot-mini acts on is unmapped in a game remap
//!   (`input_player1_btn_x = "-1"`), the way Onion's own remaps do it;
//! - the speed of fast forward is `fastforward_ratio`, which no command
//!   can set, so it goes in a game override.
//!
//! Every key written is noted in a journal first, with what it replaced,
//! so [`undo`] puts back exactly that and leaves alone anything the player
//! changed in RetroArch meanwhile.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use slot_mini_gfx::Button;
use slot_mini_store::{atomic_write, Cart};

use crate::paths::Paths;

/// One of the four buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Extra {
    X,
    Y,
    L2,
    R2,
}

impl Extra {
    pub const ALL: [Extra; 4] = [Extra::X, Extra::Y, Extra::L2, Extra::R2];

    /// As settings.txt, the helper's argument and RetroArch's remap name it.
    pub fn key(self) -> &'static str {
        match self {
            Extra::X => "x",
            Extra::Y => "y",
            Extra::L2 => "l2",
            Extra::R2 => "r2",
        }
    }

    /// As the menu names it.
    pub fn name(self) -> &'static str {
        match self {
            Extra::X => "X",
            Extra::Y => "Y",
            Extra::L2 => "L2",
            Extra::R2 => "R2",
        }
    }

    pub fn of(b: Button) -> Option<Extra> {
        match b {
            Button::X => Some(Extra::X),
            Button::Y => Some(Extra::Y),
            Button::L2 => Some(Extra::L2),
            Button::R2 => Some(Extra::R2),
            _ => None,
        }
    }
}

/// What a button does in a game.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Bind {
    /// Left to the game (the core's own use of it); nothing is unmapped.
    #[default]
    Game,
    /// Speed up while held.
    SpeedHold,
    /// Speed up until pressed again.
    SpeedToggle,
    SaveState,
    LoadState,
}

impl Bind {
    /// In the order Left and Right turn through them.
    pub const ALL: [Bind; 5] = [
        Bind::Game,
        Bind::SpeedHold,
        Bind::SpeedToggle,
        Bind::SaveState,
        Bind::LoadState,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Bind::Game => "game",
            Bind::SpeedHold => "speed_hold",
            Bind::SpeedToggle => "speed_toggle",
            Bind::SaveState => "save_state",
            Bind::LoadState => "load_state",
        }
    }

    pub fn parse(s: &str) -> Option<Bind> {
        let s = s.trim().to_ascii_lowercase();
        Bind::ALL.into_iter().find(|b| b.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Bind::Game => "Game button",
            Bind::SpeedHold => "Speed up (hold)",
            Bind::SpeedToggle => "Speed up (toggle)",
            Bind::SaveState => "Save state",
            Bind::LoadState => "Load state",
        }
    }

    /// The menu's line under the row.
    pub fn note(self) -> &'static str {
        match self {
            Bind::Game => "Left to the game: whatever its core does with it.",
            Bind::SpeedHold => "The game runs faster while this is held.",
            Bind::SpeedToggle => "Press for speed, press again for normal.",
            Bind::SaveState => "Saves a state, as MENU, Save state does.",
            Bind::LoadState => "Loads the state last saved.",
        }
    }

    fn speeds(self) -> bool {
        matches!(self, Bind::SpeedHold | Bind::SpeedToggle)
    }

    /// The next choice, or the one before.
    pub fn turn(self, forward: bool) -> Bind {
        let n = Bind::ALL.len();
        let at = Bind::ALL.iter().position(|b| *b == self).unwrap_or(0);
        Bind::ALL[(at + if forward { 1 } else { n - 1 }) % n]
    }
}

/// What each of the four does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Binds([Bind; 4]);

impl Binds {
    pub fn get(&self, e: Extra) -> Bind {
        self.0[e as usize]
    }

    pub fn set(&mut self, e: Extra, b: Bind) {
        self.0[e as usize] = b;
    }

    /// Whether slot-mini acts on any of them.
    pub fn any(&self) -> bool {
        self.0.iter().any(|b| *b != Bind::Game)
    }

    /// `x=save_state,y=load_state,l2=speed_toggle,r2=speed_hold`, as the
    /// helper's `--buttons` carries it. Buttons left to the game are not
    /// named.
    pub fn spec(&self) -> String {
        Extra::ALL
            .into_iter()
            .filter(|e| self.get(*e) != Bind::Game)
            .map(|e| format!("{}={}", e.key(), self.get(e).key()))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Anything not understood is left to the game.
    pub fn parse_spec(spec: &str) -> Binds {
        let mut out = Binds::default();
        for part in spec.split(',') {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            let e = Extra::ALL.into_iter().find(|e| e.key() == k.trim());
            if let (Some(e), Some(b)) = (e, Bind::parse(v)) {
                out.set(e, b);
            }
        }
        out
    }
}

/// The speeds on offer, as multiples of the game's own; 0 is as fast as the
/// Miyoo manages (RetroArch's "unlimited", Onion's own setting).
pub const SPEEDS: [u8; 6] = [2, 3, 4, 6, 8, 0];

/// MENU -> Settings -> Buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Buttons {
    pub binds: Binds,
    /// One of [`SPEEDS`].
    pub speed: u8,
}

impl Default for Buttons {
    fn default() -> Self {
        let mut binds = Binds::default();
        binds.set(Extra::X, Bind::SaveState);
        binds.set(Extra::Y, Bind::LoadState);
        binds.set(Extra::L2, Bind::SpeedToggle);
        binds.set(Extra::R2, Bind::SpeedHold);
        Buttons { binds, speed: 2 }
    }
}

impl Buttons {
    /// settings.txt's key for a button.
    pub fn setting(e: Extra) -> String {
        format!("button_{}", e.key())
    }

    pub const SPEED_SETTING: &'static str = "speed_up";

    /// From settings.txt; anything missing or not understood is the default.
    pub fn read(m: &std::collections::HashMap<String, String>) -> Buttons {
        let mut out = Buttons::default();
        for e in Extra::ALL {
            if let Some(b) = m.get(&Buttons::setting(e)).and_then(|v| Bind::parse(v)) {
                out.binds.set(e, b);
            }
        }
        if let Some(s) = m.get(Buttons::SPEED_SETTING).and_then(|v| parse_speed(v)) {
            out.speed = s;
        }
        out
    }

    /// `2x` ... `8x`, `max`.
    pub fn speed_value(&self) -> String {
        match self.speed {
            0 => "max".into(),
            n => format!("{n}x"),
        }
    }

    pub fn speed_label(&self) -> String {
        match self.speed {
            0 => "Max".into(),
            n => format!("{n}x"),
        }
    }

    pub fn turn_speed(&mut self, forward: bool) {
        let n = SPEEDS.len();
        let at = SPEEDS.iter().position(|s| *s == self.speed).unwrap_or(0);
        self.speed = SPEEDS[(at + if forward { 1 } else { n - 1 }) % n];
    }

    /// RetroArch's `fastforward_ratio`.
    fn ratio(&self) -> String {
        format!("{}.000000", self.speed)
    }
}

/// Whether settings.txt already holds this key.
pub fn has_key(text: &str, key: &str) -> bool {
    slot_mini_store::ini::parse(text).contains_key(key)
}

fn parse_speed(v: &str) -> Option<u8> {
    let v = v.trim().to_ascii_lowercase();
    let n = match v.as_str() {
        "max" => 0,
        _ => v.trim_end_matches('x').parse().ok()?,
    };
    SPEEDS.contains(&n).then_some(n)
}

// ---- RetroArch's files ---------------------------------------------------

/// The name RetroArch files a core's overrides and remaps under: the
/// core's own "library name", which is not in its file name. Only cores
/// listed here get the buttons; with any other the launch is as it was
/// before 0.8.0.
pub fn library_name(core: &str) -> Option<&'static str> {
    Some(match core {
        "mgba_libretro" => "mGBA",
        "gpsp_libretro" => "gpSP",
        "gambatte_libretro" => "Gambatte",
        "vbam_libretro" => "VBA-M",
        "vba_next_libretro" => "VBA Next",
        "mednafen_gba_libretro" => "Beetle GBA",
        "tgbdual_libretro" => "TGB Dual",
        "sameboy_libretro" => "SameBoy",
        "gearboy_libretro" => "Gearboy",
        _ => return None,
    })
}

/// Where the journal is kept: on the card, so a power cut in a game still
/// gets undone when slot-mini next starts.
pub const JOURNAL: &str = "buttons-undo.txt";

/// A line of a RetroArch config: `key = "value"`.
fn entry(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    let (key, value) = (key.trim(), value.trim());
    let value = match value.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => value.split_whitespace().next().unwrap_or(""),
    };
    (!key.is_empty()).then_some((key, value))
}

fn entries(text: &str) -> BTreeMap<String, String> {
    // RetroArch keeps the first of a repeated key.
    let mut out = BTreeMap::new();
    for (k, v) in text.lines().filter_map(entry) {
        out.entry(k.to_string()).or_insert_with(|| v.to_string());
    }
    out
}

fn get(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(entry)
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.to_string())
}

/// `text` with `key` set to `value`, or without it.
fn set(text: &str, key: &str, value: Option<&str>) -> String {
    let mut out = String::with_capacity(text.len() + key.len() + 16);
    let mut done = false;
    for line in text.lines() {
        if entry(line).is_some_and(|(k, _)| k == key) {
            if let (false, Some(v)) = (done, value) {
                out.push_str(&format!("{key} = \"{v}\"\n"));
            }
            done = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if let (false, Some(v)) = (done, value) {
        out.push_str(&format!("{key} = \"{v}\"\n"));
    }
    out
}

/// A directory setting of Onion's retroarch.cfg, as a path on this card.
fn dir_setting(paths: &Paths, cfg: &str, key: &str, default: &str) -> PathBuf {
    let value = get(cfg, key).unwrap_or_default();
    let rel = value
        .strip_prefix("/mnt/SDCARD/")
        .map(|r| r.trim_end_matches('/'))
        .filter(|r| !r.is_empty() && !r.split('/').any(|p| p == ".."))
        .unwrap_or(default);
    paths.sd.join(rel)
}

/// Where RetroArch looks for overrides, and for remaps.
fn dirs(paths: &Paths) -> (PathBuf, PathBuf) {
    let cfg = std::fs::read_to_string(paths.sd.join("RetroArch/.retroarch/retroarch.cfg"))
        .unwrap_or_default();
    (
        dir_setting(
            paths,
            &cfg,
            "rgui_config_directory",
            "Saves/CurrentProfile/config",
        ),
        dir_setting(
            paths,
            &cfg,
            "input_remapping_directory",
            "Saves/CurrentProfile/config/remaps",
        ),
    )
}

/// One file's part of the journal.
#[derive(Debug, Default, PartialEq)]
struct Edit {
    path: PathBuf,
    /// The file was not there before.
    created: bool,
    /// How many of the folders above it were not there before.
    made_dirs: u8,
    /// What a file slot-mini created started from (the remap RetroArch
    /// would have loaded instead): if that is all that is left, it goes.
    base: BTreeMap<String, String>,
    /// Key, the value written, the value it replaced.
    keys: Vec<(String, String, Option<String>)>,
}

fn clean(s: &str) -> bool {
    !s.contains(['\t', '\n', '\r'])
}

fn journal_text(edits: &[Edit]) -> Option<String> {
    let mut out = String::new();
    for e in edits {
        let path = e.path.to_str().filter(|p| clean(p))?;
        out.push_str(&format!(
            "file\t{path}\t{}\t{}\n",
            e.created as u8, e.made_dirs
        ));
        for (k, v) in &e.base {
            if !clean(k) || !clean(v) {
                return None;
            }
            out.push_str(&format!("base\t{k}\t{v}\n"));
        }
        for (k, ours, prior) in &e.keys {
            if !clean(k) || !clean(ours) || !prior.as_deref().is_none_or(clean) {
                return None;
            }
            out.push_str(&format!(
                "key\t{k}\t{ours}\t{}\t{}\n",
                prior.is_some() as u8,
                prior.as_deref().unwrap_or("")
            ));
        }
    }
    Some(out)
}

fn journal_parse(text: &str) -> Vec<Edit> {
    let mut out: Vec<Edit> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match (f.first().copied(), out.last_mut()) {
            (Some("file"), _) if f.len() == 4 => out.push(Edit {
                path: PathBuf::from(f[1]),
                created: f[2] == "1",
                made_dirs: f[3].parse().unwrap_or(0),
                ..Edit::default()
            }),
            (Some("base"), Some(e)) if f.len() == 3 => {
                e.base.insert(f[1].to_string(), f[2].to_string());
            }
            (Some("key"), Some(e)) if f.len() == 5 => e.keys.push((
                f[1].to_string(),
                f[2].to_string(),
                (f[3] == "1").then(|| f[4].to_string()),
            )),
            _ => {}
        }
    }
    out
}

/// Plan one file: `text` is what it holds now (or starts from), `wanted`
/// the keys to set.
fn plan(
    path: PathBuf,
    existing: Option<String>,
    base: String,
    wanted: &[(String, String)],
) -> (Edit, String) {
    let created = existing.is_none();
    let mut text = existing.unwrap_or_else(|| base.clone());
    let mut keys = Vec::new();
    for (k, v) in wanted {
        let prior = get(&text, k);
        if prior.as_deref() == Some(v.as_str()) {
            // Already so: not ours to take back.
            continue;
        }
        text = set(&text, k, Some(v));
        keys.push((k.clone(), v.clone(), prior));
    }
    let edit = Edit {
        made_dirs: path
            .ancestors()
            .skip(1)
            .take_while(|d| !d.as_os_str().is_empty() && !d.is_dir())
            .count()
            .min(8) as u8,
        base: if created {
            entries(&base)
        } else {
            BTreeMap::new()
        },
        path,
        created,
        keys,
    };
    (edit, text)
}

fn read_opt(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Get RetroArch ready for the buttons in the game about to run, and say
/// what the helper is to act on. Nothing is written, and nothing returned,
/// when every button is left to the game or the game's core is not one
/// slot-mini knows the folder of.
pub fn apply(paths: &Paths, cart: &Cart, buttons: &Buttons) -> Binds {
    // Whatever an earlier game left goes first.
    undo(paths);
    if !buttons.binds.any() {
        return Binds::default();
    }
    let Some(core) = crate::launch::core_for(paths, cart)
        .as_deref()
        .and_then(library_name)
    else {
        return Binds::default();
    };
    match write(paths, cart, core, buttons) {
        Ok(()) => buttons.binds,
        Err(e) => {
            eprintln!("slot-mini: buttons: {e}");
            undo(paths);
            Binds::default()
        }
    }
}

fn write(paths: &Paths, cart: &Cart, core: &str, buttons: &Buttons) -> std::io::Result<()> {
    let bad = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, what.to_string());
    let stem = cart
        .rom
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad("the game's file name"))?;
    let (config, remaps) = dirs(paths);

    // The override: the speed, and RetroArch not writing the remap back
    // when the game ends (it would turn slot-mini's remap into the
    // player's own).
    let mut wanted = vec![("remap_save_on_exit".to_string(), "false".to_string())];
    if Extra::ALL
        .into_iter()
        .any(|e| buttons.binds.get(e).speeds())
    {
        wanted.push(("fastforward_ratio".to_string(), buttons.ratio()));
    }
    let path = config.join(core).join(format!("{stem}.cfg"));
    let over = plan(path.clone(), read_opt(&path)?, String::new(), &wanted);

    // The remap. RetroArch loads one only: the game's, else its folder's,
    // else the core's. A game remap made here starts from the one it
    // takes the place of.
    let wanted: Vec<(String, String)> = Extra::ALL
        .into_iter()
        .filter(|e| buttons.binds.get(*e) != Bind::Game)
        .map(|e| (format!("input_player1_btn_{}", e.key()), "-1".to_string()))
        .collect();
    let path = remaps.join(core).join(format!("{stem}.rmp"));
    let existing = read_opt(&path)?;
    let mut base = String::new();
    if existing.is_none() {
        let folder = cart
            .rom
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|d| d.to_str())
            .unwrap_or_default();
        for name in [folder, core] {
            if name.is_empty() {
                continue;
            }
            if let Some(text) = read_opt(&remaps.join(core).join(format!("{name}.rmp")))? {
                base = text;
                break;
            }
        }
    }
    let remap = plan(path, existing, base, &wanted);

    let edits = [over.0, remap.0];
    let journal = journal_text(&edits).ok_or_else(|| bad("a name the journal cannot hold"))?;
    std::fs::create_dir_all(paths.data())?;
    atomic_write(&paths.data().join(JOURNAL), journal.as_bytes())?;
    for (edit, text) in edits.iter().zip([over.1, remap.1]) {
        if edit.keys.is_empty() {
            continue;
        }
        if let Some(dir) = edit.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        atomic_write(&edit.path, text.as_bytes())?;
    }
    Ok(())
}

/// Take back what [`apply`] wrote: each key that still holds slot-mini's
/// value gets what it held before; a file slot-mini made goes if nothing
/// else was put in it. Safe to call at any time, and twice.
pub fn undo(paths: &Paths) {
    let journal = paths.data().join(JOURNAL);
    let Ok(text) = std::fs::read_to_string(&journal) else {
        return;
    };
    let mut failed = false;
    let edits = journal_parse(&text);
    for edit in &edits {
        if let Err(e) = undo_one(edit) {
            eprintln!("slot-mini: buttons: {}: {e}", edit.path.display());
            failed = true;
        }
    }
    // The folders made for the files, innermost first, over again for each
    // file as one's folder can hold another's. Only an empty one goes.
    for _ in &edits {
        for edit in &edits {
            for dir in edit.path.ancestors().skip(1).take(edit.made_dirs as usize) {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
    // Kept after a failure, to be tried again at the next start.
    if !failed {
        let _ = std::fs::remove_file(&journal);
    }
}

fn undo_one(edit: &Edit) -> std::io::Result<()> {
    let Some(old) = read_opt(&edit.path)? else {
        return Ok(());
    };
    let mut text = old.clone();
    for (key, ours, prior) in &edit.keys {
        if get(&text, key).as_deref() == Some(ours.as_str()) {
            text = set(&text, key, prior.as_deref());
        }
    }
    if edit.created && entries(&text) == edit.base {
        std::fs::remove_file(&edit.path)?;
        return Ok(());
    }
    if text != old {
        atomic_write(&edit.path, text.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_ones_the_menu_promises() {
        let b = Buttons::default();
        assert_eq!(b.binds.get(Extra::R2), Bind::SpeedHold);
        assert_eq!(b.binds.get(Extra::L2), Bind::SpeedToggle);
        assert_eq!(b.binds.get(Extra::X), Bind::SaveState);
        assert_eq!(b.binds.get(Extra::Y), Bind::LoadState);
        assert_eq!(b.speed, 2);
        assert_eq!(b.ratio(), "2.000000");
    }

    #[test]
    fn the_helpers_argument_round_trips() {
        let b = Buttons::default().binds;
        assert_eq!(
            b.spec(),
            "x=save_state,y=load_state,l2=speed_toggle,r2=speed_hold"
        );
        assert_eq!(Binds::parse_spec(&b.spec()), b);
        let mut some = Binds::default();
        some.set(Extra::R2, Bind::SpeedHold);
        assert_eq!(some.spec(), "r2=speed_hold");
        assert_eq!(Binds::parse_spec("r2=speed_hold"), some);
        assert_eq!(Binds::parse_spec(""), Binds::default());
        assert_eq!(
            Binds::parse_spec("q=save_state,x=dance,,r2"),
            Binds::default(),
            "nonsense is left to the game"
        );
        assert!(!Binds::default().any() && some.any());
    }

    #[test]
    fn choices_and_speeds_turn_both_ways_and_wrap() {
        let mut seen = vec![Bind::Game];
        while seen.len() < Bind::ALL.len() {
            seen.push(seen.last().unwrap().turn(true));
        }
        assert_eq!(seen, Bind::ALL);
        assert_eq!(Bind::LoadState.turn(true), Bind::Game);
        assert_eq!(Bind::Game.turn(false), Bind::LoadState);
        for b in Bind::ALL {
            assert_eq!(b.turn(true).turn(false), b);
            assert_eq!(Bind::parse(b.key()), Some(b));
        }
        let mut b = Buttons::default();
        let mut speeds = vec![b.speed_label()];
        for _ in 0..SPEEDS.len() {
            b.turn_speed(true);
            speeds.push(b.speed_label());
        }
        assert_eq!(speeds, ["2x", "3x", "4x", "6x", "8x", "Max", "2x"]);
        b.turn_speed(false);
        assert_eq!((b.speed, b.ratio().as_str()), (0, "0.000000"));
        assert_eq!(parse_speed("max"), Some(0));
        assert_eq!(parse_speed("4x"), Some(4));
        assert_eq!(parse_speed("4"), Some(4));
        assert_eq!(parse_speed("5x"), None);
        assert_eq!(parse_speed("fast"), None);
    }

    #[test]
    fn retroarch_config_lines_are_read_and_set() {
        let text =
            "# a comment\ninput_player1_btn_r2 = \"-1\"\nfoo = bar # tail\n\nfoo = \"second\"\n";
        assert_eq!(get(text, "input_player1_btn_r2").as_deref(), Some("-1"));
        assert_eq!(get(text, "foo").as_deref(), Some("bar"), "the first wins");
        assert_eq!(get(text, "nope"), None);
        let set_ = set(text, "foo", Some("x y"));
        assert_eq!(
            set_,
            "# a comment\ninput_player1_btn_r2 = \"-1\"\nfoo = \"x y\"\n\n"
        );
        assert_eq!(get(&set_, "foo").as_deref(), Some("x y"));
        assert_eq!(set("a = \"1\"", "b", Some("2")), "a = \"1\"\nb = \"2\"\n");
        assert_eq!(set("a = \"1\"\nb = \"2\"\n", "a", None), "b = \"2\"\n");
        assert_eq!(set("", "a", None), "");
    }

    #[test]
    fn the_journal_round_trips() {
        let edits = vec![
            Edit {
                path: "/sd/config/mGBA/Golden Sun.cfg".into(),
                created: true,
                made_dirs: 2,
                base: BTreeMap::new(),
                keys: vec![("fastforward_ratio".into(), "2.000000".into(), None)],
            },
            Edit {
                path: "/sd/remaps/mGBA/Golden Sun.rmp".into(),
                created: false,
                made_dirs: 0,
                base: [("input_player1_btn_l3".to_string(), "-1".to_string())].into(),
                keys: vec![
                    ("input_player1_btn_x".into(), "-1".into(), Some("9".into())),
                    ("input_player1_btn_y".into(), "-1".into(), Some("".into())),
                ],
            },
        ];
        let text = journal_text(&edits).unwrap();
        assert_eq!(journal_parse(&text), edits);
        assert_eq!(journal_parse("nonsense\nkey\ta\tb\t0\t\n"), vec![]);
        let odd = Edit {
            path: "/sd/a\tb.cfg".into(),
            ..Edit::default()
        };
        assert_eq!(journal_text(&[odd]), None);
    }

    #[test]
    fn retroarchs_folders_come_from_its_config_or_onions_defaults() {
        let d = tempfile::tempdir().unwrap();
        let p = Paths::new(d.path().join("sd"), d.path().join("tmp"));
        assert_eq!(
            dirs(&p),
            (
                p.sd.join("Saves/CurrentProfile/config"),
                p.sd.join("Saves/CurrentProfile/config/remaps")
            )
        );
        let ra = p.sd.join("RetroArch/.retroarch");
        std::fs::create_dir_all(&ra).unwrap();
        std::fs::write(
            ra.join("retroarch.cfg"),
            "rgui_config_directory = \"/mnt/SDCARD/Saves/Other/config/\"\ninput_remapping_directory = \"/somewhere/else\"\n",
        )
        .unwrap();
        assert_eq!(
            dirs(&p),
            (
                p.sd.join("Saves/Other/config"),
                p.sd.join("Saves/CurrentProfile/config/remaps")
            ),
            "a folder off the card falls back to Onion's"
        );
    }

    #[test]
    fn every_core_slot_mini_offers_has_a_folder_name() {
        for core in slot_mini_store::Core::ALL {
            assert!(
                library_name(core.libretro()).is_some(),
                "{}",
                core.libretro()
            );
        }
        assert_eq!(library_name("mgba_libretro"), Some("mGBA"));
        assert_eq!(library_name("snes9x_libretro"), None);
    }
}
