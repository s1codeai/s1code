use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use rusqlite::{Connection, OpenFlags};

use crate::usage::logs::{Record, Tokens};

#[derive(Clone, Copy)]
enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

#[derive(Default)]
struct Fields<'a>(Vec<(u64, Field<'a>)>);

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut result = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        if shift == 63 && byte > 1 {
            return None;
        }
        result |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Some(result);
        }
    }
    None
}

impl<'a> Fields<'a> {
    fn parse(mut bytes: &'a [u8]) -> Option<Self> {
        let mut fields = Vec::new();
        while !bytes.is_empty() {
            let tag = varint(&mut bytes)?;
            let number = tag >> 3;
            if number == 0 {
                return None;
            }
            let value = match tag & 7 {
                0 => Field::Number(varint(&mut bytes)?),
                2 => {
                    let len = usize::try_from(varint(&mut bytes)?).ok()?;
                    let (field, rest) = bytes.split_at_checked(len)?;
                    bytes = rest;
                    Field::Bytes(field)
                }
                1 | 5 => {
                    bytes = bytes.get(if tag & 7 == 1 { 8 } else { 4 }..)?;
                    continue;
                }
                _ => return None,
            };
            fields.push((number, value));
        }
        Some(Self(fields))
    }

    fn values(&self, number: u64) -> impl Iterator<Item = Field<'a>> + '_ {
        self.0
            .iter()
            .filter(move |(n, _)| *n == number)
            .map(|(_, value)| *value)
    }

    fn bytes(&self, number: u64) -> Option<&'a [u8]> {
        match self.values(number).next()? {
            Field::Bytes(bytes) => Some(bytes),
            Field::Number(_) => None,
        }
    }

    fn nested(&self, number: u64) -> Option<Self> {
        Self::parse(self.bytes(number)?)
    }

    fn number(&self, number: u64) -> u64 {
        match self.values(number).next() {
            Some(Field::Number(value)) => value,
            _ => 0,
        }
    }

    fn text(&self, number: u64) -> Option<&'a str> {
        let value = std::str::from_utf8(self.bytes(number)?).ok()?.trim();
        (!value.is_empty()).then_some(value)
    }

    fn timestamp(&self) -> Option<i64> {
        let seconds = i64::try_from(self.number(1)).ok()?;
        (seconds > 0).then_some(
            seconds
                .checked_mul(1000)?
                .checked_add((self.number(2).min(999_999_999) / 1_000_000) as i64)?,
        )
    }
}

fn normalize(name: &str) -> String {
    let name = name
        .to_ascii_lowercase()
        .replace(" (", "-")
        .replace(')', "")
        .replace(' ', "-");
    if let Some((version, family)) = name.strip_prefix("claude-").and_then(|s| s.split_once('-'))
        && version.starts_with(|c: char| c.is_ascii_digit())
    {
        return format!("claude-{family}-{}", version.replace('.', "-"));
    }
    name
}

fn known_model(id: u64) -> Option<&'static str> {
    Some(match id {
        246 => "gemini-2.5-pro",
        312 => "gemini-2.5-flash",
        313 | 329 => "gemini-2.5-flash-thinking",
        330 => "gemini-2.5-flash-lite",
        281 | 282 => "claude-sonnet-4",
        290 | 291 => "claude-opus-4",
        333 | 334 => "claude-sonnet-4-5",
        340 | 341 => "claude-haiku-4-5",
        342 => "gpt-oss-120b-medium",
        1026 => "claude-opus-4-6",
        1035 => "claude-sonnet-4-6",
        1016 | 1036 | 1037 => "gemini-3.1-pro",
        1018 | 1084 | 1047 => "gemini-3-flash-preview",
        1020 => "gemini-3.5-flash-medium",
        1021 => "gemini-3.1-flash-image",
        1050 => "gemini-3.1-flash-lite",
        1071 => "gemini-3.6-flash-high",
        1072 => "gemini-3.6-flash-medium",
        1073 => "gemini-3.6-flash-low",
        1132 | 1133 => "gemini-3.5-flash-high",
        1187 => "gemini-3.5-flash-extra-low",
        1196 | 1266 => "gemini-3.6-flash",
        1298 => "gemini-3.7-flash-high",
        1299 => "gemini-3.7-flash-medium",
        1300 => "gemini-3.7-flash-low",
        1301 => "gemini-3.7-flash-tiered",
        1318 => "gemini-3.8-flash-high",
        1319 => "gemini-3.8-flash-medium",
        1320 => "gemini-3.8-flash-low",
        1322 => "gemini-3.8-flash-tiered",
        1402 => "claude-opus-5-5",
        1417..=1419 => "gemini-4-argon",
        1427 | 1437 => "gemini-4-carbon",
        1525..=1527 => "gemini-4-hydrogen",
        1532 | 1533 => "gemini-4-neon",
        1537 => "gemini-pro-orchestrator-neon",
        1667 => "gemini-pro-orchestrator",
        1669 => "gemini-4-hydrogen-orchestrator",
        1681 => "gemini-pro-orchestrator-argon",
        _ => return None,
    })
}

