// Adapted from slot (https://github.com/BrandonKowalski/slot) at e66715d:
//   crates/slot/src/art/jobs.rs (load_index, other, path_of, make_one, lost,
//     got, image, label_for, fetch_art, get_index)
//   crates/slot/src/art/rom.rs (rom_crc)
//   crates/slot/src/update.rs (UpdateFail, agent, request_fail, timeouts)
// Changes: the art host is a parameter (tests point it at a local server and
//   a settings key can move it); the index cache lives in
//   App/slot-mini/cache/art; slot's background job queue, bulk fetching and
//   studio save are replaced by `studio_prints`, which fetches the two labels
//   the on-device studio offers. Requests run on the caller's thread; the app
//   calls them from a worker thread. `label_for` is handed the index entry
//   instead of reading the ROM for it. `fetch_missing` keeps a memo
//   (`labels.memo`, see memo.rs, which is slot-mini's own) of ROM checksums,
//   of the carts the index had nothing for and of when the index was last
//   checked, so a start with nothing new to learn reads no ROM and asks the
//   host nothing. A 5xx, 408 or 429 for an image ends the fetch like a lost
//   network (`status_fail`), so it is never remembered as a missing label.
// Copyright (C) Brandon Kowalski and slot contributors. GPL-3.0-or-later.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use slot_mini_store::Cart;

use super::index::{ArtIndex, Entry, Look};
use super::make::{self, Kind};
use super::memo::{self, Memo, RomKey};

const CACHE: &str = "App/slot-mini/cache/art";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const API_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const DOWNLOAD_LIMIT: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateFail {
    NoWifi,
    Offline,
    Clock,
    Download,
    Bad,
}

pub enum IndexFetch {
    Fresh { body: Vec<u8>, etag: Option<String> },
    NotModified,
}

type GetIndex<'a> = dyn FnMut(Option<&str>) -> Result<IndexFetch, UpdateFail> + 'a;

/// An index, and what the label memo needs to know about it.
struct Loaded {
    index: ArtIndex,
    /// Names this very index: its ETag or, without one, a checksum of its
    /// bytes. Another index from the host has another identity.
    identity: String,
    /// Whether the host answered for it just now. Not so for the cached
    /// index standing in when the host cannot be reached.
    answered: bool,
}

fn identity(etag: Option<&str>, body: &[u8]) -> String {
    match etag {
        Some(t) if !t.is_empty() && !t.contains(['\n', '\r']) => format!("etag {t}"),
        _ => format!("crc {:08x}", crc32fast::hash(body)),
    }
}

/// The index, from the host when it changed (ETag) or from the cache.
pub fn load_index(root: &Path, get: &mut GetIndex) -> Result<ArtIndex, UpdateFail> {
    load(root, get).map(|loaded| loaded.index)
}

fn load(root: &Path, get: &mut GetIndex) -> Result<Loaded, UpdateFail> {
    let dir = root.join(CACHE);
    let (json, tag) = (dir.join("index.json"), dir.join("index.etag"));
    let mut etag = None;
    let cached = std::fs::read_to_string(&json).ok().and_then(|text| {
        let index = ArtIndex::parse(&text)?;
        etag = std::fs::read_to_string(&tag).ok();
        Some(Loaded {
            index,
            identity: identity(etag.as_deref(), text.as_bytes()),
            answered: false,
        })
    });
    let from_cache = |fail: UpdateFail| cached.ok_or(fail);
    match get(etag.as_deref()) {
        Ok(IndexFetch::Fresh { body, etag }) => {
            let Some(index) = std::str::from_utf8(&body).ok().and_then(ArtIndex::parse) else {
                return from_cache(UpdateFail::Bad);
            };
            let identity = identity(etag.as_deref(), &body);
            let _ = std::fs::remove_file(&tag);
            let saved = make::write_replacing(&json, &body).is_ok();
            if let (true, Some(t)) = (saved, etag) {
                let _ = make::write_replacing(&tag, t.as_bytes());
            }
            Ok(Loaded {
                index,
                identity,
                answered: true,
            })
        }
        Ok(IndexFetch::NotModified) => from_cache(UpdateFail::Bad).map(|loaded| Loaded {
            answered: true,
            ..loaded
        }),
        Err(e) => from_cache(e),
    }
}

fn other(kind: Kind) -> Kind {
    match kind {
        Kind::Real => Kind::Logo,
        Kind::Logo => Kind::Real,
    }
}

