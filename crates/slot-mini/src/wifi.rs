//! Onion's Wi-Fi switch, turned from slot-mini's MENU (docs/PLATFORM.md,
//! Wi-Fi).
//!
//! The switch is the `wifi` key of MainUI's `system.json`. Onion's
//! `update_networking.sh check` brings the radio up or down to match it:
//! the runtime runs that after MainUI when the key has changed, and
//! slot-mini runs it itself so the change does not wait for a game.
//! keymon keeps its own copy of the settings and writes all of them back
//! when the volume or the brightness changes, so it is told to read them
//! again (`/tmp/settings_changed`) or the next volume press would undo the
//! switch.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use crate::paths::Paths;

/// Where the kernel lists its routes.
const ROUTES: &str = "/proc/net/route";

pub struct Switch {
    system_json: PathBuf,
    /// keymon reads the settings again when it finds this.
    changed: PathBuf,
    script: PathBuf,
    routes: PathBuf,
    /// Counts the turns: a run of Onion's script that a later turn has
    /// overtaken is followed by another.
    turns: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
}

/// `"wifi": 1` in MainUI's system.json, if it says.
pub fn setting(json: &str) -> Option<bool> {
    let (at, len) = digits(json)?;
    Some(json[at..at + len].parse::<u32>().ok()? != 0)
}

/// system.json with the switch turned, and nothing else touched. `None`
/// when it has no `wifi` key to turn.
pub fn with_setting(json: &str, on: bool) -> Option<String> {
    let (at, len) = digits(json)?;
    let value = if on { "1" } else { "0" };
    Some(format!("{}{value}{}", &json[..at], &json[at + len..]))
}

/// Where the `wifi` key's number is, and how long.
fn digits(json: &str) -> Option<(usize, usize)> {
    let key = json.find("\"wifi\"")? + 6;
    let rest = &json[key..];
    let value = rest.trim_start().strip_prefix(':')?.trim_start();
    let len = value.chars().take_while(char::is_ascii_digit).count();
    (len > 0).then_some((json.len() - value.len(), len))
}

/// Whether the kernel has a default route through Wi-Fi: the radio is
/// joined and has its address, so a request can go out.
pub fn routed(routes: &str) -> bool {
    routes.lines().any(|l| {
        let mut f = l.split_whitespace();
        f.next() == Some("wlan0") && f.next() == Some("00000000")
    })
}