fn rate_model(model: &str) -> String {
    match model {
        "gemini-3-flash-agent"
        | "gemini-3-flash-agent-a"
        | "gemini-3-flash-agent-b"
        | "gemini-3-flash-a"
        | "gemini-3-flash-b" => "gemini-3.5-flash",
        "gemini-3.7-flash-safety-le" => "gemini-3.7-flash",
        "gemini-pro-orchestrator-neon" => "gemini-4-neon",
        "gemini-pro-orchestrator-argon" | "gemini-pro-orchestrator-g1-pro" => "gemini-4-argon",
        "gemini-pro-orchestrator" => "gemini-4-carbon",
        _ => {
            let base = [
                "-extra-low",
                "-low",
                "-medium",
                "-high",
                "-tiered",
                "-control",
                "-thinking",
                "-agent",
                "-orchestrator",
                "-trial",
                "-n",
                "-r",
            ]
            .iter()
            .find_map(|suffix| model.strip_suffix(suffix))
            .unwrap_or(model);
            if base == "gemini-3-flash" {
                "gemini-3-flash-preview"
            } else {
                base
            }
        }
    }
    .to_owned()
}

struct Candidate {
    model_id: u64,
    record: Record,
}

#[derive(Clone, Copy)]
enum Shape {
    Generation,
    Step,
}

struct Layout {
    model_id: u64,
    model_name: u64,
    model_alias: u64,
    usage: u64,
    retries: u64,
}

impl Shape {
    fn layout(self) -> Layout {
        match self {
            Self::Generation => Layout {
                model_id: 3,
                model_name: 19,
                model_alias: 21,
                usage: 4,
                retries: 17,
            },
            Self::Step => Layout {
                model_id: 1,
                model_name: 12,
                model_alias: 8,
                usage: 9,
                retries: 28,
            },
        }
    }
}

fn decode(
    bytes: &[u8],
    shape: Shape,
    fallback: i64,
    models: &mut HashMap<u64, Option<String>>,
) -> Option<Vec<Candidate>> {
    let layout = shape.layout();
    let root = Fields::parse(bytes)?;
    let (row, model_fields) = match shape {
        Shape::Generation => (root.nested(1)?, Fields::default()),
        Shape::Step => {
            let model_fields = root.nested(24).unwrap_or_default();
            (root, model_fields)
        }
    };
    let model_data = match shape {
        Shape::Generation => &row,
        Shape::Step => &model_fields,
    };
    let model_id = model_data.number(layout.model_id);
    let model = model_data
        .text(layout.model_name)
        .or_else(|| model_data.text(layout.model_alias))
        .filter(|value| !value.starts_with("MODEL_"))
        .map(normalize);
    if model_id > 0
        && let Some(name) = &model
    {
        let held = models.entry(model_id).or_insert_with(|| Some(name.clone()));
        if held
            .as_ref()
            .is_some_and(|value| rate_model(value) != rate_model(name))
        {
            *held = None;
        }
    }
    let at = match shape {
        Shape::Generation => row.nested(9).and_then(|v| v.nested(4)?.timestamp()),
        Shape::Step => row
            .nested(8)
            .and_then(|v| v.timestamp())
            .or_else(|| row.nested(1)?.timestamp()),
    }
    .unwrap_or(fallback);
    let retries = row.values(layout.retries).filter_map(|field| match field {
        Field::Bytes(bytes) => Fields::parse(bytes)?.bytes(2),
        Field::Number(_) => None,
    });
    let records = row
        .bytes(layout.usage)
        .into_iter()
        .chain(retries)
        .filter_map(|bytes| {
            let data = Fields::parse(bytes)?;
            let id = data.number(1);
            let model = model.clone().filter(|_| id == 0 || id == model_id);
            let output = data
                .number(3)
                .max(data.number(9).saturating_add(data.number(10)));
            Some(Candidate {
                model_id: if id == 0 { model_id } else { id },
                record: Record {
                    at,
                    model,
                    usage: Tokens {
                        fresh: data.number(2),
                        read: data.number(5),
                        write: data.number(4),
                        output,
                        write_1h: 0,
                    }
                    .usage(None),
                    keys: [11, 12, 7]
                        .into_iter()
                        .filter_map(|key| Some(format!("{key}:{}", data.text(key)?)))
                        .collect(),
                    ..Record::default()
                },
            })
        })
        .collect();
    Some(records)
}

