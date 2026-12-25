//! Experimental dense workspace; all IDs are snapshot-local.
use super::{csr_storage::CsrStorage, interning::NodeId, workspace_accounting::{dense_bfs_memory,dense_order_memory}};

fn zeroed<T: Copy>(n: usize, value: T) -> Result<Vec<T>, &'static str> {
    let mut v=Vec::new();
    v.try_reserve_exact(n).map_err(|_| "workspace allocation")?;
    v.resize(n,value);
    Ok(v)
}

fn mark(bits: &mut [u64], id: NodeId) -> bool {
    let i=id.index();
    let mask=1u64<<(i%64);
    let word=&mut bits[i/64];
    let fresh=*word & mask == 0;
    *word |= mask;
    fresh
}

impl CsrStorage {
    // FN-UEGDI-055: bitset BFS, budget bounds logical workspace payload.
    pub(super) fn affected_dense(&self, root: NodeId, limit: usize, budget: usize)
        -> Result<Vec<NodeId>, &'static str>
    {
        if self.neighbors(root).is_none() { return Err("unknown root"); }
        let cap=limit.min(self.node_count());
        if cap==0 { return Err("visit limit"); }
        let words=self.node_count()/64+usize::from(self.node_count()%64!=0);
        let bytes=dense_bfs_memory(self.node_count(),limit)?.admission_bytes;
        if bytes>budget { return Err("workspace budget"); }
        let mut bits=zeroed(words,0u64)?;
        let mut queue=Vec::new();
        queue.try_reserve_exact(cap).map_err(|_| "queue allocation")?;
        mark(&mut bits,root);
        queue.push(root);
        self.finish_dense(queue,bits,0,cap)
    }

    // Shared specialized hot loop: no engine dispatch or edge cursor in the loop.
    fn finish_dense(&self, mut queue:Vec<NodeId>, mut bits:Vec<u64>, mut cursor:usize, cap:usize)
        -> Result<Vec<NodeId>, &'static str>
    {
        while cursor<queue.len() {
            let node=queue[cursor];
            cursor+=1;
            for &child in self.neighbors(node).ok_or("unknown node")? {
                if mark(&mut bits,child) {
                    if queue.len()==cap { return Err("visit limit"); }
                    queue.push(child);
                }
            }
        }
        Ok(queue)
    }

    // FN-UEGDI-074: resume a private probe prefix on the same immutable CSR.
    // Caller guarantees BFS prefix completeness and holds the workspace lease.
    pub(super) fn resume_dense(&self, prefix:&[NodeId], cursor:usize, edge:usize, cap:usize, budget:usize)
        -> Result<Vec<NodeId>, &'static str>
    {
        if prefix.is_empty() || cursor>=prefix.len() || prefix.len()>cap || cap>self.node_count() {
            return Err("invalid probe state");
        }
        if dense_bfs_memory(self.node_count(),cap)?.admission_bytes>budget {
            return Err("workspace budget");
        }
        let row=self.neighbors(prefix[cursor]).ok_or("unknown node")?;
        let tail=row.get(edge..).ok_or("invalid probe edge")?;
        let words=self.node_count()/64+usize::from(self.node_count()%64!=0);
        let mut bits=zeroed(words,0u64)?;
        let mut queue=Vec::new();
        queue.try_reserve_exact(cap).map_err(|_| "queue allocation")?;
        for &id in prefix {
            if id.index()>=self.node_count() || !mark(&mut bits,id) { return Err("invalid probe node"); }
            queue.push(id);
        }
        // Finish the partially processed row once, outside the shared hot loop.
        for &child in tail {
            if mark(&mut bits,child) {
                if queue.len()==cap { return Err("visit limit"); }
                queue.push(child);
            }
        }
        self.finish_dense(queue,bits,cursor+1,cap)
    }

    // FN-UEGDI-056: deterministic induced topological order using dense degrees.
    // Sentinel denotes nodes outside the reachable set.
    pub(super) fn impact_order_dense(&self, root: NodeId, limit: usize, budget: usize)
        -> Result<Vec<NodeId>, &'static str>
    {
        let memory=dense_order_memory(self.node_count(),limit)?;
        if memory.admission_bytes>budget { return Err("workspace budget"); }
        let remaining=memory.bfs_phase_bytes;
        let affected=self.affected_dense(root,limit,remaining)?;
        self.finish_impact_order(affected)
    }

    // FN-UEGDI-076: shared Kahn phase; caller supplies complete BFS closure
    // on this CSR and admits the entire order workspace before allocation.
    pub(super) fn finish_impact_order(&self, affected:Vec<NodeId>)
        -> Result<Vec<NodeId>, &'static str>
    {
        let mut degree=zeroed(self.node_count(),usize::MAX)?;
        for &id in &affected { degree[id.index()]=0; }
        for &id in &affected {
            for &child in self.neighbors(id).ok_or("unknown node")? {
                let d=&mut degree[child.index()];
                if *d==usize::MAX { return Err("reachability mismatch"); }
                *d=d.checked_add(1).filter(|v| *v!=usize::MAX).ok_or("degree overflow")?;
            }
        }
        let mut order=Vec::new();
        order.try_reserve_exact(affected.len()).map_err(|_| "order allocation")?;
        for &id in &affected { if degree[id.index()]==0 { order.push(id); } }
        let mut cursor=0;
        while cursor<order.len() {
            let node=order[cursor];
            cursor+=1;
            for &child in self.neighbors(node).ok_or("unknown node")? {
                let d=&mut degree[child.index()];
                *d=d.checked_sub(1).ok_or("degree underflow")?;
                if *d==0 { order.push(child); }
            }
        }
        if order.len()!=affected.len() { return Err("cycle"); }
        Ok(order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(i:usize)->NodeId { NodeId::from_index(i).unwrap() }
    #[test]
    fn dense_matches_sparse_and_checks_budget() {
        let g=CsrStorage::from_rows(5,4,128,[
            vec![id(1),id(2)],vec![id(3)],vec![id(3)],vec![],vec![],
        ]).unwrap();
        assert_eq!(g.affected_dense(id(0),5,128),g.affected_sparse(id(0),5));
        assert_eq!(g.affected_dense(id(0),3,128),Err("visit limit"));
        assert_eq!(g.affected_dense(id(0),5,0),Err("workspace budget"));
        assert_eq!(g.impact_order_dense(id(0),5,128).unwrap(),vec![id(0),id(1),id(2),id(3)]);
        assert_eq!(g.impact_order_dense(id(4),1,128).unwrap(),vec![id(4)]);
    }
    #[test]
    fn dense_word_boundary_and_cycle() {
        let g=CsrStorage::from_rows(65,64,1024,(0..65).map(|i|
            (i+1..(i+2).min(65)).map(id))).unwrap();
        assert_eq!(g.affected_dense(id(0),65,1024).unwrap().len(),65);
        let cycle=CsrStorage::from_rows(2,2,128,[vec![id(1)],vec![id(0)]]).unwrap();
        assert_eq!(cycle.impact_order_dense(id(0),2,128),Err("cycle"));
    }
}
