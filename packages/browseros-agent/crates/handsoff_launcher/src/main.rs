//! `juno.exe`: opens the person's Juno browser and supervises Juno's claw-server.
//!
//! Lifecycle, all on the person's computer:
//! 1. Take `juno.lock`. If another launcher holds it, only open a window in that browser.
//! 2. Verify the server's release signature (see `signature.rs`); refuse to continue if bad.
//! 3. Start neo with its bundled server and UI switched off and Juno's UI loaded.
//! 4. When neo's CDP port answers, start Juno's server on loopback; restart it if it stops.
//! 5. When the browser closes, stop the server.
//!
//! The launcher is a windowed app (no console). Problems are written to
//! `<data>/logs/launcher.log` and shown in a dialog.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use ed25519_dalek::VerifyingKey;
use handsoff_launcher::plan::{
    DataLayout, InstallLayout, Ports, browser_args, second_window_args, server_env, sidecar_json,
};
use handsoff_launcher::{PRODUCT_NAME, SERVER_PORT, signature};

/// How long neo may take to open its CDP port before the launcher gives up.
const BROWSER_START_TIMEOUT: Duration = Duration::from_secs(60);
/// Restarts allowed within [`RESTART_WINDOW`] before the launcher stops retrying.
const MAX_QUICK_RESTARTS: u32 = 5;
const RESTART_WINDOW: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(500);

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--verify") {
        std::process::exit(verify_only());
    }
    if let Err(error) = run(&args) {
        log_line(&format!("error: {error:#}"));
        show_error(&format!("{PRODUCT_NAME} could not start.\n\n{error:#}"));
        std::process::exit(1);
    }
}

/// `juno.exe --verify`: checks the installed server's signature and reports on stdout.
/// Used by the packaging script and handy for support.
fn verify_only() -> i32 {
    let result = install_layout().and_then(|install| {
        let key = signature::release_key()?;
        signature::verify_file(&install.server_binary(), &key)
    });
    let mut out = std::io::stdout();
    match result {
        Ok(()) => {
            let _ = writeln!(out, "ok: server signature matches Juno's release key");
            0
        }
        Err(error) => {
            let _ = writeln!(out, "failed: {error:#}");
            1
        }
    }
}

fn run(extra: &[OsString]) -> anyhow::Result<()> {
    let install = install_layout()?;
    let data = DataLayout::new(data_root()?);
    for dir in [data.root.clone(), data.profile(), data.state(), data.logs()] {
        fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let neo = find_neo()?;

    // The lock lives as long as this process; the OS releases it if the launcher dies.
    let lock = File::create(data.lock()).context("cannot create the Juno lock file")?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            log_line("Juno is already running; opening another window");
            Command::new(&neo)
                .args(second_window_args(&data, extra))
                .spawn()
                .context("cannot open a window in the running Juno browser")?;
            return Ok(());
        }
        Err(TryLockError::Error(error)) => return Err(error).context("cannot lock juno.lock"),
    }

    let key = signature::release_key()?;
    signature::verify_file(&install.server_binary(), &key)?;
    if !install.ui_extension().join("manifest.json").is_file() {
        bail!(
            "Juno's UI is missing from {}",
            install.ui_extension().display()
        );
    }

    TcpListener::bind((Ipv4Addr::LOCALHOST, SERVER_PORT))
        .map_err(|_| anyhow!("port {SERVER_PORT} on this computer is in use by another program"))?;
    let ports = Ports {
        cdp: free_port()?,
        server: SERVER_PORT,
    };
    let sidecar = sidecar_json(&install, &data, ports, &browseros_version(&neo));
    fs::write(data.sidecar(), serde_json::to_vec_pretty(&sidecar)?)
        .context("cannot write the server config")?;
    rotate_log(&data.logs().join("server.log"));

    log_line(&format!(
        "starting {} (cdp {}, server {})",
        neo.display(),
        ports.cdp,
        ports.server
    ));
    let mut browser = Command::new(&neo)
        .args(browser_args(&install, &data, ports, extra))
        .spawn()
        .with_context(|| format!("cannot start the browser at {}", neo.display()))?;

    wait_for_port(ports.cdp, &mut browser)?;
    supervise(&install, &data, &key, &mut browser)
}

