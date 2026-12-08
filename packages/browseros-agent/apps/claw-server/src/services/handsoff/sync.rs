//! The same Juno on each of the person's computers (a personal and a work laptop, say).
//!
//! There is no Juno server. Each computer writes one sealed file, `<device id>.juno`, into a
//! folder the person already syncs (iCloud Drive, Dropbox, OneDrive, Google Drive), and reads the
//! others' files from it. The files are AES-256-GCM sealed with a key that only the person's
//! computers hold: the first computer makes it and shows it as a pairing code, which the person
//! types on the next one. The sync service sees only ciphertext.
//!
//! What travels: rules, the profile and answer bank, the account registry (never passwords),
//! page recipes, the jobs pipeline, spending limits and history, the agent roster and limits,
//! agents' memory notes, the calendar and watches. The person can switch any of these off per
//! computer, so a work laptop can keep, say, the profile to itself.
//!
//! What stays: logins, passwords, codes and cards (the browser's own stores), approvals (each
//! browser enforces its own gate, and agents on one computer can't be approved from another),
//! today's token use, which browser profile an agent works in (profiles differ per computer),
//! and a watch's checks (only the computer that made it runs it; the others show it). Each
//! computer also writes a short status, so the others can say "Work laptop: 2 agents working,
//! 1 waiting for you there".
//!
//! Merging is three-way per other computer: the base is that computer's file as it was the last
//! time it was merged here. Lists of records with an `id` merge record by record (a record
//! deleted on one side and unchanged on the other goes; one changed on the other side stays),
//! objects merge key by key, and when both sides changed the same value the newer file wins.

use super::store::{JsonStore, now_ms};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;

const CONFIG_FILE: &str = "sync.json";
const KEY_FILE: &str = "sync.key";
const BASE_FILE: &str = "sync-base.enc";
const MAGIC: &[u8] = b"JUNOSYNC1";
const SUBFOLDER: &str = "Juno sync";
/// A computer rewrites its file at least this often, so the others know it is on.
const HEARTBEAT_MS: i64 = 5 * 60_000;
/// A computer whose file is older than this is shown as off.
const ONLINE_MS: i64 = 12 * 60_000;
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Section {
    Rules,
    Profile,
    Accounts,
    Recipes,
    Jobs,
    Payments,
    Agents,
    Memory,
    Calendar,
    Watches,
}

impl Section {
    pub const ALL: [Section; 10] = [
        Section::Rules,
        Section::Profile,
        Section::Accounts,
        Section::Recipes,
        Section::Jobs,
        Section::Payments,
        Section::Agents,
        Section::Memory,
        Section::Calendar,
        Section::Watches,
    ];

    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Section::Rules => "rules",
            Section::Profile => "profile",
            Section::Accounts => "accounts",
            Section::Recipes => "recipes",
            Section::Jobs => "jobs",
            Section::Payments => "payments",
            Section::Agents => "agents",
            Section::Memory => "memory",
            Section::Calendar => "calendar",
            Section::Watches => "watches",
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Section::Rules => "Rules and permissions",
            Section::Profile => "Your profile and answers",
            Section::Accounts => "Accounts list (not passwords)",
            Section::Recipes => "Page shortcuts",
            Section::Jobs => "Job pipeline",
            Section::Payments => "Spending limits and history",
            Section::Agents => "Agents and their limits",
            Section::Memory => "Agents' notes",
            Section::Calendar => "Calendar",
            Section::Watches => "Watches",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.id() == text)
    }
}

/// What a computer is doing, written with its file so the others can show it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceStatus {
    /// One line per errand being worked on ("Apply to Grab: filling in page 3").
    pub working: Vec<String>,
    /// How many things wait for the person on that computer, and the first few.
    pub waiting: usize,
    pub waiting_headlines: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bundle {
    version: u32,
    device_id: String,
    device_name: String,
    written_ms: i64,
    #[serde(default)]
    status: DeviceStatus,
    #[serde(default)]
    sections: BTreeMap<String, Value>,
}