fn path_of(entry: &Entry, kind: Kind) -> Option<&str> {
    match kind {
        Kind::Real => entry.real.as_deref(),
        Kind::Logo => entry.logo.as_deref(),
    }
}

fn make_one(kind: Kind, bytes: &[u8], look: Option<&Look>, cart: &Cart) -> Option<Vec<u8>> {
    match kind {
        Kind::Real => make::real_label(bytes, cart.platform),
        Kind::Logo => make::logo_label(bytes, look, &cart.stem, cart.platform),
    }
}

fn lost(e: &UpdateFail) -> bool {
    matches!(
        e,
        UpdateFail::Offline | UpdateFail::Clock | UpdateFail::NoWifi
    )
}

type Fetch<'a> = dyn FnMut(&str) -> Result<Vec<u8>, UpdateFail> + 'a;

fn got(fetch: &mut Fetch, url: &str) -> Result<Option<Vec<u8>>, UpdateFail> {
    match fetch(url) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if lost(&e) => Err(e),
        Err(_) => Ok(None),
    }
}

/// slot's index names PNGs; the host serves WebP beside each one.
fn image(base: &str, fetch: &mut Fetch, path: &str) -> Result<Option<Vec<u8>>, UpdateFail> {
    if let Some(stem) = path.strip_suffix(".png") {
        if let Some(bytes) = got(fetch, &format!("{base}{stem}.webp"))? {
            return Ok(Some(bytes));
        }
    }
    got(fetch, &format!("{base}{path}"))
}

pub fn rom_crc(path: &Path) -> std::io::Result<u32> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hasher.finalize());
        }
        hasher.update(&buf[..n]);
    }
}

fn entry_for<'a>(cart: &Cart, index: &'a ArtIndex) -> Option<&'a Entry> {
    index.get(rom_crc(&cart.rom).ok()?)
}

/// One label of `kind` (or, failing that, the other kind), as a PNG, from
/// the cart's entry in the index.
pub fn label_for(
    base: &str,
    cart: &Cart,
    kind: Kind,
    entry: &Entry,
    fetch: &mut Fetch,
) -> Result<Option<Vec<u8>>, UpdateFail> {
    for k in [kind, other(kind)] {
        let Some(path) = path_of(entry, k) else {
            continue;
        };
        let Some(bytes) = image(base, fetch, path)? else {
            continue;
        };
        if let Some(png) = make_one(k, &bytes, entry.look.as_ref(), cart) {
            return Ok(Some(png));
        }
    }
    Ok(None)
}

/// What the on-device label printer offers for a cart: the scanned label
/// and the logo label, each if the service has it.
#[derive(Default, Debug)]
pub struct Prints {
    pub real: Option<Vec<u8>>,
    pub logo: Option<Vec<u8>>,
}

pub fn studio_prints(root: &Path, base: &str, cart: &Cart) -> Result<Prints, UpdateFail> {
    let agent = agent(DOWNLOAD_TIMEOUT);
    let index = load_index(root, &mut |etag| get_index(base, etag))?;
    let Some(entry) = entry_for(cart, &index) else {
        return Ok(Prints::default());
    };
    let mut fetch = |url: &str| fetch_art(&agent, url);
    let mut one = |kind: Kind| -> Result<Option<Vec<u8>>, UpdateFail> {
        let Some(path) = path_of(entry, kind) else {
            return Ok(None);
        };
        let Some(bytes) = image(base, &mut fetch, path)? else {
            return Ok(None);
        };
        Ok(make_one(kind, &bytes, entry.look.as_ref(), cart))
    };
    Ok(Prints {
        real: one(Kind::Real)?,
        logo: one(Kind::Logo)?,
    })
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(timeout))
        .user_agent(format!("slot-mini/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn request_fail(e: &ureq::Error) -> UpdateFail {
    let text = format!("{e:?}");
    match text.contains("Expired") || text.contains("NotValidYet") {
        true => UpdateFail::Clock,
        false => UpdateFail::Offline,
    }
}

/// What a refusal from the host means for one image. "Not there" is an
/// answer, and the label memo may remember it; a host in trouble (5xx) or
/// asking for patience (408, 429) has not answered, so the fetch stops as
/// it does when the network goes and nothing is remembered as missing.
fn status_fail(code: u16) -> UpdateFail {
    match code {
        408 | 429 | 500..=599 => UpdateFail::Offline,
        _ => UpdateFail::Download,
    }
}

fn fetch_art(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, UpdateFail> {
    let response = match agent.get(url).call() {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(code)) => return Err(status_fail(code)),
        Err(e) => return Err(request_fail(&e)),
    };
    let mut body = Vec::new();
    response
        .into_body()
        .into_with_config()
        .limit(DOWNLOAD_LIMIT)
        .reader()
        .read_to_end(&mut body)
        .map_err(|_| UpdateFail::Offline)?;
    Ok(body)
}

fn get_index(base: &str, etag: Option<&str>) -> Result<IndexFetch, UpdateFail> {
    let mut request = agent(API_TIMEOUT).get(format!("{base}index.json"));
    if let Some(t) = etag {
        request = request.header("If-None-Match", t);
    }
    let response = match request.call() {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(304)) => return Ok(IndexFetch::NotModified),
        Err(e) => return Err(request_fail(&e)),
    };
    if response.status() == 304 {
        return Ok(IndexFetch::NotModified);
    }
    let etag = response
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut body = Vec::new();
    response
        .into_body()
        .into_with_config()
        .limit(DOWNLOAD_LIMIT)
        .reader()
        .read_to_end(&mut body)
        .map_err(|_| UpdateFail::Download)?;
    Ok(IndexFetch::Fresh { body, etag })
}

