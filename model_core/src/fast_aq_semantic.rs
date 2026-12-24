//! Model-backed candidate ranking. Hash embeddings are not semantic evidence.
pub fn cosine(a: &[f32], b: &[f32]) -> Option<f64> {
    if a.is_empty() || a.len() != b.len() { return None; }
    let (mut dot, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
    for (&x, &y) in a.iter().zip(b) {
        if !x.is_finite() || !y.is_finite() { return None; }
        let (x, y) = (x as f64, y as f64);
        dot += x*y; aa += x*x; bb += y*y;
    }
    if aa == 0.0 || bb == 0.0 { return None; }
    Some((dot / (aa*bb).sqrt()).clamp(-1.0, 1.0))
}
pub fn best(query: &[f32], candidates: &[Vec<f32>]) -> Option<usize> {
    let mut scores: Vec<(usize,f64)> = candidates.iter().enumerate()
        .filter_map(|(i,v)| cosine(query,v).map(|s|(i,s))).collect();
    scores.sort_by(|a,b| b.1.total_cmp(&a.1));
    let &(i,score) = scores.first()?;
    if score < 0.90 || scores.get(1).map(|s| score-s.1 < 0.05).unwrap_or(false) { return None; }
    Some(i)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn rejects_ambiguous_and_invalid() {
        assert_eq!(best(&[1.,0.], &[vec![1.,0.],vec![0.,1.]]),Some(0));
        assert_eq!(best(&[1.,0.], &[vec![1.,0.],vec![1.,0.]]),None);
        assert_eq!(cosine(&[0.,0.], &[1.,0.]),None);
        assert_eq!(cosine(&[f32::NAN], &[1.]),None);
    }
}
