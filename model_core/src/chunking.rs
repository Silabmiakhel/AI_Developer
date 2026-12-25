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
    if !meaningful_text(t) || t.len() > 220 {
        return None;
    }
    let lower = t.to_lowercase();
    let level = if t.starts_with("## ") {
        2
    } else if t.starts_with("# ") {
        1
    } else if lower.starts_with("chapter ")
        || lower.starts_with("فصل ")
        || lower.starts_with("بخش ")
        || lower.starts_with("section ")
    {
        1
    } else if t.len() <= 80 && (t.ends_with(':') || t.chars().all(|c| {
        c.is_uppercase() || c.is_whitespace() || c.is_ascii_digit() || c == ':'
    })) {
        2
    } else {
        return None;
    };
    let clean = t.trim_start_matches('#').trim().to_string();
    if clean.is_empty() {
        None
    } else {
        Some((level, clean))
    }
}

/// Split a page into labeled units, tracking headings as they appear line-by-line.
/// Heading lines themselves are not emitted as units; they only update the
/// active chapter/section context for the units that follow.
fn page_units(page_text: &str, chunk_size: usize, page: u32, headings: &[Heading]) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut active_chapter: Option<String> = headings
        .iter()
        .filter(|h| h.level == 1 && h.page < page)
        .last()
        .map(|h| h.text.clone());
    let mut active_heading: Option<String> = headings
        .iter()
        .filter(|h| h.level >= 2 && h.page < page)
        .last()
        .map(|h| h.text.clone());

    for para in page_text.split(|c| c == '\n' || c == '\r') {
        let p = para.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((level, title)) = heading_line(p) {
            if level == 1 {
                active_chapter = Some(title.clone());
                active_heading = None;
            } else {
                active_heading = Some(title.clone());
            }
            // Retain heading text as searchable evidence, not just metadata.
        }
        let meta = (active_chapter.clone(), active_heading.clone());
        if p.chars().count() <= chunk_size {
            units.push(Unit {
                text: p.to_string(),
                chapter: meta.0,
                heading: meta.1,
            });
        } else {
            let mut sentence = String::new();
            for ch in p.chars() {
                sentence.push(ch);
                if matches!(ch, '.' | '!' | '?' | '؟' | '؛' | '。')
                    && sentence.chars().count() >= 40
                {
                    units.push(Unit {
                        text: sentence.trim().to_string(),
                        chapter: meta.0.clone(),
                        heading: meta.1.clone(),
                    });
                    sentence.clear();
                }
            }
            if !sentence.trim().is_empty() {
                units.push(Unit {
                    text: sentence.trim().to_string(),
                    chapter: meta.0,
                    heading: meta.1,
                });
            }
        }
    }
    units
}

/// Reject isolated glyphs and punctuation; preserve short meaningful code/text.
pub(crate) fn meaningful_text(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).take(8).count() >= 8
        && text.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphanumeric()).take(2).count() >= 2).take(2).count() >= 2
}

fn push_chunk(
    chunks: &mut Vec<Chunk>,
    index: &mut i32,
    page_number: i32,
    text: String,
    chapter: Option<String>,
    heading: Option<String>,
) {
    let text = text.trim().to_string();
    if !meaningful_text(&text) {
        return;
    }
    chunks.push(Chunk {
        index: *index,
        page_number: Some(page_number),
        chapter,
        heading,
        token_count: count_tokens(&text) as i32,
        text,
    });
    *index += 1;
}

