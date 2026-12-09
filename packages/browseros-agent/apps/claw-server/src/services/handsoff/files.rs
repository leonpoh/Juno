//! Files: the person's shelf of documents agents may send, and what agents bring back.
//!
//! Agents only ever upload a file the person keeps in Juno: a CV version from their profile, a
//! document written for them through `juno_files write` (a tailored CV or a cover letter, saved
//! as a PDF), or something an agent downloaded for them. The `upload` guard checks every path
//! against this shelf, so a misled agent can't send `~/.ssh/id_rsa` or a tax return anywhere, and
//! the approval card shows which file it is and how it starts (the upload preview).
//!
//! ```text
//!   juno_files write ─► shelf (files/*.pdf + files.json) ─► Update "Cover letter for Acme"
//!   download tool    ─► shelf (kind download, site)      ─► Update "Saved offer.pdf from acme.com"
//!   upload tool      ─► gate guard: path on shelf or a profile CV? else refused
//!                                    └► ShareFile card: File, Kind, Size, Starts with
//! ```
//!
//! Files stay on this computer. The shelf index is plain JSON; the PDFs sit beside it so the
//! browser can read them for an upload.

use super::store::{JsonStore, now_ms};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;

const SHELF_FILE: &str = "files.json";
const SHELF_DIR: &str = "files";
/// How much of a document the approval card shows.
const PREVIEW_CHARS: usize = 280;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Cv,
    CoverLetter,
    Document,
    Download,
}

impl FileKind {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Cv => "CV",
            Self::CoverLetter => "Cover letter",
            Self::Document => "Document",
            Self::Download => "Download",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfFile {
    pub id: String,
    /// The name the file has on disk and on the site it's uploaded to.
    pub name: String,
    pub kind: FileKind,
    pub path: String,
    pub bytes: u64,
    pub created_ms: i64,
    pub agent: String,
    /// For downloads: the site it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// The start of the text, for the upload card.
    #[serde(default)]
    pub preview: String,
}

/// What an upload card shows about one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadPreview {
    pub name: String,
    pub kind: &'static str,
    pub bytes: u64,
    pub preview: String,
    pub from_site: Option<String>,
}

/// A CV version from the profile, as the shelf sees it.
#[derive(Clone, Debug)]
pub struct ProfileCv {
    pub name: String,
    pub path: String,
    pub text: String,
}

pub struct Files {
    store: JsonStore,
    shelf: Mutex<Vec<ShelfFile>>,
}

#[must_use]
pub fn preview_of(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= PREVIEW_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(PREVIEW_CHARS).collect();
    format!("{}…", cut.trim_end())
}

/// A file name that is safe on every OS and still readable: "Leon Poh - Cover letter (Acme).pdf".
#[must_use]
pub fn safe_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_().,&'".contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned: String = cleaned.chars().take(80).collect();
    if cleaned.is_empty() {
        "Document".into()
    } else {
        cleaned
    }
}

fn canonical(path: &str) -> Option<PathBuf> {
    std::fs::canonicalize(Path::new(path)).ok()
}

