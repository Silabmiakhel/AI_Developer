//! FN-UEGDI-035: typed dependency admission over the shared DAG engine.
use super::dense_kind_store::DenseKindStore;
use super::{compatibility, edge::GraphEdge,
    node_id::PersistentNodeId, node_kind::NodeKind};
use super::super::{numeric_graph::SharedGraph, native_registry::NativeRegistry, interning::NodeId};
type NativeGraph = SharedGraph<NativeRegistry>;

pub struct DependencyGate {
    graph: NativeGraph,
    kinds: DenseKindStore,
}

impl DependencyGate {
    pub fn new(nodes: usize, edges: usize, identity_bytes: usize, payload_bytes: usize) -> Self {
        Self {
            graph: NativeGraph::with_payload_budget(nodes, edges, identity_bytes, payload_bytes),
            kinds: DenseKindStore::default(),
        }
    }

    /// FN-UEGDI-036: construct a private validated dependency snapshot.
    /// Input slices are caller-owned; semantic edges are checked but not retained.
    pub fn from_batch(
        nodes: usize, edges: usize, identity_bytes: usize, payload_bytes: usize,
        records: &[(PersistentNodeId, NodeKind)], relations: &[GraphEdge],
    ) -> Result<Self, &'static str> {
        let mut gate = Self::new(nodes, edges, identity_bytes, payload_bytes);
        for &(id, kind) in records { gate.register(id, kind)?; }
        for &edge in relations {
            let (a, b) = gate.check_endpoints(edge)?;
            if edge.kind().is_computational() {
                gate.graph.insert_batch_resolved(a, b)?;
            }
        }
        gate.graph.rebuild_topological_order()?;
        gate.validate()?;
        Ok(gate)
    }

    // FN-UEGDI-045: reserve metadata before graph mutation.
    pub fn register(&mut self, id: PersistentNodeId, kind: NodeKind) -> Result<(), &'static str> {
        let count = self.graph.node_count();
        let kinds = &mut self.kinds;
        let inserted = self.graph.register_with(id.as_nonzero(), |existing| {
            if let Some(slot) = existing {
                let current = kinds.get(slot).ok_or("node kind cardinality")?;
                return if current == kind { Ok(()) } else { Err("node kind conflict") };
            }
            if count != kinds.len() { return Err("node kind cardinality"); }
            kinds.reserve_next()
        })?;
        if inserted { kinds.push_reserved(kind); }
        Ok(())
    }

    fn kind_of(&self, id: PersistentNodeId) -> Option<NodeKind> {
        self.graph.dense_id(id.as_nonzero()).and_then(|slot| self.kinds.get(slot))
    }

    /// FN-UEGDI-048: resolve each endpoint once and validate its typed slot.
    fn check_endpoints(&self, edge: GraphEdge) -> Result<(NodeId, NodeId), &'static str> {
        let a = self.graph.dense_id(edge.source().as_nonzero()).ok_or("unknown source")?;
        let source = self.kinds.get(a).ok_or("node kind cardinality")?;
        let b = self.graph.dense_id(edge.target().as_nonzero()).ok_or("unknown target")?;
        let target = self.kinds.get(b).ok_or("node kind cardinality")?;
        if !compatibility::allows(source, target, edge.kind()) {
            return Err("incompatible endpoints");
        }
        Ok((a, b))
    }

    /// Returns true for admitted computational dependencies (including duplicates).
    /// False means a compatible semantic edge was excluded, not persisted.
    pub fn admit(&mut self, edge: GraphEdge) -> Result<bool, &'static str> {
        let (a, b) = self.check_endpoints(edge)?;
        if !edge.kind().is_computational() { return Ok(false); }
        self.graph.connect_resolved(a, b)?;
        Ok(true)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        self.graph.validate()?;
        if self.graph.node_count() != self.kinds.len() {
            return Err("node kind cardinality");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::relation_kind::RelationKind;
    fn id(n: u64) -> PersistentNodeId { PersistentNodeId::new(n).unwrap() }
    fn edge(a: u64, b: u64, kind: RelationKind) -> GraphEdge {
        GraphEdge::new(id(a), id(b), kind).unwrap()
    }

    // BENCH-UEGDI-026: baseline, excluded from normal regression.
    #[test]
    #[ignore]
    fn benchmark_dependency_gate() {
        use std::time::Instant;
        println!("nodes,mode,ready_median_us,revalidate_median_us,identity_bytes,edge_payload_bytes,kind_capacity");
        for n in [1000usize, 10000, 100000] {
            let records: Vec<_> = (1..=n as u64).map(|i| (id(i), NodeKind::Skill)).collect();
            let relations: Vec<_> = (1..n as u64).rev()
                .map(|i| edge(i,i+1,RelationKind::Requires)).collect();
            let mut builds = [Vec::new(), Vec::new()];
            let mut validations = [Vec::new(), Vec::new()];
            let mut metrics = [(0,0,0); 2];
            for round in 0..6 {
                for offset in 0..2 {
                    let mode = (round + offset) % 2;
                    let start = Instant::now();
                    let gate = if mode == 0 {
                        let mut gate = DependencyGate::new(n,n-1,n*20,n*24);
                        for &(id,kind) in &records { gate.register(id,kind).unwrap(); }
                        for &e in &relations { assert!(gate.admit(e).unwrap()); }
                        gate
                    } else {
                        DependencyGate::from_batch(n,n-1,n*20,n*24,&records,&relations).unwrap()
                    };
                    if mode == 0 { gate.validate().unwrap(); }
                    let build = start.elapsed().as_micros();
                    let start = Instant::now();
                    gate.validate().unwrap();
                    let validation = start.elapsed().as_micros();
                    let report = gate.graph.memory_report().unwrap();
                    assert_eq!(report.nodes,n);
                    assert_eq!(report.edges,n-1);
                    metrics[mode] = (report.identity_bytes,report.edge_payload_bytes,gate.kinds.capacity());
                    if round > 0 { builds[mode].push(build); validations[mode].push(validation); }
                }
            }
            for mode in 0..2 {
                builds[mode].sort_unstable();
                validations[mode].sort_unstable();
                let (identity,edge,capacity) = metrics[mode];
                println!("{},{},{},{},{},{},{}",n,["incremental","bulk"][mode],
                    builds[mode][2],validations[mode][2],identity,edge,capacity);
            }
        }
    }

    #[test]
    fn dense_gate_registration_is_atomic() {
        let mut gate = DependencyGate::new(3, 1, 16, 20);
        gate.register(id(u64::MAX), NodeKind::Book).unwrap();
        gate.register(id(1), NodeKind::Chunk).unwrap();
        gate.register(id(1), NodeKind::Chunk).unwrap();
        assert_eq!(gate.register(id(1), NodeKind::Skill), Err("node kind conflict"));
        assert!(gate.register(id(2), NodeKind::Skill).is_err());
        assert_eq!(gate.kind_of(id(2)), None);
        assert_eq!(gate.kinds.len(), 2);
        assert_eq!(gate.kind_of(id(u64::MAX)), Some(NodeKind::Book));
        gate.validate().unwrap();
        let records = [(id(u64::MAX), NodeKind::Book), (id(1), NodeKind::Chunk),
            (id(1), NodeKind::Chunk)];
        let bulk = DependencyGate::from_batch(3,1,16,20,&records,
            &[edge(u64::MAX,1,RelationKind::DerivedFrom)]).unwrap();
        assert_eq!(bulk.kind_of(id(1)), Some(NodeKind::Chunk));
        assert_eq!(bulk.kind_of(id(u64::MAX)), Some(NodeKind::Book));
        assert_eq!(bulk.kinds.len(), 2);
        bulk.validate().unwrap();
    }

    #[test]
    fn batch_validation_and_cycle_rejection() {
        let records = [(id(1), NodeKind::Skill), (id(2), NodeKind::Skill),
            (id(3), NodeKind::Skill)];
        let a = edge(1,2,RelationKind::Requires);
        let b = edge(2,3,RelationKind::Requires);
        let semantic = edge(3,1,RelationKind::RelatedTo);
        let gate = DependencyGate::from_batch(3, 3, 60, 100, &records,
            &[a,b,a,semantic]).unwrap();
        assert_eq!(gate.graph.memory_report().unwrap().edges, 2);
        gate.validate().unwrap();
        assert!(matches!(DependencyGate::from_batch(3,3,60,100,&records,
            &[a,b,edge(3,1,RelationKind::Requires)]), Err("cycle")));
        assert!(matches!(DependencyGate::from_batch(3,3,60,100,&records,
            &[edge(1,4,RelationKind::RelatedTo)]), Err("unknown target")));
        assert!(DependencyGate::from_batch(2,3,60,100,&records,&[]).is_err());
        assert!(DependencyGate::from_batch(3,1,60,100,&records,&[a,b]).is_err());
        assert!(DependencyGate::from_batch(3,3,60,1,&records,&[a]).is_err());
    }

    #[test]
    fn cycle_rejection_and_semantic_isolation() {
        let mut gate = DependencyGate::new(3, 2, 60, 100);
        for n in 1..=3 { gate.register(id(n), NodeKind::Skill).unwrap(); }
        assert_eq!(gate.admit(edge(1,2,RelationKind::Requires)), Ok(true));
        assert_eq!(gate.admit(edge(2,3,RelationKind::RelatedTo)), Ok(false));
        assert_eq!(gate.admit(edge(2,3,RelationKind::Requires)), Ok(true));
        assert!(gate.admit(edge(3,1,RelationKind::Requires)).is_err());
        assert_eq!(gate.graph.memory_report().unwrap().edges, 2);
        gate.validate().unwrap();
        // Spare capacity ensures rejection is specifically due to a cycle.
        let mut gate = DependencyGate::new(3, 3, 60, 100);
        for n in 1..=3 { gate.register(id(n), NodeKind::Skill).unwrap(); }
        gate.admit(edge(1,2,RelationKind::Requires)).unwrap();
        gate.admit(edge(2,3,RelationKind::Requires)).unwrap();
        assert_eq!(gate.admit(edge(3,1,RelationKind::Requires)), Err("cycle"));
        gate.validate().unwrap();
    }

    #[test]
    fn native_gate_full_width_and_budget() {
        let records = [(id(1), NodeKind::Skill), (id(u64::MAX), NodeKind::Skill)];
        let relation = edge(1,u64::MAX,RelationKind::Requires);
        let mut incremental = DependencyGate::new(2,1,16,20);
        for (id,kind) in records { incremental.register(id,kind).unwrap(); }
        incremental.admit(relation).unwrap();
        let bulk = DependencyGate::from_batch(2,1,16,20,&records,&[relation]).unwrap();
        for gate in [&incremental,&bulk] {
            gate.validate().unwrap();
            assert_eq!(gate.graph.memory_report().unwrap().identity_bytes,16);
            assert_eq!(gate.graph.impact_order(id(1).as_nonzero()).unwrap(),
                vec![*id(1).as_nonzero(),*id(u64::MAX).as_nonzero()]);
        }
        assert!(DependencyGate::from_batch(2,1,15,20,&records,&[relation]).is_err());
        assert!(DependencyGate::from_batch(2,1,16,19,&records,&[relation]).is_err());
    }

    #[test]
    fn rejects_missing_and_conflicting_types() {
        let mut gate = DependencyGate::new(2, 2, 60, 100);
        gate.register(id(1), NodeKind::Book).unwrap();
        assert_eq!(gate.register(id(1), NodeKind::Skill), Err("node kind conflict"));
        assert_eq!(gate.admit(edge(1,2,RelationKind::DerivedFrom)), Err("unknown target"));
        gate.register(id(2), NodeKind::Chunk).unwrap();
        assert_eq!(gate.admit(edge(2,1,RelationKind::DerivedFrom)), Err("incompatible endpoints"));
        assert_eq!(gate.admit(edge(1,2,RelationKind::DerivedFrom)), Ok(true));
        gate.validate().unwrap();
    }
}

