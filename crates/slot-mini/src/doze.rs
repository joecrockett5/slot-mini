//! Letting the device sleep while slot's in-game menu is open.
//!
//! While the menu is up the helper holds the buttons (`EVIOCGRAB`), so
//! Onion's keymon sees none of them. keymon is also what puts the device to
//! sleep after Onion's sleep timer, and it starts by taking the buttons for
//! itself, waiting for as long as someone else has them. So a menu left
//! open kept the screen on and the CPU awake until the battery ran out,
//! and a menu closed after a long while put the device to sleep at once
//! (keymon had seen no button since before the menu opened).
//!
//! What the helper does about it (docs/PLATFORM.md, Power):
//!
//! - While the buttons are ours it sets Onion's own `/tmp/stay_awake`, so
//!   keymon does not start a sleep it cannot finish.
//! - Once the menu has been quiet for Onion's sleep timer it gives the
//!   buttons back and takes the flag away. keymon then sleeps the device
//!   the way it does anywhere else, and powers it off later; the game stays
//!   frozen under the menu throughout.
//! - The next button after that only brings the menu back: keymon and the
//!   frozen game have seen it go down, so they must see it come up too.
//!   The buttons are ours again once none is down.
//! - After the menu closes the flag stays until keymon has seen a button
//!   (its idle clock is fresh then), or for one sleep timer.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use slot_mini_ui::Millis;

/// Onion's flag: while it exists keymon does not sleep the device for
/// being idle, and a sleep by POWER never turns into a power-off.
pub const STAY_AWAKE: &str = "stay_awake";

/// What the flag holds when it is ours (keymon only looks for the file).
const MARK: &str = "slot-mini";

/// Onion's sleep timer when system.json does not say: keymon's default.
const DEFAULT_MINUTES: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// No menu, and nothing of ours in keymon's way.
    Idle,
    /// The menu is open and the buttons are ours.
    Held,
    /// The menu is open but has been quiet for the sleep timer: the
    /// buttons are keymon's again, so that it can sleep the device.
    LetGo,
    /// A button came while let go. It is taken back once none is down.
    Returning,
    /// The menu has just closed: keymon's idle clock is as old as the menu.
    Closed,
}

/// What moved since the last step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    None,
    /// POWER alone: Onion's sleep button, which the menu leaves to it.
    Power,
    Buttons,
}

/// What the helper should hold now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold {
    /// The input device, for ourselves.
    pub grab: bool,
    /// Onion's `stay_awake` flag.
    pub awake: bool,
}

pub struct Doze {
    /// Onion's sleep timer. `None` is never: keymon sleeps nothing then.
    after: Option<Millis>,
    state: State,
    quiet_since: Millis,
}

impl Doze {
    pub fn new(after: Option<Millis>) -> Doze {
        Doze {
            after,
            state: State::Idle,
            quiet_since: 0,
        }
    }

    /// Whether the buttons are for the menu to act on. While let go they
    /// are keymon's, and only bring the menu back.
    pub fn listening(&self) -> bool {
        !matches!(self.state, State::LetGo | State::Returning)
    }

    /// Whether the menu has been given up for the device to sleep.
    pub fn let_go(&self) -> bool {
        self.state == State::LetGo
    }

    /// How long nothing has been pressed in the open menu.
    pub fn quiet_for(&self, now: Millis) -> Millis {
        now.saturating_sub(self.quiet_since)
    }

    /// `open`: the menu is up. `input`: what moved since the last step.
    /// `any_down`: a button is down now (only asked while not listening).
    pub fn step(&mut self, open: bool, input: Input, any_down: bool, now: Millis) -> Hold {
        let Some(after) = self.after else {
            // Onion never sleeps the device for being idle: there is
            // nothing to stay out of the way of.
            let state = if open { State::Held } else { State::Idle };
            if state != self.state || input != Input::None {
                self.quiet_since = now;
            }
            self.state = state;
            return Hold {
                grab: open,
                awake: false,
            };
        };
        let quiet = self.quiet_for(now) >= after;
        self.state = match (self.state, open) {
            (State::Idle | State::Closed, true) => {
                self.quiet_since = now;
                State::Held
            }
            (State::Idle, false) => State::Idle,
            (State::Held, true) if input != Input::None => {
                self.quiet_since = now;
                State::Held
            }
            (State::Held, true) if quiet => State::LetGo,
            (State::Held, true) => State::Held,
            // The buttons that closed the menu were ours alone.
            (State::Held, false) => {
                self.quiet_since = now;
                State::Closed
            }
            // POWER is Onion's to act on: the device is being put to
            // sleep by hand, and the flag must not be in its way.
            (State::LetGo, true) if input == Input::Buttons => State::Returning,
            (State::LetGo, true) => State::LetGo,
            (State::Returning, true) => State::Returning,
            // keymon has had the buttons all along.
            (State::LetGo | State::Returning, false) => State::Idle,
            (State::Closed, false) if input != Input::None || quiet => State::Idle,
            (State::Closed, false) => State::Closed,
        };
        if self.state == State::Returning && !any_down {
            self.quiet_since = now;
            self.state = State::Held;
        }
        Hold {
            grab: self.state == State::Held,
            awake: matches!(self.state, State::Held | State::Closed),
        }
    }
}