pub(crate) fn wal(path: &Path) -> PathBuf {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    wal.into()
}

pub(super) fn read(path: &Path, modified: Option<SystemTime>) -> io::Result<Vec<Record>> {
    let journal = wal(path);
    let work = tempfile::tempdir()?;
    let copy = work.path().join("conversation.db");
    let fingerprint = |path: &Path| {
        fs::metadata(path)
            .ok()
            .map(|m| (m.len(), m.modified().ok()))
    };
    let before = (fingerprint(path), fingerprint(&journal));
    fs::copy(path, &copy)?;
    if before.1.is_some() {
        fs::copy(&journal, wal(&copy))?;
    }
    if before != (fingerprint(path), fingerprint(&journal)) {
        return Err(io::Error::other(
            "Conversation database changed during scan",
        ));
    }
    let db = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(io::Error::other)?;
    let fallback = db
        .query_row(
            "SELECT data FROM trajectory_metadata_blob LIMIT 1",
            [],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .ok()
        .and_then(|bytes| Fields::parse(&bytes)?.nested(2)?.timestamp())
        .or_else(|| i64::try_from(modified?.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok())
        .unwrap_or_default();
    let mut models = HashMap::new();
    let mut candidates = Vec::new();
    for (query, shape) in [
        (
            "SELECT data FROM gen_metadata ORDER BY rowid",
            Shape::Generation,
        ),
        (
            "SELECT metadata FROM steps WHERE metadata IS NOT NULL ORDER BY rowid",
            Shape::Step,
        ),
    ] {
        let Ok(mut stmt) = db.prepare(query) else {
            continue;
        };
        let rows = stmt
            .query_map([], |row| row.get::<_, Vec<u8>>(0))
            .map_err(io::Error::other)?;
        for bytes in rows.flatten() {
            candidates.extend(
                decode(&bytes, shape, fallback, &mut models)
                    .into_iter()
                    .flatten(),
            );
        }
    }
    Ok(candidates
        .into_iter()
        .map(
            |Candidate {
                 model_id,
                 mut record,
             }| {
                if record.model.is_none() {
                    record.model = match models.get(&model_id) {
                        Some(name) => name.clone(),
                        None => known_model(model_id).map(str::to_owned),
                    };
                }
                record.rate_model = record.model.as_deref().map(rate_model);
                record
            },
        )
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_committed_wal_without_modifying_agent_database() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("conversation.db");
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; CREATE TABLE gen_metadata (data BLOB);",
        ).unwrap();
        let mut body = vec![34, 10, 16, 12, 24, 7, 40, 3, 72, 4, 80, 6, 154, 1, 12];
        body.extend(b"gemini-3-pro");
        let mut row = vec![10, body.len() as u8];
        row.extend(body);
        connection
            .execute("INSERT INTO gen_metadata VALUES (?1)", [row])
            .unwrap();
        let wal_before = fs::read(wal(&path)).unwrap();
        let database_before = fs::read(&path).unwrap();
        let records = read(&path, Some(UNIX_EPOCH)).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].model.as_deref(), Some("gemini-3-pro"));
        assert_eq!(records[0].usage.input_tokens, Some(15));
        assert_eq!(records[0].usage.output_tokens, Some(10));
        assert_eq!(fs::read(wal(&path)).unwrap(), wal_before);
        assert_eq!(fs::read(path).unwrap(), database_before);
    }
}
