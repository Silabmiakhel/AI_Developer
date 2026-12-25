use pdf_oxide::PdfDocument;
use std::{path::PathBuf, time::Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let input = PathBuf::from(args.next().ok_or("PDF path required")?);
    let output = PathBuf::from(args.next().ok_or("new output directory required")?);
    if args.next().is_some() { return Err("unexpected argument".into()); }
    let start = Instant::now();
    let doc = PdfDocument::open(&input)?;
    let count = doc.page_count()?;
    std::fs::create_dir(&output)?;
    let mut failures = 0;
    for i in 0..count {
        match doc.extract_text(i) {
            Ok(text) => {
                std::fs::write(output.join(format!("page-{:05}.txt", i+1)), &text)?;
                println!("page={} chars={} replacement_chars={}", i+1, text.chars().count(), text.matches('\u{fffd}').count());
            }
            Err(e) => { failures += 1; eprintln!("page={} error={}", i+1,e); }
        }
    }
    println!("pages={} failures={} elapsed_ms={}",count,failures,start.elapsed().as_millis());
    if failures > 0 { return Err("page extraction failed".into()); }
    Ok(())
}