/// `"hibernate": 5` in Onion's system.json: the minutes of quiet before
/// keymon sleeps the device. 0 is never.
pub fn sleep_minutes(json: &str) -> Option<u64> {
    let at = json.find("\"hibernate\"")?;
    let rest = json[at + 11..]
        .trim_start()
        .trim_start_matches(':')
        .trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Onion's sleep timer as the helper uses it; `None` is never.
pub fn sleep_after(system_json: &Path) -> Option<Millis> {
    let minutes = std::fs::read_to_string(system_json)
        .ok()
        .and_then(|j| sleep_minutes(&j))
        .unwrap_or(DEFAULT_MINUTES);
    (minutes > 0).then_some(minutes * 60_000)
}

/// Onion's `stay_awake` flag, set only where nobody else has set it and
/// taken away only if it is ours (MAME 2003-Plus and Onion's own apps set
/// it too).
pub struct Awake {
    path: PathBuf,
    on: bool,
    ours: Arc<AtomicBool>,
}

impl Awake {
    pub fn new(tmp: &Path) -> Awake {
        Awake {
            path: tmp.join(STAY_AWAKE),
            on: false,
            ours: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn set(&mut self, on: bool) {
        if on == self.on {
            return;
        }
        self.on = on;
        if !on {
            return self.clear();
        }
        if !self.path.exists() && std::fs::write(&self.path, MARK).is_ok() {
            self.ours.store(true, Ordering::SeqCst);
        }
    }

    /// Take the flag away if it is ours.
    pub fn clear(&self) {
        self.remover()();
    }

    /// The same, for a panic hook.
    pub fn remover(&self) -> impl Fn() + Send + Sync + 'static {
        let (path, ours) = (self.path.clone(), self.ours.clone());
        move || {
            if ours.swap(false, Ordering::SeqCst) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.clear();
    }
}

/// A flag a killed helper left behind would keep the device awake for
/// good. Called when slot-mini starts, when no helper is running.
pub fn clear_leftover(tmp: &Path) {
    let path = tmp.join(STAY_AWAKE);
    if std::fs::read_to_string(&path).is_ok_and(|s| s == MARK) {
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Millis = 60_000;
    const HELD: Hold = Hold {
        grab: true,
        awake: true,
    };
    const NOTHING: Hold = Hold {
        grab: false,
        awake: false,
    };
    const AWAKE_ONLY: Hold = Hold {
        grab: false,
        awake: true,
    };

    #[test]
    fn an_open_menu_holds_the_buttons_and_keeps_keymon_awake() {
        let mut d = Doze::new(Some(5 * MIN));
        assert_eq!(d.step(false, Input::None, false, 0), NOTHING);
        assert_eq!(d.step(true, Input::Buttons, false, 1000), HELD);
        assert_eq!(d.step(true, Input::None, false, 4 * MIN), HELD);
        assert!(d.listening());
    }

    #[test]
    fn a_quiet_menu_lets_go_after_the_sleep_timer() {
        let mut d = Doze::new(Some(5 * MIN));
        d.step(true, Input::Buttons, false, 0);
        // A press restarts the wait.
        assert_eq!(d.step(true, Input::Buttons, false, 4 * MIN), HELD);
        assert_eq!(d.step(true, Input::None, false, 8 * MIN), HELD);
        assert_eq!(d.step(true, Input::None, false, 9 * MIN), NOTHING);
        assert!(d.let_go());
        assert!(!d.listening());
        // And stays let go: keymon sleeps the device in its own time.
        assert_eq!(d.step(true, Input::None, false, 30 * MIN), NOTHING);
    }

    #[test]
    fn a_button_brings_the_menu_back_once_it_is_up_again() {
        let mut d = Doze::new(Some(MIN));
        d.step(true, Input::Buttons, false, 0);
        d.step(true, Input::None, false, MIN);
        assert!(d.let_go());
        // Down: keymon and the frozen game see it, so it is not ours yet.
        assert_eq!(d.step(true, Input::Buttons, true, MIN + 500), NOTHING);
        assert!(!d.listening());
        assert_eq!(d.step(true, Input::None, true, MIN + 520), NOTHING);
        // Up: ours again, with a fresh wait.
        assert_eq!(d.step(true, Input::Buttons, false, MIN + 600), HELD);
        assert!(d.listening());
        assert_eq!(d.step(true, Input::None, false, 2 * MIN + 500), HELD);
        assert_eq!(d.step(true, Input::None, false, 2 * MIN + 600), NOTHING);
    }

    #[test]
    fn a_tap_that_arrives_whole_brings_the_menu_back_at_once() {
        let mut d = Doze::new(Some(MIN));
        d.step(true, Input::Buttons, false, 0);
        d.step(true, Input::None, false, MIN);
        assert_eq!(d.step(true, Input::Buttons, false, MIN + 10), HELD);
    }

    #[test]
    fn power_while_let_go_is_left_to_onion() {
        let mut d = Doze::new(Some(MIN));
        d.step(true, Input::Buttons, false, 0);
        d.step(true, Input::None, false, MIN);
        // POWER down and up: Onion sleeps the device; the flag would stop
        // that sleep from ever becoming a power-off.
        assert_eq!(d.step(true, Input::Power, true, MIN + 100), NOTHING);
        assert_eq!(d.step(true, Input::Power, false, MIN + 200), NOTHING);
        assert!(d.let_go());
    }

    #[test]
    fn after_the_menu_closes_the_flag_stays_until_keymon_sees_a_button() {
        let mut d = Doze::new(Some(5 * MIN));
        d.step(true, Input::Buttons, false, 0);
        // The release that closed the menu was ours alone.
        assert_eq!(d.step(false, Input::Buttons, false, 7 * MIN), AWAKE_ONLY);
        assert_eq!(d.step(false, Input::None, false, 7 * MIN + 20), AWAKE_ONLY);
        // The first button of the game: keymon's idle clock is fresh.
        assert_eq!(d.step(false, Input::Buttons, true, 7 * MIN + 900), NOTHING);
        assert_eq!(d.step(false, Input::None, false, 20 * MIN), NOTHING);
    }

    #[test]
    fn power_right_after_the_menu_closes_drops_the_flag_on_the_press() {
        let mut d = Doze::new(Some(5 * MIN));
        d.step(true, Input::Buttons, false, 0);
        d.step(false, Input::Buttons, false, 1000);
        assert_eq!(d.step(false, Input::Power, true, 2000), NOTHING);
    }

    #[test]
    fn a_closed_menu_and_no_button_gives_up_after_one_sleep_timer() {
        let mut d = Doze::new(Some(5 * MIN));
        d.step(true, Input::Buttons, false, 0);
        d.step(false, Input::Buttons, false, MIN);
        assert_eq!(d.step(false, Input::None, false, 5 * MIN), AWAKE_ONLY);
        assert_eq!(d.step(false, Input::None, false, 6 * MIN), NOTHING);
    }

    #[test]
    fn reopening_the_menu_holds_again() {
        let mut d = Doze::new(Some(5 * MIN));
        d.step(true, Input::Buttons, false, 0);
        d.step(false, Input::Buttons, false, 1000);
        assert_eq!(d.step(true, Input::Buttons, false, 2000), HELD);
    }

    #[test]
    fn a_menu_that_closes_while_let_go_leaves_nothing_behind() {
        let mut d = Doze::new(Some(MIN));
        d.step(true, Input::Buttons, false, 0);
        d.step(true, Input::None, false, MIN);
        assert_eq!(d.step(false, Input::None, false, MIN + 10), NOTHING);
        assert!(d.listening());
    }

    #[test]
    fn with_onions_sleep_timer_off_only_the_buttons_are_held() {
        let mut d = Doze::new(None);
        let held = Hold {
            grab: true,
            awake: false,
        };
        assert_eq!(d.step(true, Input::Buttons, false, 0), held);
        assert_eq!(d.step(true, Input::None, false, 600 * MIN), held);
        assert!(d.listening());
        assert_eq!(d.step(false, Input::Buttons, false, 601 * MIN), NOTHING);
    }

    #[test]
    fn sleep_timer_from_system_json() {
        assert_eq!(sleep_minutes("{\n\t\"hibernate\":\t5,\n}"), Some(5));
        assert_eq!(sleep_minutes("{\"hibernate\": 30}"), Some(30));
        assert_eq!(sleep_minutes("{\"hibernate\":0}"), Some(0));
        assert_eq!(sleep_minutes("{\"wifi\": 1}"), None);
        let d = tempfile::tempdir().unwrap();
        let json = d.path().join("system.json");
        // No file: Onion's default.
        assert_eq!(sleep_after(&json), Some(5 * MIN));
        std::fs::write(&json, "{\"hibernate\":\t2}").unwrap();
        assert_eq!(sleep_after(&json), Some(2 * MIN));
        std::fs::write(&json, "{\"hibernate\":\t0}").unwrap();
        assert_eq!(sleep_after(&json), None);
    }

    #[test]
    fn the_flag_is_set_and_taken_away_only_when_ours() {
        let d = tempfile::tempdir().unwrap();
        let flag = d.path().join(STAY_AWAKE);
        let mut a = Awake::new(d.path());
        a.set(true);
        assert!(flag.exists());
        a.set(false);
        assert!(!flag.exists());
        // Someone else's (a MAME game, Onion's updater) is left alone.
        std::fs::write(&flag, "").unwrap();
        a.set(true);
        a.set(false);
        assert!(flag.exists());
        clear_leftover(d.path());
        assert!(flag.exists());
        std::fs::remove_file(&flag).unwrap();
        // Ours goes when the helper does, or by the panic hook.
        a.set(true);
        let remove = a.remover();
        remove();
        assert!(!flag.exists());
        a.set(false);
        a.set(true);
        drop(a);
        assert!(!flag.exists());
        // One a killed helper left is cleared when slot-mini starts.
        std::fs::write(&flag, MARK).unwrap();
        clear_leftover(d.path());
        assert!(!flag.exists());
    }
}
