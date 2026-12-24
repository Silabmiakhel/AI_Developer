//! FN-UEGDI-040: native numeric identity registry.
use std::{collections::HashMap, num::NonZeroU64};
use super::{interning::NodeId, registry_contract::RegistryContract};

pub(super) struct NativeRegistry {
    by_key: HashMap<NonZeroU64, NodeId>,
    keys: Vec<NonZeroU64>,
    limit: usize,
    budget: usize,
}

impl RegistryContract for NativeRegistry {
    type Key = NonZeroU64;
    type OwnedKey = NonZeroU64;

    fn new(limit: usize, budget: usize) -> Self {
        Self { by_key: HashMap::new(), keys: Vec::new(), limit, budget }
    }
    fn lookup(&self, key: &Self::Key) -> Option<NodeId> {
        self.by_key.get(key).copied()
    }
    fn resolve_owned(&self, id: NodeId) -> Option<Self::OwnedKey> {
        self.keys.get(id.index()).copied()
    }
    fn key_bytes(_: &Self::Key) -> Result<usize, &'static str> {
        Ok(std::mem::size_of::<NonZeroU64>())
    }
    fn intern(&mut self, key: &Self::Key) -> Result<NodeId, &'static str> {
        if let Some(id) = self.lookup(key) { return Ok(id); }
        if self.keys.len() >= self.limit { return Err("node capacity"); }
        let id = NodeId::from_index(self.keys.len())?;
        let bytes = self.keys.len().checked_add(1)
            .and_then(|n| n.checked_mul(std::mem::size_of::<NonZeroU64>()))
            .ok_or("byte overflow")?;
        if bytes > self.budget { return Err("identity budget"); }
        self.keys.try_reserve(1).map_err(|_| "allocation")?;
        self.by_key.try_reserve(1).map_err(|_| "allocation")?;
        self.keys.push(*key);
        self.by_key.insert(*key, id);
        Ok(id)
    }
    fn memory_counts(&self) -> (usize, usize, usize) {
        (self.keys.len() * std::mem::size_of::<NonZeroU64>(), self.keys.capacity(), self.by_key.capacity())
    }
    fn validate(&self) -> Result<usize, &'static str> {
        if self.keys.len() > self.limit { return Err("node capacity"); }
        if self.keys.len() != self.by_key.len() { return Err("registry cardinality"); }
        if self.memory_counts().0 > self.budget { return Err("identity budget"); }
        for (i, key) in self.keys.iter().enumerate() {
            if self.lookup(key) != Some(NodeId::from_index(i)?) { return Err("registry mapping"); }
        }
        Ok(self.keys.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(n: u64) -> NonZeroU64 { NonZeroU64::new(n).unwrap() }

    #[test]
    fn native_roundtrip_and_atomic_limits() {
        let mut r = NativeRegistry::new(3, 16);
        let a = r.intern(&key(1)).unwrap();
        let b = r.intern(&key(u64::MAX)).unwrap();
        assert_ne!(a, b);
        assert_eq!(r.intern(&key(1)), Ok(a));
        assert_eq!(r.resolve_owned(b), Some(key(u64::MAX)));
        assert_eq!(r.intern(&key(2)), Err("identity budget"));
        assert_eq!(r.lookup(&key(2)), None);
        assert_eq!(r.memory_counts().0, 16);
        assert_eq!(r.validate(), Ok(2));
        r.limit = 2;
        assert_eq!(r.intern(&key(2)), Err("node capacity"));
        assert_eq!(r.resolve_owned(NodeId::from_index(2).unwrap()), None);
        assert_eq!(r.validate(), Ok(2));
    }

    #[test]
    fn native_detects_corrupt_mapping() {
        let mut r = NativeRegistry::new(2, 16);
        let a = r.intern(&key(1)).unwrap();
        r.intern(&key(2)).unwrap();
        r.by_key.insert(key(2), a);
        assert_eq!(r.validate(), Err("registry mapping"));
        r.by_key.remove(&key(2));
        assert_eq!(r.validate(), Err("registry cardinality"));
    }

    #[test]
    fn checked_index_boundaries() {
        assert_eq!(NodeId::from_index(0).unwrap().index(), 0);
        assert_eq!(NodeId::from_index(u32::MAX as usize).unwrap().index(), u32::MAX as usize);
        if let Some(overflow) = (u32::MAX as usize).checked_add(1) {
            assert_eq!(NodeId::from_index(overflow), Err("id capacity"));
        }
    }
}

