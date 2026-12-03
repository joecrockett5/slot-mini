//! The footer's battery, Wi-Fi and clock, read the cheap way Onion exposes
//! them (see docs/PLATFORM.md). A fixed source is used for tests.

use std::path::PathBuf;

use crate::paths::Paths;

pub trait Status {
    /// Battery percentage, if known.
    fn battery(&mut self) -> Option<u8>;
    fn wifi(&mut self) -> bool;
    /// Whether the battery is charging now.
    fn charging(&mut self) -> bool {
        false
    }
    /// The CPU's governor and clock and slot-mini's own CPU use, for MENU's
    /// bottom line ("CPU ondemand 408 MHz, slot-mini 0.3%").
    fn cpu(&mut self) -> Option<String> {
        None
    }
    /// Local wall-clock time as (hour, minute).
    fn clock(&mut self) -> (u32, u32);
    /// How Onion's Wi-Fi switch stands, where slot-mini can turn it;
    /// `None` on the PC and wherever there is no switch.
    fn wifi_switch(&mut self) -> Option<bool> {
        None
    }
    /// Turn Onion's Wi-Fi switch. `Ok(false)`: saved, but it only takes
    /// effect once slot-mini closes.
    fn set_wifi(&mut self, _on: bool) -> Result<bool, String> {
        Err("there is no Wi-Fi switch here".into())
    }
    /// Whether a request can go out now: Wi-Fi is up and has its address.
    fn online(&mut self) -> bool {
        self.wifi()
    }
}

/// Fixed values, for tests and screenshots.
pub struct FixedStatus {
    pub battery: Option<u8>,
    pub wifi: bool,
    pub clock: (u32, u32),
    pub charging: bool,
}

impl Status for FixedStatus {
    fn battery(&mut self) -> Option<u8> {
        self.battery
    }
    fn wifi(&mut self) -> bool {
        self.wifi
    }
    fn clock(&mut self) -> (u32, u32) {
        self.clock
    }
    fn charging(&mut self) -> bool {
        self.charging
    }
}

/// Onion's files: `/tmp/percBat`, `/tmp/.axp_result`, `system.json`'s
/// `wifi`, `wlan0`'s state.
pub struct OnionStatus {
    cpu_use: crate::cpufreq::CpuUse,
    perc_bat: PathBuf,
    axp_result: PathBuf,
    system_json: PathBuf,
    operstate: PathBuf,
    switch: crate::wifi::Switch,
}

impl OnionStatus {
    pub fn new(paths: &Paths) -> OnionStatus {
        OnionStatus {
            cpu_use: crate::cpufreq::CpuUse::new(),
            perc_bat: paths.tmp.join("percBat"),
            axp_result: paths.tmp.join(".axp_result"),
            system_json: paths.sd.join("system.json"),
            operstate: PathBuf::from("/sys/class/net/wlan0/operstate"),
            switch: crate::wifi::Switch::new(paths),
        }
    }

    #[cfg(test)]
    fn with_operstate(mut self, p: PathBuf) -> Self {
        self.operstate = p;
        self
    }
}

/// Onion's flag for "this screen shows the battery itself". Without it (and
/// without a process named MainUI) batmon paints its red low-battery icon
/// over the screen some sixty times a second while the battery is under
/// Onion's warning level: over slot-mini's own footer, which already says.
pub const HAS_BATTERY_DISPLAY: &str = "hasBatteryDisplay";

/// What the flag holds when it is ours (batmon only looks for the file).
const OURS: &str = "slot-mini";

/// Say that slot-mini's screen shows the battery, or stop saying so. A
/// flag that is someone else's (an Onion app's) is left as it is. Games
/// run without it, so batmon's icon still warns there.
pub fn battery_display(tmp: &std::path::Path, on: bool) {
    let flag = tmp.join(HAS_BATTERY_DISPLAY);
    match on {
        true if !flag.exists() => {
            let _ = std::fs::write(&flag, OURS);
        }
        true => {}
        false => {
            if std::fs::read_to_string(&flag).is_ok_and(|s| s == OURS) {
                let _ = std::fs::remove_file(&flag);
            }
        }
    }
}

/// batmon's file: a decimal percentage. Over 100 is a known bad read.
pub fn parse_perc_bat(text: &str) -> Option<u8> {
    let n: i64 = text.trim().parse().ok()?;
    (0..=100).contains(&n).then_some(n as u8)
}

/// `"charging": 3` in batmon's copy of `axp_test`'s answer
/// (`{"battery":87, "voltage":4012, "charging":3}`), which batmon rewrites
/// within a second of the charger being plugged in or out.
pub fn axp_charging(json: &str) -> bool {
    let Some(at) = json.find("\"charging\"") else {
        return false;
    };
    let rest = json[at + 10..]
        .trim_start()
        .trim_start_matches(':')
        .trim_start();
    rest.starts_with('3') && !rest[1..].starts_with(|c: char| c.is_ascii_digit())
}

/// `"wifi": 1` in MainUI's system.json, without a JSON parser.
pub fn wifi_setting(json: &str) -> bool {
    let Some(at) = json.find("\"wifi\"") else {
        return false;
    };
    let rest = json[at + 6..]
        .trim_start()
        .trim_start_matches(':')
        .trim_start();
    rest.starts_with('1')
}

