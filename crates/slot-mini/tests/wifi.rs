//! MENU's Wi-Fi switch on the Miyoo, and the prompt that offers to turn it
//! on when a row that needs it is chosen with it off. The radio is a
//! stand-in; Onion's side is docs/PLATFORM.md's.

mod common;

use std::sync::{Arc, Mutex};

use common::desk::Desk;
use common::{golden, Driver, Net, Rig, SwitchStatus};
use slot_mini::about::{Row, WIFI_WAIT_MS};
use slot_mini::sync::Stage;
use slot_mini::update::Status;
use slot_mini::Phase;
use slot_mini_gfx::Button;

type Radio = Arc<Mutex<Net>>;

/// A card whose update check goes nowhere, and an app with a Wi-Fi switch.
fn app(rig: &Rig, switch: bool) -> (Driver, Radio) {
    let settings = rig.paths.data().join("settings.txt");
    std::fs::create_dir_all(rig.paths.data()).unwrap();
    let mut text = std::fs::read_to_string(&settings).unwrap_or_default();
    text.push_str("update_repo = http://127.0.0.1:9/latest\nauto_sync = off\n");
    std::fs::write(&settings, text).unwrap();
    let net = Arc::new(Mutex::new(Net {
        switch,
        connected: switch,
        ..Net::default()
    }));
    let d = rig.app_status(
        Box::new(SwitchStatus(net.clone())),
        slot_mini::sync::Options::default(),
    );
    (d, net)
}

fn rows(d: &Driver) -> Vec<Row> {
    d.app.about.as_ref().unwrap().rows().to_vec()
}

fn note(d: &Driver) -> Option<String> {
    d.app.about.as_ref().unwrap().note.clone()
}

fn asking(d: &Driver) -> bool {
    d.app.about.as_ref().unwrap().asking_for_wifi()
}

/// MENU, with `row` chosen.
fn menu_at(d: &mut Driver, row: Row) {
    d.tap(Button::Menu);
    assert_eq!(d.app.phase, Phase::About);
    let at = rows(d).iter().position(|r| *r == row).unwrap();
    for _ in 0..at {
        d.tap(Button::Down);
    }
    assert_eq!(d.app.about.as_ref().unwrap().row, at);
}

#[test]
fn the_row_is_only_there_with_a_switch() {
    let rig = Rig::new();
    let mut d = rig.app();
    d.tap(Button::Menu);
    assert!(!rows(&d).contains(&Row::Wifi));

    let rig = Rig::new();
    let (mut d, _) = app(&rig, true);
    d.tap(Button::Menu);
    assert_eq!(
        rows(&d),
        [Row::Settings, Row::Update, Row::Wifi, Row::ExitToOnion]
    );
}

#[test]
fn the_row_turns_onions_switch() {
    let rig = Rig::new();
    let (mut d, net) = app(&rig, true);
    menu_at(&mut d, Row::Wifi);
    d.run(700);
    golden("about_wifi_row", &d.frame);
    d.tap(Button::A);
    assert_eq!(net.lock().unwrap().turns, [false]);
    assert_eq!(d.app.about.as_ref().unwrap().wifi_switch(), Some(false));
    d.run(700);
    golden("about_wifi_row_off", &d.frame);
    // Left and Right turn it as A does.
    d.tap(Button::Right);
    assert_eq!(net.lock().unwrap().turns, [false, true]);
    assert_eq!(d.app.about.as_ref().unwrap().wifi_switch(), Some(true));
    assert!(!asking(&d));
    assert_eq!(note(&d), None);
}

#[test]
fn a_switch_that_cannot_be_turned_says_so() {
    let rig = Rig::new();
    let (mut d, net) = app(&rig, true);
    net.lock().unwrap().refuse = Some(Err("Onion's settings: read-only".into()));
    menu_at(&mut d, Row::Wifi);
    d.tap(Button::A);
    assert_eq!(d.app.about.as_ref().unwrap().wifi_switch(), Some(true));
    assert_eq!(
        note(&d).as_deref(),
        Some("Wi-Fi not changed: Onion's settings: read-only")
    );
    // Saved, but nothing here to bring the radio down: Onion does later.
    net.lock().unwrap().refuse = Some(Ok(false));
    d.tap(Button::A);
    assert_eq!(d.app.about.as_ref().unwrap().wifi_switch(), Some(false));
    assert_eq!(
        note(&d).as_deref(),
        Some("Saved. Onion applies it when slot-mini closes.")
    );
}

