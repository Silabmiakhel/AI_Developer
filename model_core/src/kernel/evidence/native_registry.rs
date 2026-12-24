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

// BENCH-UEGDI-029: paired registry comparison, identical ordered inputs.
#[cfg(test)]
mod paired_benchmark {
    use super::*;
    use super::super::numeric_graph::{SharedGraph, NumericGraph};
    use std::time::Instant;

    #[test]
    #[ignore]
    fn benchmark_paired_registries() {
        println!("nodes,shape,key_width,registry,p50_us,p95_us,identity_bytes");
        for n in [1000usize,10000,100000] {
            for shape in ["chain","tree","layered"] {
                let mut edges = Vec::new();
                for i in 1..n {
                    match shape {
                        "chain" => edges.push((i-1,i)),
                        "tree" => edges.push(((i-1)/2,i)),
                        _ => for d in 1..=4 { if i>=d { edges.push((i-d,i)); } },
                    }
                }
                for wide in [false,true] {
                    let keys: Vec<_> = (0..n).map(|i| NonZeroU64::new(if wide {u64::MAX-i as u64} else {i as u64+1}).unwrap()).collect();
                    let names: Vec<_> = keys.iter().map(ToString::to_string).collect();
                    let mut samples = [Vec::new(),Vec::new()];
                    let mut bytes = [0usize;2];
                    for round in 0..24 {
                        for offset in 0..2 {
                            let mode = (round+offset)%2;
                            let start = Instant::now();
                            let report = if mode==0 {
                                let g = NumericGraph::from_batch(n,edges.len(),n*20,n*20+edges.len()*4,
                                    names.iter(),edges.iter().map(|&(a,b)| (&names[a],&names[b]))).unwrap();
                                g.validate().unwrap();
                                let elapsed = start.elapsed().as_micros();
                                if round>=3 { samples[mode].push(elapsed); }
                                g.memory_report().unwrap()
                            } else {
                                let g = SharedGraph::<NativeRegistry>::build_batch(n,edges.len(),n*20,n*20+edges.len()*4,
                                    keys.iter().copied(),edges.iter().map(|&(a,b)| (keys[a],keys[b])),|k| k,|k| k,|k| k).unwrap();
                                g.validate().unwrap();
                                let elapsed = start.elapsed().as_micros();
                                if round>=3 { samples[mode].push(elapsed); }
                                g.memory_report().unwrap()
                            };
                            assert_eq!((report.nodes,report.edges),(n,edges.len()));
                            bytes[mode]=report.identity_bytes;
                        }
                    }
                    for mode in 0..2 {
                        samples[mode].sort_unstable();
                        println!("{},{},{},{},{},{},{}",n,shape,if wide {"full"} else {"short"},
                            ["string","native"][mode],samples[mode][10],samples[mode][19],bytes[mode]);
                    }
                }
            }
        }
    }
}

// BENCH-UEGDI-030: paired incremental registry comparison.
#[cfg(test)]
mod paired_incremental_benchmark {
    use super::*;
    use super::super::numeric_graph::{SharedGraph, NumericGraph};
    use std::time::Instant;