/// Build overlapping chunks from an extracted document.
///
/// A new chunk starts at a chapter boundary. Within a chapter, chunks are
/// cut when adding the next unit would exceed `chunk_size`; the tail of the
/// previous chunk (last `chunk_overlap` characters) is carried over so that
/// consecutive chunks overlap.
pub fn build_chunks(doc: &ExtractedDoc, chunk_size: usize, chunk_overlap: usize) -> Vec<Chunk> {
    let chunk_size = chunk_size.max(120);
    let chunk_overlap = chunk_overlap.min(chunk_size / 2);
    let mut chunks = Vec::new();
    let mut index = 0i32;

    for page in &doc.pages {
        let raw_units = page_units(&page.text, chunk_size, page.number, &doc.headings);
        let mut units = Vec::new();
        for unit in raw_units {
            // Bound long unpunctuated paragraphs while preferring word boundaries.
            let mut part = String::new();
            let limit = chunk_size - chunk_overlap;
            for word in unit.text.split_whitespace() {
                if !part.is_empty() && part.chars().count() + 1 + word.chars().count() > limit {
                    units.push(Unit { text: std::mem::take(&mut part), chapter: unit.chapter.clone(), heading: unit.heading.clone() });
                }
                for ch in word.chars() {
                    if part.chars().count() >= limit {
                        units.push(Unit { text: std::mem::take(&mut part), chapter: unit.chapter.clone(), heading: unit.heading.clone() });
                    }
                    part.push(ch);
                }
                if part.chars().count() < limit { part.push(' '); }
            }
            if !part.trim().is_empty() { units.push(Unit { text: part.trim().to_string(), chapter: unit.chapter, heading: unit.heading }); }
        }
        let mut buf = String::new();
        let mut cur_chapter: Option<String> = None;
        let mut cur_heading: Option<String> = None;

        for unit in &units {
            // Chapter change: close the current chunk, start a new one.
            if let Some(ch) = &unit.chapter {
                if buf.trim().is_empty() {
                    cur_chapter = Some(ch.clone());
                    cur_heading = None;
                } else if cur_chapter.as_deref() != Some(ch.as_str()) {
                    push_chunk(
                        &mut chunks,
                        &mut index,
                        page.number as i32,
                        buf.clone(),
                        cur_chapter.clone(),
                        cur_heading.clone(),
                    );
                    buf.clear();
                    cur_chapter = Some(ch.clone());
                    cur_heading = None;
                }
            }
            if !buf.trim().is_empty() && cur_heading != unit.heading {
                push_chunk(&mut chunks, &mut index, page.number as i32, std::mem::take(&mut buf), cur_chapter.clone(), cur_heading.clone());
            }
            cur_heading = unit.heading.clone();
            if !buf.is_empty() && buf.chars().count() + 1 + unit.text.chars().count() > chunk_size {
                // Size limit: flush and carry the overlap tail forward.
                push_chunk(
                    &mut chunks,
                    &mut index,
                    page.number as i32,
                    buf.clone(),
                    cur_chapter.clone(),
                    cur_heading.clone(),
                );
                let chars: Vec<char> = buf.chars().collect();
                let start = chars.len().saturating_sub(chunk_overlap);
                buf = chars[start..].iter().collect::<String>().trim().to_string();
                if start > 0 && !chars[start-1].is_whitespace() {
                    buf = buf.split_once(char::is_whitespace).map(|(_, tail)| tail.to_string()).unwrap_or_default();
                }
                if !buf.is_empty() {
                    buf.push(' ');
                }
            }
            if !buf.is_empty() && !buf.ends_with(' ') {
                buf.push(' ');
            }
            buf.push_str(&unit.text);
        }
        push_chunk(
            &mut chunks,
            &mut index,
            page.number as i32,
            buf.clone(),
            cur_chapter.clone(),
            cur_heading.clone(),
        );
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

#[test]
fn fix04_meaningful_text_contract() {
    for text in [".", "و", "; = ", "د د د د د د د د"] { assert!(!meaningful_text(text)); }
    for text in ["int variable = 42;", "متحول یک محل حافظه است", "A variable stores a value"] { assert!(meaningful_text(text)); }
}

#[test]
fn fix2b_long_multilingual_chunks_are_bounded() {
    let text = "متحول یک محل حافظه است و variable stores a value ".repeat(100);
    let doc = ExtractedDoc { pages: vec![crate::document::ExtractedPage { number: 1, text }], headings: vec![], total_pages: 1 };
    let chunks = build_chunks(&doc, 120, 20);
    assert!(chunks.len() > 10);
    assert!(chunks.iter().all(|c| c.text.chars().count() <= 120));
    assert!(chunks.iter().any(|c| c.text.contains("متحول")));
}