/// Another computer, as last read from its file.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub written_ms: i64,
    #[serde(default)]
    pub status: DeviceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Config {
    device_id: String,
    device_name: String,
    /// The folder the person syncs; our files go in its "Juno sync" subfolder.
    folder: Option<String>,
    /// Sections this computer neither sends nor takes.
    off: BTreeSet<Section>,
    peers: Vec<Peer>,
    last_sync_ms: Option<i64>,
    last_error: Option<String>,
    /// When this computer's own data last changed, for "newer wins" on a clash.
    changed_ms: i64,
    written_ms: i64,
    written_hash: Option<String>,
}

/// Each other computer's sections as they were when last merged here.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Bases {
    peers: BTreeMap<String, PeerBase>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PeerBase {
    written_ms: i64,
    sections: BTreeMap<String, Value>,
}

/// What the cockpit's sync screen shows.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncView {
    pub on: bool,
    pub device_id: String,
    pub device_name: String,
    pub folder: Option<String>,
    pub sections: Vec<SectionView>,
    pub computers: Vec<ComputerView>,
    pub last_sync_ms: Option<i64>,
    pub last_error: Option<String>,
    pub suggested_folders: Vec<SuggestedFolder>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionView {
    pub id: &'static str,
    pub label: &'static str,
    pub on: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerView {
    pub id: String,
    pub name: String,
    pub online: bool,
    pub last_seen_ms: i64,
    pub status: DeviceStatus,
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedFolder {
    pub name: &'static str,
    pub path: String,
}

/// What one sync did, for the audit and the screen.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    /// Sections changed here by another computer, with who changed them.
    pub took: Vec<(String, String)>,
    pub wrote: bool,
    pub problems: Vec<String>,
}

pub struct Sync {
    store: JsonStore,
    state: Mutex<Inner>,
}

struct Inner {
    config: Config,
    key: Option<[u8; 32]>,
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    if SystemRandom::new().fill(&mut bytes).is_err() {
        // ring's system randomness never fails on supported platforms; fall back to a ULID.
        let ulid = ulid::Ulid::new().0.to_be_bytes();
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = ulid[index % ulid.len()];
        }
    }
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn checksum(key: &[u8; 32]) -> u8 {
    ring::digest::digest(&ring::digest::SHA256, key).as_ref()[0]
}

/// The pairing code for a key: base32, in groups of four, with a check character at the end so
/// a typo is caught on the spot.
#[must_use]
pub fn pairing_code(key: &[u8; 32]) -> String {
    let mut bytes = key.to_vec();
    bytes.push(checksum(key));
    let mut chars = String::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            chars.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        chars.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    chars
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

/// Reads a pairing code back, ignoring case, spaces and dashes. `None` when it is mistyped.
#[must_use]
pub fn parse_pairing_code(code: &str) -> Option<[u8; 32]> {
    let mut bytes = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in code.chars().filter(|ch| ch.is_ascii_alphanumeric()) {
        let ch = ch.to_ascii_uppercase();
        // Common misreadings of a code typed from a screen.
        let ch = match ch {
            '0' => 'O',
            '1' => 'I',
            '8' => 'B',
            other => other,
        };
        let value = ALPHABET.iter().position(|&a| a as char == ch)?;
        buffer = (buffer << 5) | u32::try_from(value).ok()?;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    if bytes.len() != 33 {
        return None;
    }
    let key: [u8; 32] = bytes[..32].try_into().ok()?;
    (checksum(&key) == bytes[32]).then_some(key)
}

fn aead(key: &[u8; 32]) -> anyhow::Result<LessSafeKey> {
    let key = UnboundKey::new(&AES_256_GCM, key).map_err(|_| anyhow::anyhow!("bad sync key"))?;
    Ok(LessSafeKey::new(key))
}

/// Seals a file for one computer: the device id is bound in, so files can't be swapped.
fn seal(key: &[u8; 32], device: &str, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
    let nonce: [u8; NONCE_LEN] = random_bytes();
    let mut data = plain.to_vec();
    aead(key)?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(device.as_bytes()),
            &mut data,
        )
        .map_err(|_| anyhow::anyhow!("could not encrypt"))?;
    let mut out = MAGIC.to_vec();
    out.extend(nonce);
    out.extend(data);
    Ok(out)
}

fn unseal(key: &[u8; 32], device: &str, sealed: &[u8]) -> anyhow::Result<Vec<u8>> {
    let rest = sealed
        .strip_prefix(MAGIC)
        .ok_or_else(|| anyhow::anyhow!("not a Juno sync file"))?;
    anyhow::ensure!(rest.len() > NONCE_LEN, "sync file is too short");
    let (nonce, rest) = rest.split_at(NONCE_LEN);
    let nonce =
        Nonce::try_assume_unique_for_key(nonce).map_err(|_| anyhow::anyhow!("bad nonce"))?;
    let mut data = rest.to_vec();
    let plain = aead(key)?
        .open_in_place(nonce, Aad::from(device.as_bytes()), &mut data)
        .map_err(|_| anyhow::anyhow!("paired with a different code"))?;
    Ok(plain.to_vec())
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// `~/x` and `~` expanded; anything else must already be absolute.
fn expand(folder: &str) -> Option<PathBuf> {
    let folder = folder.trim();
    let path = if folder == "~" {
        home()?
    } else if let Some(rest) = folder
        .strip_prefix("~/")
        .or_else(|| folder.strip_prefix("~\\"))
    {
        home()?.join(rest)
    } else {
        PathBuf::from(folder)
    };
    path.is_absolute().then_some(path)
}

/// Synced folders that exist on this computer, for the setup screen.
#[must_use]
pub fn suggested_folders() -> Vec<SuggestedFolder> {
    let Some(home) = home() else {
        return Vec::new();
    };
    let candidates: [(&'static str, &str); 7] = [
        ("iCloud Drive", "Library/Mobile Documents/com~apple~CloudDocs"),
        ("iCloud Drive", "iCloudDrive"),
        ("Dropbox", "Dropbox"),
        ("OneDrive", "OneDrive"),
        ("Google Drive", "Google Drive/My Drive"),
        ("Google Drive", "My Drive"),
        ("Google Drive", "Google Drive"),
    ];
    let mut out: Vec<SuggestedFolder> = Vec::new();
    for (name, rel) in candidates {
        let path = home.join(rel);
        if path.is_dir() && !out.iter().any(|existing| existing.name == name) {
            out.push(SuggestedFolder {
                name,
                path: path.to_string_lossy().into_owned(),
            });
        }
    }
    out
}

fn default_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|name| name.trim().trim_end_matches(".local").to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "This computer".into())
}

fn id_of(value: &Value) -> Option<&str> {
    value.get("id").and_then(Value::as_str)
}

fn keyed(items: &[Value]) -> bool {
    items.iter().all(|item| id_of(item).is_some())
}

/// Three-way merge of one value. `None` is "absent" (deleted, or never there).
#[must_use]
pub fn merge3(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
    prefer_remote: bool,
) -> Option<Value> {
    if local == remote || remote == base {
        return local.cloned();
    }
    if local == base {
        return remote.cloned();
    }
    match (local, remote) {
        (Some(Value::Object(l)), Some(Value::Object(r))) => {
            let b = base.and_then(Value::as_object);
            let mut out = Map::new();
            for key in l.keys().chain(r.keys().filter(|key| !l.contains_key(*key))) {
                if let Some(value) = merge3(
                    b.and_then(|b| b.get(key)),
                    l.get(key),
                    r.get(key),
                    prefer_remote,
                ) {
                    out.insert(key.clone(), value);
                }
            }
            Some(Value::Object(out))
        }
        (Some(Value::Array(l)), Some(Value::Array(r))) if keyed(l) && keyed(r) => {
            let by_id = |items: &[Value]| -> BTreeMap<String, Value> {
                items
                    .iter()
                    .filter_map(|item| id_of(item).map(|id| (id.to_string(), item.clone())))
                    .collect()
            };
            let b = base
                .and_then(Value::as_array)
                .filter(|items| keyed(items))
                .map(|items| by_id(items))
                .unwrap_or_default();
            let (lm, rm) = (by_id(l), by_id(r));
            let mut out = Vec::new();
            let order = l.iter().chain(
                r.iter()
                    .filter(|item| id_of(item).is_some_and(|id| !lm.contains_key(id))),
            );
            for item in order {
                let Some(id) = id_of(item) else { continue };
                if let Some(value) = merge3(b.get(id), lm.get(id), rm.get(id), prefer_remote) {
                    out.push(value);
                }
            }
            Some(Value::Array(out))
        }
        (Some(l), Some(r)) => Some(if prefer_remote { r.clone() } else { l.clone() }),
        // Deleted on one side, changed on the other: keep the change.
        (Some(only), None) | (None, Some(only)) => Some(only.clone()),
        (None, None) => None,
    }
}

fn hash_of(value: &impl Serialize) -> String {
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    hex(&ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref()[..12])
}

impl Sync {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let mut config = store
            .load::<Config>(CONFIG_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        if config.device_id.is_empty() {
            config.device_id = hex(&random_bytes::<8>());
            config.device_name = default_name();
        }
        let key = store
            .load_bytes(KEY_FILE)
            .ok()
            .flatten()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok());
        Self {
            store,
            state: Mutex::new(Inner { config, key }),
        }
    }

    /// This computer's id when sync is on, read without waiting (for startup wiring).
    #[must_use]
    pub fn device_if_on(&self) -> Option<String> {
        let inner = self.state.try_lock().ok()?;
        (inner.key.is_some() && inner.config.folder.is_some())
            .then(|| inner.config.device_id.clone())
    }

    fn save(&self, config: &Config) {
        if let Err(error) = self.store.save(CONFIG_FILE, config) {
            tracing::warn!(%error, "could not save sync settings");
        }
    }

    fn save_key(&self, key: &[u8; 32]) -> anyhow::Result<()> {
        self.store.save_bytes(KEY_FILE, key)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                self.store.path(KEY_FILE),
                std::fs::Permissions::from_mode(0o600),
            )?;
        }
        Ok(())
    }

    pub async fn view(&self) -> SyncView {
        let inner = self.state.lock().await;
        let config = &inner.config;
        let now = now_ms();
        SyncView {
            on: inner.key.is_some() && config.folder.is_some(),
            device_id: config.device_id.clone(),
            device_name: config.device_name.clone(),
            folder: config.folder.clone(),
            sections: Section::ALL
                .into_iter()
                .map(|section| SectionView {
                    id: section.id(),
                    label: section.label(),
                    on: !config.off.contains(&section),
                })
                .collect(),
            computers: config
                .peers
                .iter()
                .map(|peer| ComputerView {
                    id: peer.id.clone(),
                    name: peer.name.clone(),
                    online: now - peer.written_ms < ONLINE_MS,
                    last_seen_ms: peer.written_ms,
                    status: peer.status.clone(),
                    problem: peer.problem.clone(),
                })
                .collect(),
            last_sync_ms: config.last_sync_ms,
            last_error: config.last_error.clone(),
            suggested_folders: suggested_folders(),
        }
    }

    fn check_folder(folder: &str) -> Result<PathBuf, String> {
        let path = expand(folder).ok_or_else(|| {
            "Pick a folder by its full path, like ~/Dropbox or C:\\Users\\you\\OneDrive.".to_string()
        })?;
        if !path.is_dir() {
            return Err(format!("There's no folder at {}.", path.display()));
        }
        Ok(path)
    }

    /// The first computer: a new key, shown as the code to type on the others.
    pub async fn start(&self, folder: &str, name: Option<&str>) -> Result<String, String> {
        let path = Self::check_folder(folder)?;
        let dir = path.join(SUBFOLDER);
        if dir.is_dir()
            && std::fs::read_dir(&dir).is_ok_and(|mut entries| {
                entries.any(|entry| {
                    entry.is_ok_and(|entry| {
                        entry.path().extension().is_some_and(|ext| ext == "juno")
                    })
                })
            })
        {
            return Err(
                "Another computer already syncs Juno in this folder. Use \"Join\" with the code it shows."
                    .into(),
            );
        }
        let key: [u8; 32] = random_bytes();
        self.save_key(&key).map_err(|error| error.to_string())?;
        let mut inner = self.state.lock().await;
        inner.key = Some(key);
        inner.config.folder = Some(path.to_string_lossy().into_owned());
        if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
            inner.config.device_name = name.to_string();
        }
        inner.config.peers.clear();
        inner.config.written_hash = None;
        inner.config.last_error = None;
        self.save(&inner.config);
        let _ = self.store.save_bytes(BASE_FILE, b"");
        Ok(pairing_code(&key))
    }

    /// A further computer, with the code the first one showed. If the folder already holds
    /// Juno files, the code must open them.
    pub async fn join(&self, folder: &str, name: Option<&str>, code: &str) -> Result<(), String> {
        let path = Self::check_folder(folder)?;
        let key = parse_pairing_code(code).ok_or_else(|| {
            "That code isn't right. Check it against the one on your other computer.".to_string()
        })?;
        let device_id = self.state.lock().await.config.device_id.clone();
        let files = read_bundles(&path.join(SUBFOLDER), &device_id, &key);
        if !files.is_empty() && files.iter().all(Result::is_err) {
            return Err(
                "That code doesn't open the Juno files in this folder. Check the folder and the code."
                    .into(),
            );
        }
        self.save_key(&key).map_err(|error| error.to_string())?;
        let mut inner = self.state.lock().await;
        inner.key = Some(key);
        inner.config.folder = Some(path.to_string_lossy().into_owned());
        if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
            inner.config.device_name = name.to_string();
        }
        inner.config.peers.clear();
        inner.config.written_hash = None;
        inner.config.last_error = None;
        self.save(&inner.config);
        let _ = self.store.save_bytes(BASE_FILE, b"");
        Ok(())
    }

    /// The code again, to add one more computer. Only the person sees it (HTTP, never a tool).
    pub async fn code(&self) -> Option<String> {
        self.state.lock().await.key.as_ref().map(pairing_code)
    }

    /// Stops syncing on this computer. Its data stays; its file is removed from the folder.
    pub async fn stop(&self) {
        let mut inner = self.state.lock().await;
        if let Some(folder) = inner.config.folder.take() {
            let _ = std::fs::remove_file(
                Path::new(&folder)
                    .join(SUBFOLDER)
                    .join(format!("{}.juno", inner.config.device_id)),
            );
        }
        inner.key = None;
        inner.config.peers.clear();
        inner.config.written_hash = None;
        let _ = std::fs::remove_file(self.store.path(KEY_FILE));
        let _ = std::fs::remove_file(self.store.path(BASE_FILE));
        self.save(&inner.config);
    }

    pub async fn set_section(&self, section: Section, on: bool) {
        let mut inner = self.state.lock().await;
        if on {
            inner.config.off.remove(&section);
        } else {
            inner.config.off.insert(section);
        }
        inner.config.written_hash = None;
        self.save(&inner.config);
    }

    pub async fn rename(&self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err("Give this computer a short name, like \"Work laptop\".".into());
        }
        let mut inner = self.state.lock().await;
        inner.config.device_name = name.to_string();
        inner.config.written_hash = None;
        self.save(&inner.config);
        Ok(())
    }

    fn load_bases(&self, key: &[u8; 32], device: &str) -> Bases {
        self.store
            .load_bytes(BASE_FILE)
            .ok()
            .flatten()
            .filter(|bytes| !bytes.is_empty())
            .and_then(|sealed| unseal(key, device, &sealed).ok())
            .and_then(|plain| serde_json::from_slice(&plain).ok())
            .unwrap_or_default()
    }

    fn save_bases(&self, key: &[u8; 32], device: &str, bases: &Bases) -> anyhow::Result<()> {
        let sealed = seal(key, device, &serde_json::to_vec(bases)?)?;
        self.store.save_bytes(BASE_FILE, &sealed)
    }
}

