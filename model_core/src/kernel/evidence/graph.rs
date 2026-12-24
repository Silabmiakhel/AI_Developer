use std::collections::{HashMap, HashSet, VecDeque};

/// In-memory computational dependency graph. Edges point from prerequisite to dependent.
pub struct DependencyGraph {
    reverse: HashMap<String, HashSet<String>>,
    limit: usize,
    edges: usize,
    edge_limit: usize,
}

impl DependencyGraph {
    pub fn new(node_limit: usize, edge_limit: usize) -> Self {
        Self { reverse: HashMap::new(), limit: node_limit, edges: 0, edge_limit }
    }

    pub fn affected(&self, root: &str) -> HashSet<String> {
        let mut seen = HashSet::new();
        if !self.reverse.contains_key(root) { return seen; }
        let mut queue = VecDeque::from([root]);
        seen.insert(root.to_owned());
        while let Some(node) = queue.pop_front() {
            if let Some(children) = self.reverse.get(node) {
                for child in children {
                    if seen.insert(child.clone()) { queue.push_back(child.as_str()); }
                }
            }
        }
        seen
    }

    /// Kahn ordering of the affected induced subgraph; prerequisites outside
    /// this subgraph must be independently validated by the caller.
    pub fn impact_order(&self, root: &str) -> Result<Vec<String>, &'static str> {
        let affected = self.affected(root);
        let mut degree: HashMap<&str, usize> = affected.iter().map(|n| (n.as_str(), 0)).collect();
        for node in &affected {
            for child in &self.reverse[node] {
                if let Some(d) = degree.get_mut(child.as_str()) { *d += 1; }
            }
        }
        let mut ready: VecDeque<&str> = degree.iter().filter_map(|(&n, &d)| (d == 0).then_some(n)).collect();
        let mut order = Vec::with_capacity(affected.len());
        while let Some(node) = ready.pop_front() {
            order.push(node.to_owned());
            for child in &self.reverse[node] {
                if let Some(d) = degree.get_mut(child.as_str()) {
                    *d -= 1;
                    if *d == 0 { ready.push_back(child.as_str()); }
                }
            }
        }
        if order.len() != affected.len() { return Err("cycle"); }
        Ok(order)
    }

    pub fn connect(&mut self, prerequisite: &str, dependent: &str) -> Result<(), &'static str> {
        if prerequisite.is_empty() || dependent.is_empty() || prerequisite.len() > 128 || dependent.len() > 128 {
            return Err("invalid node identity");
        }
        if prerequisite == dependent { return Err("cycle"); }
        if self.reverse.get(prerequisite).is_some_and(|s| s.contains(dependent)) { return Ok(()); }
        let added = usize::from(!self.reverse.contains_key(prerequisite)) + usize::from(!self.reverse.contains_key(dependent));
        if added > self.limit.saturating_sub(self.reverse.len()) || self.edges >= self.edge_limit {
            return Err("graph capacity");
        }
        if self.affected(dependent).contains(prerequisite) { return Err("cycle"); }
        self.reverse.entry(dependent.to_owned()).or_default();
        self.reverse.entry(prerequisite.to_owned()).or_default().insert(dependent.to_owned());
        self.edges += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transitive_impact_and_cycle_rejection() {
        let mut g = DependencyGraph::new(5, 5);
        for (a,b) in [("a","b"),("a","c"),("b","d"),("c","d")] { g.connect(a,b).unwrap(); }
        assert_eq!(g.affected("a").len(),4);
        let order = g.impact_order("a").unwrap();
        assert_eq!(order.first().unwrap(), "a");
        assert_eq!(order.last().unwrap(), "d");
        assert_eq!(order.len(), 4);
        assert!(g.impact_order("unknown").unwrap().is_empty());
        assert_eq!(g.affected("b").len(),2);
        assert!(g.connect("d","a").is_err());
        assert!(g.connect("a","a").is_err());
        assert_eq!(g.affected("d").len(),1);
        assert!(g.affected("unknown").is_empty());
    }
    #[test]
    fn capacity_and_duplicate_edges() {
        let mut g = DependencyGraph::new(2,1);
        g.connect("a","b").unwrap();
        g.connect("a","b").unwrap();
        assert!(g.connect("b","c").is_err());
        assert!(g.affected("c").is_empty());
    }
}