#[test]
fn checking_for_updates_offers_to_turn_wifi_on() {
    let rig = Rig::new();
    let (mut d, net) = app(&rig, false);
    menu_at(&mut d, Row::Update);
    d.tap(Button::A);
    assert!(asking(&d));
    assert_eq!(d.app.updater.status(), Status::Idle);
    d.run(700);
    golden("about_wifi_ask", &d.frame);

    // B leaves everything as it was.
    d.tap(Button::B);
    assert!(!asking(&d));
    assert_eq!(d.app.phase, Phase::About);
    assert!(net.lock().unwrap().turns.is_empty());
    assert_eq!(d.app.updater.status(), Status::Idle);

    // A turns it on, and the check waits for it to connect.
    d.tap(Button::A);
    d.tap(Button::A);
    assert_eq!(net.lock().unwrap().turns, [true]);
    assert!(d.app.about.as_ref().unwrap().waiting_for_wifi());
    d.run(3000);
    assert_eq!(d.app.updater.status(), Status::Idle);
    // The rows are out of reach meanwhile.
    d.tap(Button::Down);
    d.tap(Button::A);
    assert_eq!(net.lock().unwrap().turns, [true]);
    golden("about_wifi_waiting", &d.frame);
    net.lock().unwrap().connected = true;
    d.run(600);
    assert!(!asking(&d));
    assert_ne!(d.app.updater.status(), Status::Idle);
    assert_eq!(d.app.about.as_ref().unwrap().wifi_switch(), Some(true));
    // Wi-Fi is on now: the next check asks nothing.
    d.wait_until("the check to end", |d| {
        d.app.updater.status() != Status::Checking
    });
    d.tap(Button::A);
    assert!(!asking(&d));
}

#[test]
fn wifi_that_never_connects_is_given_up_on() {
    let rig = Rig::new();
    let (mut d, net) = app(&rig, false);
    menu_at(&mut d, Row::Update);
    d.tap(Button::A);
    d.tap(Button::A);
    d.run(WIFI_WAIT_MS - 2000);
    assert!(asking(&d));
    d.run(3000);
    assert!(!asking(&d));
    assert_eq!(
        note(&d).as_deref(),
        Some("Wi-Fi did not connect. Onion's settings have its network.")
    );
    assert_eq!(d.app.updater.status(), Status::Idle);
    // It is left on: the row turns it off again.
    assert_eq!(net.lock().unwrap().turns, [true]);
    assert_eq!(d.app.about.as_ref().unwrap().wifi_switch(), Some(true));
}

#[test]
fn b_stops_the_wait_for_wifi() {
    let rig = Rig::new();
    let (mut d, net) = app(&rig, false);
    menu_at(&mut d, Row::Update);
    d.tap(Button::A);
    d.tap(Button::A);
    assert!(d.app.about.as_ref().unwrap().waiting_for_wifi());
    d.tap(Button::B);
    assert_eq!(d.app.phase, Phase::About);
    assert!(!asking(&d));
    net.lock().unwrap().connected = true;
    d.run(1000);
    assert_eq!(d.app.updater.status(), Status::Idle);
}

#[test]
fn sync_now_offers_to_turn_wifi_on() {
    let rig = Rig::new();
    let desk = Desk::new(&rig);
    desk.pair_and_seed(&rig);
    std::fs::write(
        rig.paths.data().join("settings.txt"),
        "online_labels = off\nauto_sync = off\n",
    )
    .unwrap();
    let net = Arc::new(Mutex::new(Net::default()));
    let mut d = rig.app_status(Box::new(SwitchStatus(net.clone())), desk.options());
    d.run(500);
    assert!(!d.app.sync.busy());
    menu_at(&mut d, Row::SyncNow);
    assert_eq!(
        rows(&d),
        [
            Row::Settings,
            Row::SyncNow,
            Row::Update,
            Row::Wifi,
            Row::ExitToOnion
        ]
    );
    d.tap(Button::A);
    assert!(asking(&d));
    assert_eq!(d.app.sync.view().stage, Stage::Idle);
    d.tap(Button::A);
    assert_eq!(net.lock().unwrap().turns, [true]);
    d.run(1000);
    assert_eq!(d.app.sync.view().stage, Stage::Idle);
    net.lock().unwrap().connected = true;
    d.wait_until("the sync to start", |d| {
        d.app.sync.view().stage != Stage::Idle
    });
    assert!(!asking(&d));
    d.wait_until("the summary", |d| {
        matches!(d.app.sync.view().stage, Stage::Summary(_))
    });
    assert!(d.app.sync.last_report().unwrap().is_clean());
}
