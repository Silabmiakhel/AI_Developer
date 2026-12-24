//! Structural signals only; not a semantic difficulty classifier.
#[derive(Debug, PartialEq, Eq)]
pub struct TaskProfile {
    pub chars: usize,
    pub words: usize,
    pub questions: usize,
    pub lines: usize,
    pub complex_signal: bool,
}
pub fn analyze(text: &str) -> TaskProfile {
    let mut p = TaskProfile { chars:0, words:0, questions:0, lines:1, complex_signal:false };
    let mut in_word=false;
    for c in text.chars() {
        p.chars+=1;
        if matches!(c,'?'|'؟'|'？') { p.questions+=1; }
        if c=='\n' { p.lines+=1; }
        let word=c.is_alphanumeric();
        if word && !in_word { p.words+=1; }
        in_word=word || (in_word && matches!(c,'\u{200c}'|'\u{200d}'|'\u{064b}'..='\u{065f}'));
    }
    p.complex_signal=p.words>=80 || p.questions>=2 || p.lines>=5;
    p
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn multilingual_questions() {
        for s in ["Why? How?", "چرا؟ چگونه؟", "لماذا؟ كيف؟", "ولې؟ څنګه؟"] {
            let p=analyze(s); assert_eq!(p.questions,2); assert!(p.complex_signal);
        }
    }
    #[test] fn short_is_not_proof_of_easy() {
        let p=analyze("آیا اجماع حجت است؟"); assert!(!p.complex_signal);
        assert_eq!(p.questions,1);
    }
    #[test] fn multiline_and_empty() {
        assert!(analyze("a\nb\nc\nd\ne").complex_signal);
        assert_eq!(analyze("").words,0);
        assert_eq!(analyze("می‌روم").words,1);
    }
}
