mod graph;
mod node;
mod validate;

pub use graph::{Belt, Graph, PortRef};
pub use node::{Example, FrozenRecord, Implementation, Node, NodeContract, NodeId, NodeKind, TestCase};
pub use validate::{contract_hash, validate, ValidationError};

pub const FORMAT_VERSION: u32 = 2;

/// The program's file extension (without the dot) for factory files. The
/// canonical graph itself is plain JSON; `.dfactory` is only the file-naming
/// convention interfaces use by default (see docs/FORMAT.md, "Files on disk").
pub const FILE_EXTENSION: &str = "dfactory";

#[cfg(test)]
mod tests {
    #[test]
    fn file_extension_is_dfactory() {
        assert_eq!(super::FILE_EXTENSION, "dfactory");
        assert!(!super::FILE_EXTENSION.contains('.'));
    }
}
