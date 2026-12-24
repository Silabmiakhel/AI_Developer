//! Persistent graph identity and relationship contracts.
pub mod node_kind;
pub mod node_id;
pub mod logical_key;
pub mod relation_kind;

pub mod edge;

pub mod compatibility;

pub mod id_adapter;

pub mod dependency_gate;

mod dense_kind_store;

#[cfg(test)]
mod dense_kind_benchmark;
