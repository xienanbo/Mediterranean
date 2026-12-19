use serde::{Deserialize, Serialize};

/// One parameter accepted by a shell module (self-describing metadata).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModuleParam {
    pub name: String,
    pub description: String,
    pub required: bool,
    pub default: Option<String>,
    pub example: Option<String>,
}

/// Metadata for a built-in shell program module.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModuleInfo {
    pub name: String,
    pub description: String,
    /// low | medium | high
    pub risk: String,
    pub params: Vec<ModuleParam>,
    pub notes: Vec<String>,
}
