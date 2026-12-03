#![allow(dead_code)]

pub mod desk;

use std::path::{Path, PathBuf};

use slot_mini::status::FixedStatus;
use slot_mini::{App, Options, Paths};
use slot_mini_gfx::{Button, Canvas, Event, SCREEN_H, SCREEN_W};

pub const FRAME_MS: u64 = 16;

pub struct Rig {
    pub dir: tempfile::TempDir,
    pub paths: Paths,
}

impl Rig {
    /// A fake Onion card with labels.
    pub fn new() -> Rig {
        Rig::with(true)
    }

    pub fn with(labels: bool) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("sd"), dir.path().join("tmp"));
        slot_mini::fixture::build(&paths.sd, labels).unwrap();
        std::fs::create_dir_all(&paths.tmp).unwrap();
        // Online labels are on by default; tests stay off the network
        // unless they turn them on (tests/label_service.rs).
        std::fs::create_dir_all(paths.data()).unwrap();
        std::fs::write(paths.data().join("settings.txt"), "online_labels = off\n").unwrap();
        Rig { dir, paths }
    }

    /// A PC library: the same folders, read as the PC app reads them, with
    /// a standalone RetroArch's cores beside it.
    #[cfg(feature = "pc")]
    pub fn pc() -> Rig {
        let mut rig = Rig::new();
        let cores = rig.dir.path().join("retroarch/cores");
        std::fs::create_dir_all(&cores).unwrap();
        for core in ["mgba_libretro", "gpsp_libretro", "gambatte_libretro"] {
            let name = format!("{core}{}", std::env::consts::DLL_SUFFIX);
            std::fs::write(cores.join(name), b"not a real core").unwrap();
        }
        rig.paths = Paths::pc(
            rig.paths.sd.clone(),
            rig.paths.tmp.clone(),
            slot_mini::paths::Pc { cores: Some(cores) },
        );
        rig
    }

    pub fn app(&self) -> Driver {
        let status = FixedStatus {
            battery: Some(76),
            wifi: false,
            clock: (12, 0),
            charging: false,
        };
        self.app_with(status)
    }

    pub fn app_with(&self, status: FixedStatus) -> Driver {
        self.app_sync(status, slot_mini::sync::Options::default())
    }

    /// The app with sync looking for PCs where `sync` says (a local hub).
    pub fn app_sync(&self, status: FixedStatus, sync: slot_mini::sync::Options) -> Driver {
        self.app_status(Box::new(status), sync)
    }

    /// The app over any status source.
    pub fn app_status(
        &self,
        status: Box<dyn slot_mini::status::Status>,
        sync: slot_mini::sync::Options,
    ) -> Driver {
        let opts = Options {
            sound: None,
            face_wait: None,
            seed: 7,
        };
        let app = App::new(self.paths.clone(), status, opts, 0).with_sync(sync);
        let mut d = Driver {
            app,
            frame: Canvas::new(SCREEN_W, SCREEN_H),
            now: 0,
        };
        d.frame();
        d
    }
}

pub struct Driver {
    pub app: App,
    pub frame: Canvas,
    pub now: u64,
}

impl Driver {
    pub fn frame(&mut self) {
        self.app.tick(self.now);
        self.app.render(&mut self.frame);
    }