fn read_bundles(dir: &Path, me: &str, key: &[u8; 32]) -> Vec<Result<Bundle, (String, String)>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "juno") {
            continue;
        }
        let Some(device) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if device == me || !device.chars().all(|ch| ch.is_ascii_hexdigit()) {
            continue;
        }
        let result = std::fs::read(&path)
            .map_err(anyhow::Error::from)
            .and_then(|sealed| unseal(key, device, &sealed))
            .and_then(|plain| Ok(serde_json::from_slice::<Bundle>(&plain)?))
            .and_then(|bundle| {
                anyhow::ensure!(bundle.device_id == device, "file name doesn't match");
                Ok(bundle)
            })
            .map_err(|error| (device.to_string(), error.to_string()));
        out.push(result);
    }
    out
}

impl super::Handsoff {
    async fn sync_export_section(&self, section: Section) -> Value {
        match section {
            Section::Rules => self.rules.sync_export().await,
            Section::Profile => serde_json::to_value(self.profile.vault().await).unwrap_or_default(),
            Section::Accounts => self.accounts.sync_export().await,
            Section::Recipes => self.recipes.sync_export().await,
            Section::Jobs => self.jobs.sync_export().await,
            Section::Payments => self.payments.sync_export().await,
            Section::Agents => self.agents.sync_export().await,
            Section::Memory => self.memory.sync_export().await,
            Section::Calendar => self.calendar.sync_export().await,
            Section::Watches => self.watches.sync_export().await,
        }
    }

