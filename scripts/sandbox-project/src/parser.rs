#[derive(Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub key: &'a str,
    pub value: &'a str,
}

pub fn parse(line: &str) -> Option<Entry<'_>> {
    let (key, value) = line.split_once('=')?;
    Some(Entry {
        key: key.trim(),
        value: value.trim(),
    })
}

pub fn is_record(line: &str) -> bool {
    parse(line).is_some()
}
