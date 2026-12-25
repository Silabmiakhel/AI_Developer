//! Logical payload and capacity proxies are separate, non-additive metrics.
use super::{interning::NodeId,numeric_graph::MemoryReport};
use std::{collections::HashSet,mem::size_of,num::NonZeroU64};

#[derive(Debug,PartialEq,Eq)]
pub(super) struct GraphMemory {
    pub logical_bytes:usize,
    pub vector_capacity_bytes:usize,
    pub hash_slot_proxy_bytes:usize,
}

fn mul(n:usize,width:usize)->Result<usize,&'static str>{
    n.checked_mul(width).ok_or("memory overflow")
}
fn add(a:usize,b:usize)->Result<usize,&'static str>{
    a.checked_add(b).ok_or("memory overflow")
}

// FN-UEGDI-057: native registry only; hash slots are not actual buckets.
pub(super) fn native_graph_memory(r:&MemoryReport)->Result<GraphMemory,&'static str>{
    if r.identity_bytes!=mul(r.nodes,size_of::<NonZeroU64>())?
        || r.edge_payload_bytes!=mul(r.edges,size_of::<NodeId>())?
        || r.adjacency_capacity<r.nodes || r.registry_vector_capacity<r.nodes
        || r.registry_map_capacity<r.nodes || r.edge_capacity_slots<r.edges {
        return Err("memory report mismatch");
    }
    Ok(GraphMemory{
        logical_bytes:add(r.identity_bytes,r.edge_payload_bytes)?,
        vector_capacity_bytes:add(add(mul(r.adjacency_capacity,size_of::<HashSet<NodeId>>())?,
            mul(r.registry_vector_capacity,size_of::<NonZeroU64>())?)?,r.rank_capacity_bytes)?,
        hash_slot_proxy_bytes:add(mul(r.edge_capacity_slots,size_of::<NodeId>())?,
            mul(r.registry_map_capacity,size_of::<(NonZeroU64,NodeId)>())?)?,
    })
}

// FN-UEGDI-058: CSR logical array payload, excludes identity and metadata.
pub(super) fn csr_payload(nodes:usize,edges:usize)->Result<usize,&'static str>{
    add(mul(add(nodes,1)?,size_of::<usize>())?,mul(edges,size_of::<NodeId>())?)
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::{native_registry::NativeRegistry,numeric_graph::SharedGraph};
    #[test]
    fn native_accounting_and_overflow(){
        let mut g=SharedGraph::<NativeRegistry>::new(3,2,24);
        for i in 1..=3 {g.register(&NonZeroU64::new(i).unwrap()).unwrap();}
        g.connect(&NonZeroU64::new(1).unwrap(),&NonZeroU64::new(2).unwrap()).unwrap();
        let mut r=g.memory_report().unwrap();
        let m=native_graph_memory(&r).unwrap();
        assert_eq!(m.logical_bytes,24+size_of::<NodeId>());
        assert!(m.vector_capacity_bytes>=24);
        assert!(m.hash_slot_proxy_bytes>=size_of::<NodeId>());
        r.registry_map_capacity=usize::MAX;
        assert_eq!(native_graph_memory(&r),Err("memory overflow"));
        r.identity_bytes=0;
        assert_eq!(native_graph_memory(&r),Err("memory report mismatch"));
        assert_eq!(csr_payload(3,2),Ok(4*size_of::<usize>()+2*size_of::<NodeId>()));
        assert_eq!(csr_payload(usize::MAX,0),Err("memory overflow"));
        assert_eq!(csr_payload(0,usize::MAX),Err("memory overflow"));
    }
}
