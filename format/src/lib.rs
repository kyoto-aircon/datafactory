mod graph;
mod node;
mod validate;

pub use graph::{Belt, Graph, PortRef};
pub use node::{Example, FrozenRecord, Node, NodeContract, NodeId, NodeKind, TestCase};
pub use validate::{contract_hash, validate, ValidationError};

pub const FORMAT_VERSION: u32 = 1;