/// Keeps the server running for as long as the browser is open, then stops it.
fn supervise(
    install: &InstallLayout,
    data: &DataLayout,
    key: &VerifyingKey,
    browser: &mut Child,
) -> anyhow::Result<()> {
    let mut server = Some(spawn_server(install, data, key)?);
    let mut started = Instant::now();
    let mut quick_restarts = 0;
    loop {
        if let Some(status) = browser.try_wait()? {
            log_line(&format!("browser closed ({status})"));
            break;
        }
        let exited = match server.as_mut() {
            Some(child) => child.try_wait()?,
            None => None,
        };
        if let Some(status) = exited {
            log_line(&format!("server stopped ({status})"));
            server = None;
            quick_restarts = if started.elapsed() < RESTART_WINDOW {
                quick_restarts + 1
            } else {
                1
            };
            if quick_restarts > MAX_QUICK_RESTARTS {
                // Fail closed: the browser stays usable, but no agent can act without the gate.
                show_error(&format!(
                    "{PRODUCT_NAME}'s agent service keeps stopping, so agents can't use this browser until you restart {PRODUCT_NAME}.\n\nDetails: {}",
                    data.logs().join("server.log").display()
                ));
            } else {
                sleep(Duration::from_secs(u64::from(quick_restarts)));
                // Re-verified on every start, so a binary swapped while running is caught.
                server = Some(spawn_server(install, data, key)?);
                started = Instant::now();
            }
        }
        sleep(POLL);
    }
    if let Some(mut child) = server {
        let _ = child.kill();
        let _ = child.wait();
    }
    Ok(())
}

fn spawn_server(
    install: &InstallLayout,
    data: &DataLayout,
    key: &VerifyingKey,
) -> anyhow::Result<Child> {
    let binary = install.server_binary();
    signature::verify_file(&binary, key)?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.logs().join("server.log"))?;
    let mut command = Command::new(&binary);
    command
        .arg("--config")
        .arg(data.sidecar())
        .current_dir(&install.root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    let (removed, set) = server_env(data);
    for key in removed {
        command.env_remove(key);
    }
    for (key, value) in set {
        command.env(key, value);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    log_line("starting Juno server");
    command.spawn().context("cannot start Juno's server")
}

fn wait_for_port(port: u16, browser: &mut Child) -> anyhow::Result<()> {
    let deadline = Instant::now() + BROWSER_START_TIMEOUT;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    while Instant::now() < deadline {
        if TcpStream::connect_timeout(&address, POLL).is_ok() {
            return Ok(());
        }
        if let Some(status) = browser.try_wait()? {
            bail!("the browser closed while starting ({status})");
        }
        sleep(POLL);
    }
    bail!("the browser did not open its control port within a minute")
}

fn free_port() -> anyhow::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    Ok(listener.local_addr()?.port())
}

fn install_layout() -> anyhow::Result<InstallLayout> {
    let exe = std::env::current_exe().context("cannot locate juno.exe")?;
    let root = exe
        .parent()
        .ok_or_else(|| anyhow!("juno.exe has no parent folder"))?;
    Ok(InstallLayout::new(root))
}

/// `JUNO_DATA_DIR` overrides the default, for tests and side-by-side installs.
fn data_root() -> anyhow::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("JUNO_DATA_DIR").filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
    };
    base.map(|base| base.join(PRODUCT_NAME))
        .ok_or_else(|| anyhow!("cannot find a folder for Juno's data"))
}

/// The installed BrowserOS neo. `JUNO_BROWSER` overrides the search.
fn find_neo() -> anyhow::Result<PathBuf> {
    if let Some(path) = std::env::var_os("JUNO_BROWSER").filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    let mut candidates = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        candidates.push(
            local
                .join("BrowserClaw")
                .join("Application")
                .join("chrome.exe"),
        );
        candidates.push(
            local
                .join("BrowserOS neo")
                .join("Application")
                .join("chrome.exe"),
        );
    }
    candidates.push(PathBuf::from(
        "/Applications/BrowserOS neo.app/Contents/MacOS/BrowserOS neo",
    ));
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            anyhow!("BrowserOS neo is not installed. Juno runs on top of it: install neo, then open Juno again.")
        })
}

/// The BrowserOS release the browser reports, which gates native features in the server.
/// Unknown for now on Windows: an empty value keeps those features hidden, the safe default.
fn browseros_version(_neo: &Path) -> String {
    String::new()
}

fn rotate_log(path: &Path) {
    if path.is_file() {
        let _ = fs::rename(path, path.with_extension("previous.log"));
    }
}

fn log_line(message: &str) {
    let Ok(root) = data_root() else { return };
    let logs = root.join("logs");
    let _ = fs::create_dir_all(&logs);
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(logs.join("launcher.log"))
    {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or_default();
        let _ = writeln!(file, "[{stamp}] {message}");
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() };
    let text = wide(message);
    let title = wide(PRODUCT_NAME);
    // SAFETY: both buffers are NUL-terminated UTF-16 that outlive the call, and a null owner
    // window is allowed. MessageBoxW only reads them.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error(message: &str) {
    let _ = writeln!(std::io::stderr(), "{message}");
}