// TEST-UEGDI-027: exercise the actual shared engine with native identities.
#[cfg(test)]
mod graph_tests {
    use super::*;
    use super::super::numeric_graph::SharedGraph;
    type Graph = SharedGraph<NativeRegistry>;

    #[test]
    fn native_batch_and_incremental_agree() {
        let keys = [1, 1 + u32::MAX as u64, u64::MAX].map(|n| NonZeroU64::new(n).unwrap());
        let [a,b,c] = keys;
        let edges = [(b,c),(a,b),(a,b)];
        let mut batch = Graph::build_batch(3,2,24,32,keys,edges,|k| k,|k| k,|k| k).unwrap();
        let mut incremental = Graph::with_payload_budget(3,2,24,32);
        for k in keys { incremental.register(&k).unwrap(); }
        for (x,y) in edges { incremental.connect(&x,&y).unwrap(); }
        for g in [&mut batch,&mut incremental] {
            g.validate().unwrap();
            assert_eq!(g.impact_order(&a).unwrap(), vec![a,b,c]);
            assert_eq!(g.affected(&a), keys.into_iter().collect());
            let report = g.memory_report().unwrap();
            assert_eq!((report.nodes,report.edges,report.identity_bytes,report.edge_payload_bytes),(3,2,24,8));
        }
    }

    #[test]
    fn native_batch_rejects_invalid_graphs() {
        let a = NonZeroU64::new(1).unwrap();
        let b = NonZeroU64::new(u64::MAX).unwrap();
        let c = NonZeroU64::new(2).unwrap();
        let build = |edges: [(NonZeroU64,NonZeroU64);2], budget| {
            Graph::build_batch(2,2,16,budget,[a,b],edges,|k| k,|k| k,|k| k)
        };
        assert_eq!(build([(a,b),(b,a)],24).err(),Some("cycle"));
        assert_eq!(build([(a,b),(b,c)],24).err(),Some("unknown dependent"));
        assert_eq!(build([(a,b),(a,b)],19).err(),Some("payload budget"));
    }
}

// TEST-UEGDI-028: differential validation against independent transitive closure.
#[cfg(test)]
mod differential_tests {
    use super::*;
    use super::super::numeric_graph::{SharedGraph, NumericGraph};

    #[test]
    fn native_and_string_match_independent_closure() {
        const N: usize = 24;
        let keys: [NonZeroU64; N] = std::array::from_fn(|i| NonZeroU64::new(u64::MAX-i as u64).unwrap());
        let names = keys.map(|k| k.to_string());
        for seed in 1..=16u64 {
            let mut state = seed;
            let mut native = SharedGraph::<NativeRegistry>::new(N,N*N,N*8);
            let mut string = NumericGraph::new(N,N*N,N*20);
            let mut direct = [[false;N];N];
            let mut reach = direct;
            for i in 0..N {
                native.register(&keys[i]).unwrap();
                string.register(&names[i]).unwrap();
            }
            for step in 0..512 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let a = ((state >> 32) as usize)%N;
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let b = ((state >> 32) as usize)%N;
                let allowed = a != b && !reach[b][a];
                assert_eq!(native.connect(&keys[a],&keys[b]).is_ok(),allowed);
                assert_eq!(string.connect(&names[a],&names[b]).is_ok(),allowed);
                if allowed {
                    direct[a][b] = true;
                    reach = direct;
                    for k in 0..N { for i in 0..N { for j in 0..N {
                        reach[i][j] |= reach[i][k] && reach[k][j];
                    }}}
                }
                if step%32 == 0 || step == 511 {
                    native.validate().unwrap();
                    string.validate().unwrap();
                    for root in 0..N {
                        let expected: std::collections::HashSet<_> = (0..N)
                            .filter(|&i| i==root || reach[root][i]).map(|i| keys[i]).collect();
                        assert_eq!(native.affected(&keys[root]),expected);
                        let actual: std::collections::HashSet<_> = string.affected(&names[root])
                            .into_iter().map(|s| s.parse::<NonZeroU64>().unwrap()).collect();
                        assert_eq!(actual,expected);
                        let order = native.impact_order(&keys[root]).unwrap();
                        assert_eq!(order.len(),expected.len());
                        assert_eq!(order.iter().copied().collect::<std::collections::HashSet<_>>(),expected);
                        for i in 0..N { for j in 0..N {
                            if direct[i][j] {
                                if let (Some(x),Some(y)) = (order.iter().position(|k| *k==keys[i]),order.iter().position(|k| *k==keys[j])) {
                                    assert!(x<y);
                                }
                            }
                        }}
                    }
                }
            }
        }
    }
}
