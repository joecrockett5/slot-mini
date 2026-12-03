# Progress

## Status

| Phase | State |
| --- | --- |
| 1. Research | done |
| 2. Skeleton and toolchain | done |
| 3. Carousel | done |
| 4. Launching | done |
| 5. Extras | done |
| 6. Device backends | done |
| 7. Packaging and the switch | done |
| 8. Docs | done |

## Phase 1: Research

- slot submodule at `e66715d` (removed in 0.5.3; see below). Onion (`07505ea`) and Open MainUI (`17fe90d`)
  were cloned into a scratch folder outside the repo; re-clone them with
  `git clone --depth 1` if needed.
- `docs/PLATFORM.md`: every lead marked confirmed, corrected or unresolved.
- `docs/DESIGN-PARITY.md`: screens and effects, and what slot-mini does.
- Reference images: `docs/reference/slot-*.png`, extracted from slot's site
  media with ffmpeg.

## Phase 2: Skeleton and toolchain

- Workspace with `slot-mini-gfx` (software `Canvas`, sprites, an executor for
  slot's `Draw` list, fontdue text with a glyph cache, headless and desktop
  backends) and the `slot-mini` binary.
- Device build: `cargo build --release --target armv7-unknown-linux-musleabihf -p slot-mini`.
  `.cargo/config.toml` links with `rust-lld`, builds C with clang, and turns
  on NEON (`+neon` is needed: the target spec disables it even with
  `target-cpu=cortex-a7`). `scripts/check-device-binary.sh` checks `file`.
- Tests also run on armv7 under `qemu-arm-static`
  (`CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_RUNNER=qemu-arm-static`).
- CI: `.github/workflows/ci.yml`, desktop (fmt, clippy, tests) and device
  (build, `file` check, tests under qemu).

## Phase 3: Carousel

- `slot-mini-store`: slot-store's scanner, cart_shell.txt parser, header
  readers and ini parser, with slot's own tests (Roms/ instead of Games/).
- `slot-mini-ui`: slot-ui's shelf, cart faces, shells, slot chrome, footer,
  icons and legends, unchanged apart from imports and removed GL-only parts.
