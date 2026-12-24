//! Pure-Rust structured document extraction for PDF, DOCX and text formats.
//! Preserves pages, chapter titles and section headings. Originals are never modified.

use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct ExtractedPage {
    pub number: u32,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Heading {
    pub page: u32,
    pub level: u32, // 1 = chapter, 2+ = section
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct ExtractedDoc {
    pub pages: Vec<ExtractedPage>,
    pub headings: Vec<Heading>,
    pub total_pages: u32,
}

impl ExtractedDoc {
    pub fn full_text(&self) -> String {
        self.pages.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n\n")
    }
}

/// Extract structured text from a resource file based on its extension.
pub fn extract(file_path: &Path, filename: &str) -> Result<ExtractedDoc, String> {
    let ext = Path::new(filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let pages = match ext.as_str() {
        "pdf" => extract_pdf(file_path)?,
        "docx" => extract_docx(file_path)?,
        _ => extract_text(file_path)?,
    };
    let headings = detect_headings(&pages);
    let total_pages = pages.len() as u32;
    Ok(ExtractedDoc { pages, headings, total_pages })
}

fn extract_pdf(path: &Path) -> Result<Vec<ExtractedPage>, String> {
    let doc = lopdf::Document::load(path).map_err(|e| format!("PDF load failed: {}", e))?;
    let mut page_ids: Vec<(u32, lopdf::ObjectId)> = doc.get_pages().into_iter()
        .map(|(n, id)| (n, id)).collect();
    page_ids.sort_by_key(|(n, _)| *n);
    let mut pages = Vec::with_capacity(page_ids.len());
    for (num, _id) in page_ids {
        // Document::extract_text takes 1-based page numbers.
        let text = doc.extract_text(&[num]).unwrap_or_default();
        pages.push(ExtractedPage { number: num, text: normalize_text(&text) });
    }
    if pages.is_empty() {
        return Err("PDF has no readable pages".to_string());
    }
    Ok(pages)
}

fn extract_docx(path: &Path) -> Result<Vec<ExtractedPage>, String> {
    let file = File::open(path).map_err(|e| format!("DOCX open: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("DOCX zip: {}", e))?;
    let mut xml = String::new();
    {
        let mut entry = archive.by_name("word/document.xml")
            .map_err(|e| format!("DOCX missing word/document.xml: {}", e))?;
        entry.read_to_string(&mut xml).map_err(|e| format!("DOCX xml read: {}", e))?;
    }

    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut paragraphs: Vec<(Option<String>, String)> = Vec::new();
    let mut in_paragraph = false;
    let mut current_style: Option<String> = None;
    let mut current_text = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = e.name().as_ref().to_vec();
                if name == b"w:p" {
                    in_paragraph = true;
                    current_style = None;
                    current_text.clear();
                } else if name == b"w:pStyle" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"w:val" {
                            current_style = Some(String::from_utf8_lossy(&attr.value).to_string());
                        }
                    }
                } else if name == b"w:br" && in_paragraph {
                    current_text.push('\n');
                }
            }
            Ok(Event::Text(e)) => {
                if in_paragraph {
                    let s = e.unescape().unwrap_or_default();
                    current_text.push_str(&s);
                }
            }
            Ok(Event::End(e)) => {
                if e.name().as_ref() == b"w:p" {
                    if !current_text.trim().is_empty() {
                        paragraphs.push((current_style.clone(), normalize_text(&current_text)));
                    }
                    in_paragraph = false;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("DOCX XML parse: {}", e)),
            _ => {}
        }
        buf.clear();
    }

    let mut text = String::new();
    for (style, para) in paragraphs {
        if let Some(ref s) = style {
            let s = s.to_ascii_lowercase();
            if s.contains("heading") || s.contains("title") {
                text.push_str("\n# ");
            }
        }
        text.push_str(&para);
        text.push_str("\n\n");
    }
    Ok(vec![ExtractedPage { number: 1, text: normalize_text(&text) }])
}

fn extract_text(path: &Path) -> Result<Vec<ExtractedPage>, String> {
    let raw = std::fs::read(path).map_err(|e| format!("read text file: {}", e))?;
    let mut text = match String::from_utf8(raw.clone()) {
        Ok(s) => s,
        Err(_) => String::from_utf8_lossy(&raw).into_owned(),
    };
    // Simple HTML tag removal for .html/.htm files.
    if text.contains('<') && text.contains('>') && text.lines().any(|l| l.contains("<html") || l.contains("<body") || l.contains("<p>")) {
        text = strip_html_tags(&text);
    }
    let chunks: Vec<&str> = text.split('\x0c').collect();
    let mut pages = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        let norm = normalize_text(chunk);
        if !norm.is_empty() || chunks.len() == 1 {
            pages.push(ExtractedPage { number: (i + 1) as u32, text: norm });
        }
    }
    if pages.is_empty() {
        pages.push(ExtractedPage { number: 1, text: String::new() });
    }
    Ok(pages)
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn normalize_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_blank = false;
    for line in s.lines() {
        let l = line.trim_end().trim_start_matches('\u{feff}');
        if l.trim().is_empty() {
            if !prev_blank { out.push('\n'); prev_blank = true; }
        } else {
            out.push_str(l);
            out.push('\n');
            prev_blank = false;
        }
    }
    out.trim().to_string()
}

