//! X, Y, L2 and R2 in a game (MENU -> Settings -> Buttons): the menu page,
//! what is written into RetroArch's folders for a launch and taken back
//! after it, and the real helper acting on the buttons beside a game.

mod common;

use std::path::{Path, PathBuf};

use common::{golden, Rig};
use slot_mini::buttons::{self, Bind, Binds, Buttons, Extra};
use slot_mini_gfx::Button;
use slot_mini_store::Cart;

const GOLDEN_SUN: &str = "Golden Sun (USA, Europe)";
const TETRIS: &str = "Tetris (World)";

fn cart(rig: &Rig, stem: &str) -> Cart {
    slot_mini::library::scan(&rig.paths)
        .into_iter()
        .find(|c| c.stem == stem)
        .unwrap_or_else(|| panic!("no cart {stem}"))
}

fn config(rig: &Rig) -> PathBuf {
    rig.paths.sd.join("Saves/CurrentProfile/config")
}

fn game_override(rig: &Rig, core: &str, stem: &str) -> PathBuf {
    config(rig).join(core).join(format!("{stem}.cfg"))
}

fn remap(rig: &Rig, core: &str, name: &str) -> PathBuf {
    config(rig)
        .join("remaps")
        .join(core)
        .join(format!("{name}.rmp"))
}

fn journal(rig: &Rig) -> PathBuf {
    rig.paths.data().join(buttons::JOURNAL)
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// Every file under RetroArch's config folder, with its text.
fn tree(rig: &Rig) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            match p.is_dir() {
                true => {
                    out.push((p.clone(), "<dir>".into()));
                    walk(&p, out)
                }
                false => out.push((p.clone(), std::fs::read_to_string(&p).unwrap())),
            }
        }
    }
    let mut out = Vec::new();
    walk(&config(rig), &mut out);
    out.sort();
    out
}

const ALL_UNMAPPED: &str = "input_player1_btn_x = \"-1\"\ninput_player1_btn_y = \"-1\"\ninput_player1_btn_l2 = \"-1\"\ninput_player1_btn_r2 = \"-1\"\n";

// ---- RetroArch's files -----------------------------------------------------

#[test]
fn a_launch_writes_a_game_override_and_remap_and_the_undo_leaves_nothing() {
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    let binds = buttons::apply(&rig.paths, &game, &Buttons::default());
    assert_eq!(
        binds,
        Buttons::default().binds,
        "the helper acts on all four"
    );
    // The fake card runs GBA on mGBA, as Onion 4.3.1-1 does.
    assert_eq!(
        read(&game_override(&rig, "mGBA", GOLDEN_SUN)),
        "remap_save_on_exit = \"false\"\nfastforward_ratio = \"2.000000\"\n"
    );
    assert_eq!(read(&remap(&rig, "mGBA", GOLDEN_SUN)), ALL_UNMAPPED);
    assert!(journal(&rig).is_file());

    buttons::undo(&rig.paths);
    assert_eq!(tree(&rig), vec![], "folders made for it go too");
    assert!(!config(&rig).exists() || std::fs::read_dir(config(&rig)).unwrap().count() == 0);
    assert!(!journal(&rig).exists());
    // Undoing again is harmless.
    buttons::undo(&rig.paths);
}

#[test]
fn the_speed_setting_is_retroarchs_fast_forward_ratio() {
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    for (speed, ratio) in [(3, "3.000000"), (8, "8.000000"), (0, "0.000000")] {
        let b = Buttons {
            speed,
            ..Buttons::default()
        };
        buttons::apply(&rig.paths, &game, &b);
        let text = read(&game_override(&rig, "mGBA", GOLDEN_SUN));
        assert!(
            text.contains(&format!("fastforward_ratio = \"{ratio}\"\n")),
            "{speed}: {text}"
        );
    }
    buttons::undo(&rig.paths);
    assert_eq!(tree(&rig), vec![]);
}

