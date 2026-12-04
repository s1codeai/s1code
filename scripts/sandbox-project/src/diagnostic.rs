#[derive(Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: usize,
    pub source: String,
}

impl Diagnostic {
    pub fn invalid(line: usize, source: String) -> Self {
        Self { line, source }
    }

    pub fn label(&self) -> String {
        format!("line {}: expected a record", self.line)
    }
}