#[cfg(test)]
mod dense_regression {
    use super::*;
    use super::super::relation_kind::RelationKind;

    // TEST-UEGDI-032: heterogeneous types, shuffled durable keys, both build paths.
    #[test]
    fn mixed_kind_paths_preserve_identity_and_dependencies() {
        let kinds = [NodeKind::Book, NodeKind::Chunk, NodeKind::Evidence,
            NodeKind::Claim, NodeKind::Experience, NodeKind::Skill, NodeKind::Capability];
        let keys = [u64::MAX, 1, 900, 2, 77, 3, 42];
        let records: Vec<_> = keys.into_iter().zip(kinds).map(|(key, kind)|
            (PersistentNodeId::new(key).unwrap(), kind)).collect();
        let mut relations = Vec::new();
        for i in 0..5 {
            relations.push(GraphEdge::new(records[i].0, records[i+1].0,
                RelationKind::DerivedFrom).unwrap());
        }
        relations.push(GraphEdge::new(records[6].0, records[5].0, RelationKind::Requires).unwrap());
        relations.push(GraphEdge::new(records[5].0, records[0].0, RelationKind::RelatedTo).unwrap());
        relations.push(relations[0]);
        let mut incremental = DependencyGate::new(7, 6, 56, 80);
        for &(id, kind) in records.iter().rev() { incremental.register(id, kind).unwrap(); }
        for &edge in &relations { incremental.admit(edge).unwrap(); }
        let bulk = DependencyGate::from_batch(7, 6, 56, 80, &records, &relations).unwrap();
        for gate in [&incremental, &bulk] {
            gate.validate().unwrap();
            assert_eq!(gate.graph.memory_report().unwrap().edges, 6);
            for &(id, kind) in &records { assert_eq!(gate.kind_of(id), Some(kind)); }
        }
        for &(id, _) in &records {
            assert_eq!(incremental.graph.affected(id.as_nonzero()), bulk.graph.affected(id.as_nonzero()));
        }
        assert_eq!(bulk.graph.affected(records[0].0.as_nonzero()).len(), 6);
        assert_eq!(bulk.graph.affected(records[6].0.as_nonzero()).len(), 2);
    }