#[test]
fn only_the_buttons_slot_mini_acts_on_are_taken_from_the_game() {
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    // Everything left to the game: nothing at all is written.
    let none = Buttons {
        binds: Binds::default(),
        speed: 4,
    };
    assert_eq!(buttons::apply(&rig.paths, &game, &none), Binds::default());
    assert_eq!(tree(&rig), vec![]);
    assert!(!journal(&rig).exists());

    // X saves, the rest is the game's: one line in the remap, and no speed
    // in the override.
    let mut b = none;
    b.binds.set(Extra::X, Bind::SaveState);
    assert_eq!(buttons::apply(&rig.paths, &game, &b), b.binds);
    assert_eq!(
        read(&remap(&rig, "mGBA", GOLDEN_SUN)),
        "input_player1_btn_x = \"-1\"\n"
    );
    assert_eq!(
        read(&game_override(&rig, "mGBA", GOLDEN_SUN)),
        "remap_save_on_exit = \"false\"\n"
    );

    // R2 alone holds speed.
    let mut b = none;
    b.binds.set(Extra::R2, Bind::SpeedHold);
    buttons::apply(&rig.paths, &game, &b);
    assert_eq!(
        read(&remap(&rig, "mGBA", GOLDEN_SUN)),
        "input_player1_btn_r2 = \"-1\"\n"
    );
    assert_eq!(
        read(&game_override(&rig, "mGBA", GOLDEN_SUN)),
        "remap_save_on_exit = \"false\"\nfastforward_ratio = \"4.000000\"\n"
    );
    buttons::undo(&rig.paths);
    assert_eq!(tree(&rig), vec![]);
}

#[test]
fn a_new_game_remap_starts_from_the_remap_it_takes_the_place_of() {
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    // Onion ships a core remap for mGBA (L3 and R3 unmapped).
    let core = "input_player1_btn_l3 = \"-1\"\ninput_player1_btn_r3 = \"-1\"\n";
    write(&remap(&rig, "mGBA", "mGBA"), core);
    let before = tree(&rig);
    buttons::apply(&rig.paths, &game, &Buttons::default());
    assert_eq!(
        read(&remap(&rig, "mGBA", GOLDEN_SUN)),
        format!("{core}{ALL_UNMAPPED}"),
        "RetroArch loads the game's remap alone: the core's lines come along"
    );
    buttons::undo(&rig.paths);
    assert_eq!(tree(&rig), before, "the core remap is as it was");

    // A remap for the game's folder comes before the core's, as in RetroArch.
    let folder = "input_player1_btn_l = \"-1\"\n";
    write(&remap(&rig, "mGBA", "GBA"), folder);
    let before = tree(&rig);
    buttons::apply(&rig.paths, &game, &Buttons::default());
    assert_eq!(
        read(&remap(&rig, "mGBA", GOLDEN_SUN)),
        format!("{folder}{ALL_UNMAPPED}")
    );
    buttons::undo(&rig.paths);
    assert_eq!(tree(&rig), before);
}

#[test]
fn the_players_own_game_files_get_their_values_back_to_the_byte() {
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    let over = "video_scale_integer = \"true\"\nfastforward_ratio = \"0.000000\"\naudio_volume = \"-3.000000\"\n";
    // The player's remap: X does what Y did, R2 already unmapped.
    let map = "input_player1_btn_x = \"1\"\ninput_player1_btn_r2 = \"-1\"\ninput_player1_btn_select = \"2\"\n";
    write(&game_override(&rig, "mGBA", GOLDEN_SUN), over);
    write(&remap(&rig, "mGBA", GOLDEN_SUN), map);
    write(
        &remap(&rig, "mGBA", "mGBA"),
        "input_player1_btn_l3 = \"-1\"\n",
    );
    let before = tree(&rig);

    buttons::apply(&rig.paths, &game, &Buttons::default());
    assert_eq!(
        read(&game_override(&rig, "mGBA", GOLDEN_SUN)),
        "video_scale_integer = \"true\"\nfastforward_ratio = \"2.000000\"\naudio_volume = \"-3.000000\"\nremap_save_on_exit = \"false\"\n"
    );
    assert_eq!(
        read(&remap(&rig, "mGBA", GOLDEN_SUN)),
        "input_player1_btn_x = \"-1\"\ninput_player1_btn_r2 = \"-1\"\ninput_player1_btn_select = \"2\"\ninput_player1_btn_y = \"-1\"\ninput_player1_btn_l2 = \"-1\"\n",
        "their own remap is used, not the core's"
    );
    buttons::undo(&rig.paths);
    assert_eq!(tree(&rig), before);
}