/// Detect chapter/section headings from page lines.
fn detect_headings(pages: &[ExtractedPage]) -> Vec<Heading> {
    let mut headings = Vec::new();
    for page in pages {
        for line in page.text.lines() {
            let t = line.trim();
            if t.is_empty() || t.len() > 220 { continue; }
            let lower = t.to_lowercase();
            let level = if t.starts_with("# ") || t.starts_with("## ") {
                if t.starts_with("## ") { 2 } else { 1 }
            } else if lower.starts_with("chapter ") || lower.starts_with("فصل ")
                || lower.starts_with("بخش ") || lower.starts_with("section ")
            {
                1
            } else if t.len() <= 80 && (t.ends_with(':') || t.chars().all(|c| c.is_uppercase() || c.is_whitespace() || c.is_ascii_digit() || c == ':')) {
                2
            } else {
                continue;
            };
            let clean = t.trim_start_matches('#').trim().to_string();
            if !clean.is_empty() {
                headings.push(Heading { page: page.number, level, text: clean });
            }
        }
    }
    headings
}

/// Serialize extracted document to JSON for `resources/extracted/<id>.json`.
pub fn to_json(doc: &ExtractedDoc) -> String {
    let pages: Vec<String> = doc.pages.iter().map(|p| {
        format!("{{\"number\":{},\"text\":{}}}", p.number, crate::json::json_string(&p.text))
    }).collect();
    let headings: Vec<String> = doc.headings.iter().map(|h| {
        format!("{{\"page\":{},\"level\":{},\"text\":{}}}", h.page, h.level, crate::json::json_string(&h.text))
    }).collect();
    format!(
        "{{\"total_pages\":{},\"pages\":[{}],\"headings\":[{}]}}",
        doc.total_pages,
        pages.join(","),
        headings.join(",")
    )
}

/// Extract a chapter label active at a given page.
pub fn chapter_at(headings: &[Heading], page: u32) -> Option<String> {
    headings.iter()
        .filter(|h| h.level == 1 && h.page <= page)
        .last()
        .map(|h| h.text.clone())
}

/// Extract a section heading active at a given page.
pub fn heading_at(headings: &[Heading], page: u32) -> Option<String> {
    headings.iter()
        .filter(|h| h.level >= 2 && h.page <= page)
        .last()
        .map(|h| h.text.clone())
}

/// Map of page number -> page text (utility for chunking).
pub fn page_map(doc: &ExtractedDoc) -> BTreeMap<u32, String> {
    doc.pages.iter().map(|p| (p.number, p.text.clone())).collect()
}