/// The host with exactly one trailing slash.
pub fn base_url(host: &str) -> String {
    format!("{}/", host.trim_end_matches('/'))
}

type Crc<'a> = dyn FnMut(&Path) -> std::io::Result<u32> + 'a;

/// A cart the fetch is after: no label yet, at `label` once it has one.
struct Wanted {
    cart: Cart,
    label: PathBuf,
    key: Option<RomKey>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A ROM's checksum: the memo's while the file is as it was, else read from
/// the file and remembered.
fn checksum(memo: &mut Memo, wanted: &Wanted, crc: &mut Crc) -> Option<u32> {
    let key = wanted.key.as_ref();
    if let Some(sum) = key.and_then(|k| memo.crc(k)) {
        return Some(sum);
    }
    let sum = crc(&wanted.cart.rom).ok()?;
    if let Some(k) = key {
        memo.set_crc(k, sum);
    }
    Some(sum)
}

/// Fetch labels for carts that have no local label, one at a time, writing
/// each new file with `make::write_new` (which never replaces a file).
/// Every label that lands is sent back. Stops at the first sign the network
/// is gone. Local label files always win: carts with one are skipped.
///
/// What it learns is kept in `labels.memo`, so the next start does not read
/// the same ROMs and ask for the same missing labels again. While every cart
/// left is one the index is known to have nothing for, the index itself is
/// only checked once a day.
pub fn fetch_missing(
    root: &Path,
    base: &str,
    carts: Vec<Cart>,
    landed: &std::sync::mpsc::Sender<(Cart, PathBuf)>,
) -> Result<usize, UpdateFail> {
    let mut downloads = None;
    fetch_missing_with(
        root,
        base,
        carts,
        landed,
        unix_now(),
        &mut |etag| get_index(base, etag),
        &mut |url| {
            let agent = downloads.get_or_insert_with(|| agent(DOWNLOAD_TIMEOUT));
            fetch_art(agent, url)
        },
        &mut |rom| rom_crc(rom),
    )
}

/// `fetch_missing` with the clock, the host and the ROM reader passed in.
fn fetch_missing_with(
    root: &Path,
    base: &str,
    carts: Vec<Cart>,
    landed: &std::sync::mpsc::Sender<(Cart, PathBuf)>,
    now: u64,
    get: &mut GetIndex,
    fetch: &mut Fetch,
    crc: &mut Crc,
) -> Result<usize, UpdateFail> {
    let wanted: Vec<Wanted> = carts
        .into_iter()
        .filter(|c| c.label.is_none())
        .filter_map(|cart| {
            let label = make::label_path(root, &cart);
            if label.exists() {
                return None;
            }
            let key = RomKey::of(root, &cart.rom);
            Some(Wanted { cart, label, key })
        })
        .collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let file = root.join(CACHE).join(memo::FILE);
    let was = Memo::load(&file);
    let missed = |memo: &Memo, w: &Wanted| w.key.as_ref().is_some_and(|k| memo.missed(k));
    if was.fresh(base, now) && wanted.iter().all(|w| missed(&was, w)) {
        return Ok(0);
    }
    let loaded = load(root, get)?;
    let mut memo = was.clone();
    memo.see_index(base, &loaded.identity);
    if loaded.answered {
        memo.checked_at(now);
    }
    let keys = wanted.iter().filter_map(|w| w.key.as_ref());
    memo.keep_only(&keys.map(|k| k.path.clone()).collect::<HashSet<_>>());
    let mut n = 0;
    let mut end = Ok(());
    for w in wanted {
        if w.label.exists() {
            memo.forget(w.key.as_ref());
            continue;
        }
        if missed(&memo, &w) {
            continue;
        }
        let Some(sum) = checksum(&mut memo, &w, crc) else {
            continue;
        };
        let found = match loaded.index.get(sum) {
            Some(entry) => label_for(base, &w.cart, Kind::Real, entry, fetch),
            None => Ok(None),
        };
        let png = match found {
            Ok(Some(png)) => png,
            Ok(None) => {
                memo.set_missed(w.key.as_ref());
                continue;
            }
            // The network went: this cart is no miss, and what was learned
            // before it still holds.
            Err(e) => {
                end = Err(e);
                break;
            }
        };
        let Ok(new) = make::write_new(&w.label, &png) else {
            continue;
        };
        memo.forget(w.key.as_ref());
        if !new {
            continue;
        }
        n += 1;
        if landed.send((w.cart, w.label)).is_err() {
            break;
        }
    }
    if memo != was {
        let _ = memo.save(&file);
    }
    end.map(|()| n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use slot_mini_store::Platform;
    use std::collections::HashMap;

    const REAL: &[u8] = include_bytes!("../../../../assets/fetch_example_real.png");
    const BASE: &str = "http://art.test/";
    const NOON: u64 = 1_800_000_000;
    const DAY: u64 = memo::FRESH_SECS;

    /// A pretend label host: an index, perhaps with an ETag, and images.
    struct Host {
        index: String,
        etag: Option<&'static str>,
        images: HashMap<String, Vec<u8>>,
        /// No answer at all.
        offline: bool,
        /// The index is served, then the network goes.
        drops: bool,
    }

    impl Host {
        fn new(index: String) -> Host {
            Host {
                index,
                etag: Some("\"v1\""),
                images: HashMap::new(),
                offline: false,
                drops: false,
            }
        }

        /// A host with a scanned label for each of these carts.
        fn with_labels(carts: &[&Cart]) -> Host {
            let mut host = Host::new(index_of(carts));
            host.images
                .insert(format!("{BASE}labels/real.png"), REAL.to_vec());
            host
        }
    }

    fn index_of(carts: &[&Cart]) -> String {
        let entries: Vec<String> = carts
            .iter()
            .map(|c| {
                let crc = rom_crc(&c.rom).unwrap();
                format!("\"{crc:08x}\": {{\"support-texture\": \"labels/real.png\"}}")
            })
            .collect();
        format!("{{{}}}", entries.join(", "))
    }

    /// What one run asked of the host and of the card.
    struct Ran {
        result: Result<usize, UpdateFail>,
        index_asked: usize,
        images_asked: Vec<String>,
        roms_read: Vec<String>,
        landed: Vec<(Cart, PathBuf)>,
    }

    fn run(root: &Path, host: &Host, carts: &[&Cart], now: u64) -> Ran {
        run_at(root, BASE, host, carts, now)
    }

    fn run_at(root: &Path, base: &str, host: &Host, carts: &[&Cart], now: u64) -> Ran {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut index_asked = 0;
        let mut images_asked = Vec::new();
        let mut roms_read = Vec::new();
        let result = fetch_missing_with(
            root,
            base,
            carts.iter().map(|&c| c.clone()).collect(),
            &tx,
            now,
            &mut |etag| {
                index_asked += 1;
                if host.offline {
                    return Err(UpdateFail::Offline);
                }
                if etag.is_some() && etag == host.etag {
                    return Ok(IndexFetch::NotModified);
                }
                Ok(IndexFetch::Fresh {
                    body: host.index.clone().into_bytes(),
                    etag: host.etag.map(str::to_string),
                })
            },
            &mut |url| {
                images_asked.push(url.to_string());
                if host.offline || host.drops {
                    return Err(UpdateFail::Offline);
                }
                host.images.get(url).cloned().ok_or(UpdateFail::Download)
            },
            &mut |rom| {
                roms_read.push(rom.file_name().unwrap().to_str().unwrap().to_string());
                rom_crc(rom)
            },
        );
        drop(tx);
        Ran {
            result,
            index_asked,
            images_asked,
            roms_read,
            landed: rx.iter().collect(),
        }
    }

    /// An unlabelled GBA cart with a ROM of these bytes under `root`.
    fn cart(root: &Path, stem: &str, bytes: &[u8]) -> Cart {
        let rom = root.join("Roms/GBA").join(format!("{stem}.gba"));
        std::fs::create_dir_all(rom.parent().unwrap()).unwrap();
        std::fs::write(&rom, bytes).unwrap();
        Cart {
            platform: Platform::Gba,
            stem: stem.into(),
            rom,
            label: None,
            title: String::new(),
            code: String::new(),
            shell: None,
        }
    }

    fn memo_text(root: &Path) -> String {
        std::fs::read_to_string(root.join(CACHE).join(memo::FILE)).unwrap()
    }

    fn set_mtime(rom: &Path, secs: u64) {
        let file = std::fs::File::options().write(true).open(rom).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn a_second_run_within_a_day_asks_nothing_and_reads_no_rom() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (a, b) = (cart(root, "A", b"aaaa"), cart(root, "B", b"bbbb"));
        let host = Host::new("{}".into());
        let first = run(root, &host, &[&a, &b], NOON);
        assert_eq!(first.result, Ok(0));
        assert_eq!(first.index_asked, 1);
        assert_eq!(first.roms_read, ["A.gba", "B.gba"]);
        for later in [NOON, NOON + 3600, NOON + DAY - 1] {
            let again = run(root, &host, &[&a, &b], later);
            assert_eq!(again.result, Ok(0));
            assert_eq!(again.index_asked, 0, "at {later}");
            assert!(again.images_asked.is_empty() && again.roms_read.is_empty());
        }
    }

    #[test]
    fn an_entry_without_a_usable_image_is_a_miss_too() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = cart(root, "A", b"aaaa");
        // The index names an image the host does not have.
        let host = Host::new(index_of(&[&a]));
        let first = run(root, &host, &[&a], NOON);
        assert_eq!(first.result, Ok(0));
        assert_eq!(
            first.images_asked,
            [
                format!("{BASE}labels/real.webp"),
                format!("{BASE}labels/real.png")
            ]
        );
        let again = run(root, &host, &[&a], NOON + 60);
        assert_eq!((again.index_asked, again.images_asked.len()), (0, 0));
        assert!(again.roms_read.is_empty());
    }

    #[test]
    fn after_a_day_the_index_is_checked_but_misses_are_not_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (a, b) = (cart(root, "A", b"aaaa"), cart(root, "B", b"bbbb"));
        let host = Host::new("{}".into());
        run(root, &host, &[&a, &b], NOON);
        let next_day = run(root, &host, &[&a, &b], NOON + DAY);
        assert_eq!(next_day.result, Ok(0));
        assert_eq!(next_day.index_asked, 1);
        assert!(next_day.images_asked.is_empty() && next_day.roms_read.is_empty());
        // That check counts for the day after it.
        let soon = run(root, &host, &[&a, &b], NOON + DAY + 60);
        assert_eq!(soon.index_asked, 0);
    }

