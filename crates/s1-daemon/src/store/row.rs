use rusqlite::types::Type;
use rusqlite::{Connection, Params, Row};
use serde::de::DeserializeOwned;

use super::StoreResult;

#[derive(Debug, thiserror::Error)]
#[error("unknown stored value {0:?}")]
struct UnknownValue(String);

pub(super) fn list<T, P: Params>(
    conn: &Connection,
    sql: &str,
    params: P,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> StoreResult<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, map)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(super) fn ids<T: From<String>, P: Params>(
    conn: &Connection,
    sql: &str,
    params: P,
) -> StoreResult<Vec<T>> {
    list(conn, sql, params, |row| row.id(0))
}

pub(super) fn list_with<R, T, P: Params>(
    conn: &Connection,
    sql: &str,
    params: P,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<R>,
    mut finish: impl FnMut(R) -> StoreResult<Option<T>>,
) -> StoreResult<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let mut kept = Vec::new();
    for row in stmt.query_map(params, read)? {
        if let Some(value) = finish(row?)? {
            kept.push(value);
        }
    }
    Ok(kept)
}

pub(super) fn json_filter_map<T: DeserializeOwned, U, P: Params>(
    conn: &Connection,
    sql: &str,
    params: P,
    mut keep: impl FnMut(T) -> Option<U>,
) -> StoreResult<Vec<U>> {
    list_with(
        conn,
        sql,
        params,
        |row| row.get::<_, String>(0),
        |text| Ok(keep(serde_json::from_str(&text)?)),
    )
}

pub(super) fn json_list<T: DeserializeOwned, P: Params>(
    conn: &Connection,
    sql: &str,
    params: P,
) -> StoreResult<Vec<T>> {
    json_filter_map(conn, sql, params, Some)
}

fn parse_column<T>(index: usize, value: &str, parse: fn(&str) -> Option<T>) -> rusqlite::Result<T> {
    parse(value).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            Type::Text,
            Box::new(UnknownValue(value.to_owned())),
        )
    })
}

fn json_column<T: DeserializeOwned>(index: usize, text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text)
        .map_err(|err| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, err.into()))
}

pub(super) trait RowExt {
    fn id<T: From<String>>(&self, index: usize) -> rusqlite::Result<T>;
    fn id_opt<T: From<String>>(&self, index: usize) -> rusqlite::Result<Option<T>>;
    fn parsed<T>(&self, index: usize, parse: fn(&str) -> Option<T>) -> rusqlite::Result<T>;
    fn parsed_opt<T>(
        &self,
        index: usize,
        parse: fn(&str) -> Option<T>,
    ) -> rusqlite::Result<Option<T>>;
    fn json<T: DeserializeOwned>(&self, index: usize) -> rusqlite::Result<T>;
    fn json_opt<T: DeserializeOwned>(&self, index: usize) -> rusqlite::Result<Option<T>>;
    fn unsigned(&self, index: usize) -> rusqlite::Result<u64>;
}

impl RowExt for Row<'_> {
    fn id<T: From<String>>(&self, index: usize) -> rusqlite::Result<T> {
        self.get::<_, String>(index).map(T::from)
    }

    fn id_opt<T: From<String>>(&self, index: usize) -> rusqlite::Result<Option<T>> {
        Ok(self.get::<_, Option<String>>(index)?.map(T::from))
    }

    fn parsed<T>(&self, index: usize, parse: fn(&str) -> Option<T>) -> rusqlite::Result<T> {
        parse_column(index, &self.get::<_, String>(index)?, parse)
    }

    fn parsed_opt<T>(
        &self,
        index: usize,
        parse: fn(&str) -> Option<T>,
    ) -> rusqlite::Result<Option<T>> {
        self.get::<_, Option<String>>(index)?
            .map(|value| parse_column(index, &value, parse))
            .transpose()
    }

    fn json<T: DeserializeOwned>(&self, index: usize) -> rusqlite::Result<T> {
        json_column(index, &self.get::<_, String>(index)?)
    }

    fn json_opt<T: DeserializeOwned>(&self, index: usize) -> rusqlite::Result<Option<T>> {
        self.get::<_, Option<String>>(index)?
            .map(|text| json_column(index, &text))
            .transpose()
    }

    fn unsigned(&self, index: usize) -> rusqlite::Result<u64> {
        Ok(from_db(self.get::<_, i64>(index)?))
    }
}

pub(super) fn to_db(value: u64) -> i64 {
    value as i64
}

pub(super) fn from_db(value: i64) -> u64 {
    value as u64
}