    #[test]
    fn rejected_registration_does_not_shift_next_dense_slot() {
        let a = PersistentNodeId::new(1).unwrap();
        let b = PersistentNodeId::new(u64::MAX).unwrap();
        let mut gate = DependencyGate::new(2, 0, 16, 16);
        gate.register(a, NodeKind::Book).unwrap();
        assert_eq!(gate.register(a, NodeKind::Claim), Err("node kind conflict"));
        gate.register(b, NodeKind::Capability).unwrap();
        assert_eq!(gate.graph.dense_id(b.as_nonzero()).unwrap().index(), 1);
        assert_eq!(gate.kind_of(b), Some(NodeKind::Capability));
        gate.validate().unwrap();
    }
}

#[cfg(test)]
mod resolved_regression {
    use super::*;
    use super::super::relation_kind::RelationKind;

    // TEST-UEGDI-033: compare both typed paths against independent reachability.
    #[test]
    fn resolved_paths_match_independent_closure() {
        const N: usize = 16;
        let records: Vec<_> = (0..N).map(|i|
            (PersistentNodeId::new(u64::MAX-i as u64).unwrap(), NodeKind::Skill)).collect();
        for seed in 1..=8u64 {
            let mut state = seed;
            let mut closure = [[false; N]; N];
            let mut direct = [[false; N]; N];
            let mut accepted = Vec::new();
            let mut gate = DependencyGate::new(N,N*N,N*8,N*8+N*N*4);
            for &(id,kind) in records.iter().rev() { gate.register(id,kind).unwrap(); }
            for _ in 0..256 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let a = ((state >> 32) as usize)%N;
                let b = ((state >> 48) as usize)%N;
                if a==b { continue; }
                let edge = GraphEdge::new(records[a].0,records[b].0,RelationKind::Requires).unwrap();
                if closure[b][a] {
                    assert_eq!(gate.admit(edge),Err("cycle"));
                } else {
                    assert_eq!(gate.admit(edge),Ok(true));
                    accepted.push(edge);
                    direct[a][b]=true;
                    closure=direct;
                    for k in 0..N { for i in 0..N { for j in 0..N {
                        closure[i][j] = closure[i][j] || (closure[i][k] && closure[k][j]);
                    }}}
                }
            }
            let bulk = DependencyGate::from_batch(N,N*N,N*8,N*8+N*N*4,&records,&accepted).unwrap();
            for g in [&gate,&bulk] {
                g.validate().unwrap();
                assert_eq!(g.graph.memory_report().unwrap().edges,
                    direct.iter().flatten().filter(|&&v| v).count());
                for i in 0..N {
                    let affected = g.graph.affected(records[i].0.as_nonzero());
                    assert_eq!(affected.len(),1+closure[i].iter().filter(|&&v| v).count());
                    for j in 0..N {
                        assert_eq!(affected.contains(records[j].0.as_nonzero()),i==j || closure[i][j]);
                    }
                }
            }
        }
    }

    #[test]
    fn failed_registration_preserves_slot_and_duplicate_at_capacity() {
        let mut gate = DependencyGate::new(2,0,16,16);
        let a = PersistentNodeId::new(1).unwrap();
        let b = PersistentNodeId::new(2).unwrap();
        let c = PersistentNodeId::new(3).unwrap();
        gate.register(a,NodeKind::Skill).unwrap();
        gate.register(b,NodeKind::Skill).unwrap();
        assert!(gate.register(c,NodeKind::Skill).is_err());
        assert_eq!(gate.register(b,NodeKind::Skill),Ok(()));
        assert_eq!(gate.register(b,NodeKind::Book),Err("node kind conflict"));
        assert_eq!(gate.kind_of(c),None);
        assert_eq!(gate.kinds.len(),2);
        gate.validate().unwrap();
    }
}

