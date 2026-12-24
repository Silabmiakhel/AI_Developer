use super::interning::{IdentityRegistry, NodeId};
use super::registry_contract::RegistryContract;
use std::collections::{HashSet, HashMap, VecDeque};

#[derive(Debug, PartialEq, Eq)]
pub struct MemoryReport {
    pub nodes: usize,
    pub edges: usize,
    pub identity_bytes: usize,
    pub edge_payload_bytes: usize,
    pub adjacency_capacity: usize,
    pub edge_capacity_slots: usize,
    pub registry_vector_capacity: usize,
    pub registry_map_capacity: usize,
    pub rank_capacity_bytes: usize,
}

/// Prototype: register nodes explicitly before connecting them.
pub(super) type NumericGraph = SharedGraph<IdentityRegistry>;

pub(super) struct SharedGraph<R: RegistryContract> {
    registry: R,
    reverse: Vec<HashSet<NodeId>>,
    edges: usize,
    edge_limit: usize,
    payload_budget: usize,
    registration_order_valid: bool,
    ranks: Option<Vec<usize>>,
    rebuild_interval: usize,
    slow_insertions: usize,
}

impl<R: RegistryContract> SharedGraph<R> {
    pub fn new(nodes: usize, edges: usize, bytes: usize) -> Self {
        Self { registry: R::new(nodes, bytes), reverse: Vec::new(), edges: 0, edge_limit: edges, payload_budget: usize::MAX, registration_order_valid: true, ranks: None, rebuild_interval: 0, slow_insertions: 0 }
    }

}

impl SharedGraph<IdentityRegistry> {
    /// Construct a private graph and publish it only after global DAG validation.
    pub fn from_batch<N: AsRef<str>, A: AsRef<str>, B: AsRef<str>>(
        nodes: usize, edges: usize, bytes: usize, payload_budget: usize,
        names: impl IntoIterator<Item = N>,
        relations: impl IntoIterator<Item = (A, B)>,
    ) -> Result<Self, &'static str> {
        Self::build_batch(nodes, edges, bytes, payload_budget, names, relations,
            |n| n.as_ref(), |a| a.as_ref(), |b| b.as_ref())
    }

}