    /// Run frames for `ms` milliseconds.
    pub fn run(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.now += FRAME_MS.min(end - self.now);
            self.frame();
        }
    }

    /// Run frames until `done`, for up to a minute of real time. Work done
    /// on threads (faces, prints, downloads) takes real time while the
    /// test's clock is simulated, and a loaded machine or qemu can take
    /// many times longer than a desktop: wait for the state, not a count.
    pub fn wait_until(&mut self, what: &str, done: impl Fn(&Driver) -> bool) {
        let start = std::time::Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(60),
                "gave up waiting for {what}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.run(FRAME_MS);
        }
    }

    pub fn press(&mut self, b: Button) {
        self.app.handle(Event::Press(b));
    }

    pub fn release(&mut self, b: Button) {
        self.app.handle(Event::Release(b));
    }

    /// Press, one frame, release, one frame.
    pub fn tap(&mut self, b: Button) {
        self.press(b);
        self.run(FRAME_MS);
        self.release(b);
        self.run(FRAME_MS);
    }

    pub fn selected(&self) -> String {
        self.app
            .current()
            .map(|(_, c)| c.stem.clone())
            .unwrap_or_default()
    }

    /// Tap Right until `stem` is selected.
    pub fn go_to(&mut self, stem: &str) {
        for _ in 0..64 {
            if self.selected() == stem {
                return;
            }
            self.tap(Button::Right);
        }
        panic!("{stem} is not on this shelf");
    }
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn failures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/golden-failures")
}

/// Compare against `tests/golden/<name>.png`. With `UPDATE_GOLDEN=1` the
/// golden is (re)written instead. Small differences are allowed so that the
/// same test passes on x86 and on armv7 under qemu, whose float rounding can
/// move an anti-aliased edge by a step.
pub fn golden(name: &str, frame: &Canvas) {
    let path = golden_dir().join(format!("{name}.png"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        slot_mini_gfx::save_png(frame, &path).unwrap();
        return;
    }
    let Ok(file) = std::fs::File::open(&path) else {
        let out = failures_dir().join(format!("{name}.png"));
        slot_mini_gfx::save_png(frame, &out).unwrap();
        panic!(
            "no golden {}; wrote {} (run with UPDATE_GOLDEN=1)",
            path.display(),
            out.display()
        );
    };
    let decoder = png::Decoder::new(file);
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(
        (info.width, info.height),
        (frame.w, frame.h),
        "{name}: size"
    );
    let want = &buf[..info.buffer_size()];
    let got = frame.to_rgba();
    let mut off = 0usize;
    let mut worst = 0u8;
    for (a, b) in want.chunks_exact(4).zip(got.chunks_exact(4)) {
        let d = (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap();
        worst = worst.max(d);
        if d > 24 {
            off += 1;
        }
    }
    let limit = (frame.w * frame.h) as usize / 500;
    if off > limit {
        let out = failures_dir().join(format!("{name}.png"));
        slot_mini_gfx::save_png(frame, &out).unwrap();
        panic!(
            "{name}: {off} pixels differ (limit {limit}, worst {worst}); actual written to {}",
            out.display()
        );
    }
}

/// A Miyoo's Wi-Fi as a test holds it: Onion's switch, whether the radio
/// has connected, and every turn of the switch slot-mini asked for.
#[derive(Default)]
pub struct Net {
    pub switch: bool,
    pub connected: bool,
    pub turns: Vec<bool>,
    /// What turning the switch answers; `None` is "done, and applied".
    pub refuse: Option<Result<bool, String>>,
}

/// A status source with a Wi-Fi switch.
pub struct SwitchStatus(pub std::sync::Arc<std::sync::Mutex<Net>>);

impl slot_mini::status::Status for SwitchStatus {
    fn battery(&mut self) -> Option<u8> {
        Some(76)
    }
    fn wifi(&mut self) -> bool {
        let n = self.0.lock().unwrap();
        n.switch && n.connected
    }
    fn clock(&mut self) -> (u32, u32) {
        (12, 0)
    }
    fn wifi_switch(&mut self) -> Option<bool> {
        Some(self.0.lock().unwrap().switch)
    }
    fn set_wifi(&mut self, on: bool) -> Result<bool, String> {
        let mut n = self.0.lock().unwrap();
        n.turns.push(on);
        match n.refuse.clone() {
            Some(Err(e)) => Err(e),
            Some(Ok(applied)) => {
                n.switch = on;
                Ok(applied)
            }
            None => {
                n.switch = on;
                n.connected &= on;
                Ok(true)
            }
        }
    }
}