    #[test]
    #[ignore]
    fn benchmark_paired_incremental_registries() {
        println!("nodes,shape,key_width,registry,p50_us,p95_us,identity_bytes");
        for n in [1000usize,10000,100000] {
            for shape in ["chain","tree","layered"] {
                let mut edges = Vec::new();
                for i in 1..n {
                    match shape {
                        "chain" => edges.push((i-1,i)),
                        "tree" => edges.push(((i-1)/2,i)),
                        _ => for d in 1..=4 { if i>=d { edges.push((i-d,i)); } },
                    }
                }
                for wide in [false,true] {
                    let keys: Vec<_> = (0..n).map(|i| NonZeroU64::new(if wide {u64::MAX-i as u64} else {i as u64+1}).unwrap()).collect();
                    let names: Vec<_> = keys.iter().map(ToString::to_string).collect();
                    let mut samples = [Vec::new(),Vec::new()];
                    let mut bytes = [0usize;2];
                    for round in 0..24 {
                        for offset in 0..2 {
                            let mode = (round+offset)%2;
                            let start = Instant::now();
                            let report = if mode==0 {
                                let mut g = NumericGraph::with_payload_budget(n,edges.len(),n*20,n*20+edges.len()*4);
                                for name in &names { g.register(name).unwrap(); }
                                for &(a,b) in &edges { g.connect(&names[a],&names[b]).unwrap(); }
                                g.validate().unwrap();
                                let elapsed = start.elapsed().as_micros();
                                if round>=3 { samples[mode].push(elapsed); }
                                g.memory_report().unwrap()
                            } else {
                                let mut g = SharedGraph::<NativeRegistry>::with_payload_budget(n,edges.len(),n*20,n*20+edges.len()*4);
                                for key in &keys { g.register(key).unwrap(); }
                                for &(a,b) in &edges { g.connect(&keys[a],&keys[b]).unwrap(); }
                                g.validate().unwrap();
                                let elapsed = start.elapsed().as_micros();
                                if round>=3 { samples[mode].push(elapsed); }
                                g.memory_report().unwrap()
                            };
                            assert_eq!((report.nodes,report.edges),(n,edges.len()));
                            bytes[mode]=report.identity_bytes;
                        }
                    }
                    for mode in 0..2 {
                        samples[mode].sort_unstable();
                        println!("{},{},{},{},{},{},{}",n,shape,if wide {"full"} else {"short"},
                            ["string","native"][mode],samples[mode][10],samples[mode][19],bytes[mode]);
                    }
                }
            }
        }
    }
}

// BENCH-UEGDI-031: one graph per fresh test process; resident memory snapshots.
#[cfg(test)]
mod resident_memory_benchmark {
    use super::*;
    use super::super::numeric_graph::{SharedGraph, NumericGraph};
    use sysinfo::{System,get_current_pid};

    fn resident_bytes() -> u64 {
        let system = System::new_all();
        system.process(get_current_pid().unwrap()).unwrap().memory()
    }

    #[test]
    #[ignore]
    fn benchmark_registry_resident_memory() {
        let mode = std::env::var("MADAR_BENCH_REGISTRY").expect("set MADAR_BENCH_REGISTRY");
        let n: usize = std::env::var("MADAR_BENCH_NODES").expect("set MADAR_BENCH_NODES").parse().unwrap();
        assert!([10000,100000,1000000].contains(&n));
        assert!(mode=="string" || mode=="native");
        let before = resident_bytes();
        let after;
        let bytes;
        if mode=="string" {
            let g = NumericGraph::from_batch(n,n-1,n*20,n*24,
                (0..n).map(|i| (u64::MAX-i as u64).to_string()),
                (1..n).map(|i| ((u64::MAX-((i-1)/2) as u64).to_string(),(u64::MAX-i as u64).to_string()))).unwrap();
            g.validate().unwrap();
            let report = g.memory_report().unwrap();
            assert_eq!((report.nodes,report.edges),(n,n-1));
            bytes=report.identity_bytes;
            after=resident_bytes();
            std::hint::black_box(&g);
        } else {
            let key = |i:usize| NonZeroU64::new(u64::MAX-i as u64).unwrap();
            let g = SharedGraph::<NativeRegistry>::build_batch(n,n-1,n*20,n*24,
                (0..n).map(key),(1..n).map(|i| (key((i-1)/2),key(i))),|k| k,|k| k,|k| k).unwrap();
            g.validate().unwrap();
            let report = g.memory_report().unwrap();
            assert_eq!((report.nodes,report.edges),(n,n-1));
            bytes=report.identity_bytes;
            after=resident_bytes();
            std::hint::black_box(&g);
        }
        println!("MEMORY,{},{},{},{},{},{}",n,mode,before,after,after as i128-before as i128,bytes);
    }
}