impl<R: RegistryContract> SharedGraph<R> {
    // FN-UEGDI-041: shared batch construction with borrowed key projections.
    pub(super) fn build_batch<N, A, B>(
        nodes: usize, edges: usize, bytes: usize, payload_budget: usize,
        names: impl IntoIterator<Item = N>,
        relations: impl IntoIterator<Item = (A, B)>,
        name_key: impl Fn(&N) -> &R::Key,
        source_key: impl Fn(&A) -> &R::Key,
        target_key: impl Fn(&B) -> &R::Key,
    ) -> Result<Self, &'static str> {
        let mut graph = Self::with_payload_budget(nodes, edges, bytes, payload_budget);
        for name in names { graph.register(name_key(&name))?; }
        graph.finish_batch(relations, source_key, target_key)?;
        Ok(graph)
    }

    /// FN-UEGDI-046: finish a private, pre-registered batch.
    /// On failure the caller must discard the entire unpublished graph.
    pub(super) fn finish_batch<A, B>(
        &mut self, relations: impl IntoIterator<Item = (A, B)>,
        source_key: impl Fn(&A) -> &R::Key,
        target_key: impl Fn(&B) -> &R::Key,
    ) -> Result<(), &'static str> {
        for (prerequisite, dependent) in relations {
            let a = self.registry.lookup(source_key(&prerequisite)).ok_or("unknown prerequisite")?;
            let b = self.registry.lookup(target_key(&dependent)).ok_or("unknown dependent")?;
            self.insert_batch_resolved(a, b)?;
        }
        self.rebuild_topological_order()?;
        Ok(())
    }

    /// FN-UEGDI-050: insert a resolved edge into an unpublished batch.
    /// Global cycle validation is deferred; discard the batch on any error.
    pub(super) fn insert_batch_resolved(&mut self, a: NodeId, b: NodeId) -> Result<(), &'static str> {
        if a.index() >= self.reverse.len() { return Err("unknown prerequisite"); }
        if b.index() >= self.reverse.len() { return Err("unknown dependent"); }
        if a == b { return Err("cycle"); }
        if self.reverse[a.index()].contains(&b) { return Ok(()); }
        if self.edges >= self.edge_limit { return Err("edge capacity"); }
        self.check_payload(std::mem::size_of::<NodeId>())?;
        self.insert_checked_edge(a, b)?;
        self.ranks = None;
        Ok(())
    }

    pub fn with_payload_budget(nodes: usize, edges: usize, bytes: usize, payload_budget: usize) -> Self {
        let mut graph = Self::new(nodes, edges, bytes);
        graph.payload_budget = payload_budget;
        graph
    }

    /// FN-UEGDI-043: borrowed identity lookup; IDs are local to this graph.
    /// No allocation, mutation or conversion. Never persist the returned index.
    pub(super) fn dense_id(&self, key: &R::Key) -> Option<NodeId> {
        self.registry.lookup(key)
    }

    /// Number of registered dense slots, without scanning adjacency.
    pub(super) fn node_count(&self) -> usize {
        self.reverse.len()
    }

    fn check_payload(&self, extra: usize) -> Result<(), &'static str> {
        let (bytes, _, _) = self.registry.memory_counts();
        let total = self.edges.checked_mul(std::mem::size_of::<NodeId>())
            .and_then(|n| n.checked_add(bytes))
            .and_then(|n| n.checked_add(extra)).ok_or("payload overflow")?;
        if total > self.payload_budget { return Err("payload budget"); }
        Ok(())
    }

    /// Read-only consistency validation. Cached ranks, when present, must
    /// be a permutation and certify every edge; otherwise use Kahn traversal.
    pub fn validate(&self) -> Result<(), &'static str> {
        let n = self.registry.validate()?;
        if n != self.reverse.len() { return Err("adjacency cardinality"); }
        if self.edges > self.edge_limit { return Err("edge capacity"); }
        self.check_payload(0)?;
        let mut workspace = Vec::new();
        workspace.try_reserve_exact(n).map_err(|_| "allocation")?;
        workspace.resize(n, 0usize);
        if let Some(ranks) = &self.ranks {
            if ranks.len() != n { return Err("rank cardinality"); }
            for &rank in ranks {
                let slot = workspace.get_mut(rank).ok_or("rank range")?;
                if *slot != 0 { return Err("duplicate rank"); }
                *slot = 1;
            }
        }
        workspace.fill(0);
        let mut count = 0usize;
        for (a, children) in self.reverse.iter().enumerate() {
            for child in children {
                let b = child.index();
                let degree = workspace.get_mut(b).ok_or("missing node")?;
                if a == b { return Err("cycle"); }
                if self.registration_order_valid && a >= b { return Err("registration order"); }
                if let Some(ranks) = &self.ranks {
                    if ranks[a] >= ranks[b] { return Err("rank order"); }
                }
                *degree = degree.checked_add(1).ok_or("degree overflow")?;
                count = count.checked_add(1).ok_or("edge overflow")?;
            }
        }
        if count != self.edges { return Err("edge accounting"); }
        if self.registration_order_valid || self.ranks.is_some() { return Ok(()); }
        let mut ready = VecDeque::new();
        ready.try_reserve(n).map_err(|_| "allocation")?;
        for (i, &d) in workspace.iter().enumerate() {
            if d == 0 { ready.push_back(i); }
        }
        let mut visited = 0usize;
        while let Some(a) = ready.pop_front() {
            visited += 1;
            for child in &self.reverse[a] {
                let d = &mut workspace[child.index()];
                *d -= 1;
                if *d == 0 { ready.push_back(child.index()); }
            }
        }
        if visited != n { return Err("cycle"); }
        Ok(())
    }

    /// FN-UEGDI-052: borrow adjacency rows only after validating the graph.
    #[cfg(test)]
    pub(super) fn validated_rows(&self) -> Result<impl Iterator<Item=impl Iterator<Item=NodeId> + '_> + '_, &'static str> {
        self.validate()?;
        Ok(self.reverse.iter().map(|row| row.iter().copied()))
    }

    pub fn memory_report(&self) -> Result<MemoryReport, &'static str> {
        let (identity_bytes, registry_vector_capacity, registry_map_capacity) =
            self.registry.memory_counts();
        let edge_capacity_slots = self.reverse.iter().try_fold(0usize, |sum, set|
            sum.checked_add(set.capacity())).ok_or("capacity overflow")?;
        Ok(MemoryReport {
            nodes: self.reverse.len(),
            edges: self.edges,
            identity_bytes,
            edge_payload_bytes: self.edges.checked_mul(std::mem::size_of::<NodeId>())
                .ok_or("byte overflow")?,
            adjacency_capacity: self.reverse.capacity(),
            edge_capacity_slots,
            registry_vector_capacity,
            registry_map_capacity,
            rank_capacity_bytes: self.ranks.as_ref().map_or(0, |r| r.capacity()).checked_mul(std::mem::size_of::<usize>()).ok_or("rank capacity overflow")?,
        })
    }

    pub fn register(&mut self, name: &R::Key) -> Result<(), &'static str> {
        self.register_with(name, |_| Ok(())).map(|_| ())
    }

    /// FN-UEGDI-049: share the initial lookup with metadata admission.
    /// The callback runs before any logical graph mutation.
    pub(super) fn register_with(
        &mut self, name: &R::Key,
        prepare: impl FnOnce(Option<NodeId>) -> Result<(), &'static str>,
    ) -> Result<bool, &'static str> {
        let existing = self.registry.lookup(name);
        prepare(existing)?;
        if existing.is_some() { return Ok(false); }
        self.check_payload(R::key_bytes(name)?)?;
        if let Some(ranks) = &mut self.ranks {
            ranks.try_reserve(1).map_err(|_| "allocation")?;
        }
        self.reverse.try_reserve(1).map_err(|_| "allocation")?;
        let id = self.registry.intern(name)?;
        debug_assert_eq!(id.index(), self.reverse.len());
        self.reverse.push(HashSet::new());
        if let Some(ranks) = &mut self.ranks { ranks.push(id.index()); }
        Ok(true)
    }

    fn reachable(&self, start: NodeId, target: NodeId) -> bool {
        let mut seen = HashSet::from([start]);
        let mut stack = vec![start];
        while let Some(n) = stack.pop() {
            if n == target { return true; }
            for &child in &self.reverse[n.index()] {
                if seen.insert(child) { stack.push(child); }
            }
        }
        false
    }

    #[cfg(test)]
    pub(super) fn benchmark_affected_ids(&self, root: NodeId) -> HashSet<NodeId> {
        self.affected_ids(root)
    }

    fn affected_ids(&self, root: NodeId) -> HashSet<NodeId> {
        let mut seen = HashSet::from([root]);
        let mut queue = VecDeque::from([root]);
        while let Some(n) = queue.pop_front() {
            for &child in &self.reverse[n.index()] {
                if seen.insert(child) { queue.push_back(child); }
            }
        }
        seen
    }

    pub fn affected(&self, root: &R::Key) -> HashSet<R::OwnedKey> {
        self.registry.lookup(root).map(|id| {
            self.affected_ids(id).into_iter()
                .map(|n| self.registry.resolve_owned(n).expect("registered node")).collect()
        }).unwrap_or_default()
    }

    pub fn impact_order(&self, root: &R::Key) -> Result<Vec<R::OwnedKey>, &'static str> {
        let Some(root) = self.registry.lookup(root) else { return Ok(Vec::new()); };
        let affected = self.affected_ids(root);
        let mut degree: HashMap<NodeId, usize> = affected.iter().map(|&n| (n, 0)).collect();
        for &n in &affected {
            for child in &self.reverse[n.index()] {
                if let Some(d) = degree.get_mut(child) { *d += 1; }
            }
        }
        let mut ready: VecDeque<NodeId> = degree.iter()
            .filter_map(|(&n,&d)| (d == 0).then_some(n)).collect();
        let mut order = Vec::with_capacity(affected.len());
        while let Some(n) = ready.pop_front() {
            order.push(self.registry.resolve_owned(n).ok_or("missing identity")?);
            for child in &self.reverse[n.index()] {
                if let Some(d) = degree.get_mut(child) {
                    *d -= 1;
                    if *d == 0 { ready.push_back(*child); }
                }
            }
        }
        if order.len() != affected.len() { return Err("cycle"); }
        Ok(order)
    }

    /// Zero disables automatic recovery. Explicit rebuild remains available.
    pub fn set_rebuild_interval(&mut self, interval: usize) {
        self.rebuild_interval = interval;
        self.slow_insertions = 0;
    }

    /// Rebuild a valid global topological ranking without changing node IDs.
    pub fn rebuild_topological_order(&mut self) -> Result<(), &'static str> {
        let n = self.reverse.len();
        let mut degree = Vec::new();
        degree.try_reserve_exact(n).map_err(|_| "allocation")?;
        degree.resize(n, 0usize);
        for children in &self.reverse {
            for child in children {
                let d = degree.get_mut(child.index()).ok_or("missing node")?;
                *d = d.checked_add(1).ok_or("degree overflow")?;
            }
        }
        let mut ready = VecDeque::new();
        ready.try_reserve(n).map_err(|_| "allocation")?;
        for (i, &d) in degree.iter().enumerate() {
            if d == 0 { ready.push_back(i); }
        }
        let mut ranks = Vec::new();
        ranks.try_reserve_exact(n).map_err(|_| "allocation")?;
        ranks.resize(n, 0usize);
        let mut count = 0;
        while let Some(i) = ready.pop_front() {
            ranks[i] = count;
            count += 1;
            for child in &self.reverse[i] {
                let d = &mut degree[child.index()];
                *d -= 1;
                if *d == 0 { ready.push_back(child.index()); }
            }
        }
        if count != n { return Err("cycle"); }
        self.ranks = Some(ranks);
        self.slow_insertions = 0;
        Ok(())
    }

    // Shared mutation path. Callers must check endpoints, duplicates, capacity,
    // payload and cycle policy before insertion (batch validates before return).
    fn insert_checked_edge(&mut self, a: NodeId, b: NodeId) -> Result<(), &'static str> {
        self.reverse[a.index()].try_reserve(1).map_err(|_| "allocation")?;
        self.reverse[a.index()].insert(b);
        self.edges += 1;
        if a.index() >= b.index() { self.registration_order_valid = false; }
        Ok(())
    }

    pub fn connect(&mut self, prerequisite: &R::Key, dependent: &R::Key) -> Result<(), &'static str> {
        let a = self.registry.lookup(prerequisite).ok_or("unknown prerequisite")?;
        let b = self.registry.lookup(dependent).ok_or("unknown dependent")?;
        self.connect_resolved(a, b)
    }

    /// FN-UEGDI-047: reuse graph-local IDs resolved by the caller from this graph.
    /// Bounds are checked; callers must not mix IDs from different graphs.
    pub(super) fn connect_resolved(&mut self, a: NodeId, b: NodeId) -> Result<(), &'static str> {
        if a.index() >= self.reverse.len() { return Err("unknown prerequisite"); }
        if b.index() >= self.reverse.len() { return Err("unknown dependent"); }
        if self.reverse[a.index()].contains(&b) { return Ok(()); }
        if self.edges >= self.edge_limit { return Err("edge capacity"); }
        self.check_payload(std::mem::size_of::<NodeId>())?;
        if a == b { return Err("cycle"); }
        let forward = a.index() < b.index();
        let ranked_forward = self.ranks.as_ref().is_some_and(|r| r[a.index()] < r[b.index()]);
        if !(self.registration_order_valid && forward || ranked_forward)
            && !self.reverse[b.index()].is_empty() && self.reachable(b,a) {
            return Err("cycle");
        }
        self.insert_checked_edge(a, b)?;
        if !ranked_forward { self.ranks = None; }
        if !self.registration_order_valid && self.ranks.is_none() && self.rebuild_interval > 0 {
            self.slow_insertions = self.slow_insertions.saturating_add(1);
            if self.slow_insertions >= self.rebuild_interval {
                self.slow_insertions = 0;
                // Recovery is optional: an allocation failure cannot undo a committed edge.
                let _ = self.rebuild_topological_order();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_string_graph() {
        use super::super::graph::DependencyGraph;
        for seed in 1u64..=32 {
            let mut state = seed;
            let mut old = DependencyGraph::new(32,496);
            let mut new = NumericGraph::new(32,496,4096);
            let mut edges = Vec::new();
            for a in 0..32 {
                for b in a+1..32 {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                    if state >> 60 < 3 {
                        let (a,b) = (a.to_string(),b.to_string());
                        old.connect(&a,&b).unwrap();
                        new.register(&a).unwrap();
                        new.register(&b).unwrap();
                        new.connect(&a,&b).unwrap();
                        edges.push((a,b));
                    }
                }
            }
            for root in 0..32 {
                let root = root.to_string();
                let expected = old.affected(&root);
                assert_eq!(new.affected(&root), expected);
                let order = new.impact_order(&root).unwrap();
                assert_eq!(order.len(), expected.len());
                assert_eq!(order.iter().cloned().collect::<HashSet<_>>(), expected);
                let positions: HashMap<_,_> = order.iter().enumerate().map(|(i,n)| (n,i)).collect();
                for (a,b) in &edges {
                    if let (Some(x),Some(y)) = (positions.get(a),positions.get(b)) { assert!(x < y); }
                }
            }
        }
        let mut g = NumericGraph::new(1,0,10);
        g.register("isolated").unwrap();
        assert_eq!(g.impact_order("isolated").unwrap(), vec!["isolated".to_owned()]);
        assert!(g.affected("missing").is_empty());
    }

    #[test]
    fn converging_paths_cycle_rejection() {
        let mut g = NumericGraph::new(64, 1024, 4096);
        for n in 0..64 { g.register(&n.to_string()).unwrap(); }
        for layer in 0..7 {
            for a in layer*8..layer*8+8 {
                for b in (layer+1)*8..(layer+2)*8 {
                    g.connect(&a.to_string(), &b.to_string()).unwrap();
                }
            }
        }
        assert_eq!(g.edges,448);
        assert_eq!(g.connect("63","0"),Err("cycle"));
        assert_eq!(g.edges,448);
        assert_eq!(g.affected("0").len(),57);
    }

    #[test]
    fn memory_report_counts_unique_payload() {
        let mut g = NumericGraph::new(3, 2, 5);
        for n in ["a","bb","cc"] { g.register(n).unwrap(); }
        g.connect("a","bb").unwrap();
        g.connect("a","cc").unwrap();
        let report = g.memory_report().unwrap();
        assert_eq!(report.nodes,3);
        assert_eq!(report.edges,2);
        assert_eq!(report.identity_bytes,5);
        assert_eq!(report.edge_payload_bytes,8);
        assert!(report.adjacency_capacity >= 3);
        assert!(report.edge_capacity_slots >= 2);
        assert!(report.registry_vector_capacity >= 3);
        assert!(report.registry_map_capacity >= 3);
        g.connect("a","bb").unwrap();
        assert_eq!(g.memory_report().unwrap(),report);
    }

    #[test]
    fn combined_payload_budget_is_atomic() {
        let mut g = NumericGraph::with_payload_budget(5, 5, 100, 7);
        g.register("a").unwrap();
        g.register("bb").unwrap();
        g.connect("a","bb").unwrap();
        let before = g.memory_report().unwrap();
        assert_eq!(g.register("c"), Err("payload budget"));
        assert_eq!(g.connect("bb","a"), Err("payload budget"));
        g.connect("a","bb").unwrap();
        g.register("a").unwrap();
        assert_eq!(g.memory_report().unwrap(), before);
        assert!(g.affected("c").is_empty());
    }

    #[test]
    fn arbitrary_insertions_match_independent_closure() {
        const N: usize = 24;
        for interval in [0, 1, 8, 64] {
            for seed in 1u64..=16 {
                let mut g = NumericGraph::new(N, N*N, 4096);
                g.set_rebuild_interval(interval);
                let names: Vec<_> = (0..N).map(|i| i.to_string()).collect();
                for name in &names { g.register(name).unwrap(); }
                let mut direct = [[false; N]; N];
                let mut closure = [[false; N]; N];
                let mut state = seed;
                for step in 0..512 {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let a = ((state >> 32) as usize) % N;
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let b = ((state >> 32) as usize) % N;
                    let allowed = a != b && !closure[b][a];
                    let result = g.connect(&names[a], &names[b]);
                    assert_eq!(result.is_ok(), allowed, "seed={seed} interval={interval} step={step}");
                    if allowed && !direct[a][b] {
                        direct[a][b] = true;
                        closure = direct;
                        for k in 0..N {
                            for i in 0..N {
                                for j in 0..N {
                                    closure[i][j] |= closure[i][k] && closure[k][j];
                                }
                            }
                        }
                    }
                    assert_eq!(g.edges, direct.iter().flatten().filter(|&&v| v).count());
                    if let Some(ranks) = &g.ranks {
                        for i in 0..N {
                            for j in 0..N {
                                if direct[i][j] { assert!(ranks[i] < ranks[j]); }
                            }
                        }
                    }
                    if step % 64 == 0 {
                        for i in 0..N {
                            let expected: HashSet<String> = (0..N)
                                .filter(|&j| i == j || closure[i][j])
                                .map(|j| names[j].clone()).collect();
                            assert_eq!(g.affected(&names[i]), expected);
                            let order = g.impact_order(&names[i]).unwrap();
                            assert_eq!(order.len(), expected.len());
                            assert_eq!(order.iter().cloned().collect::<HashSet<_>>(), expected);
                            let positions: HashMap<_,_> = order.iter().enumerate()
                                .map(|(p,name)| (name,p)).collect();
                            for a in 0..N {
                                for b in 0..N {
                                    if direct[a][b] {
                                        if let (Some(x),Some(y)) = (positions.get(&names[a]),positions.get(&names[b])) {
                                            assert!(x < y);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn validation_fixture() -> NumericGraph {
        NumericGraph::from_batch(4, 4, 100, 100,
            ["a","b","c"], [("a","b"),("b","c")]).unwrap()
    }

    #[test]
    fn rejects_corrupt_graph_accounting() {
        let mut g = validation_fixture();
        g.reverse.pop();
        assert_eq!(g.validate(), Err("adjacency cardinality"));
        let mut g = validation_fixture();
        g.edges += 1;
        assert_eq!(g.validate(), Err("edge accounting"));
        let mut g = validation_fixture();
        g.edge_limit = 1;
        assert_eq!(g.validate(), Err("edge capacity"));
        let mut g = validation_fixture();
        g.payload_budget = 1;
        assert_eq!(g.validate(), Err("payload budget"));
    }

    #[test]
    fn rejects_corrupt_graph_endpoints_and_cycles() {
        let mut g = validation_fixture();
        let mut other = IdentityRegistry::new(4, 100);
        for name in ["a","b","c"] { other.intern(name).unwrap(); }
        let missing = other.intern("d").unwrap();
        g.reverse[0].insert(missing);
        g.edges += 1;
        assert_eq!(g.validate(), Err("missing node"));
        let mut g = validation_fixture();
        g.reverse[0].insert(g.registry.lookup("a").unwrap());
        g.edges += 1;
        assert_eq!(g.validate(), Err("cycle"));
        let mut g = validation_fixture();
        g.reverse[2].insert(g.registry.lookup("a").unwrap());
        g.edges += 1;
        assert_eq!(g.validate(), Err("registration order"));
        g.registration_order_valid = false;
        assert_eq!(g.validate(), Err("rank order"));
        g.ranks = None;
        assert_eq!(g.validate(), Err("cycle"));
    }

    #[test]
    fn rejects_corrupt_rank_certificates() {
        let mut g = validation_fixture();
        g.ranks = Some(vec![0,1]);
        assert_eq!(g.validate(), Err("rank cardinality"));
        g.ranks = Some(vec![0,1,3]);
        assert_eq!(g.validate(), Err("rank range"));
        g.ranks = Some(vec![0,1,1]);
        assert_eq!(g.validate(), Err("duplicate rank"));
        g.ranks = Some(vec![2,1,0]);
        assert_eq!(g.validate(), Err("rank order"));
        g.ranks = Some(vec![0,1,2]);
        assert_eq!(g.validate(), Ok(()));
    }

    #[test]
    fn validates_all_graph_order_modes() {
        let mut g = NumericGraph::new(4, 4, 100);
        assert_eq!(g.validate(), Ok(()));
        for name in ["a","b","c","d"] { g.register(name).unwrap(); }
        g.connect("a","b").unwrap();
        assert_eq!(g.validate(), Ok(()));
        g.connect("c","a").unwrap();
        assert_eq!(g.validate(), Ok(()));
        g.rebuild_topological_order().unwrap();
        assert_eq!(g.validate(), Ok(()));
        let batch = NumericGraph::from_batch(4,4,100,100,
            ["d","c","b","a"], [("a","b"),("b","c")]).unwrap();
        assert_eq!(batch.validate(), Ok(()));
    }

    #[test]
    fn batch_construction_validates_before_publication() {
        let names = ["c","b","a","isolated"];
        let relations = [("a","b"),("b","c"),("a","b")];
        let mut g = NumericGraph::from_batch(4,3,100,100,names,relations).unwrap();
        assert_eq!(g.edges,2);
        assert_eq!(g.impact_order("a").unwrap(),vec!["a","b","c"]);
        assert_eq!(g.affected("isolated").len(),1);
        assert!(g.ranks.is_some());
        assert_eq!(g.connect("c","a"),Err("cycle"));
        assert_eq!(NumericGraph::from_batch(4,3,100,100,names,
            [("a","b"),("b","c"),("c","a")]).err(),Some("cycle"));
        assert_eq!(NumericGraph::from_batch(4,3,100,100,names,
            [("a","missing")]).err(),Some("unknown dependent"));
        assert_eq!(NumericGraph::from_batch(4,1,100,100,names,relations).err(),Some("edge capacity"));
        assert_eq!(NumericGraph::from_batch(4,3,100,11,names,relations).err(),Some("payload budget"));
    }

    #[test]
    fn automatic_recovery_is_batched() {
        let mut g = NumericGraph::new(4,8,100);
        g.set_rebuild_interval(2);
        for n in ["a","b","c","d"] { g.register(n).unwrap(); }
        g.connect("c","a").unwrap();
        assert!(g.ranks.is_none());
        g.connect("c","a").unwrap();
        assert!(g.ranks.is_none());
        g.connect("a","b").unwrap();
        assert!(g.ranks.is_some());
        assert!(g.memory_report().unwrap().rank_capacity_bytes >= 4*std::mem::size_of::<usize>());
        assert_eq!(g.connect("b","c"),Err("cycle"));
        assert!(g.ranks.is_some());
        g.connect("b","d").unwrap();
        assert_eq!(g.affected("c").len(),4);
    }

    #[test]
    fn rebuilt_order_preserves_cycle_safety() {
        let mut g = NumericGraph::new(5,10,100);
        for n in ["a","b","c","d"] { g.register(n).unwrap(); }
        g.connect("c","a").unwrap();
        g.connect("a","b").unwrap();
        g.rebuild_topological_order().unwrap();
        assert!(g.ranks.is_some());
        g.register("e").unwrap();
        g.connect("b","e").unwrap();
        assert!(g.ranks.is_some());
        assert_eq!(g.connect("e","c"),Err("cycle"));
        assert!(g.ranks.is_some());
        let ranks = g.ranks.as_ref().unwrap();
        for (a,children) in g.reverse.iter().enumerate() {
            for b in children { assert!(ranks[a] < ranks[b.index()]); }
        }
        assert_eq!(g.affected("c").len(),4);
    }

    #[test]
    fn registration_order_fast_path_and_fallback() {
        let mut g = NumericGraph::new(10000, 10000, 100000);
        for n in 0..10000 { g.register(&n.to_string()).unwrap(); }
        for n in (1..10000).rev() {
            g.connect(&(n-1).to_string(), &n.to_string()).unwrap();
        }
        assert!(g.registration_order_valid);
        assert_eq!(g.connect("9999","0"),Err("cycle"));
        assert!(g.registration_order_valid);
        let mut h = NumericGraph::new(3,3,10);
        for n in ["a","b","c"] { h.register(n).unwrap(); }
        h.connect("c","a").unwrap();
        assert!(!h.registration_order_valid);
        h.connect("a","b").unwrap();
        assert_eq!(h.connect("b","c"),Err("cycle"));
        assert_eq!(h.edges,2);
    }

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

#[cfg(test)]
mod dense_access_tests {
    use super::*;

    #[test]
    fn dense_access_preserves_registration_and_failure_boundaries() {
        let mut graph = NumericGraph::with_payload_budget(2, 1, 2, 6);
        assert_eq!(graph.node_count(), 0);
        assert_eq!(graph.dense_id("a"), None);
        graph.register("a").unwrap();
        graph.register("a").unwrap();
        graph.register("b").unwrap();
        assert_eq!(graph.dense_id("a").unwrap().index(), 0);
        assert_eq!(graph.dense_id("b").unwrap().index(), 1);
        assert!(graph.register("c").is_err());
        assert_eq!(graph.dense_id("c"), None);
        assert_eq!(graph.node_count(), 2);
        graph.connect("b", "a").unwrap();
        graph.rebuild_topological_order().unwrap();
        assert_eq!(graph.dense_id("a").unwrap().index(), 0);
        assert_eq!(graph.dense_id("b").unwrap().index(), 1);
        graph.validate().unwrap();
    }
}

#[cfg(test)]
mod resolved_access_tests {
    use super::*;

    #[test]
    fn resolved_connection_checks_bounds_and_preserves_cycle_policy() {
        let mut graph = NumericGraph::with_payload_budget(3, 3, 3, 15);
        for key in ["a", "b", "c"] { graph.register(key).unwrap(); }
        let a = graph.dense_id("a").unwrap();
        let b = graph.dense_id("b").unwrap();
        let c = graph.dense_id("c").unwrap();
        let missing = NodeId::from_index(3).unwrap();
        assert_eq!(graph.connect_resolved(missing, b), Err("unknown prerequisite"));
        assert_eq!(graph.connect_resolved(a, missing), Err("unknown dependent"));
        assert_eq!(graph.connect_resolved(a, a), Err("cycle"));
        graph.connect_resolved(a, b).unwrap();
        graph.connect("b", "c").unwrap();
        graph.connect_resolved(a, b).unwrap();
        assert_eq!(graph.connect_resolved(c, a), Err("cycle"));
        assert_eq!(graph.memory_report().unwrap().edges, 2);
        graph.validate().unwrap();
    }
}
