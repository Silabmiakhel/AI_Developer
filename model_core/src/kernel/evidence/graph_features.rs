//! Experimental structural features; no freshness or DAG certification.
use super::{csr_storage::CsrStorage,interning::NodeId};

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum Operation { Affected, ImpactOrder }

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) struct GraphFeatures {
    pub nodes:usize,
    pub edges:usize,
    pub root_degree:usize,
    pub visit_cap:usize,
    pub operation:Operation,
}

// FN-UEGDI-064: constant-time extraction, no allocation or traversal.
// Features describe only the borrowed CSR; never certify generation identity.
pub(super) fn extract(graph:&CsrStorage,root:NodeId,limit:usize,operation:Operation)
    ->Result<GraphFeatures,&'static str>{
    let degree=graph.neighbors(root).ok_or("unknown root")?.len();
    if limit==0{return Err("visit limit");}
    Ok(GraphFeatures{nodes:graph.node_count(),edges:graph.edge_count(),
        root_degree:degree,visit_cap:limit.min(graph.node_count()),operation})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(i:usize)->NodeId{NodeId::from_index(i).unwrap()}
    #[test]
    fn features_and_boundaries(){
        let g=CsrStorage::from_rows(4,3,128,[vec![id(1),id(2)],vec![id(3)],vec![],vec![]]).unwrap();
        assert_eq!(extract(&g,id(0),usize::MAX,Operation::Affected).unwrap(),
            GraphFeatures{nodes:4,edges:3,root_degree:2,visit_cap:4,operation:Operation::Affected});
        let leaf=extract(&g,id(3),1,Operation::ImpactOrder).unwrap();
        assert_eq!(leaf.root_degree,0);
        assert_eq!(leaf.visit_cap,1);
        assert_eq!(leaf.operation,Operation::ImpactOrder);
        assert_eq!(extract(&g,id(0),0,Operation::Affected),Err("visit limit"));
        assert_eq!(extract(&g,id(4),1,Operation::Affected),Err("unknown root"));
        let empty=CsrStorage::from_rows(0,0,128,std::iter::empty::<Vec<NodeId>>()).unwrap();
        assert_eq!(extract(&empty,id(0),1,Operation::Affected),Err("unknown root"));
    }
    #[test]
    fn degree_does_not_predict_reachability(){
        let g=CsrStorage::from_rows(5,3,128,[vec![id(1)],vec![id(2)],vec![],vec![id(4)],vec![]]).unwrap();
        assert_eq!(extract(&g,id(0),5,Operation::Affected),extract(&g,id(3),5,Operation::Affected));
        assert_ne!(g.affected_sparse(id(0),5).unwrap().len(),g.affected_sparse(id(3),5).unwrap().len());
    }
}
