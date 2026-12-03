//! What the background label fetch learned, kept between starts so it is
//! not learned again: each ROM's checksum, which carts the service had no
//! label for, and when the index was last checked.
//!
//! `labels.memo` beside the cached index, one fact a line, tab-separated:
//!
//! ```text
//! host<TAB><the label host's base URL>
//! index<TAB><identity of the index the misses were found under>
//! checked<TAB><unix seconds the host last answered for the index>
//! rom<TAB><size><TAB><mtime, unix seconds><TAB><crc32, 8 hex digits><TAB><miss or -><TAB><path>
//! ```
//!
//! The identity is `etag <ETag>` or, for an index served without one,
//! `crc <crc32 of index.json, 8 hex digits>`. A ROM's path is relative to
//! the card. A line that does not read is skipped, so a damaged file is an
//! empty memo. Deleting the file only costs one more full pass.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::make;

pub const FILE: &str = "labels.memo";

/// How long a checked index is trusted while every cart left is a miss.
pub const FRESH_SECS: u64 = 24 * 60 * 60;

/// A ROM as the memo knows it: where it is and the size and time it had.
/// A file that was replaced has another size or time, and is read again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RomKey {
    pub path: String,
    size: u64,
    mtime: u64,
}

impl RomKey {
    /// `None` for a ROM the memo cannot name or cannot stat; such a cart is
    /// simply looked up every time.
    pub fn of(root: &Path, rom: &Path) -> Option<RomKey> {
        let path = rom.strip_prefix(root).unwrap_or(rom).to_str()?;
        if path.is_empty() || path.contains(['\n', '\r']) {
            return None;
        }
        let meta = std::fs::metadata(rom).ok()?;
        let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(RomKey {
            path: path.to_string(),
            size: meta.len(),
            mtime: mtime.as_secs(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rom {
    size: u64,
    mtime: u64,
    crc: u32,
    miss: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memo {
    host: Option<String>,
    identity: Option<String>,
    checked: Option<u64>,
    roms: BTreeMap<String, Rom>,
}

impl Memo {
    pub fn load(path: &Path) -> Memo {
        match std::fs::read(path) {
            Ok(bytes) => Memo::parse(&String::from_utf8_lossy(&bytes)),
            Err(_) => Memo::default(),
        }
    }

    pub fn parse(text: &str) -> Memo {
        let mut memo = Memo::default();
        for line in text.lines() {
            match line.split_once('\t') {
                Some(("host", host)) if !host.is_empty() => memo.host = Some(host.to_string()),
                Some(("index", id)) if !id.is_empty() => memo.identity = Some(id.to_string()),
                Some(("checked", at)) => memo.checked = at.parse().ok().or(memo.checked),
                Some(("rom", rest)) => {
                    if let Some((path, rom)) = rom_line(rest) {
                        memo.roms.insert(path.to_string(), rom);
                    }
                }
                _ => {}
            }
        }
        memo
    }

    fn text(&self) -> String {
        let mut out = String::new();
        if let Some(host) = &self.host {
            out.push_str(&format!("host\t{host}\n"));
        }
        if let Some(id) = &self.identity {
            out.push_str(&format!("index\t{id}\n"));
        }
        if let Some(at) = self.checked {
            out.push_str(&format!("checked\t{at}\n"));
        }
        for (path, rom) in &self.roms {
            let miss = if rom.miss { "miss" } else { "-" };
            out.push_str(&format!(
                "rom\t{}\t{}\t{:08x}\t{miss}\t{path}\n",
                rom.size, rom.mtime, rom.crc
            ));
        }
        out
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        make::write_replacing(path, self.text().as_bytes())
    }

    /// Whether this host's index was checked within the last day. A clock
    /// that reads earlier than the check says nothing, so that is not fresh.
    pub fn fresh(&self, host: &str, now: u64) -> bool {
        let checked = |at: u64| now >= at && now - at < FRESH_SECS;
        self.host.as_deref() == Some(host) && self.checked.is_some_and(checked)
    }

    pub fn checked_at(&mut self, now: u64) {
        self.checked = Some(now);
    }

    /// The index in use. Misses belong to the index they were found under:
    /// under another one, or another host's, every cart is tried again.
    pub fn see_index(&mut self, host: &str, identity: &str) {
        if self.host.as_deref() == Some(host) && self.identity.as_deref() == Some(identity) {
            return;
        }
        if self.host.as_deref() != Some(host) {
            self.checked = None;
        }
        self.host = one_line(host).map(str::to_string);
        self.identity = one_line(identity).map(str::to_string);
        for rom in self.roms.values_mut() {
            rom.miss = false;
        }
    }

    fn rom(&self, key: &RomKey) -> Option<&Rom> {
        self.roms
            .get(&key.path)
            .filter(|rom| rom.size == key.size && rom.mtime == key.mtime)
    }

    pub fn crc(&self, key: &RomKey) -> Option<u32> {
        self.rom(key).map(|rom| rom.crc)
    }

    pub fn set_crc(&mut self, key: &RomKey, crc: u32) {
        let rom = Rom {
            size: key.size,
            mtime: key.mtime,
            crc,
            miss: false,
        };
        self.roms.insert(key.path.clone(), rom);
    }

    /// Whether the index in use is known to have nothing for this ROM.
    pub fn missed(&self, key: &RomKey) -> bool {
        self.identity.is_some() && self.rom(key).is_some_and(|rom| rom.miss)
    }

    /// Remember that the index in use has nothing for this ROM. Without a
    /// checksum for the file as it is now there is nothing to tie it to.
    pub fn set_missed(&mut self, key: Option<&RomKey>) {
        let (Some(key), Some(_)) = (key, &self.identity) else {
            return;
        };
        if let Some(rom) = self.roms.get_mut(&key.path) {
            rom.miss = rom.size == key.size && rom.mtime == key.mtime;
        }
    }

    /// Forget a ROM whose cart has its label.
    pub fn forget(&mut self, key: Option<&RomKey>) {
        if let Some(key) = key {
            self.roms.remove(&key.path);
        }
    }

    /// Forget every ROM but these, so the memo never outgrows the carts
    /// that still lack a label.
    pub fn keep_only(&mut self, paths: &HashSet<String>) {
        self.roms.retain(|path, _| paths.contains(path));
    }
}

/// A value that fits on one line of the memo, or none.
fn one_line(value: &str) -> Option<&str> {
    match value.is_empty() || value.contains(['\n', '\r']) {
        true => None,
        false => Some(value),
    }
}

fn rom_line(rest: &str) -> Option<(&str, Rom)> {
    let mut parts = rest.splitn(5, '\t');
    let size = parts.next()?.parse().ok()?;
    let mtime = parts.next()?.parse().ok()?;
    let crc = parts.next()?;
    let miss = match parts.next()? {
        "miss" => true,
        "-" => false,
        _ => return None,
    };
    let path = parts.next().filter(|p| !p.is_empty())?;
    if crc.len() != 8 {
        return None;
    }
    let crc = u32::from_str_radix(crc, 16).ok()?;
    let rom = Rom {
        size,
        mtime,
        crc,
        miss,
    };
    Some((path, rom))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(path: &str, size: u64, mtime: u64) -> RomKey {
        RomKey {
            path: path.into(),
            size,
            mtime,
        }
    }

    const HOST: &str = "http://art.test/";

    #[test]
    fn a_memo_reads_back_what_it_wrote() {
        let mut memo = Memo::default();
        memo.see_index(HOST, "etag \"v1\"");
        memo.checked_at(1_700_000_000);
        let (a, b) = (
            key("Roms/GBA/A (USA).gba", 10, 20),
            key("Roms/GB/b\tb.gb", 3, 4),
        );
        memo.set_crc(&a, 0x0000_beef);
        memo.set_crc(&b, 0xdead_0001);
        memo.set_missed(Some(&b));
        let text = memo.text();
        assert_eq!(
            text,
            "host\thttp://art.test/\nindex\tetag \"v1\"\nchecked\t1700000000\n\
             rom\t3\t4\tdead0001\tmiss\tRoms/GB/b\tb.gb\n\
             rom\t10\t20\t0000beef\t-\tRoms/GBA/A (USA).gba\n"
        );
        let back = Memo::parse(&text);
        assert_eq!(back, memo);
        assert_eq!(back.crc(&a), Some(0xbeef));
        assert!(back.missed(&b) && !back.missed(&a));
    }

    #[test]
    fn garbled_lines_are_skipped_and_garbage_is_an_empty_memo() {
        assert_eq!(
            Memo::parse("\u{0}\u{1}\u{fffd} not a memo\n\n\t\t\t"),
            Memo::default()
        );
        let text = "what\tis this\n\
                    rom\t10\t20\t0000beef\t-\tgood.gba\n\
                    rom\tten\t20\t0000beef\t-\tbad size.gba\n\
                    rom\t10\t20\tbeef\t-\tshort crc.gba\n\
                    rom\t10\t20\t0000beef\tmaybe\tbad flag.gba\n\
                    rom\t10\t20\t0000beef\t-\n\
                    checked\tyesterday\n\
                    host\t\n\
                    index\t\n";
        let memo = Memo::parse(text);
        assert_eq!(memo.crc(&key("good.gba", 10, 20)), Some(0xbeef));
        assert_eq!(memo.roms.len(), 1);
        assert_eq!((memo.host, memo.identity, memo.checked), (None, None, None));
    }

    #[test]
    fn a_checksum_holds_only_for_the_same_size_and_time() {
        let mut memo = Memo::default();
        memo.see_index(HOST, "crc 00000001");
        memo.set_crc(&key("a.gba", 10, 20), 7);
        memo.set_missed(Some(&key("a.gba", 10, 20)));
        assert!(memo.missed(&key("a.gba", 10, 20)));
        for other in [key("a.gba", 11, 20), key("a.gba", 10, 21)] {
            assert_eq!(memo.crc(&other), None);
            assert!(!memo.missed(&other));
        }
    }

    #[test]
    fn another_index_forgets_the_misses_and_keeps_the_checksums() {
        let mut memo = Memo::default();
        let a = key("a.gba", 10, 20);
        memo.see_index(HOST, "etag one");
        memo.set_crc(&a, 7);
        memo.set_missed(Some(&a));
        memo.see_index(HOST, "etag one");
        assert!(memo.missed(&a));
        memo.see_index(HOST, "etag two");
        assert!(!memo.missed(&a));
        assert_eq!(memo.crc(&a), Some(7));
    }

    #[test]
    fn another_host_forgets_the_misses_and_its_index_is_unchecked() {
        let mut memo = Memo::default();
        let a = key("a.gba", 10, 20);
        memo.see_index(HOST, "etag one");
        memo.checked_at(1000);
        memo.set_crc(&a, 7);
        memo.set_missed(Some(&a));
        assert!(memo.fresh(HOST, 1001) && !memo.fresh("http://other.test/", 1001));
        memo.see_index("http://other.test/", "etag one");
        assert!(!memo.missed(&a));
        assert!(!memo.fresh("http://other.test/", 1001));
        assert_eq!(memo.crc(&a), Some(7));
    }

    #[test]
    fn misses_without_an_index_count_for_nothing() {
        let memo = Memo::parse("rom\t10\t20\t00000007\tmiss\ta.gba\n");
        assert!(!memo.missed(&key("a.gba", 10, 20)));
    }

    #[test]
    fn fresh_is_under_a_day_and_never_with_a_clock_gone_back() {
        let mut memo = Memo::default();
        assert!(!memo.fresh(HOST, 5));
        memo.see_index(HOST, "etag one");
        assert!(!memo.fresh(HOST, 5));
        memo.checked_at(1000);
        assert!(memo.fresh(HOST, 1000) && memo.fresh(HOST, 1000 + FRESH_SECS - 1));
        assert!(!memo.fresh(HOST, 1000 + FRESH_SECS));
        assert!(!memo.fresh(HOST, 999));
    }

    #[test]
    fn only_the_carts_still_unlabelled_are_kept() {
        let mut memo = Memo::default();
        memo.set_crc(&key("a.gba", 1, 1), 1);
        memo.set_crc(&key("b.gba", 1, 1), 2);
        memo.keep_only(&HashSet::from(["b.gba".to_string()]));
        assert_eq!(memo.crc(&key("a.gba", 1, 1)), None);
        assert_eq!(memo.crc(&key("b.gba", 1, 1)), Some(2));
    }
}
