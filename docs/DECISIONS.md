# Decisions

Calls made without asking, and why. Newest last.

1. **Run as an app first, boot launcher by opt-in.** The release zip only adds
   `App/slot-mini/`. The boot switch is a setting inside the app. (Brief.)
2. **Never run under a process name starting with `MainUI`.** Onion's keymon
   treats such a process as MainUI and steals MENU, SELECT, Y and L1 (see
   `PLATFORM.md`, Input). The boot shim re-executes itself through `/bin/sh`
   before starting slot-mini.
3. **Hold A does what Onion's own "Reset game" does.** On released Onion
   that is RetroArch run directly with `--appendconfig .tmp_update/reset.cfg`
   and the core Game List Options would pick; where the core is chosen at
   run time (Onion's development branch) the runtime's `/tmp/reset_game`
   flag is used instead. (0.1.0 used only the flag, which released Onion
   does not have; found on a device.) Either way slot-mini stays out of
   RetroArch's own config.
4. **In app mode a game returns to MainUI, not slot-mini.** Onion has no hook
   to bring an app back after a game. slot-mini remembers the cart and opens on
   it next time. As the boot launcher it returns straight to the cart.
5. **Recents are written by slot-mini** in the stock record format, to the file
   Onion's readers use (`recentlist-hidden.json` if it exists, else
   `recentlist.json`), newest first, deduplicated by ROM, at most 50 lines.
6. **Sound is off by default.** A static binary cannot use `libpadsp.so`;
   the only route found is spawning Onion's `ffplay`. It is unproven on
   hardware, so it is opt-in until `DEVICE-TESTING.md` confirms it.
7. **No charging bolt.** On the Mini Plus charging state needs a process spawn
   (`axp_test`); not worth it on the launcher's hot path.
8. **`theme.txt` uses slot's `key = value` config format.** slot itself has no
   `theme.txt`; its theme is the Dark/Light appearance setting. slot-mini reads
   `appearance` and a few colour overrides from `theme.txt` with slot's own
   `ini.rs` parser.
9. **Reference images come from slot's site media**, not slot's render tests,
   because slot's headless GL surface is macOS-only and the brief forbids
   building slot.
10. **Keep slot's `Draw` list as the drawing seam.** slot-ui already emits
    display lists over CPU-built textures, so copied layout code runs
    unchanged against a software rasteriser. slot's layout `Canvas` (a size)
    is imported as `Stage` so that the pixel buffer can be called `Canvas`,
    as the brief asks.
11. **ROM extensions follow Onion, not slot.** slot only lists `.gba`, `.gb`
    and `.gbc`; slot-mini lists what Onion's `Emu/<sys>/config.json` accepts
    (`bin`, `zip`, `7z`, `dmg` too), so nobody has to unpack or rename games.
    Header-based shell colours only work for unpacked ROMs; zipped ones get the
    platform's default shell.
12. **One level of subfolders is scanned** under `Roms/<sys>/`, skipping
    Onion's `Imgs/`. Labels still match by file name, as in slot.
13. **Faces are pre-scaled in the worker threads.** Every cart face is built
    at full size and at slot's side scale (0.78) off the main thread; the
    renderer draws whichever matches, and only moving carts use
    nearest-neighbour scaling. A smooth resize on the main thread cost ~94 ms
    per cart under qemu-armv7.
14. **Every frame waits for the cart faces it shows**, up to 500 ms, as
    slot does. (0.1.0 waited only on the first frame; on the device, letter
    jumps and shelf switches then flashed every cart as its label colour.)
    A jump now pauses briefly (about 50 ms under qemu-armv7) instead.
15. **Copied slot code is kept rustfmt-clean.** slot formats with default
    rustfmt; renaming `slot_store` to `slot_mini_store` makes a few lines
    too long, and rustfmt re-wraps them. Nothing else in copied code is
    reformatted.
