#[cfg(test)]
mod identity;
pub mod numeric_graph;
pub mod interning;
// Reference implementation for regression tests; standalone benchmarks import it directly.
#[cfg(test)]
mod graph;
use blake2::{Blake2b512,Digest};
pub fn identity(book:&str,chunk:&str,body:&str)->String {
    let mut h=Blake2b512::new();
    h.update(b"madar-evidence-v1");
    for field in [book,chunk,body] {
        h.update((field.len() as u64).to_be_bytes());
        h.update(field.as_bytes());
    }
    format!("{:x}",h.finalize())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn identity_changes_with_dependency() {
        let a=identity("a","b","متن");
        assert_eq!(a,identity("a","b","متن"));
        assert_ne!(a,identity("a","b","متن جدید"));
        assert_ne!(a,identity("a","c","متن"));
        assert_ne!(identity("ab","c","d"),identity("a","bc","d"));
    }
}