impl Status for OnionStatus {
    fn battery(&mut self) -> Option<u8> {
        parse_perc_bat(&std::fs::read_to_string(&self.perc_bat).ok()?)
    }

    fn wifi(&mut self) -> bool {
        let on = std::fs::read_to_string(&self.system_json).is_ok_and(|j| wifi_setting(&j));
        on && std::fs::read_to_string(&self.operstate).is_ok_and(|s| s.trim() == "up")
    }

    fn clock(&mut self) -> (u32, u32) {
        local_hm()
    }

    fn charging(&mut self) -> bool {
        std::fs::read_to_string(&self.axp_result).is_ok_and(|j| axp_charging(&j))
    }

    fn wifi_switch(&mut self) -> Option<bool> {
        self.switch.get()
    }

    fn set_wifi(&mut self, on: bool) -> Result<bool, String> {
        self.switch.set(on)
    }

    fn online(&mut self) -> bool {
        self.wifi() && self.switch.routed()
    }

    fn cpu(&mut self) -> Option<String> {
        let clock = crate::cpufreq::describe(std::path::Path::new(crate::cpufreq::CPUFREQ));
        let own = self.cpu_use.sample();
        match (clock, own) {
            (Some(c), Some(p)) => Some(format!("CPU {c}, slot-mini {p:.1}%")),
            (Some(c), None) => Some(format!("CPU {c}")),
            (None, Some(p)) => Some(format!("slot-mini CPU {p:.1}%")),
            (None, None) => None,
        }
    }
}

/// The local time now (TZ from the environment), if the C library knows it.
pub fn local_tm() -> Option<libc::tm> {
    // SAFETY: both calls write only into `tm`.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        let ok = !libc::localtime_r(&now, &mut tm).is_null();
        #[cfg(windows)]
        let ok = libc::localtime_s(&mut tm, &now) == 0;
        ok.then_some(tm)
    }
}

/// Hours and minutes in the local zone (TZ from the environment).
pub fn local_hm() -> (u32, u32) {
    match local_tm() {
        Some(tm) => (tm.tm_hour as u32, tm.tm_min as u32),
        None => (0, 0),
    }
}

pub fn clock_text((h, m): (u32, u32), h24: bool) -> String {
    match h24 {
        true => format!("{h:02}:{m:02}"),
        false => format!("{}:{m:02}", if h % 12 == 0 { 12 } else { h % 12 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perc_bat() {
        assert_eq!(parse_perc_bat("87\n"), Some(87));
        assert_eq!(parse_perc_bat("1735289191"), None);
        assert_eq!(parse_perc_bat(""), None);
    }

    #[test]
    fn charging_from_axp_result() {
        assert!(axp_charging(
            "{\"battery\":87, \"voltage\":4012, \"charging\":3}"
        ));
        assert!(!axp_charging(
            "{\"battery\":87, \"voltage\":4012, \"charging\":0}"
        ));
        assert!(!axp_charging("{\"battery\":87, \"charging\":30}"));
        assert!(!axp_charging(""));
    }

    #[test]
    fn wifi_from_system_json() {
        assert!(wifi_setting("{\n\t\"vol\":\t20,\n\t\"wifi\":\t1,\n}"));
        assert!(!wifi_setting("{\"wifi\": 0}"));
        assert!(!wifi_setting("{}"));
    }

    #[test]
    fn onion_files() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::new(d.path().join("sd"), d.path().join("tmp"));
        std::fs::create_dir_all(&paths.sd).unwrap();
        std::fs::create_dir_all(&paths.tmp).unwrap();
        let oper = d.path().join("operstate");
        let mut s = OnionStatus::new(&paths).with_operstate(oper.clone());
        assert_eq!(s.battery(), None);
        assert!(!s.wifi());
        std::fs::write(paths.tmp.join("percBat"), "42").unwrap();
        std::fs::write(paths.sd.join("system.json"), "{\"wifi\":\t1}").unwrap();
        std::fs::write(&oper, "up\n").unwrap();
        assert_eq!(s.battery(), Some(42));
        assert!(s.wifi());
        assert!(!s.charging());
        std::fs::write(
            paths.tmp.join(".axp_result"),
            "{\"battery\":42, \"voltage\":3900, \"charging\":3}",
        )
        .unwrap();
        assert!(s.charging());
        // The switch is Onion's `wifi` key.
        assert_eq!(s.wifi_switch(), Some(true));
        assert_eq!(s.set_wifi(false), Ok(false));
        assert_eq!(s.wifi_switch(), Some(false));
        assert!(!s.wifi());
        assert!(!s.online());
    }

    #[test]
    fn battery_display_flag_is_only_taken_away_when_ours() {
        let d = tempfile::tempdir().unwrap();
        let flag = d.path().join(HAS_BATTERY_DISPLAY);
        battery_display(d.path(), true);
        assert!(flag.exists());
        // A restart finds its own flag and keeps it.
        battery_display(d.path(), true);
        battery_display(d.path(), false);
        assert!(!flag.exists());
        // An Onion app's flag is empty: not ours to remove.
        std::fs::write(&flag, "").unwrap();
        battery_display(d.path(), true);
        battery_display(d.path(), false);
        assert!(flag.exists());
    }

    #[test]
    fn clock_formats() {
        assert_eq!(clock_text((9, 5), true), "09:05");
        assert_eq!(clock_text((0, 30), false), "12:30");
        assert_eq!(clock_text((13, 0), false), "1:00");
    }
}