impl Files {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let shelf = store
            .load::<Vec<ShelfFile>>(SHELF_FILE)
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "files shelf is unreadable; starting empty");
                None
            })
            .unwrap_or_default();
        Self {
            store,
            shelf: Mutex::new(shelf),
        }
    }

    fn save(&self, shelf: &[ShelfFile]) {
        if let Err(error) = self.store.save(SHELF_FILE, &shelf) {
            tracing::warn!(%error, "could not save the files shelf");
        }
    }

    pub async fn list(&self) -> Vec<ShelfFile> {
        self.shelf.lock().await.clone()
    }

    pub async fn get(&self, id: &str) -> Option<ShelfFile> {
        self.shelf
            .lock()
            .await
            .iter()
            .find(|file| file.id == id)
            .cloned()
    }

    /// Saves a document an agent wrote for the person as a PDF on the shelf.
    pub async fn write(
        &self,
        kind: FileKind,
        title: &str,
        text: &str,
        job: Option<String>,
        agent: &str,
    ) -> anyhow::Result<ShelfFile> {
        let pdf = pdf::render(title, text);
        let dir = self.store.path(SHELF_DIR);
        std::fs::create_dir_all(&dir)?;
        let id = format!("file-{}", ulid::Ulid::new());
        let name = format!("{}.pdf", safe_name(title));
        // Each file in its own folder, so its on-disk name is the readable one and two
        // documents with the same title never collide.
        let folder = dir.join(&id);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join(&name);
        std::fs::write(&path, &pdf)?;
        let file = ShelfFile {
            id,
            name,
            kind,
            path: path.to_string_lossy().into_owned(),
            bytes: pdf.len() as u64,
            created_ms: now_ms(),
            agent: agent.to_string(),
            site: None,
            job,
            preview: preview_of(text),
        };
        let mut shelf = self.shelf.lock().await;
        shelf.push(file.clone());
        self.save(&shelf);
        Ok(file)
    }

    /// Notes a file the browser downloaded for an agent.
    pub async fn downloaded(
        &self,
        path: &str,
        name: &str,
        bytes: u64,
        site: Option<String>,
        agent: &str,
    ) -> ShelfFile {
        let mut shelf = self.shelf.lock().await;
        if let Some(existing) = shelf.iter().find(|file| file.path == path) {
            return existing.clone();
        }
        let file = ShelfFile {
            id: format!("file-{}", ulid::Ulid::new()),
            name: name.to_string(),
            kind: FileKind::Download,
            path: path.to_string(),
            bytes,
            created_ms: now_ms(),
            agent: agent.to_string(),
            site,
            job: None,
            preview: String::new(),
        };
        shelf.push(file.clone());
        self.save(&shelf);
        file
    }

    /// Checks an upload: every path must be a shelf file or one of the profile's CVs. Returns
    /// what the approval card shows, or the reason it's refused.
    pub async fn check_upload(
        &self,
        paths: &[String],
        cvs: &[ProfileCv],
    ) -> Result<Vec<UploadPreview>, String> {
        let shelf = self.shelf.lock().await;
        let mut previews = Vec::new();
        for path in paths {
            let wanted = canonical(path);
            let same =
                |other: &str| other == path || (wanted.is_some() && canonical(other) == wanted);
            if let Some(file) = shelf.iter().find(|file| same(&file.path)) {
                previews.push(UploadPreview {
                    name: file.name.clone(),
                    kind: file.kind.label(),
                    bytes: file.bytes,
                    preview: file.preview.clone(),
                    from_site: file.site.clone(),
                });
                continue;
            }
            if let Some(cv) = cvs.iter().find(|cv| !cv.path.is_empty() && same(&cv.path)) {
                let bytes = std::fs::metadata(&cv.path).map_or(0, |meta| meta.len());
                let name = Path::new(&cv.path).file_name().map_or_else(
                    || cv.name.clone(),
                    |name| name.to_string_lossy().into_owned(),
                );
                previews.push(UploadPreview {
                    name,
                    kind: "CV",
                    bytes,
                    preview: preview_of(&cv.text),
                    from_site: None,
                });
                continue;
            }
            let shown = Path::new(path)
                .file_name()
                .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
            return Err(format!(
                "Not uploaded: \"{shown}\" isn't one of the person's files in Juno. Agents can only upload the person's CVs and documents written for them (see juno_files list), so nothing else on this computer leaves it. To send something else, ask the person with juno_ask kind \"permission\"."
            ));
        }
        Ok(previews)
    }
}

/// "48 KB", "1.2 MB".
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    if bytes < KB {
        return format!("{bytes} bytes");
    }
    if bytes < KB * KB {
        return format!("{} KB", bytes.div_ceil(KB));
    }
    #[allow(clippy::cast_precision_loss)]
    let mb = bytes as f64 / (KB * KB) as f64;
    format!("{mb:.1} MB")
}

/// A small, dependency-free PDF writer for text documents (CVs, cover letters): A4, Helvetica,
/// word-wrapped, headings in bold. Text is WinAnsi-encoded; characters outside it become "?".
pub mod pdf {
    const WIDTH: f32 = 595.0;
    const HEIGHT: f32 = 842.0;
    const MARGIN: f32 = 56.0;
    const BODY: f32 = 10.5;
    const HEADING: f32 = 13.0;
    const TITLE: f32 = 17.0;