#[test]
fn what_the_player_changed_in_retroarch_meanwhile_is_kept() {
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    write(
        &remap(&rig, "mGBA", "mGBA"),
        "input_player1_btn_l3 = \"-1\"\n",
    );
    buttons::apply(&rig.paths, &game, &Buttons::default());
    // In RetroArch's menu the player saves a game override (RetroArch
    // writes its own lines beside slot-mini's) with another speed, and
    // saves the game's remap with a button of their own changed.
    write(
        &game_override(&rig, "mGBA", GOLDEN_SUN),
        "remap_save_on_exit = \"false\"\nfastforward_ratio = \"5.000000\"\nvideo_smooth = \"true\"\n",
    );
    write(
        &remap(&rig, "mGBA", GOLDEN_SUN),
        &format!("input_player1_btn_l3 = \"-1\"\ninput_player1_btn_a = \"0\"\n{ALL_UNMAPPED}"),
    );
    buttons::undo(&rig.paths);
    assert_eq!(
        read(&game_override(&rig, "mGBA", GOLDEN_SUN)),
        "fastforward_ratio = \"5.000000\"\nvideo_smooth = \"true\"\n",
        "their speed and their setting stay; slot-mini's line goes"
    );
    assert_eq!(
        read(&remap(&rig, "mGBA", GOLDEN_SUN)),
        "input_player1_btn_l3 = \"-1\"\ninput_player1_btn_a = \"0\"\n",
        "their remap stays, with the four buttons the game's again"
    );
    assert!(!journal(&rig).exists());
}

#[test]
fn each_core_has_its_own_folder_and_an_unknown_core_is_left_alone() {
    let rig = Rig::new();
    // GB runs on Gambatte.
    let tetris = cart(&rig, TETRIS);
    assert_eq!(
        buttons::apply(&rig.paths, &tetris, &Buttons::default()),
        Buttons::default().binds
    );
    assert!(game_override(&rig, "Gambatte", TETRIS).is_file());
    assert!(remap(&rig, "Gambatte", TETRIS).is_file());

    // A game set to gpSP (Hold A, Core) is filed under gpSP; getting ready
    // for it takes back what the last game left.
    let game = cart(&rig, GOLDEN_SUN);
    slot_mini::cores::choose(&rig.paths, &game, slot_mini_store::Core::Gpsp).unwrap();
    buttons::apply(&rig.paths, &game, &Buttons::default());
    assert!(!game_override(&rig, "Gambatte", TETRIS).exists());
    assert!(!remap(&rig, "Gambatte", TETRIS).exists());
    assert!(game_override(&rig, "gpSP", GOLDEN_SUN).is_file());
    assert_eq!(read(&remap(&rig, "gpSP", GOLDEN_SUN)), ALL_UNMAPPED);
    buttons::undo(&rig.paths);
    assert_eq!(tree(&rig), vec![]);

    // A core slot-mini does not know the folder of: nothing is written and
    // the helper is told to leave the buttons alone, so they do whatever
    // they did before.
    let cores = rig.paths.sd.join("RetroArch/.retroarch/cores");
    std::fs::write(cores.join("mystery_libretro.so"), b"not a real core").unwrap();
    write(
        &slot_mini::cores::cfg_path(&game).unwrap(),
        "core = \"mystery_libretro\"\n",
    );
    assert_eq!(
        buttons::apply(&rig.paths, &game, &Buttons::default()),
        Binds::default()
    );
    assert_eq!(tree(&rig), vec![]);
    assert!(!journal(&rig).exists());
}

#[test]
fn retroarchs_folders_are_read_from_its_own_config() {
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    write(
        &rig.paths.sd.join("RetroArch/.retroarch/retroarch.cfg"),
        "rgui_config_directory = \"/mnt/SDCARD/Saves/Other/config\"\ninput_remapping_directory = \"/mnt/SDCARD/Saves/Other/remaps\"\n",
    );
    buttons::apply(&rig.paths, &game, &Buttons::default());
    let other = rig.paths.sd.join("Saves/Other");
    assert!(other
        .join(format!("config/mGBA/{GOLDEN_SUN}.cfg"))
        .is_file());
    assert!(other
        .join(format!("remaps/mGBA/{GOLDEN_SUN}.rmp"))
        .is_file());
    assert_eq!(tree(&rig), vec![]);
    buttons::undo(&rig.paths);
    assert!(!other.join(format!("config/mGBA/{GOLDEN_SUN}.cfg")).exists());
    assert!(!other.join(format!("remaps/mGBA/{GOLDEN_SUN}.rmp")).exists());
}