#[cfg(test)]
mod resolved_benchmark {
    use super::*;
    use super::super::relation_kind::RelationKind;
    use std::time::Instant;

    // BENCH-UEGDI-034: isolate edge path changes; identical current registration.
    #[test]
    #[ignore]
    fn benchmark_resolved_dependency_paths() {
        println!("nodes,shape,path,mode,p50_us,p95_us");
        for n in [1000usize,10000,100000] {
            let records: Vec<_> = (0..n).map(|i|
                (PersistentNodeId::new(u64::MAX-i as u64).unwrap(),NodeKind::Skill)).collect();
            for shape in ["chain","tree","layered"] {
                let mut relations = Vec::new();
                for i in 1..n {
                    let mut add = |a:usize| relations.push(GraphEdge::new(
                        records[a].0,records[i].0,RelationKind::Requires).unwrap());
                    match shape {
                        "chain" => add(i-1),
                        "tree" => add((i-1)/2),
                        _ => for d in 1..=4 { if i>=d { add(i-d); } },
                    }
                }
                let e = relations.len();
                for bulk in [false,true] {
                    let mut samples = [Vec::new(),Vec::new()];
                    for round in 0..24 {
                        for offset in 0..2 {
                            let mode=(round+offset)%2;
                            let start=Instant::now();
                            let gate = if bulk && mode==1 {
                                DependencyGate::from_batch(n,e,n*8,n*8+e*4,&records,&relations).unwrap()
                            } else {
                                let mut g=DependencyGate::new(n,e,n*8,n*8+e*4);
                                for &(id,kind) in &records { g.register(id,kind).unwrap(); }
                                if bulk {
                                    for &edge in &relations { g.check_endpoints(edge).unwrap(); }
                                    g.graph.finish_batch(relations.iter().map(|edge| (edge.source(),edge.target())),
                                        PersistentNodeId::as_nonzero,PersistentNodeId::as_nonzero).unwrap();
                                } else {
                                    for &edge in &relations {
                                        if mode==0 {
                                            g.check_endpoints(edge).unwrap();
                                            g.graph.connect(edge.source().as_nonzero(),edge.target().as_nonzero()).unwrap();
                                        } else { g.admit(edge).unwrap(); }
                                    }
                                }
                                g.validate().unwrap();
                                g
                            };
                            let elapsed=start.elapsed().as_micros();
                            let report=gate.graph.memory_report().unwrap();
                            assert_eq!((report.nodes,report.edges),(n,e));
                            assert_eq!(gate.graph.affected(records[0].0.as_nonzero()).len(),n);
                            std::hint::black_box(&gate);
                            if round>=3 { samples[mode].push(elapsed); }
                        }
                    }
                    for mode in 0..2 {
                        samples[mode].sort_unstable();
                        println!("{},{},{},{},{},{}",n,shape,if bulk {"bulk"} else {"incremental"},
                            ["repeated","resolved"][mode],samples[mode][10],samples[mode][19]);
                    }
                }
            }
        }
    }
}