- `slot-mini`: the app (`app.rs`), background face workers (`faces.rs`,
  adapted from slot's `cart_faces.rs`), slot's label cache, wallpaper picker,
  `theme.txt`, settings and favourites files, a fake SD card (`fixture.rs`).
- Golden tests: `crates/slot-mini/tests/shelf.rs`, images in
  `crates/slot-mini/tests/golden/`. Regenerate with `UPDATE_GOLDEN=1`.
- Side-by-side with slot in `docs/DESIGN-PARITY.md`.

### Performance (host-side, `cargo run --release --example perf -p slot-mini -- 200`)

Fake card with 207 GBA carts (every 4th with a 1280x661 label), scrolling the
whole shelf with Right held (slot's key repeat), 16 ms simulated frames.

| | x86-64 host | armv7 under qemu-arm-static |
| --- | --- | --- |
| First frame, cold caches | 194 ms | 221 ms |
| First frame, warm caches | 15 ms | 62 ms |
| Scroll frame, average | 0.6 ms | 2.4 ms |
| Scroll frame, worst | 12 ms | 4.0 ms |
| Texture memory | 15.8 MB | 15.8 MB |
| Label decode (cold, 1280x661 PNG, worker thread) | | 60 ms |
| Cart face with a text label (worker thread) | | 8.5 ms |

qemu-user on a fast x86 host is not a Cortex-A7, so treat these as relative.
Assuming the A7 is 3-5x slower than qemu here, scroll frames stay well inside
16.7 ms and the warm first frame inside 1 s. Watch on the device: a cold
first launch with a large label set (labels decode in two worker threads
while placeholders show), and texture memory (~16 MB), which the 40 MB budget
covers but not by a lot.

## Phase 4: Launching

- `launch.rs`: the command line MainUI writes, path checks (Open MainUI's
  rules), Recents in the stock record format, Onion's `/tmp/reset_game` for
  Hold A, and the two hand-offs: `/tmp/cmd_to_run.sh` as the boot launcher,
  `.tmp_update/cmd_to_run.sh` plus `/tmp/quick_switch` as an app.
- `main.rs`: `--mode app|launcher`, scripted input (`--input`) and a
  simulated clock (`--sim`) for tests; exit code 10 asks the boot shim for
  Onion's MainUI.
- `tests/fake-runtime.sh`: a stand-in for Onion's runtime loop.
  `tests/launch_cycle.rs` launches through it in both modes, checks the
  command, Recents and the fresh-start flag, and relaunches onto the same
  cart (golden `relaunch_same_cart.png`); plus insert and eject goldens.

## Phase 5: Extras

- Favourites (Y): slot's list format in `App/slot-mini/data/favorites.txt`,
  slot's Favorites shelf first. Tests: `tests/extras.rs`.
- Cart studio (SELECT): slot's `studio.rs` and `studio_view.rs`, drawn by
  `studio_ui.rs`. Shell colour, finish and shape go to `Labels/cart_shell.txt`
  with slot's own writer; printed and recoloured labels go to
  `Labels/<sys>/<stem>.png`. Tests: `tests/studio.rs`.
- Label service: slot's art client (`art/`), behind `label_service = on`
  (off by default) and an `art_host` setting. Background fetch for carts
  without a label (never replaces a file) and the studio's printer. Tests run
  against a local HTTP server: `tests/label_service.rs`.
- Sounds: slot's insert/eject clips played through Onion's ffplay, off by
  default (`sound.rs`).
- About (MENU): Sounds, Boot launcher (install/restore, `switch.rs`) and
  Exit to Onion.
- Battery and clock: `status.rs`, with tests.
- The boot switch logic (`switch.rs`, `package/shim.sh`) is written; its
  shell tests and packaging are phase 7.

## Phase 6: Device backends

- `slot-mini-gfx/src/fbdev.rs`: `/dev/fb0` mapped, frames written rotated
  180° into the hidden page and flipped with `FBIOPAN_DISPLAY` (falling back
  to `FBIOPUT_VSCREENINFO`, then to single-buffered drawing); a larger panel
  gets the frame centred. Tested into a file sized like the framebuffer.
- `slot-mini-gfx/src/evdev.rs`: `/dev/input/event0`, non-blocking, Onion's
  key codes; tested from recorded 32-bit event bytes.
- `backend::Device` combines them; `--backend device` is the default on
  armv7. `SLOT_MINI_FB` and `SLOT_MINI_INPUT` override the paths (a regular
  file as the framebuffer is mapped with the Mini Plus geometry), which
  `tests/device_backend.rs` uses to run the real binary, also under qemu.
- Audio, battery and Wi-Fi were done in phase 5 (`sound.rs`, `status.rs`).
- Memory: every shelf used to upload its own shadow and backing textures,
  and each restock leaked a set. Now shared, the prefetch radius is 4 and
  slot's cached default ground is not kept. Peak RSS on the x86 build,
  scrolling 207 carts: 42 MB before, 33 MB after (textures 10.6 MB).
  `SLOT_MINI_REPORT_RSS=1` prints it on exit.

## Phase 7: Packaging and the switch

- `scripts/package.sh` builds `dist/slot-mini-<version>.zip`: only
  `App/slot-mini/` (binary, `launch.sh`, `config.json`, icon, examples,
  licences, credits, a readable copy of the shim). CI builds it and uploads it.
- `package/shim.sh`: the boot shim, embedded in the binary. Re-executes as
  `sh` so keymon leaves MENU/SELECT/Y/L1 alone, falls back to Onion's MainUI
  (run as a file named `MainUI`) when slot-mini is missing, fails, is asked to
  (exit 10), L2 is held, or `.tmp_update/slot-mini/DISABLED` exists.
- `switch.rs`: install backs each original up to
  `.tmp_update/slot-mini/stock/<name>/MainUI` and verifies it before swapping
  in the shim (atomic rename); restore copies originals back over shims only.
  `--install-launcher` and `--restore-launcher` on the command line too.
- Tests: `package/tests/test-shim.sh` (23 cases: crash fallback, missing
  binary, L2 held, DISABLED, Expert mode, other models, double install,
  restore, Onion updated in between, half-finished install, no original, not
  an Onion card, keymon's process name, POSIX/busybox parse) and
  `package/tests/test-zip.sh` (zip layout, manifest, and the packaged
  `launch.sh` queueing a game against a fake card).

## Phase 8: Docs

- `README.md`: install, uninstall, controls, labels and Cart Studio (with the
  `Games/` workaround), the boot switch, files written, building, testing,
  roadmap, credits, licence and AI disclosure.
- `docs/DEVICE-TESTING.md`: the hardware checklist, app mode first, the boot
  switch last, with the manual recovery steps.
- Unused copied assets (bezels, link-cable art, the sticker) were removed.

## Done means (from the brief)

- [x] CI builds and tests the desktop build and the armv7 release on every push
- [x] The release zip installs as an Onion app with no other changes to the
      card (`package/tests/test-zip.sh`)
- [x] Every in-scope feature works on the desktop build against a fake Onion SD tree
- [x] The boot switch, its fallback and the restore pass their tests
- [x] `PLATFORM.md`, `DESIGN-PARITY.md`, `PROGRESS.md`, `DEVICE-TESTING.md`
      and the README are complete
- [x] Licences and credits for slot, fonts and every Rust crate ship in the zip

Nothing has run on a real Mini Plus. `DEVICE-TESTING.md` is the next step.

## Next

- Run `docs/DEVICE-TESTING.md` on hardware; fix what it finds (most likely
  areas: framebuffer orientation and pixel order, the pan ioctl, keymon
  interplay, the ffplay sound path, first-start time with many labels).
- Roadmap items in the README.

## 0.1.1 (first device feedback)

Tested on a Mini Plus by the maintainer: it works. Three fixes:

- MENU in a game (app mode) showed a black screen with the Game Switcher
  invisible but working. slot-mini now hands the framebuffer back on page 0
  when it exits (`Fbdev::hand_back`), where Onion's programs draw.
- Big jumps (letter skips, shelf switches) flashed every cart as its label
  colour. Every frame now waits up to 500 ms for the faces it shows, as slot
  does. Regression test: `big_jumps_never_flash_placeholders` in
  `tests/shelf.rs`. Under qemu-armv7: worst frame after a jump about 50 ms
  (cold) / 34 ms (warm); held scrolling worst frame 30 ms cold, 13 ms warm.
  Prefetching one more cart each side only shaved the scroll worst case to
  22 ms and raised peak memory to 37 MB, so it stays at four.

- Hold A loaded the auto state anyway. slot-mini 0.1.0 used the
  development branch's `/tmp/reset_game` flag, which released Onion
  (4.3.1-1) does not have. Hold A now writes released Onion's "Reset game"
  command (RetroArch with `.tmp_update/reset.cfg` appended and the core Game
  List Options would pick), keeping the flag only as a fallback where the
  core is chosen at run time. Tests: `launch.rs` unit tests and
  `hold_a_starts_fresh_for_one_run` / `hold_a_falls_back_to_the_dev_runtime_flag`.
  The in-game MENU problem seen after a Hold A launch is the framebuffer page
  issue above (it depended on which page the last frame used).

Also reported: in boot-launcher mode the in-game menu appears after a delay.
That menu is Onion's Game Switcher, which pauses RetroArch and takes a
screenshot first; it is not slot-mini's code. Worth comparing with Onion's
own MainUI on the same game.

## 0.2.0: slot's in-game MENU

Requested after device testing: replace the in-game MENU for games launched
from slot-mini with something like slot's, and make it open faster.

- `ingame.rs`: the helper (`slot-mini --ingame`), started detached beside
  each game slot-mini launches on the device. Tap MENU: slot's in-game menu
  over the frozen game (Resume, Save State, Load State, Settings, Game
  Switcher, Exit Game). Hold MENU (700 ms): eject. MENU combinations with
  other buttons are ignored.
- `slot-mini-ui/src/quick.rs`: slot's quick-menu type, pointer and layout.
- Framebuffer: read and draw a given page without flipping
  (`Fbdev::capture`, `draw_on`, `displayed_page`).
- About: "In-game menu: On/Off" (`ingame_menu` in settings.txt).
- Tests: `tests/ingame.rs` (gestures, every row's effect, eject, the menu
  golden, RetroArch control against a fake RetroArch with a UDP listener,
  and the real helper process end to end: flag, freeze, draw, clean-up).
- Needs the device: does RetroArch on the Mini Plus answer `GET_STATUS` and
  `PAUSE_TOGGLE`, does the frozen game leave the screen alone, and how fast
  does the menu open. See DEVICE-TESTING.md, section 10.

## 0.2.1: in-game menu fixes (device feedback on 0.2.0)

Save and Load State worked on the device. Fixed:

- **Menu sometimes invisible but taking input.** The helper drew on one of
  two pages; RetroArch can use more, and the geometry was read once. Now it
  re-reads the geometry when MENU opens, draws on every mapped page
  (`Fbdev::refresh`, `mapped_pages`, `Screen::pages`) and restores them all.
- **Menu presses reaching the game on resume.** The helper grabs
  `/dev/input/event0` (`Evdev::grab`, `EVIOCGRAB`) while its menu is open
  and performs the chosen row only when every button is up. POWER resumes.
- **No eject animation.** In boot-launcher mode the eject's clock and sound
  started at startup and the load time hid it. It now starts on the first
  frame shown (`NOT_STARTED` in `app.rs`). In app mode there is no eject by
  design: leaving a game goes back to Onion's menu, as before.
- Tests: `ingame.rs` (three-page fake screen, buttons never reach the game,
  POWER resumes), `launch_cycle.rs` (eject starts on the first frame),
  `extras.rs` (eject sound with the first frame).

## 0.2.2: app icon

- The icon in Onion's Apps list is now a Game Boy cartridge in the style of
  Onion's own icons (white outline, dark line, flat colours), with a blank
  label. `cargo run --example icon -p slot-mini` draws it from shapes.

## 0.3.0: updates over Wi-Fi

- `src/update.rs`: GitHub's `releases/latest`, download with progress,
  SHA-256 (ring, already in the tree through rustls), a small zip reader
  (miniz_oxide inflate, also already in the tree), the version check of the
  new binary, the backup-then-rename swap with roll-back, and a thread-backed
  `Updater` the About screen drives.
- About: "Check for updates" above "Exit to Onion"; it reads "Checking",
  "Up to date", "Install update x.y.z", "Downloading n%", "Installing",
  "Updated. Restarting". B is ignored while an install runs.
- `Exit::Restart` -> `execv` of the new binary with the same arguments.
  After a restart an installed boot shim is refreshed (`after_restart`).
- `update_repo` in settings.txt (default `joecrockett5/slot-mini`).
- Tests: `tests/update.rs` (a local stand-in for GitHub; check, download,
  digest and CRC failures, a binary that is not the promised version, only
  app files taken, the full MENU flow to `Exit::Restart`, the About golden
  with an update offered). Checked by hand: the real binary updating itself
  from a local server and `exec`-ing the new one.
- Needs the device: TLS to GitHub (clock, roots), download speed, renaming
  over the running binary on the card's FAT. DEVICE-TESTING.md section 11.

## 0.3.1: icon at Onion's size

- The app icon is now 74x74 like Onion's default app icons (it was
  128x128, and Onion's Game Info screen draws icons at their own size), with
  Onion's outline widths and colours (3.5 px `#f2f2f2`, 2 px `#40396e`).

## 0.3.2: charging indicator

- `Status::charging` reads `"charging":3` from batmon's `/tmp/.axp_result`
  (PLATFORM.md, Battery and charging). Status is polled every 2 s (was 10 s).
- The footer shows slot's charging bolt (`Icon::Charging` at `BOLT_PX`, in the
  footer ink, as slot builds it) and the gauge's fill turns green
  (`CHARGING_FILL` in `battery.rs`, noted as a change in the copied file).
- Tests: `status.rs` unit tests for the file, `shelf_charging` golden.
- CI: the armv7 job (release build, qemu tests, zip) runs only for pushes to
  `main` and manual runs; pull requests and other branches run the desktop
  job.

## 0.4.0: core picker (GBA)

- START on a GBA cart opens slot's core picker (`core_picker.rs`, copied;
  `core_scene.rs`, adapted from slot's app): the cart's lid lifts off its
  board, the chip hops between mGBA and gpSP, A keeps, B cancels.
- `cores.rs`: Onion 4.3.1-1's per-game core file (read, write, default from
  `launch.sh` as Game List Options does). Hold A's `core_for` uses it.
- `slot-mini-store::Core` (slot's, with Onion's libretro names);
  `slot-mini-ui`: slot's `Refusal`, the core chip faces restored in
  `board.rs`, board and lid layout exported.
- `Canvas::blit_turned`: `Draw::Turned` drawn in software.
- The test card's GBA system runs mGBA, as 4.3.1-1 does, with mGBA, gpSP and
  Gambatte cores present.
- Tests: `cores.rs` unit tests (file format, defaults, other settings kept),
  `tests/cores.rs` (the whole flow, cancel, Game Boy and missing cores, two
  goldens), the turned blit.

## 0.4.1: the save goes with the game

- When the core picker changes a game's core, `cores::carry_save` copies its
  in-game save (`Saves/CurrentProfile/saves/<core>/<rom>.srm`) to the new
  core, keeps a different save it replaces as `.bak_<time>`, and sets the new
  core's auto state aside, as Onion's `transfer_mgba_save.sh` does. If the
  save cannot be carried, the core is not changed.
- Notices: "Save carried over to gpSP", or "Now runs on gpSP" when there was
  no save to carry.
- Tests: `cores.rs` (carry, backups, empty and missing saves), and the
  picker carrying a save there and back (`tests/cores.rs`).

## 0.4.2: idle power

- Reported on the device: idling on the shelf warmed the handheld and ran
  the battery down. Every frame was drawn and shown at 60 fps even when
  nothing moved.
- `App::render` returns whether the frame changed (draw list and the
  renderer's texture generation compared with the last frame drawn into
  that canvas); unchanged frames are not rasterised.
- `main.rs`: on the device, unchanged frames are not presented, and after 30
  of them with no button held the loop waits on the button device
  (`Backend::wait`, `Evdev::wait`) for up to 100 ms per tick.
- Idle CPU, release build, device backend on a file framebuffer, 10 s:
  0.65 s before, 0.01 s after (x86; the Mini Plus is many times slower, so
  the saving there is larger in proportion of its CPU).
- Tests: `an_idle_shelf_is_not_drawn_again` (unchanged frames skipped, a
  press redraws, the kept frame equals a full redraw). The core picker
  tests now wait for its faces thread in real time instead of relying on
  slow frames.

## 0.4.3: sound test and player diagnostics

- Reported on the device: Sounds on, but no sound. slot has no menu sounds
  (only insert, eject, and the label printer's buzz and tear), so only the
  insert and eject clips are expected; the report is that they are silent.
- Turning Sounds on in MENU plays the insert clip at once, as a test.
- `ffplay` runs from `.tmp_update` (as Onion's video player app runs it)
  with `-loglevel error` and its stderr in slot-mini's log; a waiter thread
  per clip logs a failed exit. A missing player is logged.
- Tests: `turning_sounds_on_plays_one`; the player test waits on its
  waiters.
- Next: read the log from the device and fix the cause.

## 0.4.4: the sound test reports on screen

- 0.4.3 on the device: still silent (games' sound fine). The cause has to
  come from the device, so the test now says it on screen: MENU's note
  shows "Sound test: playing..." and then how the player ended (`player
  finished (N s)`, `exit N: <its first error line>`, `ffplay not found`,
  `could not start the player: ...`). The player's whole output still goes
  to the log.
- `plate::line_ink`: a small-type line with its own width limit, so the
  note can be a sentence (slot's `word_ink` caps at 320 px and drops words).
- Tests: the player's report (`sound.rs`), and MENU showing a failing
  player's error (`the_sound_test_shows_how_the_player_ended`, golden
  `about_sound_test`).

## 0.4.5: sounds play in boot-launcher mode

- The 0.4.4 sound test on the device read `exit 127: .../ffplay: err...`:
  the loader could not find `ffplay`'s libraries. As the boot launcher,
  slot-mini runs as MainUI, whose library path (`miyoo/lib:/config/lib:/lib`)
  leaves out `.tmp_update/lib/parasyte`, where Onion keeps `ffplay`'s ffmpeg
  libraries. The player is now started with the library path Onion's
  runtime exports for apps and games.
- Test: `onions_player_gets_onions_library_path`.

## 0.4.6: idle power, again

- Reported: still warm and draining while idle, and with the screen off.
  With the screen off keymon stops every process (slot-mini included) and
  sets `powersave`, so that drain is the hardware left on (Wi-Fi above all;
  PLATFORM.md, Power).
- At start on the device, a governor left at `performance` or `userspace`
  goes back to `ondemand`, as Onion's runtime does after games
  (`cpufreq.rs`).
- Idle loop: after 5 s still it wakes once a second (was 10 times); held
  buttons are read with `EVIOCGKEY` (`Evdev::any_down`, `Backend::held`).
  Device backend, 10 s idle: 100 context switches before, 12 after.
- MENU's bottom line shows the CPU's governor and clock and slot-mini's own
  CPU use when it has nothing else to say (`Status::cpu`).
- Tests: `cpufreq.rs` (settle, leave alone, describe, own use), the key
  bitmap (`evdev.rs`), `menu_shows_the_cpu_state` (golden `about_cpu`).

## 0.4.7: hotkeys, and sounds on time

- In games: MENU with any other button (in any order, the volume keys
  included, MENU held for any time) is a hotkey and is left alone; tap and
  hold are decided when MENU is released. The helper refreshes which
  buttons are down from the kernel (`Evdev::down_buttons`) before each
  batch of events. Volume keys are mapped (`Button::VolumeUp/Down`).
- Sounds: the insert clip plays at `SEATED_AT - lead` as slot does (it
  played when the cart started moving). A player is kept ready on a FIFO
  (`Player::warm`, `prepare`, `close`) so a clip starts at once; stopped
  with its process group on exit or when sounds go off; leftovers cleared.
- Tests: MENU gestures (`ingame.rs` unit and `menu_hotkeys_never_open_the_menu_or_eject`),
  the key bitmap, the warm player (FIFO hand-over, close, stale players),
  `the_insert_sound_lands_as_the_cart_seats`.

## 0.5.0: Onion's development build, alongside 4.3.1-1

- `onion.rs`: what the installed Onion offers (`reset_flag` from
  `runtime.sh`, `switcher_overlay` from `bin/gameSwitcher`), logged at start.
- Hold A on the development build touches `/tmp/reset_game` and writes the
  normal command (the runtime adds `/tmp/reset.cfg`); 4.3.1-1 unchanged.
- In-game "Game Switcher" row: with the overlay, RetroArch is thawed but left
  paused, `.tmp_update/.runGameSwitcher` is written and
  `gameSwitcher --overlay` runs (`OnionSwitcher`); the helper ignores MENU
  until it exits, then touches `/tmp/state_changed`.
- GBA default follows Onion's `launch.sh` (gpSP on the development build),
  through the existing `cores::default_core`.
- Settings store `boot_launcher` and (fixed) `ingame_menu`. At start on the
  device, `switch::keep` re-installs the shim after an Onion update and the
  shelf shows a notice.
- Tests: `onion.rs` (stable, development, none),
  `hold_a_on_the_development_build_sets_the_runtimes_flag`,
  `the_game_switcher_row_hands_over_to_onions_overlay`,
  `an_onion_update_is_followed_by_installing_again`, settings round trip.

## 0.5.1: slot's boot screen

- MENU -> Boot screen: slot / Onion (`bootscreen.rs`, `Row::BootScreen`,
  `boot_screen` setting). slot's wordmark (`assets/bootlogo.bmp`, slot's
  `card/System/bootlogo.bmp`) on its ground at 640x480, written to Onion's
  theme overrides; the player's own override kept and restored; put back at
  start after "Reset theme overrides".
- MENU rows 36 px apart (were 42) so six rows and the note line fit.
- Tests: `bootscreen.rs` (image, on/off, the player's screen, reset),
  `menu_puts_slots_boot_screen_in_onions_overrides` (golden
  `about_boot_screen`).

## CI: armv7 tests on pull requests

- 0.5.1's run on `main` failed `the_label_printer_prints_and_applies` on
  armv7: the printer was still printing when the golden was taken. The
  test waited a fixed 200 frames (about 2 s of real time); under qemu on a
  loaded runner the prints took longer. Reproduced locally by loading the
  CPU, and fixed: `Driver::wait_until` waits for a state for up to a minute
  of real time (label service, core picker, updater, sound test).
- `ci.yml`: the armv7 job also runs on pull requests, tests only, in the
  test profile. Failed goldens from the armv7 run are uploaded.

## 0.5.2: slot's shutdown screen

- The boot screen setting also writes slot's shutdown screen ("Powering
  Down" on black, slot's menu type) as Onion's `Screen_Off.png` and
  `Screen_Off_Save.png` overrides (`bootscreen::Screen`). Each screen is
  installed, kept and restored on its own; `keep` adds the new ones at start
  for 0.5.1 players who had the boot screen on.
- MENU row renamed **Splash screens: slot / Onion**.
- Tests: `bootscreen.rs` (both images, on/off with the player's screens,
  reset, the 0.5.1 upgrade), `menu_puts_slots_screens_in_onions_overrides`
  (golden `about_splash_screens`).

## 0.5.3: README and the slot submodule

- README rewritten for players first: banner, badges, a demo GIF, a
  highlights list, and credits that say what came from slot and where.
- `docs/media/demo.gif` and `docs/media/banner.png` are made from the app:
  `scripts/record-demo.sh` runs the ignored test `tests/demo.rs`, which
  drives the app headlessly on a card of homebrew titles and writes raw
  frames for ffmpeg; `scripts/banner.py` composes the banner from a still
  of the same run, the wood wallpaper and Open Sans.
- The `reference/slot` submodule is gone. Copied files still name slot's
  commit (`e66715d`); `scripts/copy-from-slot.sh` now clones slot under
  `target/slot` (or uses `$SLOT`). CLAUDE.md, PROMPT.md and
  DESIGN-PARITY.md updated to match.
- The README no longer says nothing has run on hardware: the maintainer has
  been testing on a Mini Plus since 0.1.1.

## 0.6.0: the Recents shelf

- slot's Recents shelf (roadmap item 1 of 5). `settings::Recents` keeps the
  last ten games launched from slot-mini in `data/recents.txt`, in slot's
  format, newest first; `launch::hand_off` records every launch, shown or
  not. `ShelfKind::Recents` is first in the shelf order and keeps the played
  order instead of sorting.
- **X** on the Recents shelf takes the cart off it (slot's `forget_recent`):
  the next cart is selected, and when the last one goes the cart's own
  system shelf comes up.
- **MENU → Recents: On / Off** (`recents` in settings.txt, on by default;
  the maintainer's choice, slot's is opt-in). Off hides the shelf and keeps
  the list. A shelf that goes away leaves its cart selected on its system's
  shelf (`App::restock`).
- MENU now has seven rows: the credits and rows sit a little closer (22 and
  33 px pitch) so the note line still clears the footer. The `about*`
  goldens were redrawn.
- Tests: `tests/recents.rs` (order, X, the MENU row, a launch; goldens
  `shelf_recents_named`, `about_recents`), unit tests for the list and the
  shelf order.

## 0.6.1: per-shelf wallpapers

- slot's shelf wallpapers (roadmap item 2). `wallpaper::of_shelf` finds
  `Wallpapers/<shelf>.png` by shelf key in any case (`gba`, `gbc`, `gb`,
  `favorites`, `recents`), and `wallpaper::pick` leaves those files out of
  the shuffle. No new setting (decision 58).
- `App::load_shelf_grounds`: the wallpaper of the shelf on screen at
  start-up is decoded before the first frame; the others go to
  `WallpaperLoader`'s thread and are uploaded as they land
  (`take_shelf_grounds`). `App::ground()` is the shelf's own wallpaper, else
  the random one; the shelf background and MENU both use it. The studio has
  its own cutting mat and is unchanged.
- Tests: `tests/shelf.rs` `a_shelf_named_wallpaper_is_shown_on_its_shelf`
  (GBA keeps the random one, GBC shows `gbc.png`, starting on GBC has it on
  the first frame; golden `shelf_gbc_wallpaper`), unit tests in
  `wallpaper.rs` for case-insensitive names and the shuffle. The `about*`
  goldens were redrawn for the version.
- Roadmap: logo re-tint is held back at the maintainer's request and stays
  on the README roadmap; next are the print-and-tear and apply animation
  (0.6.2) and the MENU sticker (0.6.3).

## 0.6.2: print, tear and apply

- slot's label printer scene (roadmap item 3). `studio.rs` gains slot's
  tray, light, zoom, shuffle and apply-stage code unchanged; `studio_ui.rs`
  ports `draw_studio_sheet`, `draw_slip` and the top half of
  `draw_apply_cart`. Prints drop from the printer one at a time, the light
  is green while printing and blue while fetching, the held slip zooms, and
  A peels the old label, tosses it, lifts the new one off its slip and rolls
  it onto the cart. Buttons are ignored until it lands, as in slot.
- `slot-mini-ui` copies slot's `sticker_curl.rs` and `liner.rs`;
  `slot-mini-gfx` adds `Canvas::blit_quad` and draws `Draw::Quad`.
- Performance (x86-64 host, release, `examples/perf.rs`): a full studio
  frame 0.31 ms; a curled 205x106 sticker (26 strips) 0.48 ms flat,
  0.51 ms peeling, 0.56 ms tossed. Not yet measured on the device
  (DEVICE-TESTING section 16). Decision 59.
- Tests: `tests/label_service.rs` steps through the scene with goldens
  `studio_printing`, `studio_printer`, `studio_slip_picked`, `studio_peel`,
  `studio_to_cart`, `studio_applied`; unit tests for `blit_quad`.

## 0.6.3: the MENU sticker

- slot's About sticker on MENU (roadmap item 5, decision 60). `slot-mini-ui`
  copies slot's `sticker.rs` (slot-mini's wording, no wordmark) and
  `barcode.rs`, and slot's `assets/sticker.png`. MENU draws it at 0.75
  scale over its rows and peels it in over 600 ms (`about::PEEL_MS`); the
  face is made again when the battery changes, as slot's `sync_about` does.
- `slot_mini_ui::curl_runs`: `joined` draws the flat part of a curl as one
  quad (exact; the studio uses it too), `wider` takes strips n at a time.
- `Canvas::blit_quad` is faster: each row's run is found from the edges
  instead of testing the bounding box, and the texture steps in fixed point.
  Studio sticker (host): 0.18 ms flat, 0.30 ms peeling, 0.39 ms tossed (was
  0.48-0.56 ms).
- Performance (x86-64 host, release, `examples/perf.rs`): MENU frame while
  peeling 2.3 ms average, 2.7 ms worst; flat MENU 0.9-1.1 ms. The worst
  shelf scroll frame on the same host is 3.4 ms. Not measured on a device
  (DEVICE-TESTING section 17).
- Tests: `tests/extras.rs` adds golden `about_peel`; MENU goldens are taken
  after the peel. Unit tests for the strip joining and the serial's check
  character.

## 0.6.4: MENU's Settings page, online labels on

- MENU's first page is Settings, Check for updates and Exit to Onion;
  Settings opens Sounds, In-game menu, Recents, Boot launcher, Splash
  screens and Online labels (decision 61). B goes back a page; MENU closes.
- slot's label service is on by default under the new `online_labels` key;
  the old `label_service` key is ignored. Tests' rig writes
  `online_labels = off` so only `tests/label_service.rs` goes online (to a
  local server).
- Fix: label writes each use their own temporary file. The background
  fetch and the studio's apply shared `<label>.part`, so writing one cart's
  label at once could fail with "No such file" (seen in CI as
  `the_label_printer_prints_and_applies`); unit test
  `concurrent_writes_to_one_label_do_not_collide`.
- Tests: new golden `about_settings`; MENU tests step into Settings. Not
  checked on a device (DEVICE-TESTING section 18).

## 0.6.6: only `v<x.y.z>` is an update

0.6.5 was the sync core's release (brief 1, `docs/sync/PROGRESS.md`);
nothing in the launcher changed in it.

- Check for updates takes a release only when its tag is exactly
  `v<x.y.z>` (`update::device_tag`, decision 78): the PC app's
  `pc-v<version>` releases now share the repository. Unit test
  `only_a_plain_v_tag_is_a_device_release`. Nothing else on the device
  changes: the only goldens that moved are the eight `about*` ones whose
  sticker prints the version, and the shared code the PC app uses is
  behind the `pc` feature, which the device build leaves off.
- The PC app (`crates/slot-mini-pc`, brief 2) has its own progress file,
  `docs/pc/PROGRESS.md`.

## 0.7.0: sync with slot-mini PC, and the grid view

Brief 4 (`docs/briefs/04-device-sync.md`); its own progress file is
`docs/sync/DEVICE-PROGRESS.md`, and the decisions are #101 to #118.

- The Miyoo is a sync client (`crates/slot-mini/src/sync.rs`): MENU ->
  Settings -> Sync (pair, Auto sync, Unpair), MENU -> Sync now, a status
  icon beside Wi-Fi, and automatic syncs at start, on a poke from the
  PC, before a launch (capped at 1.5 s from the press) and after a game
  (the in-game helper's `--push` in app mode). Unpaired, nothing runs
  and nothing on the screen differs.
- The grid view: R2, or MENU -> Settings -> View, kept per shelf in
  `data/views.txt`. The scrolling shelf is still the default.
- Settings scrolls (seven rows shown).
- Tests: `sync.rs` (the pages and Sync now against a local hub),
  `sync_cycle.rs` (the real binary in the fake runtime: start, poke,
  launch, helper push, shutdown), `sync_budget.rs` (memory during a
  96 MB transfer), `device_grid.rs`. Every carousel golden is
  byte-identical; the five `about*` goldens that show the Settings list
  moved for its new rows.
- Figures (decision #117; qemu-armv7 and x86-64, no device): first frame
  341 to 385 ms with 207 carts (0.6.6: 336 to 388); grid 2.5 ms a frame
  on average with none over 16.7 ms; peak memory 37.5 MB scrolling a
  shelf, 36.8 MB in the grid, 36.3 MB during Sync now; the binary grew
  by 373 KB to 5.65 MB.
- The PC app is 0.2.1: it shares the grid, whose row height is now worked
  out once a frame, not once a cart. Nothing else in it changed and its
  goldens are the same.

## 0.8.0: X, Y, L2 and R2 in a game

Asked for by the maintainer; decisions #119 to #125. Not yet tried on a
device (DEVICE-TESTING.md section 21).

- MENU -> Settings -> Buttons, a page in slot's menu: one row for each
  of X, Y, L2 and R2 (Game button, Speed up (hold), Speed up (toggle),
  Save state, Load state) and Speed (2x, 3x, 4x, 6x, 8x, Max). Defaults:
  X saves a state, Y loads it, L2 toggles speed up, R2 speeds up while
  held, 2x. Kept in `data/settings.txt` (`button_x`, `button_y`,
  `button_l2`, `button_r2`, `speed_up`), written only once changed.
- `crates/slot-mini/src/buttons.rs`: the settings, and what a launch
  writes into RetroArch's folders (a game override with
  `fastforward_ratio` and `remap_save_on_exit = "false"`, a game remap
  that unmaps the mapped buttons from the core), journalled in
  `data/buttons-undo.txt` first and undone key by key when the game ends
  (the helper) or at slot-mini's next start (after a power cut).
- The in-game helper (`ingame.rs`) acts on the buttons with RetroArch's
  network commands (`SAVE_STATE`, `LOAD_STATE`, `FAST_FORWARD`), not
  while MENU is held or slot's menu is open. It now also runs with the
  in-game menu off when a button is mapped (`--no-menu --buttons ...`),
  leaving MENU to Onion, and writes its pid to
  `/tmp/slot-mini-ingame.pid` so a new start can stop a stale one before
  undoing its files.
- Tests: `tests/buttons.rs` (14: the files written and undone in every
  case found, the menu page with goldens, the real helper beside a fake
  RetroArch hearing the commands and undoing the files, a stale helper
  stopped), eight more overlay tests in `tests/ingame.rs`, unit tests in
  `buttons.rs` and `settings.rs`. The `about*` goldens that show the
  Settings list moved for its new row, and those that show the sticker
  for the new version; no carousel golden changed.
- The PC app is untouched (still 0.2.1).

## 0.9.0: battery (sleep under the in-game menu, Wi-Fi switch)

The maintainer's Miyoo was lasting one to two hours. A read of slot-mini
against Onion 4.3.1-1's keymon and batmon found three things of
slot-mini's own, and the maintainer asked for a Wi-Fi switch with them.
Decisions #126 to #130; PLATFORM.md, Power, Battery and Wi-Fi. **None of
it has been tried on a device** (DEVICE-TESTING.md section 22).

- **The device can sleep with slot's in-game menu open.** The menu held
  the buttons, so Onion's sleep timer could never take them: a Miyoo put
  down on the menu stayed lit with the game stopped until it was flat.
  `crates/slot-mini/src/doze.rs` (new) decides, each time round the
  helper's loop, whether the buttons are held and whether Onion's
  `stay_awake` flag is set; `ingame.rs` acts on it. After Onion's own
  sleep timer of quiet the helper lets go and keymon sleeps and powers
  off as usual; the first button afterwards brings the menu back.
  `Evdev::grab` now says whether the grab was got. The helper also polls
  an open menu four times a second, not fifty, once it has been left
  alone for two seconds.
- **Onion's low-battery icon is not drawn over slot-mini.** Below 15%
  batmon painted it into the framebuffer about sixty times a second.
  slot-mini sets Onion's `hasBatteryDisplay` flag while it is on screen
  on the device (`status::battery_display`).
- **MENU -> Wi-Fi: On / Off**, on the Miyoo, above Exit to Onion.
  `crates/slot-mini/src/wifi.rs` (new) turns Onion's `wifi` key, tells
  keymon and runs Onion's `update_networking.sh check` in the
  background. With it off, Sync now, Check for updates and pairing show
  "Wi-Fi is off": A turns it on, waits for a route (up to 40 s) and
  carries on, B cancels. `Status` grew `wifi_switch`, `set_wifi` and
  `online`, with defaults, so the PC and the tests' `FixedStatus` have
  no row.
- **Online labels remember what they learned.** At every start the
  background fetch read each unlabelled ROM in full for its CRC32 and
  asked the service again, even for carts it was known to have nothing
  for. `crates/slot-mini/src/art/memo.rs` (new) keeps
  `App/slot-mini/cache/art/labels.memo`: each such ROM's checksum by
  path, size and time, the carts the index had nothing for (tied to the
  host and to the index's ETag or checksum), and when the index was last
  checked. While every cart left is a remembered miss and the check is
  under a day old, a start opens no ROM and makes no request. A 5xx, 408
  or 429 for an image now ends the fetch as a lost network does, so it is
  never remembered as a miss. The label printer does not use the memo.
- Tests: `art::jobs` and `art::memo` (22 unit tests with a counted fake
  host and ROM reader), one more in `tests/label_service.rs` against the
  local server, `doze.rs` (13 unit tests of the hold and the flag),
  `wifi.rs` (the key, the route, a stand-in for Onion's script),
  `status.rs`, and `tests/wifi.rs` (7: the row, the prompt from Check for
  updates and Sync now, B, the timeout, a switch that cannot be turned)
  with four new goldens (`about_wifi_*`). The helper's loop itself
  (`ingame::run`) is not under test: `Doze` is, and the loop is thin.
  The goldens that show the MENU sticker moved for the new version
  (`about*`, `buttons_page*`, `sync_page*` and the sync progress pages);
  no carousel, grid or PC golden changed.
- The PC app is 0.2.2: it runs the same label fetch, so it gets the memo
  too (under its own library; the memo is not synced). Nothing else in
  it changed, and it has no Wi-Fi row.

## Open questions

- Battery (0.9.0), all for the device test, section 22: does keymon sleep
  the device within its sleep timer plus 15 s of the menu being let go,
  and is the menu drawn again on waking; does `update_networking.sh
  check` bring Wi-Fi down and up from slot-mini in both app and
  boot-launcher mode, and how long does joining take; does the red
  battery icon stay away below 15%? And is the one to two hours measured
  in play, or with the device put down between sessions? The second
  points at Wi-Fi with the screen off, which the new switch answers; the
  first would be the battery itself or the core's clock, neither of which
  is slot-mini's.


- Buttons (0.8.0), all for the device test, section 21: are RetroArch's
  per-game override and remap read from the folders slot-mini writes to
  (`<core name>/<rom name>.cfg` and `remaps/<core name>/<rom name>.rmp`)
  on both Onion builds; does a `FAST_FORWARD` command toggle as the
  hotkey does; and does the 100 ms gap between two of them hold up on a
  quick tap of R2?

- Sync: how long does the pull before a launch really take on the
  Miyoo's Wi-Fi, and does the helper's push finish before Onion's menu
  is back? (Device test, section 19.)
- The grid: is a held Down smooth with a couple of hundred carts, and
  where does VmHWM end up? (Device test, section 20.)

- On the development build: does the overlay Game Switcher started from
  slot-mini's menu draw and resume as from Onion's MENU? (Device test.)

- Audio: does spawning Onion's `ffplay` with `libpadsp.so` play the clips
  promptly and release the device before RetroArch starts? (Device test.)
- Cart Studio looks for a `Games/` folder beside `Labels/`; Onion has `Roms/`.
  The README documents two workarounds; Cart Studio's source is not in the
  slot repo (its `web/` folder is the Gamebit companion), so this could not
  be checked.
- Does Onion's `mount_main_ui` pick up the shim immediately after an install
  from app mode (the replaced file shows as deleted in mountinfo), or only at
  the next boot? Either is safe; DEVICE-TESTING.md asks.
- slot's `house_label.rs` GB label size (1024x901) disagrees with its label
  well (1024x914); one of slot's own tests fails upstream at e66715d.
- slot's art service (`art.slot-cfw.fyi`) has not approved third-party use;
  the client ships disabled.
