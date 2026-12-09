//! What the launcher starts, computed without touching processes so it can be tested.
//!
//! The browser flags mirror the ones BrowserOS's own dev tooling uses
//! (`apps/claw-app/web-ext.config.ts`): `--disable-browseros-server` stops neo from starting
//! its bundled (and possibly OTA-updated) server, `--disable-browseros-extensions` stops its
//! bundled UI, and `--load-extension` loads Juno's UI in its place. The extension keeps the
//! same manifest key, so it gets the same ID and the browser's `browserOS` permission gate.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Files inside Juno's install folder, which sits next to `juno.exe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallLayout {
    pub root: PathBuf,
}

impl InstallLayout {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    #[must_use]
    pub fn server_binary(&self) -> PathBuf {
        let name = if cfg!(windows) {
            "browseros-claw-server-rs.exe"
        } else {
            "browseros-claw-server-rs"
        };
        self.root.join("server").join(name)
    }

    #[must_use]
    pub fn server_resources(&self) -> PathBuf {
        self.root.join("server").join("resources")
    }

    #[must_use]
    pub fn ui_extension(&self) -> PathBuf {
        self.root.join("ui")
    }
}

/// Juno's own data, kept apart from an installed neo's so the two never share a profile,
/// a database or a lock. On Windows this is `%LOCALAPPDATA%\Juno`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataLayout {
    pub root: PathBuf,
}

impl DataLayout {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Chromium profile: logins, cookies, history. Chromium encrypts its secrets at rest.
    #[must_use]
    pub fn profile(&self) -> PathBuf {
        self.root.join("Profile")
    }

    /// claw-server state (`BROWSERCLAW_DIR`): rules, approvals, audit, registry, replays.
    #[must_use]
    pub fn state(&self) -> PathBuf {
        self.root.join("State")
    }

    #[must_use]
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    #[must_use]
    pub fn sidecar(&self) -> PathBuf {
        self.root.join("server.json")
    }

    /// Held by the running launcher; a second launch only opens a window.
    #[must_use]
    pub fn lock(&self) -> PathBuf {
        self.root.join("juno.lock")
    }
}

/// Where the browser listens: CDP for claw-server, the server port for the UI and agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    pub cdp: u16,
    pub server: u16,
}

/// Arguments for neo's `chrome.exe`. `extra` carries what the person passed to `juno.exe`
/// (for example a URL from a shortcut) and goes last.
#[must_use]
pub fn browser_args(
    install: &InstallLayout,
    data: &DataLayout,
    ports: Ports,
    extra: &[OsString],
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        flag("--user-data-dir=", data.profile()),
        "--no-default-browser-check".into(),
        "--disable-browseros-server".into(),
        "--disable-browseros-extensions".into(),
        flag("--load-extension=", install.ui_extension()),
        // Chromium 137+ ignores --load-extension unless this feature is turned off.
        "--disable-features=DisableLoadExtensionCommandLineSwitch".into(),
        format!("--remote-debugging-port={}", ports.cdp).into(),
        format!("--browseros-mcp-port={}", ports.server).into(),
        format!("--browseros-server-port={}", ports.server).into(),
        // No bundled server means no proxy; the proxy port falls back to the server port.
        format!("--browseros-proxy-port={}", ports.server).into(),
        "--browseros-product=browserclaw".into(),
    ];
    args.extend(extra.iter().cloned());
    args
}

/// Arguments that only open another window in an already running Juno browser.
#[must_use]
pub fn second_window_args(data: &DataLayout, extra: &[OsString]) -> Vec<OsString> {
    let mut args = vec![flag("--user-data-dir=", data.profile())];
    args.extend(extra.iter().cloned());
    args
}

/// The sidecar JSON claw-server reads with `--config` (same shape as
/// `tools/dev/proc/sidecar_config.go`). `devMode` is false: this is the person's real
/// browser, so the server may manage their agent connections.
#[must_use]
pub fn sidecar_json(
    install: &InstallLayout,
    data: &DataLayout,
    ports: Ports,
    browseros_version: &str,
) -> serde_json::Value {
    serde_json::json!({
        "ports": { "server": ports.server, "cdp": ports.cdp, "proxy": ports.server },
        "directories": {
            "resources": install.server_resources(),
            "execution": data.profile(),
        },
        "flags": { "allow_remote_in_mcp": false, "devMode": false },
        "instance": {
            "client_id": "",
            "install_id": "",
            "browseros_version": browseros_version,
            "chromium_version": "",
        },
    })
}

