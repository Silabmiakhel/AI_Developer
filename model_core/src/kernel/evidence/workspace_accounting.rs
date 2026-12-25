//! Requested logical array payload, not actual capacity or RSS.
use super::interning::NodeId;
use std::mem::size_of;

#[derive(Debug,PartialEq,Eq)]
pub(super) struct WorkspaceMemory {
    pub bfs_phase_bytes:usize,
    pub order_phase_bytes:usize,
    pub output_bound_bytes:usize,
    pub peak_logical_bytes:usize,
    pub admission_bytes:usize,
}
fn mul(a:usize,b:usize)->Result<usize,&'static str>{
    a.checked_mul(b).ok_or("workspace overflow")
}
fn add(a:usize,b:usize)->Result<usize,&'static str>{
    a.checked_add(b).ok_or("workspace overflow")
}

// FN-UEGDI-059: dense BFS requested payload and retained output bound.
pub(super) fn dense_bfs_memory(nodes:usize,limit:usize)->Result<WorkspaceMemory,&'static str>{
    let cap=nodes.min(limit);
    if cap==0{return Err("visit limit");}
    let words=nodes/64+usize::from(nodes%64!=0);
    let output=mul(cap,size_of::<NodeId>())?;
    let bfs=add(mul(words,size_of::<u64>())?,output)?;
    Ok(WorkspaceMemory{bfs_phase_bytes:bfs,order_phase_bytes:0,
        output_bound_bytes:output,peak_logical_bytes:bfs,admission_bytes:bfs})
}

// FN-UEGDI-060: dense Kahn phase maximum and existing conservative budget.
pub(super) fn dense_order_memory(nodes:usize,limit:usize)->Result<WorkspaceMemory,&'static str>{
    let mut m=dense_bfs_memory(nodes,limit)?;
    let extra=add(mul(nodes,size_of::<usize>())?,m.output_bound_bytes)?;
    m.order_phase_bytes=add(extra,m.output_bound_bytes)?;
    m.peak_logical_bytes=m.bfs_phase_bytes.max(m.order_phase_bytes);
    m.admission_bytes=add(m.bfs_phase_bytes,extra)?;
    Ok(m)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn phase_bounds_and_overflow(){
        for n in [1,63,64,65,100000] {
            for limit in [1,n,n+1] {
                let b=dense_bfs_memory(n,limit).unwrap();
                let k=dense_order_memory(n,limit).unwrap();
                assert_eq!(b.output_bound_bytes,n.min(limit)*size_of::<NodeId>());
                assert_eq!(b.bfs_phase_bytes,(n/64+usize::from(n%64!=0))*8+b.output_bound_bytes);
                assert_eq!(k.order_phase_bytes,n*size_of::<usize>()+2*b.output_bound_bytes);
                assert_eq!(k.peak_logical_bytes,b.bfs_phase_bytes.max(k.order_phase_bytes));
                assert!(k.admission_bytes>=k.peak_logical_bytes);
            }
        }
        assert_eq!(dense_bfs_memory(0,1),Err("visit limit"));
        assert_eq!(dense_order_memory(1,0),Err("visit limit"));
        assert_eq!(dense_order_memory(usize::MAX,1),Err("workspace overflow"));
        assert_eq!(dense_bfs_memory(usize::MAX,usize::MAX),Err("workspace overflow"));
    }
}