/// A power cut in a game: the helper never got to undo. slot-mini's next
/// start does, from the journal on the card.
#[cfg(unix)]
#[test]
fn slot_minis_next_start_takes_back_what_a_power_cut_left() {
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    write(
        &remap(&rig, "mGBA", "mGBA"),
        "input_player1_btn_l3 = \"-1\"\n",
    );
    let before = tree(&rig);
    buttons::apply(&rig.paths, &game, &Buttons::default());
    assert_ne!(tree(&rig), before);
    slot_mini::ingame::clear_leftovers(&rig.paths);
    assert_eq!(tree(&rig), before);
    assert!(!journal(&rig).exists());
}

/// If a file cannot be put back, the journal is kept for the next try.
#[cfg(unix)]
#[test]
fn a_failed_undo_keeps_the_journal_for_the_next_start() {
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    buttons::apply(&rig.paths, &game, &Buttons::default());
    let dir = config(&rig).join("mGBA");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    // Root ignores permissions: nothing to see then.
    let blocked = std::fs::write(dir.join("probe"), b"x").is_err();
    buttons::undo(&rig.paths);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    if blocked {
        assert!(journal(&rig).is_file());
        assert!(game_override(&rig, "mGBA", GOLDEN_SUN).is_file());
        buttons::undo(&rig.paths);
    }
    let _ = std::fs::remove_file(dir.join("probe"));
    buttons::undo(&rig.paths);
    assert!(!game_override(&rig, "mGBA", GOLDEN_SUN).exists());
    assert!(!journal(&rig).exists());
}

// ---- MENU -> Settings -> Buttons -------------------------------------------

fn settings_text(rig: &Rig) -> String {
    read(&rig.paths.data().join("settings.txt"))
}

/// MENU, Settings, down to the Buttons row.
fn to_buttons_row(d: &mut common::Driver) {
    d.tap(Button::Menu);
    d.run(700);
    d.tap(Button::A);
    d.tap(Button::Down);
    d.tap(Button::Down);
    d.run(100);
}

#[test]
fn settings_has_a_buttons_page_in_slots_menu() {
    let rig = Rig::new();
    let mut d = rig.app();
    to_buttons_row(&mut d);
    golden("about_buttons_row", &d.frame);
    // Left and Right do nothing on the row that opens the page.
    d.tap(Button::Right);
    assert_eq!(d.app.about.as_ref().unwrap().rows().len(), 9);
    d.tap(Button::A);
    d.run(100);
    assert_eq!(d.app.about.as_ref().unwrap().rows().len(), 5);
    golden("buttons_page", &d.frame);
    assert_eq!(d.app.settings.buttons, Buttons::default());
    // Down to R2 and to Speed.
    for _ in 0..3 {
        d.tap(Button::Down);
    }
    d.run(100);
    golden("buttons_page_r2", &d.frame);
    d.tap(Button::Down);
    d.run(100);
    golden("buttons_page_speed", &d.frame);
    // Nothing was changed, so nothing was written.
    assert!(!settings_text(&rig).contains("button_"));
    // B: back on the Buttons row of Settings, then the first page, then out.
    d.tap(Button::B);
    let about = d.app.about.as_ref().unwrap();
    assert_eq!((about.rows().len(), about.row), (9, 2));
    d.tap(Button::B);
    d.tap(Button::B);
    assert!(d.app.about.is_none());
}

