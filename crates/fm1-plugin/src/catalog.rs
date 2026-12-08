//! The firmware browser's list and its packages.
//!
//! The list is the page's own (web/firmwares.json as published: the firmwares that run in the emulator, which
//! tools/hub_catalog.mjs makes from the FM-1 Firmware Hub's catalog and our own list). It is read from the network at
//! most once a day and kept in the Music folder's fm1-emu/firmwares, with the packages the user loaded: the browser
//! works from what is there when there is no network. A package is fetched when it is loaded, never before, from the
//! address the list gives, and checked against the list's sha256 where the list has one.
//!
//! Nothing here runs on the audio thread or in a window's frame: [`open`] and [`fetch`] work on threads of their own.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const LIST: &str = "https://joakimeriksson.github.io/fm1-emu/firmwares.json";
/// who asks, as the Hub's rules for its list want it said
const AGENT: &str = concat!("fm1-emu-tether/", env!("CARGO_PKG_VERSION"), " (+https://github.com/GurYN/fm1-emu-tether)");
/// where the page keeps a picture of each firmware's screen, as the emulator drew it: <id>.webp, the LCD's 240 x 240
const SHOTS: &str = "https://joakimeriksson.github.io/fm1-emu/shots/";
/// a picture kept here is asked again after this long (a firmware's new version may look different)
const SHOT_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const DAY: Duration = Duration::from_secs(24 * 3600);
const MAX_LIST: usize = 8 << 20;
/// The line the Hub's licence (CC BY 4.0) asks for where its list is shown.
pub const CREDIT: &str = "Firmware list: The Firmware Hub – thefirmwarehub.com";
pub const CREDIT_URL: &str = "https://thefirmwarehub.com";

/// A firmware of the list. What the list may not have is optional: a list of a later shape still reads.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub about: String,
    pub repo: Option<String>,
    /// where the package is; none: a firmware the user brings (M-VAVE's current one)
    pub package: Option<String>,
    /// the lowest CPU clock it was seen to run at
    #[serde(rename = "minMhz")]
    pub min_mhz: Option<u32>,
    pub sha256: Option<String>,
    /// the Hub's words for what it is (synth, drums, ...): one in the list, or a few
    #[serde(default, deserialize_with = "words")]
    pub kind: Vec<String>,
}

/// A word, a list of words, or neither (anything else: none, and the entry still reads).
fn words<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => vec![s],
        serde_json::Value::Array(a) => a.into_iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    })
}

#[derive(Default)]
pub struct State {
    pub list: Arc<Vec<Entry>>,
    /// what happened last, for the browser's foot
    pub status: String,
    pub busy: bool,
    read: bool,
}

pub fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Default::default)
}

/// Where the list and the packages are kept: the Music folder's fm1-emu/firmwares (a plugin host's sandbox lets a
/// plugin write there), else the temporary folder's.
pub fn dir() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(|h| PathBuf::from(h).join("Music").join("fm1-emu").join("firmwares"))
        .filter(|d| std::fs::create_dir_all(d).is_ok())
        .unwrap_or_else(|| std::env::temp_dir().join("fm1-emu").join("firmwares"))
}

/// The list's firmwares that have a package to fetch. (An entry that does not read is left out, not the list.)
pub fn parse(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| format!("the list does not read: {e}"))?;
    let all = v["firmwares"].as_array().ok_or("the list has no firmwares")?;
    let list: Vec<Entry> = all
        .iter()
        .filter_map(|f| serde_json::from_value::<Entry>(f.clone()).ok())
        .filter(|e| !e.id.is_empty() && e.package.as_deref().is_some_and(|p| p.starts_with("https://")))
        .collect();
    if list.is_empty() {
        return Err("the list has no firmware with a package".into());
    }
    Ok(list)
}

/// The browser opens: the list kept on disk, if it was not read yet, then the network's if the kept one is a day
/// old or `force`. On a thread; [`state`] has the result.
pub fn open(force: bool) {
    {
        let mut s = state().lock().unwrap();
        if s.busy {
            return;
        }
        s.busy = true;
    }
    std::thread::spawn(move || {
        let file = dir().join("firmwares.json");
        let read = std::mem::replace(&mut state().lock().unwrap().read, true);
        if !read {
            if let Ok(list) = std::fs::read(&file).map_err(|e| e.to_string()).and_then(|b| parse(&b)) {
                state().lock().unwrap().list = Arc::new(list);
            }
        }
        let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        let have = !state().lock().unwrap().list.is_empty();
        let status = if !force && have && age.is_some_and(|a| a < DAY) {
            None
        } else {
            state().lock().unwrap().status = "Reading the list…".into();
            Some(match get(LIST, MAX_LIST).and_then(|b| parse(&b).map(|l| (b, l))) {
                Ok((bytes, list)) => {
                    let n = list.len();
                    state().lock().unwrap().list = Arc::new(list);
                    match keep(&file, &bytes) {
                        Ok(()) => format!("{n} firmwares"),
                        Err(e) => format!("{n} firmwares (the list is not kept: {e})"),
                    }
                }
                Err(e) if have => format!("The list kept here is shown; the network's: {e}"),
                Err(e) => format!("No list: {e}"),
            })
        };
        let mut s = state().lock().unwrap();
        s.status = status.unwrap_or_else(|| format!("{} firmwares", s.list.len()));
        s.busy = false;
    });
}