16. **Unsafe file names are refused, not escaped.** Onion's runtime parses
    the command with `awk` and `:`-splitting; a name with `"`, `` ` ``, `\`,
    `:` or control characters cannot round-trip. slot-mini shows "Rename this
    file to launch it" instead of writing a command Onion would mangle.
17. **Recents lines slot-mini cannot parse are kept as they are**, so a
    damaged line is never lost by a launch from slot-mini.
18. **Exit code 10 means "start Onion's MainUI"** for the boot shim (MENU →
    exit to Onion). Any other non-zero exit is treated as a failure by the
    shim, which also falls back to MainUI.
19. **slot's GB house-label size is kept as slot has it (1024x901)**, though
    slot's own test expects the 223x199 label well's shape (Cart Studio's
    1024x914); the test fails in slot at e66715d and is ignored here with
    that note. Labels are scaled to cover and centre-cropped, so either size
    shows correctly.
20. **The on-device studio is drawn in software.** slot's state machine and
    layout (`studio.rs`, `studio_view.rs`) are copied unchanged; the cart is
    tilted once in software and chips are drawn as discs. Until 0.6.2 printed
    labels were plain slips; the print and apply animations came in 0.6.2
    (decision 59).
21. **The label printer row is always shown.** With the service off it says
    labels can be made in Cart Studio on a computer; without Wi-Fi it says
    the printer needs Wi-Fi (slot hides the row without Wi-Fi).
22. **A recoloured text label is saved as a label file** on closing the
    studio, as slot does, so Cart Studio sees the same label. Recolouring a
    logo label needs the logo image, which only exists while the studio has
    fetched it; outside that the Label Color row is slot's but has no effect
    once closed.
23. **MENU opens About** with four rows: Sounds, In-game menu, Boot launcher
    and Exit to Onion. Exit to Onion returns to MainUI as an app, and asks the boot shim
    for Onion's MainUI (exit code 10) as the boot launcher.
24. **The shim falls back on L2 held**, not MENU: Onion already uses MENU
    held at boot to skip auto-resume, and MENU is pressed in games to leave
    them, so it could still be down when the launcher restarts. L2 is
    otherwise unused on the shelf. A `DISABLED` file next to the backups also
    works, as in Open MainUI's wrapper.
25. **Backups live in `.tmp_update/slot-mini/stock/`**, not in the app
    folder, so deleting the app never deletes them. Each is stored as a file
    named `MainUI` so keymon still recognises Onion's menu when it runs.
26. **Installing refreshes a backup from a genuine binary** (one without the
    shim's marker). After an Onion update restores its own MainUI, the next
    install backs up the new one; a restore never replaces a binary that is
    not the shim.
27. **With no original left, the shim runs slot-mini once more and then
    gives up** (exit 1), and Onion's loop tries again, rather than looping on
    `exec` inside one run.
28. **On exit, the last frame is left on framebuffer page 0 and shown
    there.** Onion's programs assume page 0 (`display_reset()` sets
    `yoffset = 0`), and its in-game Game Switcher draws there. 0.1.0 exited
    on whichever page its last frame used, which could leave the Game
    Switcher drawing to a hidden page: a black screen that still took input.
29. **slot's in-game MENU only for games slot-mini launches** (0.2.0, the
    maintainer's choice). A helper started with the game takes MENU through
    Onion's `/tmp/disable_menu_button` flag; nothing of Onion's is replaced,
    and games started elsewhere keep Onion's MENU. "In-game menu: Off" in
    About turns it off.
30. **First version: menu and eject; the polaroid save-state switcher
    later** (also the maintainer's choice). Save and Load State use
    RetroArch's current slot, and RetroArch's own message confirms them.
31. **The game is paused with `PAUSE_TOGGLE` and then frozen with
    `SIGSTOP`.** Pausing alone may let RetroArch redraw over the menu;
    freezing alone may leave audio running. A panic hook, the signal handler
    and the main loop all thaw RetroArch before the helper exits, and
    slot-mini clears any helper or flag left behind each time it starts, so
    MENU can never stay taken from Onion.
32. **The in-game menu is drawn on every framebuffer page** (0.2.1). The
    page RetroArch shows next cannot be known for sure; covering all of
    them (at most a few 640x480 pages) is cheap and always visible.
33. **The input device is grabbed while the in-game menu is open, and rows
    act on release** (0.2.1). Without the grab RetroArch reads the menu's
    presses when it thaws. POWER resumes the game, since keymon cannot see
    it while the device is grabbed.
34. **The eject starts on the first frame shown** (0.2.1). Its clock and
    sound used to start when slot-mini started, so the time spent loading the
    shelf ate the animation and only the last frames, or none, were seen.
35. **Updates only when asked, only numbered releases** (0.3.0). No
    background traffic, and the rolling `main-latest` build is for people
    who unzip it on purpose.
36. **An update must prove itself before it replaces anything.** SHA-256
    against GitHub's digest, CRCs, then the new binary has to run on the
    device and report the promised version. The replaced files are kept in
    `update/previous/`, and a failed swap puts them back. `data/`, `cache/`
    and `update/` can never come from a zip.
37. **Restart by `exec`, not by exiting.** Exiting would drop to Onion's
    menu in app mode and run the shim's fallbacks in launcher mode; `exec`
    keeps the PID and the arguments, so either mode carries on.
38. **Charging is read from batmon's `/tmp/.axp_result`, not by running
    `axp_test`** (0.3.2). batmon already runs it and rewrites the file within
    a second of the charger going in or out; reading a small file in memory
    every 2 seconds costs nothing. The gauge turns green while charging, as
    the maintainer asked; slot only shows the bolt.
39. **The armv7 build runs only on `main`** (maintainer's choice). Pull
    requests and branches get the desktop job (fmt, clippy, every test, the
    shim tests); the slow cross build, qemu tests and zip run where a release
    is published. An armv7-only failure therefore shows up after merging, and
    stops that release; **Run workflow** runs the armv7 job on a branch first.
    *Changed in #54.*
40. **The core choice is Onion's per-game file, not slot's** (0.4.0). Onion
    applies `.game_config/<rom>.cfg` to every launch through `launch.sh` and
    shows it in Game List Options, so the two can never disagree. mGBA is
    the default, as the maintainer asked and as 4.3.1-1 ships; choosing it
    removes the file, like "Restore default core".
41. **GBA only, START opens it** (0.4.0, the maintainer's request). slot
    also offers mGBA or Gambatte for Game Boy carts; that is a small step
    later. START was free on slot-mini's shelf and is slot's button for it.
42. **(0.4.0, replaced by 43) Say that saves are per core, move nothing.** RetroArch keeps mGBA and
    gpSP saves apart; copying or converting them is Onion's business (its
    development branch has a transfer script), so slot-mini only tells the
    player when the core changes.
43. **Carry the save when the core changes** (0.4.1, the maintainer's choice
    among: carry on switch, point gpSP at mGBA's folder with a RetroArch
    override, or stop sorting saves by core). It is what Onion's own
    transfer does, touches no Onion or RetroArch settings, and keeps every
    replaced save and auto state as a backup. It only happens when the
    switch is made in slot-mini.
44. **An unchanged screen is not drawn, and an idle launcher sleeps**
    (0.4.2, after the device ran warm idling on the shelf). Each frame's draw
    list and texture generation are compared with the last; an identical
    frame is neither rasterised nor shown. After half a second of that with
    no button held, the loop blocks on the button device for up to 100 ms
    instead of running at 60 fps. Measured with the release build on the
    device backend: 0.65 s of CPU per 10 s idle before, 0.01 s after.
45. **Put the governor back to `ondemand` at start, and show the CPU in
    MENU** (0.4.6, after the device still ran warm while idle). It is what
    Onion's runtime does after every game, only when the governor is one
    that pins the clock (`performance`, `userspace`), and only if the kernel
    offers `ondemand`. The CPU line lets the next report say whether the
    heat is slot-mini or the system.
46. **Idle wake-ups once a second after 5 s** (0.4.6). The clock moves by
    the minute and the battery is read every 2 s; a press still wakes the
    loop at once. Held buttons come from the kernel's key state, so a lost
    release can never keep the loop at 60 fps.
47. **MENU hotkeys belong to Onion and RetroArch** (0.4.7, the maintainer's
    request). Any other button with MENU, in any order, makes it a
    combination; the hold (eject) is decided on release, so a hotkey after
    a long MENU press never ejects. The price: the eject now happens when
    MENU is let go, not at 0.7 s.
48. **Sounds on slot's timing, from a player kept ready** (0.4.7). Without
    a warm player Onion's `ffplay` spends its start-up loading libraries,
    which put the clip well after the moment it belongs to. A parked player
    costs a few megabytes of memory and no CPU, and is only kept while
    sounds are on.
49. **Support Onion's development build by feature, not by version** (0.5.0,
    the maintainer's request; 4.3.1-1 stays supported). The development
    build's version string changes with each build, and a feature may land
    on stable later; looking for the runtime's `/tmp/reset_game` and the
    Game Switcher's `--overlay` keeps working either way. Without them
    slot-mini does what it did on 4.3.1-1.
50. **Follow Onion's GBA default** (0.5.0, the maintainer's choice). On the
    development build that is gpSP; slot-mini reads it from Onion's
    `launch.sh` as before, so a game's own core (Onion's per-game file) is
    the only core setting there is.
51. **The Game Switcher row opens Onion's overlay where Onion has one**
    (0.5.0, the maintainer's choice). slot-mini runs it as keymon does
    (flag, `gameSwitcher --overlay` over the paused RetroArch) instead of
    quitting the game, so switching is as quick as Onion's own.
52. **Put the boot launcher back after an Onion update** (0.5.0, the
    maintainer's choice). Onion's updater replaces its MainUI binaries; the
    setting is now stored, and slot-mini re-installs the shim at its next
    start, keeping Onion's new binaries as the backups. The shim's
    `DISABLED` file (turned off at boot) is respected. The same release
    stores **In-game menu: Off**, which was not saved before.
53. **slot's boot screen through Onion's theme overrides** (0.5.1, the
    maintainer's request: minimal, black, the word "slot." as on the RG SP).
    The override wins over every theme and survives Onion updates, without
    touching Onion's or a theme's files; the player's own override is kept.
    It is slot's own boot logo, unscaled on slot's near-black, so it matches
    the original pixel for pixel. Onion's version text cannot be hidden from
    there. The firmware's Miyoo logo is left alone (it needs flashing). Off
    by default. MENU's rows moved closer together to fit the sixth row.
54. **Pull requests run the armv7 tests too** (after 0.5.1, the maintainer's
    request; replaces the PR half of #39). 0.5.1 failed on `main` in a test
    that only failed on the slower armv7 run, which held its release back.
    Pull requests now run every test under qemu with the test profile
    (about a minute to build; the release profile's fat LTO takes three),
    without the release binary or zip. Tests that wait on work done on
    threads now wait for the state with a one-minute real-time limit, not a
    fixed number of frames (`Driver::wait_until`).
55. **slot's shutdown screen under the boot screen's setting** (0.5.2, the
    maintainer's request, design left to us). It is slot's own: slot
    blacks the panel and centres "Powering Down" in its menu type while it
    shuts down, so that is drawn at 640x480 with slot-mini's copy of the
    same face. Onion's two shutdown screens (after the menu or an app, and
    after a game) get the same image, as slot says the same from a game.
    The row is now **Splash screens: slot / Onion**; the stored key stays
    `boot_screen`, so 0.5.1's choice carries over and the new screens are
    written at the first start. The low-battery screen stays Onion's: it
    says why the device is turning off.
56. **slot is no longer vendored** (0.5.3, the maintainer's request). The
    submodule only served the build-out; keeping it made every clone fetch
    slot. Provenance lives in each copied file's header (slot `e66715d`)
    and in the README's credits, and `copy-from-slot.sh` clones slot on
    demand. The README's demo uses homebrew titles rather than the test
    fixture's commercial ones, and is recorded from the app, not mocked up.
57. **The Recents shelf is slot-mini's own list, on by default** (0.6.0, the
    maintainer's choices). It holds the games launched from slot-mini, in
    slot's `recents.txt` format, not Onion's `recentlist.json`: X can then
    take a cart off the shelf without editing Onion's history, and the
    shelf means "what I played here". slot's shelf is opt-in; slot-mini's
    has a MENU row to hide it instead. Launches are recorded either way, as
    in slot.
58. **Shelf wallpapers are found by file name, with no setting** (0.6.1, the
    maintainer's choice). `GBA.png`, `GBC.png`, `GB.png`, `Favorites.png` and
    `Recents.png` in `Wallpapers/`, in any case, belong to their shelf and
    are left out of the random pick, so a shelf's picture never turns up on
    another shelf. slot chooses between Random, Shelf and a single file in
    its settings; slot-mini has no wallpaper setting, and a card without
    shelf-named files behaves as before. Each shelf wallpaper stays decoded
    (about 1 MB at 640x420), so five cost about 5 MB of the memory budget.
59. **The print and apply animations keep slot's curl** (0.6.2, the
    maintainer's choice: simplify the curl only where it is too slow). slot's
    `sticker_curl` strips, stages and timings are copied; the GPU quads
    become `Canvas::blit_quad`, two affine-mapped bilinear triangles. On the
    host the 26 strips of a curled sticker draw in about 0.5 ms and a whole
    studio frame in 0.3 ms, so by the ratios in PROGRESS the 8 px strips fit
    a 60 Hz frame on the A7 and are kept. If the device shows them too slow,
    widen the strips (fewer quads) before dropping the curl. While the scene
    plays every button is ignored, as in slot.
60. **MENU carries slot's About sticker, reworded** (0.6.3, the maintainer's
    choice of wording). slot's sticker replaces MENU's four info lines,
    drawn at three quarters of its size so the seven rows still fit (their
    pitch goes from 33 to 28 px). It reads "slot-mini for Miyoo Mini Plus",
    the battery and the version, then credits rewritten for slot-mini
    (design and art from slot by Brandon Kowalski and Markus, games run by
    Onion's RetroArch, Open Sans and Nerd Fonts, cart sounds from slot);
    slot's © line is kept as the original design's copyright. slot prints
    its git hash as the serial; slot-mini prints `SM` and the version with a
    Code 39 check character, so the sticker only changes with a release. The
    Anbernic wordmark is dropped. slot draws its sticker flat; slot-mini
    peels it in over 600 ms with slot's curl (the roadmap's "sticker curl on
    the menu screen"). The sticker is four times the studio's, so its 8 px
    strips are taken two at a time and the flat part is drawn as one quad
    (`slot_mini_ui::curl_runs`). If the device stutters, take more strips
    at a time (`CURL_GROUP`).
61. **MENU's settings go on a page of their own, and online labels are on**
    (0.6.4, the maintainer's call). MENU's first page holds Settings, Check
    for updates and Exit to Onion; Settings opens the six switches, and B
    comes back. slot's label service at `art.slot-cfw.fyi` is on by default
    and can be switched off on that page. Its key is new, `online_labels`:
    every settings write before 0.6.4 stored `label_service = off` although
    nothing could switch it on, so the old key is ignored rather than read
    as the player's choice.

## Sync core (brief 1, `crates/slot-mini-sync`)

Calls made while building the sync core. The rules themselves, and the
reasons for them, are in `SYNC.md`; these are the choices about how it was
built.

1. **The hub plans, the client carries out.** The client sends its
   manifest and the hub answers with the whole plan. One side holds the
   rules, so a Miyoo with an older build cannot disagree with the PC about
   what a sync does; a change of rules is a change of `PROTOCOL_VERSION`.
2. **`tiny_http` for the hub, `ureq` for the client, no async.** Both are
   blocking and small, and `ureq` is already in the device binary. The
   client asks `ureq` for no TLS: sync is LAN only and every request
   is signed.
3. **Requests are signed with HMAC-SHA256 from `ring`, not encrypted.**
   The key is made at pairing and shown to nobody; the six-digit code only
   lets the two people at the two screens see that they are pairing with
   each other. Encrypting a LAN transfer of the player's own files would
   cost the Miyoo time on every ROM for little.
4. **Deletions do not travel; Remove everywhere does.** A file missing on
   one side is indistinguishable from one not yet synced, and the cost of
   guessing wrong is a lost save. The one deletion that travels is asked
   for by name on the PC and kept as a tombstone until each device has
   applied it.
5. **A save conflict keeps both, and the hub's copy stays the save.** The
   device's copy is stored beside it on the PC, where there is a screen to
   choose on (`swap_conflict`, `dismiss_conflict`). Nothing is merged and
   nothing is dropped.
6. **A side lists the saves of games it does not have.** Without that, a
   ROM deleted on the PC and synced back would arrive and then overwrite
   the save that was waiting there, or need a second sync to pick it up.
7. **Names sync creates take the receiving side's spelling of the game.**
   Labels, art and saves find their game by its stem, and on a
   case-sensitive PC a save spelled as the Miyoo spelled it would not be
   found.
8. **16 MB of the card is never planned into** (`RESERVE`). Saves, states
   and Onion itself need room after a sync; a ROM that would cross the
   line is left out and reported.
9. **The property tests use a small seeded generator, not `proptest`.**
   The device job runs them under qemu, where a shrinking framework is
   slow, and a failing seed is printed and replayed with `SYNC_SEED`. No
   new dependency reaches the workspace for it.
10. **`Event::Finished` boxes its report.** The report is far larger than
    the other events, which are made once per piece of a transfer.
11. **Setting saves aside, favourites and shell parsing live in
    `slot-mini-store`** and are used by the launcher and by sync alike, so
    there is one implementation of each. The launcher's behaviour and
    goldens are unchanged.
12. **Windows is checked, not tested, in CI** (`cargo check` for
    `x86_64-pc-windows-gnu`). The desktop job is Linux; brief 3 brings a
    Windows build of its own.
13. **The client costs the device binary 258,624 bytes** (4.9%), measured
    by linking a call of every client entry point into the static armv7
    release binary. Brief 4 pays it; this brief links nothing into the
    launcher.

## Brief 2: the PC app (`docs/briefs/02-pc-app.md`)

62. **The PC app shares the device's app logic through the `slot-mini`
    library, behind a cargo feature.** `slot-mini-pc` depends on `slot-mini`
    with the feature `pc`; `Paths::pc` describes a PC library and
    `Paths::is_pc()` gates every PC behaviour at run time. Without the
    feature `is_pc()` is a constant `false`, so the Miyoo binary carries
    none of it. Considered: moving the state machine to a new `slot-mini-app`
    crate (a large move for brief 3 and 4 to rebase over, with no gain the
    feature does not give) and copying the app into the PC crate (two apps
    to keep alike). Cargo unifies features, so `cargo test --workspace` on a
    desktop builds `slot-mini` with `pc` on; the device tests still run the
    device paths because the gate is the `Paths` value. The armv7 job
    excludes `slot-mini-pc`, so it builds and tests the library as the
    device ships it. The parts of the library that only exist on the Miyoo
    (`ingame`, the `aplay` sound player, CPU governor, Wi-Fi switch, the
    update's exec) are `cfg(unix)`, so the library compiles for Windows.
63. **The PC app's own folder is `App/slot-mini-pc`.** `slot_mini_store::
    app_dir()` is a process-wide name (default `App/slot-mini`) the PC binary
    sets once at start. A library folder can then be an SD card's copy
    without the two apps reading each other's settings and caches.
64. **Window, input and sound.** `winit` 0.30 for the window (per-monitor
    DPI, fullscreen, focus events), `softbuffer` to present the 640x480
    canvas scaled on the CPU (the app already draws in software; a GPU
    surface would add a driver dependency for nothing), `gilrs` for
    controllers (XInput and DirectInput on Windows, evdev on Linux;
    positions come as South/East/West/North, which is what "by position"
    needs). SDL2 was the alternative: one dependency for all three, but a
    C library to build or ship as a DLL on Windows. The window and devices
    live in the binary; everything else is a headless `PcApp` that tests
    drive. Sound goes through a small mixer on `tinyaudio` (WASAPI on
    Windows), only built for Windows; elsewhere the app is silent.
    Native dialogs come from `rfd`.
65. **How RetroArch is driven** (read from libretro/RetroArch master):
    `retroarch -L <core> <rom> --appendconfig <file>`. Settings from an
    appended file are written back into the main config when RetroArch
    saves it on exit (`configuration.c`, `config_save_file`), so the
    appended file sets `config_save_on_exit = "false"`. With
    `sort_savefiles_enable` / `sort_savestates_enable` the folder is the
    core's `library_name` (`runloop.c`, `runloop_path_set_redirect`): mGBA,
    gpSP, Gambatte, the names Onion uses, so saves land in the same
    `Saves/CurrentProfile/{saves,states}/<core>/` layout. The auto state is
    `<stem>.state.auto`. Cores are looked for in `libretro_directory` from
    `retroarch.cfg`, else `cores\` beside the executable. A missing core is
    offered from `https://buildbot.libretro.com/nightly/windows/x86_64/
    latest/<core>_libretro.dll.zip` (checked: 200 for mgba).
66. **PC cores default to mGBA (GBA) and Gambatte (GB, GBC).** Onion's
    defaults are tuned to the Miyoo's CPU (gpSP); a PC has no such limit and
    mGBA is the accurate one. The per-game choice uses the same
    `.game_config` files, so brief 3 can read the PC's choice from them.
67. **The grid is a storage case: carts stand in rows on rails.** Four
    columns at 0.36 of a cart's full size (GBA: three rows on screen, Game
    Boy: two), the selected cart lifts 9 px and grows 14%, rows scroll on
    the shelf's spring to keep it in view. The slot, footer and shelf name
    stay where the shelf has them. Chosen over a flat table of covers (not
    slot's look) and over a smaller scale with five columns (text labels
    stop being readable). Rendered and looked at: `tests/golden/grid_*.png`.
    D-pad moves by cell (left/right run on through the rows, up/down stop at
    the ends), L1/R1 change shelf, **R2 toggles the view**, and **L2 held
    with the D-pad jumps a letter** (Up/Down are taken by the rows). A, Y,
    X, SELECT and START are the shelf's. Insert: the case fades while the
    cart flies from its cell to where the shelf holds it (180 ms), then
    slot's insert plays unchanged; eject reverses it. The view is kept per
    shelf in `data/views.txt`; the PC defaults to grid. The Miyoo has no
    grid until brief 4 (`grid_on()` needs `is_pc()`).
68. **Grid faces are pre-scaled like the shelf's** (#13, #14): a shelf shown
    as a grid has its faces' pinned copy made at the grid's scale instead of
    the side scale, so resting carts are 1:1 blits; only the lifting cart is
    scaled. Measured with `examples/perf.rs` (200 extra carts, Down held):
    host avg 1.5 ms, worst 3.9 ms a frame; qemu-armv7 avg 18 ms, worst 33 ms,
    against the shelf's 4.0 / 21 ms. The blits are not the cost (logged:
    only the lifting cart leaves the 1:1 path): a row brings four new faces
    where a shelf step brings one, and the frame waits for them. Per cart
    the two views cost about the same. Fine on a PC; brief 4 should build a
    second row ahead or slow the repeat before the Miyoo gets the grid.
    Textures: 12.9 MB against 9.1 MB (PC only).
69. **The mouse.** The grid follows the pointer; the carousel does not
    (every cart passing under it would pull the next along). A click on a
    side cart centres it, a double click on the selected cart inserts it,
    the wheel walks carts (rows in the grid), the right button is B. On
    MENU the row under the pointer is selected and a click is A; on other
    lists the wheel walks and the right button goes back. The view button
    sits left of the clock and shows the view it leads to; the host's
    status icon (brief 3's sync state) goes left of that
    (`App::set_status_icon`).
70. **Legends name the device in hand** (`slot_mini::legend::Glyphs`). The
    last device to send input decides. A controller shows the Miyoo's
    letters: with the layout setting "by position" they are where the
    Miyoo has them, "by letter" (Xbox) swaps A/B and X/Y so the letters on
    the pad are the ones on screen. The keyboard shows key caps drawn as
    slot's hint pills: ENTER (A), X (B), S (X), A (Y), Q/W (L1/R1), BKSP
    (SELECT), SPACE (START), ESC (MENU). The device's legends are untouched
    (goldens identical).
71. **MENU on the PC** keeps the sticker (model "SLOT-MINI PC", serial
    prefix SP, the PC crate's version, credits to slot, RetroArch and the
    Miyoo build) and swaps the device's rows for the host's
    (`about_pc.rs`): Settings, Import from SD card, the update row, Quit.
    Settings: Sounds, Recents shelf, Online labels, Fullscreen, Controller,
    Folders (RetroArch, Library, missing cores), Sync (a placeholder page
    for brief 3). The shared app only reports which host row was chosen
    (`take_host_action`); the PC app does the work and pushes labels back
    (`set_host`), so no PC I/O lives in the shared crate.
72. **Sounds default on for the PC** and the setting alone rules there (the
    Miyoo keeps its default and its `--sound` flag). Mixing is our own
    (`audio::Mixer`, tested); output is `tinyaudio` on Windows (WASAPI, no
    extra DLL) and silent elsewhere, so CI needs no sound device.
73. **Updates are a link.** The check lists the repo's releases, takes the
    highest published `pc-v<x.y.z>`, and A on "Get slot-mini PC x" opens
    its page in the browser (`https` only). No self-replacing exe: less to
    go wrong on Windows, and the brief allows it.
74. **Missing cores**: MENU > Settings > Folders shows which are missing and
    offers them from libretro's buildbot. It takes two presses (the first
    says what will be downloaded and from where), an existing core is never
    replaced, and the zip is unpacked by our own small reader over
    `miniz_oxide` (already in the tree) rather than a zip crate.
75. **Native dialogs are `rfd`** on Windows only (folder and file pickers);
    elsewhere they answer "nothing chosen", which is what headless tests
    and CI need. Changing the library folder rebuilds the app
    (`Request::Reopen`) rather than re-pointing a live one.
76. **First run.** A library with no games shows a welcome screen in the
    shelf's own type instead of the Miyoo's "No games" line: where the
    library is, where ROMs go, that A (or a click) imports from an Onion
    card, and that sync is still to come. It sits on a dimmed panel because
    a wallpaper can be anything. The import's progress and result replace
    the offer line, so the first import needs no trip into MENU.
77. **Import from SD card** (`import.rs`) copies what the card's scan
    finds: each ROM, its label, its `Imgs` art and its save. The save is
    read from the folder of the core the Miyoo runs the game on (then the
    other cores for that system) and written to the folder of the core the
    PC runs it on, so RetroArch on the PC finds it. Shell choices and
    favourites are merged line by line. Nothing in the library is ever
    replaced: a file that is already there is counted, shown in the summary
    and listed in `App/slot-mini-pc/import.txt`. States are not copied
    (they belong to one build of one core), and neither are Onion's own
    files or per-game core settings (the PC's core choice is its own). A
    file lands as `<name>.importing` and is renamed when whole, so a card
    pulled half way leaves nothing that looks like a game. A name Windows
    cannot hold fails that one file and is listed; the rest carries on.
    It runs on a worker thread; the shelf rescans (games and favourites)
    once it is at rest.
78. **Two release lines.** The PC app is versioned on its own
    (`crates/slot-mini-pc`, 0.1.0) and released as `pc-v<version>` with
    `slot-mini-pc-<version>-windows-x64.zip`, always with `--latest=false`:
    the Miyoo's updater asks GitHub for the latest release and must keep
    getting a `v<version>` one. As a second lock, from 0.6.6 the device
    takes a release only when its tag is exactly `v<x.y.z>`
    (`update::device_tag`), so `pc-v...`, `main-latest` or a suffixed tag
    is never offered even if it were marked latest. Devices on 0.6.5 or
    older rely on the first lock alone.
79. **The PC zip is put together on Linux** (`scripts/package-pc.sh`, the
    `pc-package` job) around the exe the Windows job built. The script
    reads the exe's PE header and refuses one that is not x64, not the
    Windows subsystem, or without its version resource and manifest, so a
    broken build script cannot ship. The licence notice is the device's
    script with `--pc` (`slot-mini-pc`'s dependencies for
    `x86_64-pc-windows-msvc`). The zip holds one folder; text files get
    CRLF line ends for Notepad. The device release now also waits for the
    Windows build, since one `release` job publishes both.
80. **Icon, version and manifest** come from `build.rs` through
    `winresource`, an unconditional build dependency because a build
    script is compiled for the host; it does nothing for other targets.
    The icon is the Miyoo app icon (`package/app/icon.png`) resampled into
    `assets/icon.ico`. The manifest declares Windows 10/11, long-path
    awareness and the v6 common controls. Long paths still need Windows'
    own `LongPathsEnabled` switch for what RetroArch is handed; Rust's
    file calls already cope without it.
81. **One instance.** A named mutex (`Local\slot-mini-pc.one-instance`)
    decides; a second start finds the first window by its class name and
    brings it forward, then exits. If that window is hidden because a game
    is running, it is left hidden: showing the shelf over RetroArch would
    be worse than doing nothing.
82. **PC sound is `PlaySoundW`, not a mixer** (replaces the sound half of
    #64 and #72's `audio::Mixer`). On a real PC the `tinyaudio` device
    never made a sound and its thread hung the app when it was dropped
    (turning sounds off) or at exit. slot plays one short clip at a time,
    so each clip is a WAV in memory handed to `PlaySoundW` with
    `SND_MEMORY | SND_ASYNC | SND_NODEFAULT`: no device to open, no thread
    of ours, and a new clip or `stop` cuts the old one off, which is what
    the Miyoo does. `tinyaudio` is gone from the tree.
83. **Quit ends the process.** After the config is written and the window
    hidden, `std::process::exit(0)`: nothing is left to save, and waiting
    for winit, gilrs and worker threads to unwind is where "Not
    responding" came from.
84. **Black bars.** The frame sits in the window between plain black; the
    blurred wallpaper border (#64) is gone. It read as the picture being
    stretched.
85. **A game takes slot-mini's place.** RetroArch gets `-f` and
    `video_fullscreen = "true"` when slot-mini is full screen; otherwise
    `video_fullscreen = "false"` and slot-mini's outer window rectangle as
    `video_windowed_position_*` with `video_window_save_positions`, all in
    the appended config, so RetroArch's own config is still untouched
    (#65). No setting: the window already says what the player wants.
86. **Controller: Select is MENU.** XInput keeps the Guide button for the
    system, and a stick click was not discoverable. So Select (Back /
    View) is MENU, START stays the core picker, and the Miyoo's SELECT
    moves to a stick click. On the shelf `PcApp` swaps X and that click,
    so the cart studio is on X and taking a cart off Recents (rare) is on
    the stick. The keyboard keeps the Miyoo's table. New installs name
    buttons by Xbox labels (`Config::default`), since the bar prints
    them; a config that already says `nintendo` keeps it.
87. **The shortcut bar, and buttons for the mouse** (`app_bar.rs`, PC
    only). Above the footer, on the shelf, grid and first-run screen, a
    bar lists what the buttons do, with the caps of the device in hand
    (#70). The mouse is a third device (`Glyphs::Mouse`, taken up on a
    click or the wheel, not on passing over): the bar's entries and slot's
    own legends in MENU, the studio and the core picker are drawn as
    buttons and click. Legends are hit-tested from the frame's draw list
    rather than each screen learning about the mouse. The bar fades out
    under the shelf's name, which shows in the same place. The Miyoo draws
    none of it (`paths.is_pc()`, feature `pc`).
88. **The PC frame is drawn at a whole multiple** (up to 4x). Stretching
    640x480 made labels blocky on a monitor. `Renderer::render_scaled`
    lays out at 1x, snaps as before, then multiplies, and textures that
    were being shrunk (cart faces, art) are resampled from their full size
    instead, cached per size. Layout cannot drift from the device's
    because it is still computed at 640x480. Feature `pc` only; the device
    path is `render` as it was.

## Brief 3: sync in the PC app (`docs/briefs/03-pc-sync.md`)

89. **What the hub tells the PC, beyond brief 1.** Three additions to
    `Hub`, none of them on the wire, so the Miyoo's client is untouched:
    - a `Transfer` event carries the plan's action count and the file's
      size (they were 0), so the PC can show "item, n of m, bytes" while a
      Miyoo syncs;
    - `Hub::is_syncing_game`, so the app can refuse to start a game whose
      files the sync in flight moves (SYNC.md already asked for this, with
      no way to know);
    - a conflict's record also says which side the copy came from and when
      each copy was last played. The device's time is its manifest's hint
      turned into an age and put on the PC's clock, as the planner does to
      pick the winner. The brief's conflict list needs both, and the file
      name's `<who>` is a slug two devices can share. Old rows read as
      "from the device, time unknown".
    `docs/SYNC.md` and the crate changed together, in a PR of their own.
90. **MENU draws pages the PC supplies.** The shared MENU knows nothing
    of sync: `Host.page` is a `Page` (title, an optional big line, small
    lines, rows with notes) and A, Left/Right and B on it come back as
    `HostRow::Page`, `PageTurn` and `PageBack`. The PC crate owns every
    screen's content and what its rows do (`sync_ui.rs`), so the sync UI
    is testable through `PcApp` and the Miyoo's MENU is untouched (all of
    it is feature `pc`). A page with a title is a "sheet": the sticker
    gives way to a dark ground, which the pairing code and the firewall
    text need the room for.
91. **The PC's name is typed.** The row opens an editor; the keyboard
    types into it, Backspace (or Left, for a controller) rubs out, and
    Save restarts the server under the new name. A controller alone can
    shorten a name but not write one: an on-screen keyboard for a name
    that is set once was not worth its screen.
92. **Times are relative** ("just now", "3 hours ago", "5 days ago").
    They read at a glance, need no time zone, and keep the pictures in
    the tests still.
93. **The status icon is two arrows and a short word** where the device
    draws Wi-Fi: dim when idle, "3/12" while syncing, "!" for a conflict,
    "X" after a sync that failed, nothing before a Miyoo is paired. It
    clears at the next sync that ends well.
94. **"No answer" is a wait of 8 seconds.** A poke is a datagram with no
    reply, so Sync now says "Asking <name>..." and, if no sync has begun
    by then, "No answer. Is the Miyoo awake, on Wi-Fi, and on its shelf
    (not in a game)?". A sync that goes quiet for 45 seconds is shown as
    stopped. The pairing code is shown as its six digits, as the Miyoo
    shows it.
95. **Confirmations start on Cancel.** Unpair, dismissing a conflict and
    Remove everywhere each ask on a sheet of their own that says what
    will happen, with the cursor on Cancel, so a double press of A does
    nothing.
96. **Remove everywhere is a MENU row, a right click and Delete.** The
    brief offers the studio or a cart menu. The studio's list is already
    as tall as the window allows, and MENU on the PC is the cart menu in
    all but name: it opens over the cart on the shelf. So MENU has
    "Remove this game", named for that cart, between Import and Check
    for updates; a right click on the selected cart and the Delete key
    ask the same thing straight from the shelf. A right click anywhere
    else is still Back, and on another cart it selects it first, so no
    single click can ask about a game the player was not looking at. The
    row is there without a network too: the removal is local at once and
    reaches a Miyoo whenever one next syncs.
97. **A conflicted cart wears an amber "!" at its top right corner**, on
    the shelf and in the grid, drawn over the cart by the shared app from
    a set of stems the PC hands it (`App::set_marked`, `pc`-gated). The
    label is left alone, since it is the player's own picture.
98. **The first-run screen offers pairing on A and keeps the import on
    START.** With sync in the app the first thing an empty library says
    is "Pair your Miyoo to bring its library over"; A (or PAIR on the
    bar) opens the pairing screen straight from the shelf. Import from SD
    card stays one press away (START, Space, or IMPORT on the bar), and
    in MENU. Once a Miyoo is paired the screen asks for Sync now on the
    Miyoo, A becomes SYNC (the Sync page), and the last line shows the
    seeding as it runs. The line that said sync was coming is gone.
99. **The summary of a sync is a shelf notice, and only when something
    moved.** "Synced with <name>: 14 games and 1 save in, 2 saves out"
    shows where the shelf's name goes and fades as a name does. A sync
    that moved nothing says "In step with <name>" on the Sync page only,
    so the post-game poke does not put words on the shelf every time.
100. **Labels and shells that arrive for carts already on the shelf are
    loaded again at once.** A rescan that finds the same carts used to
    leave their faces alone; after a sync that brought labels or changed
    shell lines the shelf is restocked in place (`App::relabel`), with
    the selection kept.

## Brief 4: sync and the grid view on the Miyoo (`docs/briefs/04-device-sync.md`)

101. **Sync on the Miyoo is one worker thread, and nothing at all until
    paired.** An unpaired start reads `data/sync/client.txt`, finds it
    missing and stops there: no thread, no socket, no hash. Once paired
    the worker is made the first time there is a job for it and then
    sleeps on a channel. The sync client is opened per job and dropped
    after it, so no connection and no index is held between syncs. Every
    network call and every hash is on that thread; the app reads a shared
    view of what to draw. No async runtime, `ureq` and `ring` as in the
    sync crate.
102. **A launch closes a gate on the worker.** The worker reaches the card
    through a gate the app shuts before it hands a game to Onion. A local
    write under way finishes (files are written to a temporary name and
    renamed, as everywhere), the worker stops before its next one, and
    the game starts. So a launch never waits on the network beyond the
    cap in #103, and RetroArch never opens a save half written.
103. **The pull before a launch has 1.5 seconds, counted from the press.**
    `LAUNCH_CAP`. The insert animation takes 0.73 s by itself, so a PC
    that answers in time costs nothing, and the slowest case adds about
    three quarters of a second. The probe that decides whether the PC is
    there at all has 400 ms before a launch (`PROBE_LAUNCH`), 1 s for a
    quiet sync and 3 s when the player asked (Sync now). Past the cap the
    game starts with the save the card has, and the next sync sorts it
    out by the rules in `docs/SYNC.md`.
104. **64 MB of the card is never used by sync.** `MARGIN` is 48 MB on
    top of the sync crate's own 16 MB reserve. Onion writes save states,
    screenshots and logs to the same FAT card, and a card that fills
    mid-game loses the save being written. Sync sees the free space less
    the margin (`Layout::with_free_space`); a game that does not fit is
    left off and counted in the summary ("2 games did not fit on the card
    (48 MB)."), and saves, which are small, are still exchanged.
105. **Automatic syncs, and when.** All are scope `Auto`, all need a
    pairing, Auto sync on and Wi-Fi up, and all fail without a word
    (the icon alone changes):
    - at start, after the first frame is on the screen and the shelf is
      at rest, so the first frame's time is untouched (measured, #116);
    - on returning to the shelf after a game in boot-launcher mode, which
      is that same start, since slot-mini is restarted by Onion;
    - on a verified poke from the PC, answered only with an `Auto` sync
      and only while the shelf is at rest (never over the studio, a menu
      or a launch);
    - a `Game` pull beside a launch (#103);
    - in app mode, the in-game helper pushes the game's save once
      RetroArch has exited (#108).
    Sync now cancels a quiet sync under way and starts its own, so the
    player never waits behind one they did not ask for.
106. **No new timers.** The poke listener is a thread blocked on its
    socket; a poke sets a flag the app reads on the wake it already has
    (at most once a second when idle, #44). The worker blocks on its
    channel. Nothing polls. The one exception is the pairing page while
    it waits for the PC to confirm, which asks once a second and only
    while that page is open.
107. **The one gap: a game started from Onion's own menu.** slot-mini is
    not running then and its helper is not beside the game, so that
    game's save is neither pulled before nor pushed after. It is caught
    at slot-mini's next start. If the same game was played on the PC in
    between, that is a conflict like any other: the later save is in use
    and the other is kept. The README says so.
108. **The helper's push after a game.** In app mode Onion returns to its
    own menu after a game, so nothing of slot-mini's runs unless the
    helper does it. The launcher passes `--push` to the helper only in
    app mode, only when paired with Auto sync on; with the in-game menu
    off the helper still runs for the push alone (`--no-menu`) and never
    touches the buttons. It pushes after RetroArch has exited and
    written its state, has 8 s in all (`AFTER_GAME_CAP`), gives way at
    once to a shutdown (`.offOrder`, SIGTERM) and is never the reason a
    power-off waits. Unpaired, the helper is started exactly as before.
109. **"Unreachable" is decided by a TCP probe, then one rediscovery.**
    The paired PC's last address is tried first; if it does not accept,
    the PC is looked for again by name for 0.8 s (its address may have
    changed), and only then is the sync called unreachable. A PC that is
    simply off costs an automatic sync about a second on the worker and
    nothing on the frame.
110. **The status icon.** Beside Wi-Fi in the footer, drawn with strokes
    like the Wi-Fi fan so it takes the theme's footer ink: synced,
    syncing, unreachable, conflict. Nothing is drawn while unpaired, so
    every unpaired golden is unchanged. How the last sync ended is kept
    in `data/sync/status.txt` so the icon survives a game. A conflict
    stays shown until a later sync reports none, because it is settled on
    the PC (brief 3's Conflicts page) and a quiet sync that moved nothing
    must not hide it.
111. **The Sync page.** MENU -> Settings -> Sync: "Pair with a PC" (or
    the paired PC's name), Auto sync, Unpair. Pairing lists the PCs
    found, shows the six-digit code and asks for A when the PC shows the
    same one. Unpair takes two presses of A, with "A again unpairs.
    Nothing is deleted." between them; it forgets the key and removes
    the status file, and the card's games and saves stay. MENU has a
    Sync now row only while paired, so the unpaired MENU is as it was.
    `auto_sync` is written to `settings.txt` only once it has been
    turned off (or is already in the file), so the file of someone who
    never pairs does not change.
112. **Settings scrolls.** With View and Sync there are more rows than
    the sticker holds; it shows seven and scrolls, with the rows at the
    edges fading. The five `about*` goldens that show the Settings list
    were regenerated for the new rows and looked at; the rest are
    byte-identical.
113. **After a sync the shelf is brought up to date in place.** Rescan,
    the label cache's entries for what arrived dropped, favourites and
    shell lines read again, the selection kept by stem. No restart.
114. **Seams for tests, read only from the environment.**
    `SLOT_MINI_SIM_WIFI` (Wi-Fi up or down without the device's files),
    `SLOT_MINI_SYNC_DISCOVER` and `SLOT_MINI_SYNC_POKE` (a local hub's
    address and a local poke port instead of the broadcast), and
    `SLOT_MINI_TEST_HELPER`. Every network test talks to a hub on
    127.0.0.1.
115. **The grid on the Miyoo.** Per shelf, kept in `data/views.txt`,
    the scrolling shelf by default. R2 toggles it, and MENU -> Settings
    -> View does the same for the shelf you are on, so it can be found
    without knowing the button. Four rows and no shortcut bar (the bar
    is the PC's). The legend "R2 ROW" is in the grid's footer only: a
    legend on the shelf's footer would have changed every carousel
    golden, which the brief rules out, and the Settings row covers
    discovery. The legend is drawn in the footer's ink (`footer_hint_face`)
    so it reads on light and dark themes. The grid's shadows and legend
    are made the first time a grid is shown, so a player who never
    presses R2 pays nothing for them, at start or in memory.
116. **What #68 asked brief 4 to do, and what it cost.** Measured with
    `examples/perf.rs` under qemu-armv7, 200 extra carts, Down held:
    - the grid's 18 ms average was not the faces. `row_h` walked the
      whole shelf and was called for every cart, every frame; it is now
      worked out once per walk (shared code, so the PC's grid gains too).
      12.5 ms average with 30 of 317 frames over 16.7 ms became 2.6 ms;
    - the row after the visible ones is built ahead (`GRID_AHEAD = 1`),
      and a held Up or Down moves one row per 110 ms at its fastest
      (`GRID_ROW_GAP_MS`), so the faces of a row are ready before it
      scrolls in. Worst frame 13 to 16 ms unpaced, 4 to 10 ms paced;
    - only the selected cart keeps its whole face; the others keep the
      copy scaled for the grid and free the full pixels (`keep_pinned`).
      A grid of 207 carts peaked at 41.3 MB before this and 36.8 MB
      after, with textures at 7.3 MB against the shelf's 9.1. The frame
      does not wait for the selected cart's whole face; it lifts with
      the scaled copy for the frame or two that takes.
    Nothing was dropped from the picture: the lift, the insert, the
    shadows and the hearts are the PC's. What is simpler is the pace of a
    held Up or Down and the four-row page.
    Figures, branch against 0.6.6: grid average 2.5 ms a frame, no frame
    over 16.7 ms, the one frame that turns a shelf into a grid 77 to
    100 ms (it builds the shadows); shelf average 2.8 to 3.7 ms, as
    before.
117. **Budgets, measured.** No device was available; the figures are from
    the armv7 binary under qemu and from the x86-64 build, as in
    PROGRESS.md, and the device checklist asks for the real ones.
    - First frame, real binary under qemu-armv7, 207 carts: 341 to
      385 ms, against 336 to 388 ms for 0.6.6. Unchanged, paired or not,
      since the first sync waits for the first frame.
    - Idle: unpaired, no sync thread and no socket. Paired, two threads,
      both blocked (#106); the idle wake is the one that was there.
    - Memory (VmHWM, x86-64): scrolling a shelf of 207 carts 37.5 MB,
      the grid 36.8 MB, during Sync now moving 96 MB of ROMs 36.3 MB
      (`tests/sync_budget.rs` holds it under 40 MB with the real
      binary). Sync adds under 1 MB: files are streamed and hashed in
      pieces, never held whole.
    - Binary (armv7, release): 5,278,420 to 5,651,700 bytes, +373 KB
      (7%): the sync crate, its HTTP client (`ureq` without TLS) and
      `ring`.
118. **Tests made steadier along the way.** A golden taken straight after
    a `wait_until` could catch the frame drawn before the change, so
    those tests draw once more first; and `shelf_fetched_label`, which
    failed about one run in twenty on `main`, now runs past the shelf
    title's fade before comparing. No tolerance was loosened and no test
    was skipped.

119. **X, Y, L2 and R2 are acted on by the in-game helper, not by
    RetroArch hotkeys.** Onion sets `input_enable_hotkey_btn` to MENU, so
    a button alone cannot be a RetroArch hotkey without taking MENU's
    combinations away from everyone. The helper already reads the
    buttons beside the game and already speaks to RetroArch's command
    port, so it sends `SAVE_STATE`, `LOAD_STATE` and `FAST_FORWARD`.
    Nothing in Onion's or RetroArch's main config is changed.
120. **Hold is two toggles.** A network command lasts one frame in
    RetroArch, so `FAST_FORWARD_HOLD` cannot be held from outside; hold
    sends `FAST_FORWARD` on the press and again on the release. Two of
    them are kept at least 100 ms apart (queued, sent from the helper's
    tick) so a quick tap is never two commands in one frame. The cost:
    the helper cannot ask RetroArch whether it is running fast, so if
    the toggle (L2, or MENU + R) is already on, a hold slows the game
    while held. Releasing always sends the second toggle, even if MENU
    came down meanwhile, so a hold cannot be left stuck on.
121. **The core is kept off the mapped buttons with a per-game remap.**
    mGBA, gpSP and Gambatte use X, Y, L2 and R2 themselves (turbo A and
    B, their own fast forward). A game remap with
    `input_player1_btn_<x> = "-1"`, the form Onion's own remaps use,
    unmaps exactly the buttons slot-mini acts on. RetroArch loads one
    remap only (game, else content folder, else core), so a remap
    slot-mini creates starts from the lines of the one it takes the
    place of; one the player already has for the game is edited in
    place. The speed is `fastforward_ratio` in a per-game override,
    which also sets `remap_save_on_exit = "false"` so RetroArch does
    not write the unmapped buttons into the core remap on the way out.
122. **Written for one launch, journalled first, undone key by key.**
    `data/buttons-undo.txt` records each file, whether it and its
    folders were made, and for each key the value written and the one
    it replaced, before any file is touched. The undo gives a key its
    old value only if it still holds slot-mini's, and deletes a file
    slot-mini made only if nothing else was put in it, so what the
    player saves from RetroArch's menu meanwhile is kept. The helper
    undoes when the game ends; slot-mini's start undoes after a power
    cut, having first stopped a helper that is still about.
123. **Defaults: X save state, Y load state, L2 speed toggle, R2 speed
    hold, 2x.** R2, L2 and the speed are the maintainer's. Save and
    load are what the buttons are most wanted for on a handheld and
    match MENU + R2 / L2 one layer down. Y loads without asking, which
    can cost progress on a slip of the thumb; the README says so and
    "Game button" turns any of them off.
124. **Only cores whose RetroArch folder is known.** Overrides and
    remaps are filed under the core's library name, which is not the
    core's file name. A table covers the GB, GBC and GBA cores Onion
    ships (mGBA, gpSP, Gambatte, VBA-M, VBA Next, Beetle GBA, TGB Dual,
    SameBoy, Gearboy). With any other core nothing is written and the
    helper leaves the buttons alone, so a button never does two things.
125. **A page of its own in MENU's Settings.** Five rows would crowd the
    Settings list, so Settings has one "Buttons" row that opens a page
    drawn by the same menu: A or Right for the next choice, Left for
    the one before, B back. The in-game menu being off does not turn
    the buttons off: a helper without the menu runs for them and
    leaves MENU to Onion.
126. **The in-game menu lets Onion sleep** (0.9.0, after the maintainer's
    battery lasted one to two hours). While slot's menu held the buttons,
    keymon's sleep timer could not take them and the device stayed lit,
    game stopped, until the battery was flat. The helper cannot sleep the
    device itself (keymon owns that), and giving up the grab for good
    would let keymon act on the buttons under the menu. So it holds
    Onion's `stay_awake` flag with the grab, and after the menu has been
    quiet for Onion's own sleep timer lets go of both and leaves the
    sleep, the wake and the power-off to keymon (PLATFORM.md, Power). The
    price is one swallowed button press after such a sleep.
127. **`stay_awake` is marked, and outlives the menu by one press.** The
    flag is Onion's and other programs set it, so slot-mini writes its
    name into the one it creates and removes only that. It is kept after
    the menu closes until keymon has seen a button, because keymon's idle
    clock did not run while the menu had the buttons.
128. **Onion's low-battery icon is off on slot-mini's screens** (0.9.0).
    batmon redraws it about sixty times a second into the framebuffer
    slot-mini draws to, below 15%, which costs the last of the battery the
    most. slot-mini shows the level already, so it sets Onion's own
    `hasBatteryDisplay` flag as Onion's apps do, on the device only, and
    not in a game.
129. **Wi-Fi is Onion's switch, turned from MENU** (0.9.0, asked for by
    the maintainer). The radio stays powered while the screen is off, so
    it is the largest drain on a device that is put down rather than
    turned off. slot-mini has no setting of its own for it: the row reads
    and writes Onion's `wifi` key and runs Onion's own script, so Onion's
    settings and slot-mini always agree. It sits on MENU's first page, not
    in Settings, to be two presses away.
130. **What needs Wi-Fi asks for it.** With the switch off, Sync now,
    Check for updates and pairing offer to turn it on (A) or not (B),
    then wait for it to connect and carry on by themselves. Wi-Fi is left
    on afterwards: turning it off again under an update or a sync that
    may still be running would be worse than leaving it to the row. The
    automatic users of Wi-Fi (Auto sync, the label printer, the pull
    before a launch) never ask; they do nothing while it is off.
131. **Missing labels are remembered until the index changes** (0.9.0).
    Reading every unlabelled ROM at each start cost seconds of card and
    CPU, and with Wi-Fi up a request each, for an answer that had not
    changed. The memo is keyed to the host and to the index's identity,
    so a new index from the service retries everything at most a day
    late; only "not in the index" and "not on the host" are remembered,
    never a host in trouble. The memo is a cache: deleting
    `cache/art/labels.memo` only costs one slow start.
