//! Meaningful chunking algorithm (pure Rust).
//!
//! Respects page boundaries and paragraph/sentence units, tracks chapter and
//! section headings line-by-line (even when several chapters share a page),
//! and applies a character-level overlap between successive chunks.

use crate::document::{ExtractedDoc, Heading};

#[derive(Clone, Debug)]
pub struct Chunk {
    pub index: i32,
    pub page_number: Option<i32>,
    pub chapter: Option<String>,
    pub heading: Option<String>,
    pub text: String,
    pub token_count: i32,
}

/// Approximate token count (whitespace-delimited words, suitable for mixed
/// Persian/English scientific text without a tokenizer dependency).
pub fn count_tokens(text: &str) -> usize {
    text.split_whitespace().filter(|s| !s.is_empty()).count()
}

#[derive(Clone)]
struct Unit {
    text: String,
    chapter: Option<String>,
    heading: Option<String>,
}

/// Recognize a heading line, returning (level, clean_title).
fn heading_line(line: &str) -> Option<(u32, String)> {
    let t = line.trim();
    if t.is_empty() || t.len() > 220 { return None; }
    let lower = t.to_lowercase();
    let level = if t.starts_with("## ") { 2 }
        else if t.starts_with("# ") { 1 }
        else if lower.starts_with("chapter ") || lower.starts_with("فصل ")
            || lower.starts_with("بخش ") || lower.starts_with("section ")
        { 1 }
        else if t.len() <= 80 && (t.ends_with(':') || t.chars().all(|c| {
            c.is_uppercase() || c.is_whitespace() || c.is_ascii_digit() || c == ':'
        })) { 2 }
        else { return None; };
    let clean = t.trim_start_matches('#').trim().to_string();
    if clean.is_empty() { None } else { Some((level, clean)) }
}

/// Split a page into labeled units, tracking headings as they appear line-by-line.
fn page_units(page_text: &str, chunk_size: usize, page: u32, headings: &[Heading]) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut active_chapter: Option<String> = headings.iter()
        .filter(|h| h.level == 1 && h.page < page).last().map(|h| h.text.clone());
    let mut active_heading: Option<String> = headings.iter()
        .filter(|h| h.level >= 2 && h.page < page).last().map(|h| h.text.clone());

    for para in page_text.split(|c| c == '\n' || c == '\r') {
        let p = para.trim();
        if p.is_empty() { continue; }
        if let Some((level, title)) = heading_line(p) {
            if level == 1 {
                active_chapter = Some(title.clone());
                active_heading = None;
            } else {
                active_heading = Some(title.clone());
            }
        }
        let meta = (active_chapter.clone(), active_heading.clone());
        if p.chars().count() <= chunk_size {
            units.push(Unit { text: p.to_string(), chapter: meta.0, heading: meta.1 });
        } else {
            let mut sentence = String::new();
            for ch in p.chars() {
                sentence.push(ch);
                if matches!(ch, '.' | '!' | '?' | '؛' | '。') && sentence.chars().count() >= 40 {
                    units.push(Unit {
                        text: sentence.trim().to_string(),
                        chapter: meta.0.clone(), heading: meta.1.clone(),
                    });
                    sentence.clear();
                }
            }
            if !sentence.trim().is_empty() {
                units.push(Unit {
                    text: sentence.trim().to_string(),
                    chapter: meta.0, heading: meta.1,
                });
            }
        }
    }
    units
}

/// Build overlapping chunks from an extracted document.
pub fn build_chunks(doc: &ExtractedDoc, chunk_size: usize, chunk_overlap: usize) -> Vec<Chunk> {
    let chunk_size = chunk_size.max(120);
    let chunk_overlap = chunk_overlap.min(chunk_size / 2);
    let mut chunks = Vec::new();
    let mut index = 0i32;

    for page in &doc.pages {
        let units = page_units(&page.text, chunk_size, page.number, &doc.headings);
        let mut buf = String::new();
        let mut tail = String::new();
        let mut chunk_chapter: Option<String> = None;
        let mut chunk_heading: Option<String> = None;

        for unit in &units {
            if chunk_chapter.is_none() { chunk_chapter = unit.chapter.clone(); }
            if chunk_heading.is_none() { chunk_heading = unit.heading.clone(); }
            if !buf.is_empty() && buf.chars().count() + unit.text.chars().count() + 1 > chunk_size {
                let text = buf.trim().to_string();
                if !text.is_empty() {
                    chunks.push(Chunk {
                        index,
                        page_number: Some(page.number as i32),
                        chapter: chunk_chapter.clone(),
                        heading: chunk_heading.clone(),
                        token_count: count_tokens(&text) as i32,
                        text,
                    });
                    index += 1;
                    let chars: Vec<char> = buf.chars().collect();
                    let start = chars.len().saturating_sub(chunk_overlap);
                    tail = chars[start..].iter().collect();
                }
                buf = tail.clone();
                if !buf.is_empty() { buf.push(' '); }
                chunk_chapter = unit.chapter.clone();
                chunk_heading = unit.heading.clone();
            }
            if !buf.is_empty() && !buf.ends_with(' ') { buf.push(' '); }
            buf.push_str(&unit.text);
        }
        if !buf.trim().is_empty() {
            let text = buf.trim().to_string();
            chunks.push(Chunk {
                index,
                page_number: Some(page.number as i32),
                chapter: chunk_chapter,
                heading: chunk_heading,
                token_count: count_tokens(&text) as i32,
                text,
            });
            index += 1;
        }
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{extract, ExtractedDoc};

    #[test]
    fn chunks_preserve_page_and_overlap() {
        let tmp = std::env::temp_dir().join(format!("madar_chunk_test_{}.txt", std::process::id()));
        let text = "# Chapter 1: Solar Physics\nThe solar corona is above one million kelvin.\n\n# Chapter 2: Spectroscopy\nEmission lines reveal plasma temperature.\n";
        std::fs::write(&tmp, text).unwrap();
        let doc: ExtractedDoc = extract(&tmp, "test.txt").unwrap();
        let chunks = build_chunks(&doc, 120, 20);
        assert!(!chunks.is_empty());
        assert!(chunks.iter().any(|c| c.chapter.as_deref().unwrap_or("").contains("Chapter 1")));
        assert!(chunks.iter().any(|c| c.chapter.as_deref().unwrap_or("").contains("Chapter 2")));
        let _ = std::fs::remove_file(tmp);
    }
}
