//! BENCH-UEGDI-032: isolate metadata storage with the same native registry.
use super::{dense_kind_store::DenseKindStore, node_kind::NodeKind};
use super::super::{native_registry::NativeRegistry, numeric_graph::SharedGraph};
use std::{collections::HashMap, num::NonZeroU64, time::Instant, hint::black_box};

#[test]
#[ignore]
fn benchmark_dense_kind_storage() {
    println!("nodes,mode,build_p50_us,build_p95_us,lookup_p50_us,lookup_p95_us,capacity_slots,slot_payload_bytes");
    for n in [1000usize, 10000, 100000] {
        let keys: Vec<_> = (0..n).map(|i| NonZeroU64::new(u64::MAX-i as u64).unwrap()).collect();
        let kinds = [NodeKind::Book,NodeKind::Chunk,NodeKind::Evidence,NodeKind::Claim,
            NodeKind::Experience,NodeKind::Skill,NodeKind::Capability];
        let mut graph = SharedGraph::<NativeRegistry>::with_payload_budget(n,0,n*8,n*8);
        for key in &keys { graph.register(key).unwrap(); }
        graph.validate().unwrap();
        let mut build = [Vec::new(),Vec::new()];
        let mut lookup = [Vec::new(),Vec::new()];
        let mut capacity = [0;2];
        for round in 0..24 {
            for offset in 0..2 {
                let mode = (round+offset)%2;
                let start = Instant::now();
                let (b,l,cap) = if mode == 0 {
                    let mut map = HashMap::new();
                    for (i,key) in keys.iter().enumerate() {
                        map.try_reserve(1).unwrap();
                        map.insert(*key,kinds[i%7]);
                    }
                    let b = start.elapsed().as_micros();
                    let start = Instant::now();
                    let mut sum = 0u64;
                    for j in 0..n {
                        let i = (j*7919)%n;
                        sum += *map.get(black_box(&keys[i])).unwrap() as u64;
                    }
                    let l = start.elapsed().as_micros();
                    assert_eq!(black_box(sum),(0..n).map(|i| kinds[i%7] as u64).sum::<u64>());
                    for (i,key) in keys.iter().enumerate() { assert_eq!(map.get(key),Some(&kinds[i%7])); }
                    (b,l,map.capacity())
                } else {
                    let mut store = DenseKindStore::default();
                    for i in 0..n {
                        store.reserve_next().unwrap();
                        store.push_reserved(kinds[i%7]);
                    }
                    let b = start.elapsed().as_micros();
                    let start = Instant::now();
                    let mut sum = 0u64;
                    for j in 0..n {
                        let i = (j*7919)%n;
                        sum += store.get(graph.dense_id(black_box(&keys[i])).unwrap()).unwrap() as u64;
                    }
                    let l = start.elapsed().as_micros();
                    assert_eq!(black_box(sum),(0..n).map(|i| kinds[i%7] as u64).sum::<u64>());
                    for (i,key) in keys.iter().enumerate() { assert_eq!(store.get(graph.dense_id(key).unwrap()),Some(kinds[i%7])); }
                    (b,l,store.capacity())
                };
                if round>=3 { build[mode].push(b); lookup[mode].push(l); }
                capacity[mode]=cap;
            }
        }
        for mode in 0..2 {
            build[mode].sort_unstable(); lookup[mode].sort_unstable();
            let slot = if mode==0 {std::mem::size_of::<(NonZeroU64,NodeKind)>()} else {std::mem::size_of::<NodeKind>()};
            println!("{},{},{},{},{},{},{},{}",n,if mode==0 {"hash"} else {"dense"},
                build[mode][10],build[mode][19],lookup[mode][10],lookup[mode][19],capacity[mode],slot);
        }
    }
}

// BENCH-UEGDI-033: resident memory with identical prebuilt native registry.
#[test]
#[ignore]
fn benchmark_dense_kind_resident_memory() {
    use sysinfo::{System,get_current_pid};
    fn rss() -> u64 {
        let system = System::new_all();
        system.process(get_current_pid().unwrap()).unwrap().memory()
    }
    let mode = std::env::var("MADAR_BENCH_KIND").unwrap();
    let n: usize = std::env::var("MADAR_BENCH_NODES").unwrap().parse().unwrap();
    assert!([10000,100000,1000000].contains(&n));
    assert!(mode=="hash" || mode=="dense");
    let key = |i:usize| NonZeroU64::new(u64::MAX-i as u64).unwrap();
    let kinds = [NodeKind::Book,NodeKind::Chunk,NodeKind::Evidence,NodeKind::Claim,
        NodeKind::Experience,NodeKind::Skill,NodeKind::Capability];
    let mut graph = SharedGraph::<NativeRegistry>::with_payload_budget(n,0,n*8,n*8);
    for i in 0..n { graph.register(&key(i)).unwrap(); }
    graph.validate().unwrap();
    let before = rss();
    let (after, capacity, slot);
    if mode=="hash" {
        let mut map = HashMap::new();
        for i in 0..n { map.try_reserve(1).unwrap(); map.insert(key(i),kinds[i%7]); }
        for i in 0..n { assert_eq!(map.get(&key(i)),Some(&kinds[i%7])); }
        capacity=map.capacity();
        slot=std::mem::size_of::<(NonZeroU64,NodeKind)>();
        after=rss();
        black_box(&map);
    } else {
        let mut store = DenseKindStore::default();
        for i in 0..n { store.reserve_next().unwrap(); store.push_reserved(kinds[i%7]); }
        for i in 0..n { assert_eq!(store.get(graph.dense_id(&key(i)).unwrap()),Some(kinds[i%7])); }
        capacity=store.capacity();
        slot=std::mem::size_of::<NodeKind>();
        after=rss();
        black_box(&store);
    }
    black_box(&graph);
    println!("KIND_MEMORY,{},{},{},{},{},{},{}",n,mode,before,after,after as i128-before as i128,capacity,slot);
}
