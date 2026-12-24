use super::interning::{IdentityRegistry, NodeId};
use std::collections::HashSet;

/// Prototype: register nodes explicitly before connecting them.
pub struct NumericGraph {
    registry: IdentityRegistry,
    reverse: Vec<HashSet<NodeId>>,
    edges: usize,
    edge_limit: usize,
}

impl NumericGraph {
    pub fn new(nodes: usize, edges: usize, bytes: usize) -> Self {
        Self { registry: IdentityRegistry::new(nodes, bytes), reverse: Vec::new(), edges: 0, edge_limit: edges }
    }

    pub fn register(&mut self, name: &str) -> Result<(), &'static str> {
        if self.registry.lookup(name).is_some() { return Ok(()); }
        self.reverse.try_reserve(1).map_err(|_| "allocation")?;
        let id = self.registry.intern(name)?;
        debug_assert_eq!(id.index(), self.reverse.len());
        self.reverse.push(HashSet::new());
        Ok(())
    }

    fn reachable(&self, start: NodeId, target: NodeId) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![start];
        while let Some(n) = stack.pop() {
            if n == target { return true; }
            if seen.insert(n) {
                stack.extend(self.reverse[n.index()].iter().copied());
            }
        }
        false
    }

    pub fn connect(&mut self, prerequisite: &str, dependent: &str) -> Result<(), &'static str> {
        let a = self.registry.lookup(prerequisite).ok_or("unknown prerequisite")?;
        let b = self.registry.lookup(dependent).ok_or("unknown dependent")?;
        if self.reverse[a.index()].contains(&b) { return Ok(()); }
        if self.edges >= self.edge_limit { return Err("edge capacity"); }
        if self.reachable(b,a) { return Err("cycle"); }
        self.reverse[a.index()].try_reserve(1).map_err(|_| "allocation")?;
        self.reverse[a.index()].insert(b);
        self.edges += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_edges_and_cycles() {
        let mut g = NumericGraph::new(4, 3, 4);
        for n in ["a","b","c","d"] { g.register(n).unwrap(); }
        g.register("a").unwrap();
        assert!(g.register("e").is_err());
        assert!(g.connect("a","missing").is_err());
        g.connect("a","b").unwrap();
        g.connect("b","c").unwrap();
        assert_eq!(g.connect("c","a"), Err("cycle"));
        assert_eq!(g.connect("a","a"), Err("cycle"));
        g.connect("a","b").unwrap();
        assert_eq!(g.edges,2);
        g.connect("c","d").unwrap();
        assert_eq!(g.connect("a","d"), Err("edge capacity"));
        assert_eq!(g.edges,3);
    }
}