    async fn sync_import_section(&self, section: Section, value: Value) -> anyhow::Result<()> {
        match section {
            Section::Rules => self.rules.sync_import(value).await,
            Section::Profile => {
                self.profile
                    .replace(serde_json::from_value(value)?)
                    .await
            }
            Section::Accounts => self.accounts.sync_import(value).await,
            Section::Recipes => self.recipes.sync_import(value).await,
            Section::Jobs => self.jobs.sync_import(value).await,
            Section::Payments => self.payments.sync_import(value).await,
            Section::Agents => self.agents.sync_import(value).await,
            Section::Memory => self.memory.sync_import(value).await,
            Section::Calendar => self.calendar.sync_import(value).await,
            Section::Watches => self.watches.sync_import(value).await,
        }
    }

    async fn device_status(&self) -> DeviceStatus {
        let items = self.inbox.items().await;
        let waiting: Vec<&super::allow::AllowItem> = items
            .iter()
            .filter(|item| {
                item.state == super::allow::ItemState::Pending
                    && item.lane != super::allow::Lane::Updates
            })
            .collect();
        let working = self
            .mission
            .cards(&items)
            .await
            .into_iter()
            .filter(|card| card.status == super::mission::Status::Working)
            .map(|card| format!("{}: {}", card.errand.goal, card.line))
            .take(5)
            .collect();
        DeviceStatus {
            working,
            waiting: waiting.len(),
            waiting_headlines: waiting
                .iter()
                .take(3)
                .map(|item| item.headline.clone())
                .collect(),
        }
    }

