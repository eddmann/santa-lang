//! Immutable constants shared by the LLVM emitter and the native runtime.
//! The compiled module contains data descriptors but no expression trees.
use crate::parse::{Literal, Pattern};
use serde::{Deserialize, Serialize};

// Static ranges below this size keep their inlined loop. The runtime
// applies the same cut-off to dynamically bounded reductions.
pub(crate) const RANGE_THRESHOLD: usize = 1 << 19;

pub type Site = u64;
#[allow(dead_code)] // The build script only needs the indexed compiler path.
pub fn site(source: &str, at: usize) -> Site {
    let mut line = 1;
    let mut col = 1;
    let mut cr = false;
    for c in source[..at].trim_start_matches('\u{feff}').chars() {
        match c {
            '\r' => {
                line += 1;
                col = 1;
            }
            '\n' => {
                if !cr {
                    line += 1
                }
                col = 1;
            }
            _ => col += 1,
        }
        cr = c == '\r'
    }
    (line << 32) | col
}

#[derive(Default, Serialize, Deserialize)]
pub struct Data {
    pub library: bool,
    /// No function here needs more bytes for its native stack frame.
    pub frame: usize,
    /// Imported files as (lines before the first one, path), in that order.
    /// Sites number the lines of all linked files consecutively, entry first.
    #[serde(default)]
    pub sources: Vec<(u64, String)>,
    /// The text of every file, entry first, in a program that runs without
    /// them. The command line's name for the entry comes with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    pub literals: Vec<Literal>,
    pub names: Vec<String>,
    pub patterns: Vec<Pattern>,
    pub binding_sites: std::collections::BTreeMap<usize, Site>,
    pub bodies: Vec<Vec<Declaration>>,
    pub functions: Vec<Function>,
    pub modules: Vec<usize>,
    pub root: Unit,
    pub tests: Vec<Unit>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Unit {
    pub setup: usize,
    pub input: Option<usize>,
    pub parts: [Option<usize>; 2],
    pub slow: bool,
}
#[derive(Serialize, Deserialize)]
pub struct Declaration {
    pub item: usize,
    pub names: Vec<String>,
    pub candidate: bool,
    pub mutable: bool,
}
#[derive(Default, Serialize, Deserialize)]
pub struct ScalarLayout {
    pub captures: Vec<String>,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Function {
    /// Work charged on entry to a speculative callback. Zero forbids entry.
    #[serde(default)]
    pub row_cost: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scalar: Option<ScalarLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct: Option<usize>,
    pub name: String,
    pub captures: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<String>,
    pub params: Vec<(Pattern, Site)>,
    pub register_params: bool,
    #[serde(default)]
    pub indexed: bool,
    #[serde(default)]
    pub flat: bool,
    #[serde(default)]
    pub direct_each: bool,
}
