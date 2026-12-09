//! `juno_files`: the agent's side of the person's file shelf (see `files.rs`).
//!
//! `list` shows what the agent may upload (profile CVs, documents written for the person,
//! downloads), each with the path to pass to `upload`. `write` turns text the agent drafted (a
//! tailored CV, a cover letter) into a PDF on the shelf and tells the person with an Update; the
//! upload itself still meets the gate, where the card shows the file and how it starts.

use super::{
    Handsoff,
    files::{FileKind, format_bytes, preview_of},
    tools::{error, schema, str_arg, text},
};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};

pub const FILES_TOOL: &str = "juno_files";

const DESCRIPTION: &str = "The person's files that you may upload, kept by Juno. action \"list\": their CVs, documents written for them and your downloads, each with a path for the upload tool (no other file can be uploaded). action \"write\": save a document you wrote for them as a PDF: kind cv or cover_letter (or document), a title like \"Leon Poh - Cover letter (Acme)\", the text (\"# \" for headings, \"- \" for bullets), and jobKey if it's for a job. Use only facts from juno_profile; never invent experience. Then upload its path; the person sees the file and its opening on the approval card.";

#[must_use]
pub fn definition() -> Tool {
    Tool::new(
        FILES_TOOL,
        DESCRIPTION,
        schema(json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["list", "write"]},
                "kind": {"type": "string", "enum": ["cv", "cover_letter", "document"]},
                "title": {"type": "string"},
                "text": {"type": "string"},
                "jobKey": {"type": "string"}
            },
            "required": ["action"]
        })),
    )
    .with_annotations(
        ToolAnnotations::with_title("Files")
            .read_only(false)
            .destructive(false)
            .idempotent(false),
    )
}

pub async fn call(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    match str_arg(args, "action").as_deref() {
        Some("list") => list(handsoff).await,
        Some("write") => write(handsoff, session, agent, args).await,
        _ => error("juno_files: action must be list or write."),
    }
}

async fn list(handsoff: &Handsoff) -> CallToolResult {
    let vault = handsoff.profile.vault().await;
    let mut files: Vec<Value> = vault
        .profile
        .cvs
        .iter()
        .filter(|cv| !cv.path.is_empty())
        .map(|cv| {
            json!({
                "kind": "cv", "name": cv.name, "path": cv.path, "from": "profile",
                "startsWith": preview_of(&cv.text),
            })
        })
        .collect();
    files.extend(handsoff.files.list().await.into_iter().map(|file| {
        json!({
            "id": file.id, "kind": file.kind, "name": file.name, "path": file.path,
            "size": format_bytes(file.bytes), "job": file.job, "site": file.site,
            "from": if file.kind == FileKind::Download { "download" } else { "written" },
        })
    }));
    let count = files.len();
    text(
        json!({"files": files}),
        if count == 0 {
            "No files yet. Ask the person to add their CV in Profile & answers with juno_ask kind \"permission\".".to_string()
        } else {
            format!("{count} file(s) you may upload.")
        },
    )
}

async fn write(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    let (Some(title), Some(body)) = (str_arg(args, "title"), str_arg(args, "text")) else {
        return error("juno_files write: \"title\" and \"text\" are required.");
    };
    let kind = match str_arg(args, "kind").as_deref() {
        Some("cv") => FileKind::Cv,
        Some("cover_letter") => FileKind::CoverLetter,
        _ => FileKind::Document,
    };
    let job = str_arg(args, "jobKey");
    let file = match handsoff
        .files
        .write(kind, &title, &body, job.clone(), agent)
        .await
    {
        Ok(file) => file,
        Err(failure) => return error(format!("juno_files write: could not save it ({failure})")),
    };
    let job_line = match &job {
        Some(key) => handsoff
            .jobs
            .get(key)
            .await
            .map(|job| format!(" for {} at {}", job.title, job.company)),
        None => None,
    };
    handsoff
        .inbox
        .post_update(
            format!("file:{}", file.id),
            format!(
                "Your agent wrote a {}{}",
                kind.label().to_lowercase(),
                job_line.unwrap_or_default()
            ),
            Some(format!("{}: \"{}\"", file.name, file.preview)),
            None,
            handsoff.errand_for_session(session).await,
            agent,
        )
        .await;
    text(
        json!({"id": file.id, "name": file.name, "path": file.path, "size": format_bytes(file.bytes)}),
        "Saved as a PDF. Upload it with the upload tool and this path; the person approves the upload with the file in front of them.",
    )
}