#[test]
fn the_buttons_page_turns_each_button_and_the_speed_and_keeps_them() {
    let rig = Rig::new();
    let mut d = rig.app();
    to_buttons_row(&mut d);
    d.tap(Button::A);
    // X: Save state -> Load state (A), -> Game button (Right), and back
    // round the other way (Left).
    d.tap(Button::A);
    assert_eq!(d.app.settings.buttons.binds.get(Extra::X), Bind::LoadState);
    d.tap(Button::Right);
    assert_eq!(d.app.settings.buttons.binds.get(Extra::X), Bind::Game);
    assert!(settings_text(&rig).contains("button_x = game\n"));
    d.run(100);
    golden("buttons_page_x_game", &d.frame);
    d.tap(Button::Left);
    d.tap(Button::Left);
    assert_eq!(d.app.settings.buttons.binds.get(Extra::X), Bind::SaveState);
    d.tap(Button::Right);
    d.tap(Button::Right);
    // Y: Load state -> Save state.
    d.tap(Button::Down);
    d.tap(Button::Left);
    // L2: toggle -> hold.
    d.tap(Button::Down);
    d.tap(Button::Left);
    // R2: hold -> toggle.
    d.tap(Button::Down);
    d.tap(Button::Right);
    // Speed: 2x -> 3x -> 4x, and Left from 2x wraps to Max.
    d.tap(Button::Down);
    d.tap(Button::A);
    d.tap(Button::Right);
    assert_eq!(d.app.settings.buttons.speed, 4);
    d.run(100);
    golden("buttons_page_changed", &d.frame);
    for _ in 0..3 {
        d.tap(Button::Left);
    }
    assert_eq!(d.app.settings.buttons.speed, 0);
    d.run(100);
    golden("buttons_page_speed_max", &d.frame);

    let mut want = Binds::default();
    want.set(Extra::Y, Bind::SaveState);
    want.set(Extra::L2, Bind::SpeedHold);
    want.set(Extra::R2, Bind::SpeedToggle);
    assert_eq!(
        d.app.settings.buttons,
        Buttons {
            binds: want,
            speed: 0
        }
    );
    let text = settings_text(&rig);
    for line in [
        "button_x = game\n",
        "button_y = save_state\n",
        "button_l2 = speed_hold\n",
        "button_r2 = speed_toggle\n",
        "speed_up = max\n",
    ] {
        assert!(text.contains(line), "{line:?} in {text}");
    }
    assert!(
        text.contains("online_labels = off"),
        "the rest stays: {text}"
    );
    // A new start reads them back.
    drop(d);
    let d = rig.app();
    assert_eq!(
        d.app.settings.buttons,
        Buttons {
            binds: want,
            speed: 0
        }
    );
    // And the next game gets exactly these.
    let game = cart(&rig, GOLDEN_SUN);
    assert_eq!(
        buttons::apply(&rig.paths, &game, &d.app.settings.buttons),
        want
    );
    assert_eq!(
        read(&remap(&rig, "mGBA", GOLDEN_SUN)),
        "input_player1_btn_y = \"-1\"\ninput_player1_btn_l2 = \"-1\"\ninput_player1_btn_r2 = \"-1\"\n"
    );
    assert!(read(&game_override(&rig, "mGBA", GOLDEN_SUN))
        .contains("fastforward_ratio = \"0.000000\"\n"));
}

// ---- the helper beside a game ----------------------------------------------

/// One key event as this machine's kernel writes it.
#[cfg(target_os = "linux")]
fn key(code: u16, down: bool) -> Vec<u8> {
    let size = std::mem::size_of::<libc::input_event>();
    let mut r = vec![0u8; size - 8];
    r.extend_from_slice(&1u16.to_le_bytes());
    r.extend_from_slice(&code.to_le_bytes());
    r.extend_from_slice(&(down as i32).to_le_bytes());
    r
}

