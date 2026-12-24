//! FN-UEGDI-051: immutable graph-local adjacency storage.
//! Structural validation only; DAG certification belongs to snapshot construction.
use super::interning::NodeId;

pub(super) struct CsrStorage {
    offsets: Vec<usize>,
    targets: Vec<NodeId>,
}

impl CsrStorage {
    /// Construct from rows in dense index order, without an intermediate edge list.
    /// Budget covers logical array payload, not allocator overhead or workspace.
    pub(super) fn from_rows<I, J>(
        nodes: usize, edges: usize, budget: usize, rows: I,
    ) -> Result<Self, &'static str>
    where I: IntoIterator<Item=J>, J: IntoIterator<Item=NodeId> {
        if nodes != 0 { NodeId::from_index(nodes-1)?; }
        let slots = nodes.checked_add(1).ok_or("offset capacity")?;
        let bytes = slots.checked_mul(std::mem::size_of::<usize>())
            .and_then(|b| edges.checked_mul(std::mem::size_of::<NodeId>())
                .and_then(|e| b.checked_add(e))).ok_or("payload overflow")?;
        if bytes > budget { return Err("payload budget"); }
        let mut offsets = Vec::new();
        let mut targets = Vec::new();
        offsets.try_reserve_exact(slots).map_err(|_| "offset allocation")?;
        targets.try_reserve_exact(edges).map_err(|_| "target allocation")?;
        offsets.push(0);
        for row in rows {
            if offsets.len() >= slots { return Err("row count"); }
            let start = targets.len();
            for target in row {
                if target.index() >= nodes { return Err("unknown target"); }
                if target.index() == offsets.len()-1 { return Err("self edge"); }
                if targets.len() >= edges { return Err("edge count"); }
                targets.push(target);
            }
            let slice = &mut targets[start..];
            slice.sort_unstable_by_key(|id| id.index());
            if slice.windows(2).any(|w| w[0]==w[1]) { return Err("duplicate edge"); }
            offsets.push(targets.len());
        }
        if offsets.len()!=slots { return Err("row count"); }
        if targets.len()!=edges { return Err("edge count"); }
        Ok(Self { offsets, targets })
    }

    pub(super) fn node_count(&self) -> usize { self.offsets.len()-1 }
    pub(super) fn edge_count(&self) -> usize { self.targets.len() }
    pub(super) fn neighbors(&self, id: NodeId) -> Option<&[NodeId]> {
        let i=id.index();
        if i>=self.node_count() { return None; }
        self.targets.get(self.offsets[i]..self.offsets[i+1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(i:usize)->NodeId { NodeId::from_index(i).unwrap() }

    #[test]
    fn empty_and_sorted_rows() {
        let empty=CsrStorage::from_rows(0,0,std::mem::size_of::<usize>(),
            std::iter::empty::<Vec<NodeId>>()).unwrap();
        assert_eq!(empty.node_count(),0);
        assert_eq!(empty.neighbors(id(0)),None);
        let g=CsrStorage::from_rows(3,2,128,[vec![id(2),id(1)],vec![],vec![]]).unwrap();
        assert_eq!(g.edge_count(),2);
        assert_eq!(g.neighbors(id(0)),Some(&[id(1),id(2)][..]));
        assert_eq!(g.neighbors(id(2)),Some(&[][..]));
        assert_eq!(g.neighbors(id(3)),None);
    }

    #[test]
    fn rejects_invalid_rows_and_budgets() {
        assert!(CsrStorage::from_rows(2,2,128,[vec![id(1),id(1)],vec![]]).is_err());
        assert!(CsrStorage::from_rows(2,1,128,[vec![id(2)],vec![]]).is_err());
        assert!(CsrStorage::from_rows(2,1,128,[vec![id(0)],vec![]]).is_err());
        assert!(CsrStorage::from_rows(2,0,128,[vec![]]).is_err());
        assert!(CsrStorage::from_rows(1,0,128,[vec![],vec![]]).is_err());
        assert!(CsrStorage::from_rows(2,0,128,[vec![id(1)],vec![]]).is_err());
        assert!(CsrStorage::from_rows(2,1,128,[vec![],vec![]]).is_err());
        assert!(CsrStorage::from_rows(2,1,0,[vec![id(1)],vec![]]).is_err());
    }
}

impl CsrStorage {
    /// FN-UEGDI-053: copy validated graph adjacency into immutable CSR.
    /// Identity mapping remains owned by the source; no publication contract yet.
    pub(super) fn from_graph<R: super::registry_contract::RegistryContract>(
        graph: &super::numeric_graph::SharedGraph<R>, budget: usize,
    ) -> Result<Self, &'static str> {
        let report = graph.memory_report()?;
        Self::from_rows(report.nodes, report.edges, budget, graph.validated_rows()?)
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use super::super::numeric_graph::NumericGraph;

    #[test]
    fn export_preserves_edges_and_isolated_nodes() {
        let mut graph=NumericGraph::new(4,3,32);
        for key in ["a","b","c","d"] { graph.register(key).unwrap(); }
        graph.connect("c","a").unwrap();
        graph.connect("c","b").unwrap();
        let csr=CsrStorage::from_graph(&graph,128).unwrap();
        assert_eq!(csr.node_count(),4);
        assert_eq!(csr.edge_count(),2);
        assert_eq!(csr.neighbors(graph.dense_id("c").unwrap()),
            Some(&[graph.dense_id("a").unwrap(),graph.dense_id("b").unwrap()][..]));
        assert_eq!(csr.neighbors(graph.dense_id("d").unwrap()),Some(&[][..]));
        assert!(CsrStorage::from_graph(&graph,0).is_err());
        graph.validate().unwrap();
    }
}