/// The name a package is kept under: its address's last part where that is a plain `.fwsc` name, else its id.
pub fn file_name(e: &Entry) -> String {
    let plain = |s: &str| !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    let last = e.package.as_deref().and_then(|p| p.split(['?', '#']).next()).and_then(|p| p.rsplit('/').next()).unwrap_or("");
    if last.len() > 5 && last.len() <= 120 && last.to_ascii_lowercase().ends_with(".fwsc") && plain(last) {
        return last.to_string();
    }
    let id: String = e.id.chars().filter(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).take(80).collect();
    format!("{}.fwsc", if id.is_empty() { "firmware" } else { &id })
}

/// The list's firmware that runs, by the name its package was loaded under (the file's, without `.fwsc`).
pub fn running(list: &[Entry], name: &str) -> Option<usize> {
    if name.is_empty() {
        return None;
    }
    list.iter().position(|e| file_name(e).strip_suffix(".fwsc").is_some_and(|stem| stem == name))
        .or_else(|| list.iter().position(|e| e.id == name))
}

/// The package's file, if it is here already.
pub fn local(e: &Entry) -> Option<PathBuf> {
    Some(dir().join(file_name(e))).filter(|p| p.is_file())
}

/// Whether `bytes` are the package the list means (true where the list has no sha256).
pub fn matches(e: &Entry, bytes: &[u8]) -> bool {
    let Some(want) = e.sha256.as_deref() else { return true };
    let got: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    got.eq_ignore_ascii_case(want.trim())
}

/// The package's file: the one here if it is the list's, else fetched. Blocks: for a thread of its own.
pub fn fetch(e: &Entry) -> Result<PathBuf, String> {
    let path = dir().join(file_name(e));
    if let Ok(bytes) = std::fs::read(&path) {
        if matches(e, &bytes) {
            return Ok(path);
        }
    }
    let url = e.package.as_deref().filter(|p| p.starts_with("https://")).ok_or("the list gives no package for it")?;
    let bytes = get(url, crate::savefile::MAX_SAVE)?;
    if !matches(e, &bytes) {
        return Err("the package is not the one the list names (its sha256 differs): not loaded".into());
    }
    keep(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

fn get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(60)).user_agent(AGENT).build();
    let r = agent.get(url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("the server answers {code}"),
        e => e.to_string(),
    })?;
    let mut bytes = Vec::new();
    r.into_reader().take(max as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > max {
        return Err("too large".into());
    }
    Ok(bytes)
}

/// Whole or not at all: a file half written is never the list or a package.
fn keep(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("no folder")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut f = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    f.persist(path).map_err(|e| e.error.to_string())?;
    Ok(())
}

/// A firmware's screen, for the browser's card.
#[derive(Clone)]
pub enum Shot {
    /// being read (from the folder, or the network)
    Wait,
    /// the page has none, or it did not read
    None,
    /// 240 x 240, RGBA
    Here(Arc<Vec<u8>>),
}

pub const SHOT_SIDE: usize = 240;

/// The picture of the screen of the firmware `id`: kept in the folder's `shots`, asked of the page the first time
/// it is wanted and again when the one kept is a week old. Does not block: [`Shot::Wait`] until a thread has it.
pub fn shot(id: &str) -> Shot {
    static SHOTS_HERE: OnceLock<Mutex<std::collections::HashMap<String, Shot>>> = OnceLock::new();
    let all = SHOTS_HERE.get_or_init(Default::default);
    if let Some(s) = all.lock().unwrap().get(id) {
        return s.clone();
    }
    // (an id is a file's name here: only the plain ones)
    if id.is_empty() || id.len() > 80 || !id.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c)) {
        return Shot::None;
    }
    all.lock().unwrap().insert(id.to_owned(), Shot::Wait);
    let id = id.to_owned();
    std::thread::spawn(move || {
        let file = dir().join("shots").join(format!("{id}.webp"));
        let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a < SHOT_AGE);
        let kept = std::fs::read(&file).ok();
        // (an empty file: the page had none when it was asked)
        let bytes = match kept {
            Some(b) if fresh => b,
            kept => match get(&format!("{SHOTS}{id}.webp"), 1 << 20) {
                Ok(b) => {
                    let _ = keep(&file, &b);
                    b
                }
                Err(e) => {
                    if e.contains("404") {
                        let _ = keep(&file, &[]);
                    }
                    kept.unwrap_or_default()
                }
            },
        };
        let shot = decode_shot(&bytes).map_or(Shot::None, |p| Shot::Here(Arc::new(p)));
        all.lock().unwrap().insert(id, shot);
    });
    Shot::Wait
}