    /// One round: take the other computers' changes, then write this computer's file. Runs on
    /// the minute timer and from "Sync now".
    pub async fn sync_devices(&self) -> SyncReport {
        let mut report = SyncReport::default();
        let (folder, key, me, my_name, off, changed_ms) = {
            let inner = self.sync.state.lock().await;
            let (Some(folder), Some(key)) = (inner.config.folder.clone(), inner.key) else {
                return report;
            };
            (
                folder,
                key,
                inner.config.device_id.clone(),
                inner.config.device_name.clone(),
                inner.config.off.clone(),
                inner.config.changed_ms,
            )
        };
        self.watches.set_device(Some(me.clone())).await;
        let dir = Path::new(&folder).join(SUBFOLDER);
        if !Path::new(&folder).is_dir() {
            let problem = format!("The sync folder {folder} isn't there any more.");
            let mut inner = self.sync.state.lock().await;
            inner.config.last_error = Some(problem.clone());
            self.sync.save(&inner.config);
            report.problems.push(problem);
            return report;
        }
        let sections: Vec<Section> = Section::ALL
            .into_iter()
            .filter(|section| !off.contains(section))
            .collect();
        let mut local: BTreeMap<String, Value> = BTreeMap::new();
        for section in &sections {
            local.insert(
                section.id().to_string(),
                self.sync_export_section(*section).await,
            );
        }
        let before = local.clone();
        let mut bases = self.sync.load_bases(&key, &me);
        let mut peers: Vec<Peer> = Vec::new();
        let mut bundles: Vec<Bundle> = Vec::new();
        for result in read_bundles(&dir, &me, &key) {
            match result {
                Ok(bundle) => bundles.push(bundle),
                Err((device, error)) => {
                    report.problems.push(format!("{device}: {error}"));
                    peers.push(Peer {
                        id: device,
                        name: "A computer".into(),
                        written_ms: 0,
                        status: DeviceStatus::default(),
                        problem: Some(format!("Can't read its Juno file ({error}).")),
                    });
                }
            }
        }
        bundles.sort_by_key(|bundle| bundle.written_ms);
        let mut took: BTreeMap<Section, BTreeSet<String>> = BTreeMap::new();
        for bundle in &bundles {
            peers.push(Peer {
                id: bundle.device_id.clone(),
                name: bundle.device_name.clone(),
                written_ms: bundle.written_ms,
                status: bundle.status.clone(),
                problem: None,
            });
            let base = bases.peers.entry(bundle.device_id.clone()).or_default();
            if bundle.written_ms <= base.written_ms {
                continue;
            }
            let prefer_remote = bundle.written_ms > changed_ms;
            for section in &sections {
                let id = section.id();
                let Some(remote) = bundle.sections.get(id) else {
                    continue;
                };
                let current = local.get(id).cloned();
                let merged = merge3(
                    base.sections.get(id),
                    current.as_ref(),
                    Some(remote),
                    prefer_remote,
                );
                if let Some(merged) = merged
                    && Some(&merged) != current.as_ref()
                {
                    local.insert(id.to_string(), merged);
                    took.entry(*section)
                        .or_default()
                        .insert(bundle.device_name.clone());
                }
                base.sections.insert(id.to_string(), remote.clone());
            }
            base.written_ms = bundle.written_ms;
        }
        for (section, from) in &took {
            let id = section.id();
            let Some(value) = local.get(id).cloned() else {
                continue;
            };
            match self.sync_import_section(*section, value).await {
                Ok(()) => {
                    let from = from.iter().cloned().collect::<Vec<_>>().join(", ");
                    report.took.push((section.label().to_string(), from));
                }
                Err(error) => {
                    report
                        .problems
                        .push(format!("{}: {error}", section.label()));
                    if let Some(previous) = before.get(id) {
                        local.insert(id.to_string(), previous.clone());
                    }
                }
            }
        }
        if !report.took.is_empty() {
            let lines: Vec<String> = report
                .took
                .iter()
                .map(|(label, from)| format!("{label} from {from}"))
                .collect();
            self.audit.record(&super::audit::AuditRecord::new(
                super::audit::AuditEvent::DeviceSync,
                format!("Took changes from your other computers: {}", lines.join("; ")),
                "sync",
            ));
        }
        if let Err(error) = self.sync.save_bases(&key, &me, &bases) {
            report.problems.push(error.to_string());
        }

        // Re-export after imports: services normalise what they load.
        for section in &sections {
            local.insert(
                section.id().to_string(),
                self.sync_export_section(*section).await,
            );
        }
        let status = self.device_status().await;
        let now = now_ms();
        let hash = hash_of(&(&local, &status, &my_name));
        let data_hash = hash_of(&local);
        let mut inner = self.sync.state.lock().await;
        let data_changed = inner
            .config
            .written_hash
            .as_deref()
            .and_then(|written| written.split_once(':'))
            .is_none_or(|(data, _)| data != data_hash);
        if data_changed && took.is_empty() {
            inner.config.changed_ms = now;
        }
        let stale = now - inner.config.written_ms >= HEARTBEAT_MS;
        let full_hash = format!("{data_hash}:{hash}");
        if inner.config.written_hash.as_deref() != Some(full_hash.as_str()) || stale {
            let bundle = Bundle {
                version: 1,
                device_id: me.clone(),
                device_name: my_name,
                written_ms: now,
                status,
                sections: local,
            };
            let result = std::fs::create_dir_all(&dir)
                .map_err(anyhow::Error::from)
                .and_then(|()| Ok(serde_json::to_vec(&bundle)?))
                .and_then(|plain| seal(&key, &me, &plain))
                .and_then(|sealed| {
                    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
                    std::io::Write::write_all(&mut temp, &sealed)?;
                    temp.persist(dir.join(format!("{me}.juno")))?;
                    Ok(())
                });
            match result {
                Ok(()) => {
                    inner.config.written_ms = now;
                    inner.config.written_hash = Some(full_hash);
                    report.wrote = true;
                }
                Err(error) => report.problems.push(format!("Writing this computer's file: {error}")),
            }
        }
        inner.config.peers = peers;
        inner.config.last_sync_ms = Some(now);
        inner.config.last_error = report.problems.first().cloned();
        self.sync.save(&inner.config);
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pairing_codes_round_trip_and_catch_typos() {
        let key: [u8; 32] = random_bytes();
        let code = pairing_code(&key);
        assert_eq!(code.split('-').count(), 14);
        assert_eq!(parse_pairing_code(&code), Some(key));
        assert_eq!(
            parse_pairing_code(&code.to_lowercase().replace('-', " ")),
            Some(key)
        );
        let mut typo: Vec<char> = code.chars().collect();
        typo[0] = if typo[0] == 'A' { 'B' } else { 'A' };
        assert_eq!(parse_pairing_code(&typo.into_iter().collect::<String>()), None);
        assert_eq!(parse_pairing_code("JUNO"), None);
    }

    #[test]
    fn files_are_bound_to_their_computer() -> anyhow::Result<()> {
        let key: [u8; 32] = random_bytes();
        let sealed = seal(&key, "aa11", b"hello")?;
        assert_eq!(unseal(&key, "aa11", &sealed)?, b"hello");
        assert!(unseal(&key, "bb22", &sealed).is_err());
        assert!(unseal(&random_bytes(), "aa11", &sealed).is_err());
        Ok(())
    }

    #[test]
    fn records_merge_one_by_one() {
        let base = json!([{"id": "a", "text": "one"}, {"id": "b", "text": "two"}]);
        // Here: a edited, c added. There: b deleted, d added.
        let local = json!([{"id": "a", "text": "ONE"}, {"id": "b", "text": "two"}, {"id": "c", "text": "three"}]);
        let remote = json!([{"id": "a", "text": "one"}, {"id": "d", "text": "four"}]);
        let merged = merge3(Some(&base), Some(&local), Some(&remote), true);
        assert_eq!(
            merged,
            Some(json!([{"id": "a", "text": "ONE"}, {"id": "c", "text": "three"}, {"id": "d", "text": "four"}]))
        );
    }

    #[test]
    fn a_clash_goes_to_the_newer_side_and_edits_beat_deletes() {
        let base = json!({"limit": 100, "notes": [{"id": "n", "text": "x"}]});
        let local = json!({"limit": 200, "notes": [{"id": "n", "text": "edited"}]});
        let remote = json!({"limit": 300, "notes": []});
        assert_eq!(
            merge3(Some(&base), Some(&local), Some(&remote), true),
            Some(json!({"limit": 300, "notes": [{"id": "n", "text": "edited"}]}))
        );
        assert_eq!(
            merge3(Some(&base), Some(&local), Some(&remote), false),
            Some(json!({"limit": 200, "notes": [{"id": "n", "text": "edited"}]}))
        );
    }

    #[test]
    fn first_pairing_keeps_both_computers_things() {
        let local = json!({"jobs": {"grab": {"stage": "submitted"}}, "rules": [{"id": "r1"}]});
        let remote = json!({"jobs": {"shopee": {"stage": "shortlist"}}, "rules": [{"id": "r2"}]});
        assert_eq!(
            merge3(None, Some(&local), Some(&remote), false),
            Some(json!({
                "jobs": {"grab": {"stage": "submitted"}, "shopee": {"stage": "shortlist"}},
                "rules": [{"id": "r1"}, {"id": "r2"}]
            }))
        );
    }
}