    /// Helvetica's average advance, as a share of the font size; wrapping is approximate but
    /// errs towards shorter lines.
    fn chars_per_line(size: f32) -> usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let chars = ((WIDTH - 2.0 * MARGIN) / (size * 0.52)) as usize;
        chars
    }

    fn encode(c: char) -> Option<u8> {
        let code = c as u32;
        match c {
            '€' => Some(0x80),
            '‘' => Some(0x91),
            '’' => Some(0x92),
            '“' => Some(0x93),
            '”' => Some(0x94),
            '•' => Some(0x95),
            '–' => Some(0x96),
            '—' => Some(0x97),
            '\t' => Some(b' '),
            _ if (0x20..0x7f).contains(&code) || (0xa0..=0xff).contains(&code) => {
                u8::try_from(code).ok()
            }
            _ => None,
        }
    }

    fn pdf_string(text: &str) -> Vec<u8> {
        let mut out = vec![b'('];
        for c in text.chars() {
            let byte = encode(c).unwrap_or(b'?');
            if matches!(byte, b'(' | b')' | b'\\') {
                out.push(b'\\');
            }
            out.push(byte);
        }
        out.push(b')');
        out
    }

    fn wrap(text: &str, width: usize) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let mut word = word.to_string();
            while word.chars().count() > width {
                let head: String = word.chars().take(width).collect();
                word = word.chars().skip(width).collect();
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                lines.push(head);
            }
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&word);
        }
        if !line.is_empty() || lines.is_empty() {
            lines.push(line);
        }
        lines
    }

    /// One laid-out line: font (1 regular, 2 bold), size, text.
    type Line = (u8, f32, String);

    fn layout(title: &str, text: &str) -> Vec<Line> {
        let mut lines: Vec<Line> = Vec::new();
        if !title.trim().is_empty() {
            for line in wrap(title, chars_per_line(TITLE)) {
                lines.push((2, TITLE, line));
            }
            lines.push((1, BODY, String::new()));
        }
        for raw in text.lines() {
            let trimmed = raw.trim_end();
            let (font, size, body, indent) = if let Some(heading) = trimmed.strip_prefix("## ") {
                (2, HEADING, heading.to_string(), "")
            } else if let Some(heading) = trimmed.strip_prefix("# ") {
                (2, HEADING, heading.to_string(), "")
            } else if let Some(item) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
            {
                (1, BODY, format!("• {item}"), "  ")
            } else {
                (1, BODY, trimmed.to_string(), "")
            };
            if body.trim().is_empty() {
                lines.push((1, BODY, String::new()));
                continue;
            }
            // A little air above a heading, unless a blank line already gives it.
            if size == HEADING && lines.last().is_some_and(|last| !last.2.is_empty()) {
                lines.push((1, BODY * 0.6, String::new()));
            }
            for (index, line) in wrap(&body, chars_per_line(size)).into_iter().enumerate() {
                let line = if index == 0 {
                    line
                } else {
                    format!("{indent}{line}")
                };
                lines.push((font, size, line));
            }
        }
        lines
    }

    /// Renders the document; returns the PDF bytes.
    #[must_use]
    pub fn render(title: &str, text: &str) -> Vec<u8> {
        // Split into pages by height.
        let mut pages: Vec<Vec<Line>> = vec![Vec::new()];
        let mut y = HEIGHT - MARGIN;
        for line in layout(title, text) {
            let leading = line.1 * 1.35;
            if y - leading < MARGIN {
                pages.push(Vec::new());
                y = HEIGHT - MARGIN;
            }
            y -= leading;
            if let Some(page) = pages.last_mut() {
                page.push(line);
            }
        }
        let mut objects: Vec<Vec<u8>> = Vec::new();
        // 1 catalog, 2 pages, 3 regular font, 4 bold font, then (page, content) pairs.
        let page_ids: Vec<usize> = (0..pages.len()).map(|index| 5 + index * 2).collect();
        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        let kids = page_ids
            .iter()
            .map(|id| format!("{id} 0 R"))
            .collect::<Vec<_>>()
            .join(" ");
        objects
            .push(format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes());
        objects.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
        for (index, page) in pages.iter().enumerate() {
            let content_id = page_ids[index] + 1;
            objects.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {WIDTH} {HEIGHT}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_id} 0 R >>"
                )
                .into_bytes(),
            );
            let mut stream = Vec::new();
            let mut y = HEIGHT - MARGIN;
            for (font, size, text) in page {
                y -= size * 1.35;
                if text.is_empty() {
                    continue;
                }
                stream.extend(format!("BT /F{font} {size} Tf {MARGIN} {y:.1} Td ").into_bytes());
                stream.extend(pdf_string(text));
                stream.extend(b" Tj ET\n");
            }
            let mut object = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
            object.extend(stream);
            object.extend(b"\nendstream");
            objects.push(object);
        }
        let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n", index + 1).into_bytes());
            out.extend(object);
            out.extend(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
        for offset in offsets {
            out.extend(format!("{offset:010} 00000 n \n").into_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .into_bytes(),
        );
        out
    }

    #[must_use]
    pub fn page_count(pdf: &[u8]) -> usize {
        pdf.windows(b"/Type /Page ".len())
            .filter(|window| *window == b"/Type /Page ")
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf() -> (tempfile::TempDir, Files) {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let files = Files::open(JsonStore::at(dir.path().to_path_buf()));
        (dir, files)
    }

    #[test]
    fn the_pdf_is_well_formed_and_pages_long_text() {
        let short = pdf::render("Cover letter", "Dear Acme,\n\nI'd like to apply.\n\nLeon");
        assert!(short.starts_with(b"%PDF-1.4"));
        assert!(short.ends_with(b"%%EOF\n"));
        assert_eq!(pdf::page_count(&short), 1);
        let text = String::from_utf8_lossy(&short);
        assert!(text.contains("(Dear Acme,) Tj"));
        assert!(text.contains("(I'd like to apply.) Tj"));
        // The xref offsets point at the objects.
        let xref_at: usize = text
            .rsplit("startxref\n")
            .next()
            .and_then(|tail| tail.lines().next())
            .and_then(|line| line.parse().ok())
            .unwrap_or_default();
        assert!(short[xref_at..].starts_with(b"xref"));
        let long = "A line of a long CV with a few words in it.\n".repeat(200);
        assert!(pdf::page_count(&pdf::render("CV", &long)) >= 3);
    }

    #[test]
    fn pdf_text_is_escaped_and_encoded() {
        let bytes = pdf::render("", "Pay (S$) \\ “quoted” – café 中文");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains(r"Pay \(S$\) \\"));
        assert!(bytes.windows(2).any(|w| w == [0x93, b'q']));
        assert!(bytes.contains(&0xe9)); // é
        assert!(text.contains("??)"));
    }

    #[tokio::test]
    async fn only_shelf_files_and_profile_cvs_can_be_uploaded() {
        let (dir, files) = shelf();
        let letter = files
            .write(
                FileKind::CoverLetter,
                "Leon Poh - Cover letter (Acme)",
                "Dear Acme hiring team, I'm applying for the Product Manager role.",
                Some("acme-pm".into()),
                "Claude",
            )
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(letter.name.ends_with("(Acme).pdf"));
        assert!(std::path::Path::new(&letter.path).exists());
        let cv_path = dir.path().join("Leon CV.pdf");
        std::fs::write(&cv_path, b"%PDF-1.4 cv").unwrap_or_else(|_| unreachable!());
        let cvs = [ProfileCv {
            name: "Product CV".into(),
            path: cv_path.to_string_lossy().into_owned(),
            text: "Leon Poh. Product manager, payments.".into(),
        }];
        let ok = files
            .check_upload(&[letter.path.clone(), cvs[0].path.clone()], &cvs)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(ok[0].kind, "Cover letter");
        assert!(ok[0].preview.starts_with("Dear Acme hiring team"));
        assert_eq!(ok[1].name, "Leon CV.pdf");
        assert_eq!(ok[1].bytes, 11);
        // Anything else on the computer is refused, even through a path that walks into it.
        let secret = dir.path().join("id_rsa");
        std::fs::write(&secret, b"key").unwrap_or_else(|_| unreachable!());
        let refused = files
            .check_upload(&[secret.to_string_lossy().into_owned()], &cvs)
            .await;
        assert!(refused.is_err_and(|reason| reason.contains("id_rsa")));
        let sneaky = format!("{}/../{}", dir.path().join("files").display(), "id_rsa");
        assert!(files.check_upload(&[sneaky], &cvs).await.is_err());
        // The shelf survives a restart.
        let reopened = Files::open(JsonStore::at(dir.path().to_path_buf()));
        assert_eq!(reopened.list().await.len(), 1);
    }

    #[test]
    fn names_and_sizes_read_well() {
        assert_eq!(safe_name("Leon Poh / CV: Acme*"), "Leon Poh CV Acme");
        assert_eq!(format_bytes(48_000), "47 KB");
        assert_eq!(format_bytes(1_300_000), "1.2 MB");
        assert_eq!(preview_of("a\n\n b"), "a b");
    }
}