/// A WebP of the LCD's size as RGBA.
fn decode_shot(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    if d.dimensions() != (SHOT_SIDE as u32, SHOT_SIDE as u32) {
        return None;
    }
    let alpha = d.has_alpha();
    let mut px = vec![0; d.output_buffer_size()?];
    d.read_image(&mut px).ok()?;
    Some(if alpha { px } else { px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() })
}

/// The kinds the list's firmwares have, in order; none where the list does not say.
pub fn kinds(list: &[Entry]) -> Vec<String> {
    let mut k: Vec<String> = list.iter().flat_map(|e| e.kind.iter().cloned()).filter(|k| !k.is_empty()).collect();
    k.sort();
    k.dedup();
    k
}

/// Whether the firmware answers a search: every word of it in its name, author, text, licence or kind.
pub fn finds(e: &Entry, words: &str) -> bool {
    let hay = format!("{} {} {} {} {} {}", e.name, e.author, e.about, e.license, e.id, e.kind.join(" ")).to_lowercase();
    words.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"note":"n","default":"felucca","skipped":{},"firmwares":[
        {"id":"mvave","name":"M-VAVE stock firmware (your copy)","version":"","author":"M-VAVE","license":"M-VAVE's own","about":"bring it","byo":true},
        {"id":"sloop","name":"SLOOP","version":"2.8.5","author":"isod89","license":"GPL-3.0","about":"A groovebox.","repo":"https://github.com/isod89/sloop-fm1","package":"https://thefirmwarehub.com/fw/sloop-2.8.5.fwsc","hub":"sloop","kind":"groove","minMhz":120,"minMhzPackage":"sloop-2.8.5.fwsc","later":{"a":1}},
        {"id":"plain","name":"Plain","package":"http://example.com/plain.fwsc"},
        {"id":"odd","name":"Odd","author":"someone","kind":["synth","dev",3],"package":"https://example.com/get?file=../../x"},
        {"name":"no id","package":"https://example.com/a.fwsc"}]}"#;

    #[test]
    fn the_list_gives_the_firmwares_with_a_package_over_https() {
        let l = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(l.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["sloop", "odd"]);
        assert_eq!((l[0].min_mhz, l[0].version.as_str()), (Some(120), "2.8.5"));
        assert!(parse(b"{}").is_err() && parse(b"[").is_err() && parse(br#"{"firmwares":[]}"#).is_err());
    }

    #[test]
    fn a_package_is_kept_under_a_plain_name() {
        let l = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(file_name(&l[0]), "sloop-2.8.5.fwsc");
        assert_eq!((running(&l, "sloop-2.8.5"), running(&l, "odd"), running(&l, "sloop"), running(&l, "")), (Some(0), Some(1), Some(0), None));
        assert_eq!(file_name(&l[1]), "odd.fwsc");
        let e = |id: &str, p: &str| Entry { id: id.into(), package: Some(p.into()), ..Default::default() };
        assert_eq!(file_name(&e("../up", "https://x/.hidden.fwsc")), "up.fwsc");
        assert_eq!(file_name(&e("", "https://x/a b.fwsc")), "firmware.fwsc");
        assert_eq!(file_name(&e("a", "https://x/A-1.0.FWSC?x=1#y")), "A-1.0.FWSC");
    }

    #[test]
    fn a_package_is_checked_where_the_list_has_its_sha256() {
        let mut e = Entry::default();
        assert!(matches(&e, b"abc"));
        e.sha256 = Some("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD".into());
        assert!(matches(&e, b"abc") && !matches(&e, b"abd"));
    }

    #[test]
    fn a_search_wants_every_word() {
        let l = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(kinds(&l), ["dev", "groove", "synth"]);
        assert!(finds(&l[0], "") && finds(&l[0], "groove ISOD") && finds(&l[0], "gpl") && !finds(&l[0], "groove drums"));
    }
}