    #[test]
    fn a_clock_gone_backwards_checks_the_index_and_reads_no_rom() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = cart(root, "A", b"aaaa");
        let host = Host::new("{}".into());
        run(root, &host, &[&a], NOON);
        let earlier = run(root, &host, &[&a], NOON - 5);
        assert_eq!(earlier.result, Ok(0));
        assert_eq!(earlier.index_asked, 1);
        assert!(earlier.images_asked.is_empty() && earlier.roms_read.is_empty());
    }

    #[test]
    fn a_new_index_retries_the_misses_with_the_stored_checksums() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (a, b) = (cart(root, "A", b"aaaa"), cart(root, "B", b"bbbb"));
        let mut host = Host::with_labels(&[]);
        assert_eq!(run(root, &host, &[&a, &b], NOON).roms_read.len(), 2);
        // The service publishes an index that has A.
        host.index = index_of(&[&a]);
        host.etag = Some("\"v2\"");
        let retried = run(root, &host, &[&a, &b], NOON + DAY);
        assert_eq!(retried.result, Ok(1));
        assert_eq!(retried.index_asked, 1);
        assert!(retried.roms_read.is_empty(), "{:?}", retried.roms_read);
        assert_eq!(retried.landed.len(), 1);
        assert_eq!(retried.landed[0].0.stem, "A");
        // B was tried again, found missing again, and is remembered so.
        let after = run(root, &host, &[&b], NOON + DAY + 60);
        assert_eq!((after.index_asked, after.roms_read.len()), (0, 0));
    }

    #[test]
    fn without_an_etag_the_index_bytes_are_its_identity() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = cart(root, "A", b"aaaa");
        let mut host = Host::with_labels(&[]);
        host.etag = None;
        run(root, &host, &[&a], NOON);
        assert!(memo_text(root).contains("\nindex\tcrc "));
        // The same bytes again: still a miss, nothing read or fetched.
        let same = run(root, &host, &[&a], NOON + DAY);
        assert_eq!(same.index_asked, 1);
        assert!(same.images_asked.is_empty() && same.roms_read.is_empty());
        host.index = index_of(&[&a]);
        let changed = run(root, &host, &[&a], NOON + 2 * DAY);
        assert_eq!(changed.result, Ok(1));
        assert!(changed.roms_read.is_empty());
    }

    #[test]
    fn another_host_is_asked_at_once_and_the_misses_tried_on_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = cart(root, "A", b"aaaa");
        // Both hosts tag their index alike, as two copies of one site would.
        let host = Host::new(index_of(&[&a]));
        run(root, &host, &[&a], NOON);
        let other = "http://other.test/";
        let moved = run_at(root, other, &host, &[&a], NOON + 60);
        assert_eq!(moved.result, Ok(0));
        assert_eq!(moved.index_asked, 1);
        assert_eq!(moved.images_asked[0], format!("{other}labels/real.webp"));
        assert!(moved.roms_read.is_empty());
        let settled = run_at(root, other, &host, &[&a], NOON + 120);
        assert_eq!((settled.index_asked, settled.images_asked.len()), (0, 0));
    }

    #[test]
    fn a_rom_whose_size_or_time_changed_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (a, b) = (cart(root, "A", b"aaaa"), cart(root, "B", b"bbbb"));
        set_mtime(&a.rom, NOON - 500);
        set_mtime(&b.rom, NOON - 500);
        let host = Host::new("{}".into());
        run(root, &host, &[&a, &b], NOON);
        // Another size, the same time.
        std::fs::write(&a.rom, b"aaaaaa").unwrap();
        set_mtime(&a.rom, NOON - 500);
        let resized = run(root, &host, &[&a, &b], NOON + 60);
        assert_eq!(resized.index_asked, 1);
        assert_eq!(resized.roms_read, ["A.gba"]);
        // The same size, another time.
        std::fs::write(&b.rom, b"BBBB").unwrap();
        set_mtime(&b.rom, NOON - 400);
        let touched = run(root, &host, &[&a, &b], NOON + 120);
        assert_eq!(touched.roms_read, ["B.gba"]);
        let settled = run(root, &host, &[&a, &b], NOON + 180);
        assert_eq!((settled.index_asked, settled.roms_read.len()), (0, 0));
    }

    #[test]
    fn a_replaced_rom_that_is_now_in_the_index_gets_its_label() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = cart(root, "A", b"a bad dump");
        set_mtime(&a.rom, NOON - 500);
        let good = cart(&root.join("elsewhere"), "A", b"the good dump");
        let host = Host::with_labels(&[&good]);
        assert_eq!(run(root, &host, &[&a], NOON).result, Ok(0));
        std::fs::write(&a.rom, b"the good dump").unwrap();
        let replaced = run(root, &host, &[&a], NOON + 60);
        assert_eq!(replaced.result, Ok(1));
        assert_eq!(replaced.roms_read, ["A.gba"]);
    }

    #[test]
    fn a_lost_network_records_no_miss_and_keeps_the_checksums() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (a, b) = (cart(root, "A", b"aaaa"), cart(root, "B", b"bbbb"));
        let mut host = Host::with_labels(&[&a, &b]);
        // No answer at all, and no cached index: nothing is learned.
        host.offline = true;
        let dead = run(root, &host, &[&a, &b], NOON);
        assert_eq!(dead.result, Err(UpdateFail::Offline));
        assert!(dead.roms_read.is_empty());
        assert!(!root.join(CACHE).join(memo::FILE).exists());
        // The index arrives, then the network goes at A's image.
        host.offline = false;
        host.drops = true;
        let dropped = run(root, &host, &[&a, &b], NOON + 60);
        assert_eq!(dropped.result, Err(UpdateFail::Offline));
        assert_eq!(dropped.roms_read, ["A.gba"]);
        let text = memo_text(root);
        assert!(text.contains("\t-\tRoms/GBA/A.gba\n"), "{text}");
        assert!(!text.contains("miss"), "{text}");
        // Back online: both are looked up, A without reading its ROM again.
        host.drops = false;
        let back = run(root, &host, &[&a, &b], NOON + 120);
        assert_eq!(back.result, Ok(2));
        assert_eq!(back.index_asked, 1);
        assert_eq!(back.roms_read, ["B.gba"]);
    }

    #[test]
    fn a_cached_index_with_the_host_away_does_not_count_as_a_check() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = cart(root, "A", b"aaaa");
        let mut host = Host::new("{}".into());
        run(root, &host, &[&a], NOON);
        host.offline = true;
        let away = run(root, &host, &[&a], NOON + DAY);
        assert_eq!(away.result, Ok(0));
        assert_eq!(away.index_asked, 1);
        assert!(away.roms_read.is_empty());
        // The host was not reached, so the next start asks it again.
        host.offline = false;
        assert_eq!(run(root, &host, &[&a], NOON + DAY + 60).index_asked, 1);
        assert_eq!(run(root, &host, &[&a], NOON + DAY + 120).index_asked, 0);
    }

    #[test]
    fn a_corrupt_memo_is_an_empty_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = cart(root, "A", b"aaaa");
        let file = root.join(CACHE).join(memo::FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            b"\xff\xfe\x00rom\tmiss\tmiss\n\nindex\nchecked\t-1\n\x80",
        )
        .unwrap();
        let host = Host::new("{}".into());
        let first = run(root, &host, &[&a], NOON);
        assert_eq!(first.result, Ok(0));
        assert_eq!(first.index_asked, 1);
        assert_eq!(first.roms_read, ["A.gba"]);
        // It was written afresh, and holds.
        let crc = rom_crc(&a.rom).unwrap();
        assert!(memo_text(root).contains(&format!("\t{crc:08x}\tmiss\tRoms/GBA/A.gba\n")));
        let again = run(root, &host, &[&a], NOON + 60);
        assert_eq!((again.index_asked, again.roms_read.len()), (0, 0));
    }

    #[test]
    fn a_label_that_lands_is_written_new_and_sent() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (a, b) = (cart(root, "A", b"aaaa"), cart(root, "B", b"bbbb"));
        // C is scanned as unlabelled, but a label file is there by now.
        let c = cart(root, "C", b"cccc");
        let kept = make::label_path(root, &c);
        std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
        std::fs::write(&kept, b"mine").unwrap();
        let host = Host::with_labels(&[&a, &c]);
        let ran = run(root, &host, &[&a, &b, &c], NOON);
        assert_eq!(ran.result, Ok(1));
        assert_eq!(ran.roms_read, ["A.gba", "B.gba"]);
        let label = make::label_path(root, &a);
        assert_eq!(ran.landed, vec![(a.clone(), label.clone())]);
        let written = std::fs::read(&label).unwrap();
        assert!(written.starts_with(b"\x89PNG"));
        assert_eq!(std::fs::read(&kept).unwrap(), b"mine");
        // Only the cart still without a label is remembered.
        let text = memo_text(root);
        assert!(text.contains("Roms/GBA/B.gba") && !text.contains("A.gba"));
        assert!(!text.contains("C.gba"), "{text}");
        // A cart whose label is there asks for nothing at all.
        let labelled = run(root, &host, &[&a, &c], NOON + 2 * DAY);
        assert_eq!(labelled.result, Ok(0));
        assert_eq!(labelled.index_asked, 0);
        assert_eq!(std::fs::read(&label).unwrap(), written);
    }

    #[test]
    fn a_host_in_trouble_is_not_a_missing_label() {
        assert_eq!(status_fail(404), UpdateFail::Download);
        assert_eq!(status_fail(403), UpdateFail::Download);
        for code in [408, 429, 500, 502, 503] {
            assert!(lost(&status_fail(code)), "{code}");
        }
    }
}