/// The real helper, with the in-game menu off: `slot-mini --ingame
/// --no-menu --buttons ...` finds a process named retroarch, reads R2
/// (hold), X and MENU + R2 from a file standing in for the buttons, sends
/// RetroArch's commands to its port, leaves MENU to Onion, and when the
/// game ends puts RetroArch's files back.
#[cfg(target_os = "linux")]
#[test]
fn the_helper_acts_on_the_buttons_and_undoes_the_files_when_the_game_ends() {
    use std::time::{Duration, Instant};
    if cfg!(target_arch = "arm") {
        // Under qemu-user, /proc shows qemu, not the emulated programs.
        return;
    }
    let Ok(sock) = std::net::UdpSocket::bind("127.0.0.1:55355") else {
        eprintln!("port 55355 busy; skipping");
        return;
    };
    sock.set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let rig = Rig::new();
    let dir = rig.dir.path();
    let game = cart(&rig, GOLDEN_SUN);
    write(
        &remap(&rig, "mGBA", "mGBA"),
        "input_player1_btn_l3 = \"-1\"\n",
    );
    let before = tree(&rig);
    let binds = buttons::apply(&rig.paths, &game, &Buttons::default());
    assert_ne!(tree(&rig), before);

    let ra = dir.join("retroarch");
    std::fs::copy("/bin/sleep", &ra).unwrap();
    // R2 down and up, X down and up, then MENU + R2 (RetroArch's own save
    // state hotkey, which the helper must leave alone).
    let ev = dir.join("event0");
    let (x, r2, menu) = (42, 14, 1);
    let bytes: Vec<u8> = [
        key(r2, true),
        key(r2, false),
        key(x, true),
        key(x, false),
        key(menu, true),
        key(r2, true),
        key(r2, false),
        key(menu, false),
    ]
    .concat();
    std::fs::write(&ev, bytes).unwrap();

    let mut game = std::process::Command::new(&ra).arg("30").spawn().unwrap();
    let mut helper = std::process::Command::new(env!("CARGO_BIN_EXE_slot-mini"))
        .args([
            "--ingame",
            "--no-menu",
            "--buttons",
            &binds.spec(),
            "--sd",
            rig.paths.sd.to_str().unwrap(),
            "--tmp",
            rig.paths.tmp.to_str().unwrap(),
        ])
        .env("SLOT_MINI_INPUT", &ev)
        .env("SLOT_MINI_FB", dir.join("no-such-fb"))
        .spawn()
        .unwrap();

    let mut heard: Vec<(String, Instant)> = Vec::new();
    let mut buf = [0u8; 256];
    let start = Instant::now();
    while heard.len() < 3 && start.elapsed() < Duration::from_secs(15) {
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            let cmd = String::from_utf8_lossy(&buf[..n]).to_string();
            if cmd != "GET_STATUS" {
                heard.push((cmd, Instant::now()));
            }
        }
    }
    // Anything more would be the MENU + R2 the helper is to ignore.
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_millis(600) {
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            let cmd = String::from_utf8_lossy(&buf[..n]).to_string();
            if cmd != "GET_STATUS" {
                heard.push((cmd, Instant::now()));
            }
        }
    }
    let names: Vec<&str> = heard.iter().map(|h| h.0.as_str()).collect();
    assert_eq!(
        names,
        ["FAST_FORWARD", "SAVE_STATE", "FAST_FORWARD"],
        "speed on, a state saved, speed off once the gap has passed"
    );
    assert!(
        heard[2].1.duration_since(heard[0].1) >= Duration::from_millis(80),
        "the two speed changes are apart"
    );
    assert!(
        !rig.paths.tmp.join("disable_menu_button").exists(),
        "MENU stays Onion's with the in-game menu off"
    );
    assert_eq!(
        read(&rig.paths.tmp.join("slot-mini-ingame.pid")).trim(),
        helper.id().to_string()
    );
    assert_ne!(tree(&rig), before, "the files stay while the game runs");

    // The game ends: the helper takes the files back and goes.
    game.kill().unwrap();
    game.wait().unwrap();
    let done = helper.wait().unwrap();
    assert!(done.success());
    assert_eq!(tree(&rig), before);
    assert!(!journal(&rig).exists());
    assert!(!rig.paths.tmp.join("slot-mini-ingame.pid").exists());
}

/// slot-mini starting again while a helper is still about (the game never
/// came up): the helper is stopped and the files are back before the next
/// launch can write its own.
#[cfg(target_os = "linux")]
#[test]
fn a_helper_still_waiting_is_stopped_when_slot_mini_starts() {
    use std::time::{Duration, Instant};
    if cfg!(target_arch = "arm") {
        return;
    }
    let rig = Rig::new();
    let game = cart(&rig, GOLDEN_SUN);
    let binds = buttons::apply(&rig.paths, &game, &Buttons::default());
    let mut helper = std::process::Command::new(env!("CARGO_BIN_EXE_slot-mini"))
        .args([
            "--ingame",
            "--no-menu",
            "--buttons",
            &binds.spec(),
            "--sd",
            rig.paths.sd.to_str().unwrap(),
            "--tmp",
            rig.paths.tmp.to_str().unwrap(),
        ])
        .spawn()
        .unwrap();
    let pid_file = rig.paths.tmp.join("slot-mini-ingame.pid");
    let start = Instant::now();
    while !pid_file.exists() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(pid_file.exists());
    slot_mini::ingame::clear_leftovers(&rig.paths);
    assert_eq!(tree(&rig), vec![]);
    assert!(!journal(&rig).exists());
    assert!(!pid_file.exists());
    let start = Instant::now();
    loop {
        if helper.try_wait().unwrap().is_some() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "the helper goes");
        std::thread::sleep(Duration::from_millis(20));
    }
}
