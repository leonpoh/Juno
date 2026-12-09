//! Juno's launcher: the program the person opens instead of BrowserOS neo.
//!
//! Neo normally starts the claw-server bundled inside it, and BrowserOS can replace that
//! server over the air. Juno's approval gate, masking and registry live in *our* claw-server,
//! so the launcher keeps neo's bundled server switched off and runs ours instead:
//!
//! ```text
//! juno.exe ──verify signature──► server/browseros-claw-server-rs.exe (ours, signed)
//!    │                                   ▲ CDP on 127.0.0.1
//!    └─► neo chrome.exe --disable-browseros-server --load-extension=ui/ ──┘
//! ```
//!
//! An upstream over-the-air server update can never run under Juno: neo is told not to start
//! any bundled server, and the launcher refuses to start a server whose signature does not
//! match the release key compiled into it. This library holds the pure parts (layout,
//! signature check, browser arguments, server config and environment) so they can be tested;
//! `main.rs` owns processes.

pub mod plan;
pub mod signature;

/// Product name shown to the person (window titles, dialogs, folders).
pub const PRODUCT_NAME: &str = "Juno";

/// Juno's claw-server listens here, on loopback only. It is fixed rather than random because
/// agents (Claude's MCP config) need a stable address, and it differs from neo's own 9200 so
/// an installed neo and Juno never fight over one port.
pub const SERVER_PORT: u16 = 9230;