/// Variables removed from the server's environment so nothing hosted can be switched on from
/// outside: analytics and error-reporting keys, hosted mode, and a version override that
/// would unlock native features the browser may not have.
pub const SCRUBBED_ENV: &[&str] = &[
    "CLAW_POSTHOG_KEY",
    "CLAW_POSTHOG_HOST",
    "CLAW_SENTRY_DSN",
    "BROWSERCLAW_HOSTED_MODE",
    "BROWSERCLAW_CONFIG_FILE",
    "CLAW_NATIVE_BROWSEROS_VERSION",
];

/// Environment changes for claw-server: what to remove and what to set.
#[must_use]
pub fn server_env(data: &DataLayout) -> (Vec<&'static str>, Vec<(&'static str, PathBuf)>) {
    (
        SCRUBBED_ENV.to_vec(),
        vec![("BROWSERCLAW_DIR", data.state())],
    )
}

fn flag(prefix: &str, path: impl AsRef<Path>) -> OsString {
    let mut value = OsString::from(prefix);
    value.push(path.as_ref().as_os_str());
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (InstallLayout, DataLayout, Ports) {
        (
            InstallLayout::new("C:/Programs/Juno"),
            DataLayout::new("C:/Data/Juno"),
            Ports {
                cdp: 9555,
                server: 9230,
            },
        )
    }

    fn strings(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn browser_never_starts_its_bundled_server_or_ui() {
        let (install, data, ports) = fixture();
        let args = strings(&browser_args(&install, &data, ports, &[]));
        assert!(args.contains(&"--disable-browseros-server".to_owned()));
        assert!(args.contains(&"--disable-browseros-extensions".to_owned()));
        let ui = install.ui_extension();
        assert!(args.contains(&format!("--load-extension={}", ui.display())));
    }

    #[test]
    fn browser_points_at_juno_ports_and_profile() {
        let (install, data, ports) = fixture();
        let args = strings(&browser_args(&install, &data, ports, &[]));
        assert!(args.contains(&"--remote-debugging-port=9555".to_owned()));
        assert!(args.contains(&"--browseros-server-port=9230".to_owned()));
        assert!(args.contains(&"--browseros-mcp-port=9230".to_owned()));
        let profile = data.profile();
        assert!(args.contains(&format!("--user-data-dir={}", profile.display())));
    }

    #[test]
    fn extra_arguments_go_last() {
        let (install, data, ports) = fixture();
        let extra = [OsString::from("https://example.com")];
        let args = strings(&browser_args(&install, &data, ports, &extra));
        assert_eq!(args.last().map(String::as_str), Some("https://example.com"));
        let second = strings(&second_window_args(&data, &extra));
        assert_eq!(second.len(), 2);
    }

    #[test]
    fn sidecar_matches_ports_and_is_not_dev_mode() {
        let (install, data, ports) = fixture();
        let json = sidecar_json(&install, &data, ports, "0.51.2.7");
        assert_eq!(json["ports"]["server"], 9230);
        assert_eq!(json["ports"]["cdp"], 9555);
        assert_eq!(json["flags"]["devMode"], false);
        assert_eq!(json["flags"]["allow_remote_in_mcp"], false);
        assert_eq!(json["instance"]["browseros_version"], "0.51.2.7");
    }

    #[test]
    fn server_env_removes_hosted_switches_and_sets_state_dir() {
        let (_, data, _) = fixture();
        let (removed, set) = server_env(&data);
        for key in [
            "CLAW_POSTHOG_KEY",
            "CLAW_SENTRY_DSN",
            "BROWSERCLAW_HOSTED_MODE",
        ] {
            assert!(removed.contains(&key), "{key} must be scrubbed");
        }
        assert_eq!(set, vec![("BROWSERCLAW_DIR", data.state())]);
    }
}
