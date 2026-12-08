//! Small JSON-file persistence for the hands-off layer.
//!
//! Everything we keep (rules, the Allow inbox's remembered choices, errands, the profile, the
//! account registry) is small and written rarely, so each lives in its own JSON document under
//! `<browserclaw_dir>/handsoff/`. Writes go to a temp file in the same directory and are renamed
//! into place, so a crash mid-write never leaves a half-written document. Keeping our state out of
//! BrowserOS's SQLite schema means upstream migrations never collide with ours.

use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct JsonStore {
    dir: PathBuf,
}

impl JsonStore {
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Self {
            dir: root.join("handsoff"),
        }
    }

    /// A store rooted in a throwaway directory, for tests.
    #[cfg(test)]
    #[must_use]
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    #[must_use]
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Reads a document, or `None` when it has never been written. A document that exists but
    /// cannot be parsed is an error rather than silently replaced by defaults, so a person's
    /// rules are never reset behind their back.
    pub fn load<T: DeserializeOwned>(&self, name: &str) -> anyhow::Result<Option<T>> {
        let path = self.path(name);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> anyhow::Result<()> {
        self.save_bytes(name, &serde_json::to_vec_pretty(value)?)
    }

    pub fn save_bytes(&self, name: &str, bytes: &[u8]) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path(name);
        let mut temp = tempfile::NamedTempFile::new_in(&self.dir)?;
        std::io::Write::write_all(&mut temp, bytes)?;
        temp.persist(&path)?;
        Ok(())
    }

    pub fn load_bytes(&self, name: &str) -> anyhow::Result<Option<Vec<u8>>> {
        match std::fs::read(self.path(name)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Appends one JSON line, for append-only logs such as the consent audit.
    pub fn append_line<T: Serialize>(&self, name: &str, value: &T) -> anyhow::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(&self.dir)?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path(name))?;
        let mut line = serde_json::to_vec(value)?;
        line.push(b'\n');
        file.write_all(&line)?;
        Ok(())
    }

    /// The last `limit` lines of an append-only log, oldest first. Unparseable lines are skipped.
    pub fn tail_lines<T: DeserializeOwned>(&self, name: &str, limit: usize) -> Vec<T> {
        let Ok(text) = std::fs::read_to_string(self.path(name)) else {
            return Vec::new();
        };
        let lines: Vec<&str> = text.lines().collect();
        let start = lines.len().saturating_sub(limit);
        lines[start..]
            .iter()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }
}

/// Milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// The host of a URL in lower case without a leading `www.`, the unit rules and grants are
/// scoped to. `None` for URLs without a host (about:blank, data:, file:).
#[must_use]
pub fn site_of(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

/// True when `site` is `pattern` or a subdomain of it, so a rule for `greenhouse.io` covers
/// `boards.greenhouse.io`.
#[must_use]
pub fn site_matches(pattern: &str, site: &str) -> bool {
    let pattern = pattern
        .trim()
        .trim_start_matches("www.")
        .to_ascii_lowercase();
    site == pattern || site.ends_with(&format!(".{pattern}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_normalised_and_cover_subdomains() {
        assert_eq!(
            site_of("https://www.Example.com/a?b").as_deref(),
            Some("example.com")
        );
        assert_eq!(site_of("about:blank"), None);
        assert!(site_matches("greenhouse.io", "boards.greenhouse.io"));
        assert!(site_matches("greenhouse.io", "greenhouse.io"));
        assert!(!site_matches("greenhouse.io", "notgreenhouse.io"));
    }

    #[test]
    fn documents_round_trip_and_missing_reads_as_none() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = JsonStore::at(dir.path().to_path_buf());
        assert!(store.load::<Vec<u32>>("x.json")?.is_none());
        store.save("x.json", &vec![1, 2, 3])?;
        assert_eq!(store.load::<Vec<u32>>("x.json")?, Some(vec![1, 2, 3]));
        store.append_line("log.jsonl", &1)?;
        store.append_line("log.jsonl", &2)?;
        store.append_line("log.jsonl", &3)?;
        assert_eq!(store.tail_lines::<u32>("log.jsonl", 2), vec![2, 3]);
        Ok(())
    }
}
