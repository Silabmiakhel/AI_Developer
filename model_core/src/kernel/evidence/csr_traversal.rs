//! FN-UEGDI-054: sparse reachable-set traversal over immutable CSR.
use super::{csr_storage::CsrStorage, interning::NodeId};
use std::collections::HashSet;

impl CsrStorage {
    /// Includes root. IDs must belong to this snapshot's source generation.
    /// Limit bounds discovered nodes, not actual allocator bytes.
    pub(super) fn affected_sparse(&self, root: NodeId, limit: usize)
        -> Result<Vec<NodeId>, &'static str>
    {
        if self.neighbors(root).is_none() { return Err("unknown root"); }
        if limit == 0 { return Err("visit limit"); }
        let mut seen = HashSet::new();
        let mut queue = Vec::new();
        seen.try_reserve(1).map_err(|_| "visited allocation")?;
        queue.try_reserve(1).map_err(|_| "queue allocation")?;
        seen.insert(root);
        queue.push(root);
        let mut cursor = 0;
        while cursor < queue.len() {
            let node = queue[cursor];
            cursor += 1;
            for &child in self.neighbors(node).ok_or("unknown node")? {
                if seen.contains(&child) { continue; }
                if queue.len() >= limit { return Err("visit limit"); }
                seen.try_reserve(1).map_err(|_| "visited allocation")?;
                queue.try_reserve(1).map_err(|_| "queue allocation")?;
                seen.insert(child);
                queue.push(child);
            }
        }
        Ok(queue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(i:usize)->NodeId { NodeId::from_index(i).unwrap() }

    #[test]
    fn sparse_convergence_and_limits() {
        let g=CsrStorage::from_rows(5,4,128,[
            vec![id(2),id(1)],vec![id(3)],vec![id(3)],vec![],vec![],
        ]).unwrap();
        assert_eq!(g.affected_sparse(id(0),4).unwrap(),vec![id(0),id(1),id(2),id(3)]);
        assert_eq!(g.affected_sparse(id(0),3),Err("visit limit"));
        assert_eq!(g.affected_sparse(id(4),1).unwrap(),vec![id(4)]);
        assert_eq!(g.affected_sparse(id(0),0),Err("visit limit"));
        assert_eq!(g.affected_sparse(id(5),5),Err("unknown root"));
        assert_eq!(g.affected_sparse(id(0),5).unwrap().len(),4);
    }

    #[test]
    fn structural_cycle_does_not_repeat_visits() {
        // Raw storage is structurally checked but not DAG-certified.
        let g=CsrStorage::from_rows(2,2,128,[vec![id(1)],vec![id(0)]]).unwrap();
        assert_eq!(g.affected_sparse(id(0),2).unwrap(),vec![id(0),id(1)]);
    }
}
