//! Uncalibrated cost model contract. No production coefficients or routing.
use super::graph_features::{GraphFeatures,Operation};

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum Engine { Mutable, Sparse, Dense }

#[derive(Debug,Clone,Copy)]
pub(super) struct Coefficients {
    pub base_ns:u64,
    pub per_graph_node_ns:u64,
    pub per_visited_node_ns:u64,
    pub per_scanned_edge_ns:u64,
}
#[derive(Debug,PartialEq,Eq)]
pub(super) struct CostInterval {
    pub low_ns:u64,
    pub high_ns:u64,
}

// FN-UEGDI-065: evaluate a nonnegative linear model over structural work bounds.
// Intervals bound model scores, not measured latency or statistical confidence.
pub(super) fn estimate(f:&GraphFeatures,engine:Engine,c:Coefficients)
    ->Result<CostInterval,&'static str>{
    if f.nodes==0 || f.visit_cap==0 || f.visit_cap>f.nodes ||
        f.root_degree>=f.nodes || f.root_degree>f.edges {
        return Err("invalid features");
    }
    if engine==Engine::Sparse && f.operation==Operation::ImpactOrder {
        return Err("unsupported operation");
    }
    // Successful complete traversal must include every direct neighbor.
    let minimum=f.root_degree.checked_add(1).ok_or("cost overflow")?;
    if minimum>f.visit_cap{return Err("visit limit");}
    let (max_nodes,max_edges)=if f.root_degree==0{(1,0)}else{(f.visit_cap,f.edges)};
    let score=|visited:usize,edges:usize|->Result<u64,&'static str>{
        let term=|n:usize,k:u64|u64::try_from(n).ok().and_then(|n|n.checked_mul(k)).ok_or("cost overflow");
        let graph=term(f.nodes,c.per_graph_node_ns)?;
        let visit=term(visited,c.per_visited_node_ns)?;
        let scan=term(edges,c.per_scanned_edge_ns)?;
        c.base_ns.checked_add(graph).and_then(|v|v.checked_add(visit))
            .and_then(|v|v.checked_add(scan)).ok_or("cost overflow")
    };
    Ok(CostInterval{low_ns:score(minimum,f.root_degree)?,high_ns:score(max_nodes,max_edges)?})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn features()->GraphFeatures{GraphFeatures{nodes:100,edges:99,root_degree:1,visit_cap:100,operation:Operation::Affected}}
    fn coefficients()->Coefficients{Coefficients{base_ns:10,per_graph_node_ns:2,per_visited_node_ns:3,per_scanned_edge_ns:4}}
    #[test]
    fn model_bounds_and_leaf(){
        let mut f=features();
        assert_eq!(estimate(&f,Engine::Dense,coefficients()),Ok(CostInterval{low_ns:220,high_ns:906}));
        f.root_degree=0;
        assert_eq!(estimate(&f,Engine::Mutable,coefficients()),Ok(CostInterval{low_ns:213,high_ns:213}));
    }
    #[test]
    fn rejects_incompatible_invalid_and_overflow(){
        let mut f=features();
        f.operation=Operation::ImpactOrder;
        assert_eq!(estimate(&f,Engine::Sparse,coefficients()),Err("unsupported operation"));
        f.visit_cap=1;
        assert_eq!(estimate(&f,Engine::Dense,coefficients()),Err("visit limit"));
        f.visit_cap=100;
        let mut c=coefficients();c.per_graph_node_ns=u64::MAX;
        assert_eq!(estimate(&f,Engine::Dense,c),Err("cost overflow"));
        f.root_degree=100;
        assert_eq!(estimate(&f,Engine::Dense,coefficients()),Err("invalid features"));
    }
}
