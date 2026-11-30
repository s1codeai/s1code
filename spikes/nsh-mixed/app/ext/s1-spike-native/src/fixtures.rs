use nsh_core::prelude::*;

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct DiffPair {
    pub old: String,
    pub new: String,
}

#[module]
pub struct Fixtures;

#[module]
impl Fixtures {
    pub fn diff(lines: u32) -> DiffPair {
        let (old, new) = demo_core::diff_pair(lines as usize);
        DiffPair { old, new }
    }
}
