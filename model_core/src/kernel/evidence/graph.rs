use std::collections::{HashMap, HashSet, VecDeque};

/// In-memory computational dependency graph. Edges point from prerequisite to dependent.
pub struct DependencyGraph {
    reverse: HashMap<String, HashSet<String>>,
    limit: usize,
    edges: usize,
    edge_limit: usize,
    identity_bytes: usize,
    identity_budget: usize,
}

impl DependencyGraph {
    pub fn new(node_limit: usize, edge_limit: usize) -> Self {
        Self { reverse: HashMap::new(), limit: node_limit, edges: 0, edge_limit, identity_bytes: 0, identity_budget: usize::MAX }
    }

    pub fn with_identity_budget(node_limit: usize, edge_limit: usize, identity_budget: usize) -> Self {
        let mut graph = Self::new(node_limit, edge_limit);
        graph.identity_budget = identity_budget;
        graph
    }

    pub fn identity_bytes(&self) -> usize {
        self.identity_bytes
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

    /// Validate capacity, endpoints, edge accounting and acyclicity in O(V+E).
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.reverse.len() > self.limit || self.edges > self.edge_limit {
            return Err("graph capacity");
        }
        let mut degree: HashMap<&str, usize> =
            self.reverse.keys().map(|n| (n.as_str(), 0)).collect();
        let mut edges = 0usize;
        let mut bytes = 0usize;
        for (node, children) in &self.reverse {
            if node.is_empty() || node.len() > 128 { return Err("invalid identity"); }
            bytes = bytes.checked_add(node.len()).ok_or("byte overflow")?;
            for child in children {
                bytes = bytes.checked_add(child.len()).ok_or("byte overflow")?;
                let d = degree.get_mut(child.as_str()).ok_or("missing endpoint")?;
                *d = d.checked_add(1).ok_or("degree overflow")?;
                edges = edges.checked_add(1).ok_or("edge overflow")?;
            }
        }
        if bytes != self.identity_bytes || bytes > self.identity_budget { return Err("identity byte mismatch"); }
        if edges != self.edges { return Err("edge count mismatch"); }
        let mut queue: VecDeque<&str> = degree.iter()
            .filter_map(|(&n, &d)| (d == 0).then_some(n)).collect();
        let mut visited = 0usize;
        while let Some(node) = queue.pop_front() {
            visited += 1;
            for child in &self.reverse[node] {
                let d = degree.get_mut(child.as_str()).ok_or("missing endpoint")?;
                *d -= 1;
                if *d == 0 { queue.push_back(child.as_str()); }
            }
        }
        if visited != self.reverse.len() { return Err("cycle"); }
        Ok(())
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
        let extra = dependent.len()
            + if self.reverse.contains_key(prerequisite) { 0 } else { prerequisite.len() }
            + if self.reverse.contains_key(dependent) { 0 } else { dependent.len() };
        let bytes = self.identity_bytes.checked_add(extra).ok_or("byte overflow")?;
        if bytes > self.identity_budget { return Err("identity budget"); }
        if self.affected(dependent).contains(prerequisite) { return Err("cycle"); }
        self.reverse.entry(dependent.to_owned()).or_default();
        self.reverse.entry(prerequisite.to_owned()).or_default().insert(dependent.to_owned());
        self.edges += 1;
        self.identity_bytes = bytes;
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
    fn reference_reachability_and_order() {
        // Deterministic generated DAGs; reference uses repeated edge relaxation.
        for seed in 1u64..=32 {
            let mut state = seed;
            let mut g = DependencyGraph::new(32, 496);
            let mut edges = Vec::new();
            for a in 0..32 {
                for b in a+1..32 {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                    if state >> 60 < 3 {
                        g.connect(&a.to_string(), &b.to_string()).unwrap();
                        edges.push((a,b));
                    }
                }
            }
            g.validate().unwrap();
            for root in 0..32 {
                let id = root.to_string();
                let mut expected = HashSet::new();
                if edges.iter().any(|&(a,b)| a == root || b == root) {
                    expected.insert(root);
                }
                loop {
                    let before = expected.len();
                    for &(a,b) in &edges {
                        if expected.contains(&a) { expected.insert(b); }
                    }
                    if before == expected.len() { break; }
                }
                let actual = g.affected(&id);
                assert_eq!(actual, expected.iter().map(|n| n.to_string()).collect());
                let order = g.impact_order(&id).unwrap();
                assert_eq!(order.len(), expected.len());
                let positions: HashMap<_,_> = order.iter().enumerate()
                    .map(|(i,n)| (n.parse::<usize>().unwrap(), i)).collect();
                assert_eq!(positions.keys().copied().collect::<HashSet<_>>(), expected);
                for &(a,b) in &edges {
                    if let (Some(x),Some(y)) = (positions.get(&a),positions.get(&b)) {
                        assert!(x < y);
                    }
                }
            }
        }
    }

    #[test]
    fn detects_corrupt_graph() {
        let mut g = DependencyGraph::new(4, 4);
        g.connect("a","b").unwrap();
        g.validate().unwrap();
        g.reverse.get_mut("b").unwrap().insert("a".into());
        g.edges += 1;
        g.identity_bytes += 1;
        assert_eq!(g.validate(), Err("cycle"));
        g.reverse.get_mut("b").unwrap().clear();
        g.identity_bytes -= 1;
        assert_eq!(g.validate(), Err("edge count mismatch"));
    }

    #[test]
    fn identity_budget_is_atomic() {
        let mut g = DependencyGraph::with_identity_budget(10, 10, 5);
        g.connect("a","b").unwrap();
        assert_eq!(g.identity_bytes(), 3);
        g.connect("a","b").unwrap();
        assert_eq!(g.identity_bytes(), 3);
        assert_eq!(g.connect("b","cc"), Err("identity budget"));
        assert!(g.affected("cc").is_empty());
        g.connect("b","c").unwrap();
        assert_eq!(g.identity_bytes(), 5);
        g.validate().unwrap();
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