impl Switch {
    pub fn new(paths: &Paths) -> Switch {
        Switch {
            system_json: paths.sd.join("system.json"),
            changed: paths.tmp.join("settings_changed"),
            script: paths.sysdir().join("script/network/update_networking.sh"),
            routes: PathBuf::from(ROUTES),
            turns: Arc::new(AtomicU32::new(0)),
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    #[cfg(test)]
    fn with_routes(mut self, p: PathBuf) -> Self {
        self.routes = p;
        self
    }

    /// How the switch stands; `None` where there is none to read.
    pub fn get(&self) -> Option<bool> {
        setting(&std::fs::read_to_string(&self.system_json).ok()?)
    }

    pub fn routed(&self) -> bool {
        std::fs::read_to_string(&self.routes).is_ok_and(|r| routed(&r))
    }

    /// Turn the switch. `Ok(false)`: saved, but Onion's script is not
    /// there to act on it now; Onion does when slot-mini closes.
    pub fn set(&self, on: bool) -> Result<bool, String> {
        let json = std::fs::read_to_string(&self.system_json)
            .map_err(|e| format!("Onion's settings: {e}"))?;
        let turned = with_setting(&json, on).ok_or("Onion's settings have no Wi-Fi switch")?;
        if turned != json {
            slot_mini_store::atomic_write(&self.system_json, turned.as_bytes())
                .map_err(|e| format!("Onion's settings: {e}"))?;
        }
        let _ = std::fs::write(&self.changed, b"");
        if !self.script.is_file() {
            return Ok(false);
        }
        self.apply();
        Ok(true)
    }

    /// Run Onion's script, off the screen's thread: bringing Wi-Fi up
    /// takes it a few seconds. One run at a time, as Onion's runtime has
    /// it; a turn made meanwhile gets a run of its own afterwards.
    fn apply(&self) {
        self.turns.fetch_add(1, Ordering::SeqCst);
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let (script, turns, running) = (
            self.script.clone(),
            self.turns.clone(),
            self.running.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("slot-mini-wifi".into())
            .spawn(move || loop {
                let seen = turns.load(Ordering::SeqCst);
                run(&script);
                if turns.load(Ordering::SeqCst) != seen {
                    continue;
                }
                running.store(false, Ordering::SeqCst);
                // A turn between that look and the store found us
                // running: it is ours to act on, unless it has since
                // started a thread of its own.
                if turns.load(Ordering::SeqCst) == seen || running.swap(true, Ordering::SeqCst) {
                    break;
                }
            });
        if spawned.is_err() {
            self.running.store(false, Ordering::SeqCst);
        }
    }

    /// Whether Onion's script is still at work on the last turn.
    pub fn busy(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

/// `update_networking.sh check`, as Onion's runtime runs it. The boot
/// shim's environment preloads Onion's audio shim into every program;
/// Onion's script has a workaround for wpa_supplicant under it, and is
/// spared needing it.
fn run(script: &Path) {
    let done = std::process::Command::new("/bin/sh")
        .arg(script)
        .arg("check")
        .env_remove("LD_PRELOAD")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if let Err(e) = done {
        eprintln!("slot-mini: {}: {e}", script.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = "{\n\t\"vol\":\t20,\n\t\"wifi\":\t1,\n\t\"hibernate\":\t5\n}";

    #[test]
    fn reads_and_turns_only_the_wifi_key() {
        assert_eq!(setting(JSON), Some(true));
        let off = with_setting(JSON, false).unwrap();
        assert_eq!(
            off,
            "{\n\t\"vol\":\t20,\n\t\"wifi\":\t0,\n\t\"hibernate\":\t5\n}"
        );
        assert_eq!(setting(&off), Some(false));
        assert_eq!(with_setting(&off, true).unwrap(), JSON);
        assert_eq!(
            with_setting("{\"wifi\": 0}", true).unwrap(),
            "{\"wifi\": 1}"
        );
        // Nothing to turn.
        assert_eq!(setting("{\"vol\": 20}"), None);
        assert_eq!(with_setting("{\"vol\": 20}", true), None);
        assert_eq!(with_setting("{\"wifi\": true}", true), None);
        assert_eq!(with_setting("{\"wifi\"}", true), None);
    }

    #[test]
    fn a_default_route_through_wlan0_is_online() {
        let head = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\n";
        let local = "wlan0\t0001A8C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0\n";
        let default = "wlan0\t00000000\t0101A8C0\t0003\t0\t0\t0\t00000000\t0\t0\t0\n";
        assert!(!routed(head));
        assert!(!routed(&format!("{head}{local}")));
        assert!(routed(&format!("{head}{default}{local}")));
        assert!(!routed(&format!(
            "{head}{}",
            default.replace("wlan0", "lo")
        )));
    }

    #[cfg(unix)]
    #[test]
    fn turning_the_switch_writes_the_key_tells_keymon_and_runs_onions_script() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::new(d.path().join("sd"), d.path().join("tmp"));
        std::fs::create_dir_all(&paths.sd).unwrap();
        std::fs::create_dir_all(&paths.tmp).unwrap();
        let s = Switch::new(&paths).with_routes(d.path().join("route"));
        // No settings: no switch.
        assert_eq!(s.get(), None);
        assert!(s.set(true).is_err());
        std::fs::write(paths.sd.join("system.json"), JSON).unwrap();
        assert_eq!(s.get(), Some(true));
        // Without Onion's script the key is still turned.
        assert_eq!(s.set(false), Ok(false));
        assert_eq!(s.get(), Some(false));
        assert!(paths.tmp.join("settings_changed").exists());
        // With it, it is run with `check`, without the audio preload.
        let script = paths.sysdir().join("script/network/update_networking.sh");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        let ran = d.path().join("ran");
        std::fs::write(
            &script,
            format!(
                "echo \"$1 preload=${{LD_PRELOAD:-none}} wifi=$(grep -c '\"wifi\":\t1' '{}')\" >> '{}'\n",
                paths.sd.join("system.json").display(),
                ran.display()
            ),
        )
        .unwrap();
        assert_eq!(s.set(true), Ok(true));
        let start = std::time::Instant::now();
        while s.busy() {
            assert!(start.elapsed() < std::time::Duration::from_secs(30));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let log = std::fs::read_to_string(&ran).unwrap();
        assert_eq!(log.lines().last(), Some("check preload=none wifi=1"));
        assert_eq!(s.get(), Some(true));
        assert!(!s.routed());
    }
}
