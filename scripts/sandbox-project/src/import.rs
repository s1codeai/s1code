use crate::diagnostic::Diagnostic;
use crate::parser::parse;
use std::io::{self, BufRead};

#[derive(Debug, Default)]
pub struct Import {
    pub records: Vec<(String, String)>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn read(input: impl BufRead) -> io::Result<Import> {
    let mut result = Import::default();
    for (index, line) in input.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        match parse(&line) {
            Some(entry) => result.records.push((entry.key.into(), entry.value.into())),
            None => result
                .diagnostics
                .push(Diagnostic::invalid(index + 1, line)),
        }
    }
    Ok(result)
}
