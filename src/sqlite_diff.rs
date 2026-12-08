use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const ROW_LIMIT: usize = 100_000;

fn open(p: &Path) -> Result<Connection> {
    let c = Connection::open_with_flags(
        p,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    Ok(c)
}

type Schema = BTreeMap<(String, String), String>;

pub fn schema(c: &Connection) -> Result<Schema> {
    let mut stmt=c.prepare("select type,name,sql from sqlite_schema where sql is not null and name not glob 'sqlite_*' order by type,name limit 10001")?;
    let mut result = BTreeMap::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        ensure!(result.len() < 10000, "schema object limit exceeded");
        let sql: String = r.get(2)?;
        ensure!(sql.len() <= 1024 * 1024, "schema definition exceeds limit");
        result.insert((r.get(0)?, r.get(1)?), sql);
    }
    Ok(result)
}

pub fn compare(a: &Path, b: &Path, table: Option<&str>) -> Result<Value> {
    let c1 = open(a)?;
    let c2 = open(b)?;
    if let Some(t) = table {
        let a = table_rows(&c1, t)?;
        let b = table_rows(&c2, t)?;
        ensure!(
            a.0 == b.0,
            "table columns or primary keys differ; compare schema first"
        );
        let added = b.1.keys().filter(|k| !a.1.contains_key(*k)).count();
        let removed = a.1.keys().filter(|k| !b.1.contains_key(*k)).count();
        let changed =
            a.1.iter()
                .filter(|(k, v)| b.1.get(*k).is_some_and(|w| w != *v))
                .count();
        return Ok(
            json!({"table":t,"before_rows":a.1.len(),"after_rows":b.1.len(),"added":added,"removed":removed,"changed":changed,"row_values_returned":false}),
        );
    }
    let changes = schema_changes(&schema(&c1)?, &schema(&c2)?);
    Ok(
        json!({"changes":changes,"definitions_returned":false,"comparison":"stored SQLite schema SQL; formatting-only differences may appear as modified"}),
    )
}

pub fn schema_changes(a: &Schema, b: &Schema) -> Vec<Value> {
    a.keys().chain(b.keys()).collect::<BTreeSet<_>>().into_iter().filter_map(|k|{
        let x=a.get(k);let y=b.get(k);
        if x==y{return None;}
        Some(json!({"type":k.0,"name":k.1,"change":if x.is_none(){"added"}else if y.is_none(){"removed"}else{"modified"}}))
    }).collect()
}

type Shape = Vec<(String, i64)>;
type DigestMap = BTreeMap<[u8; 32], [u8; 32]>;

fn table_rows(c: &Connection, table: &str) -> Result<(Shape, DigestMap)> {
    ensure!(
        !table.is_empty() && table.len() <= 255,
        "invalid table name"
    );
    let is_ordinary: i64=c.query_row("select count(*) from pragma_table_list where schema='main' and type='table' and name=?1 and name not glob 'sqlite_*'",[table],|r|r.get(0))?;
    ensure!(is_ordinary == 1, "only ordinary user tables are supported");
    let mut stmt = c.prepare(
        "select name,pk,hidden from pragma_table_xinfo(?1,'main') order by cid limit 129",
    )?;
    let desc = stmt
        .query_map([table], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(
        !desc.is_empty() && desc.len() <= 128,
        "table exceeds supported column limit"
    );
    ensure!(
        desc.iter().all(|x| x.2 == 0),
        "generated or hidden columns are not supported for row comparison"
    );
    let mut primary = desc
        .iter()
        .enumerate()
        .filter_map(|(i, (_, pk, _))| (*pk > 0).then_some((*pk, i)))
        .collect::<Vec<_>>();
    primary.sort_unstable();
    ensure!(
        !primary.is_empty(),
        "table must have a declared primary key"
    );
    let cols = desc
        .iter()
        .map(|x| quoted(&x.0))
        .collect::<Vec<_>>()
        .join(",");
    let mut select = c.prepare(&format!(
        "select {cols} from main.{} limit {}",
        quoted(table),
        ROW_LIMIT + 1
    ))?;
    let mut rows = select.query([])?;
    let mut out = BTreeMap::new();
    while let Some(r) = rows.next()? {
        ensure!(
            out.len() < ROW_LIMIT,
            "table exceeds the 100,000-row comparison limit"
        );
        let mut k = Sha256::new();
        let mut row = Sha256::new();
        for (_, i) in &primary {
            let v = r.get_ref(*i)?;
            ensure!(
                v != ValueRef::Null,
                "NULL primary keys cannot be compared safely"
            );
            field(&mut k, v)?;
        }
        for i in 0..desc.len() {
            field(&mut row, r.get_ref(i)?)?;
        }
        ensure!(
            out.insert(k.finalize().into(), row.finalize().into())
                .is_none(),
            "duplicate primary key representation"
        );
    }
    Ok((desc.into_iter().map(|(n, k, _)| (n, k)).collect(), out))
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn field(hash: &mut Sha256, value: ValueRef<'_>) -> Result<()> {
    match value {
        ValueRef::Null => hash.update([0]),
        ValueRef::Integer(x) => {
            hash.update([1]);
            hash.update(x.to_le_bytes());
        }
        ValueRef::Real(x) => {
            hash.update([2]);
            hash.update(x.to_bits().to_le_bytes());
        }
        ValueRef::Text(x) | ValueRef::Blob(x) => {
            let n = u32::try_from(x.len()).context("value too large to compare")?;
            ensure!(
                n <= 8 * 1024 * 1024,
                "value exceeds row comparison size limit"
            );
            hash.update([if matches!(value, ValueRef::Text(_)) {
                3
            } else {
                4
            }]);
            hash.update(n.to_le_bytes());
            hash.update(x);
        }
    }
    Ok(())
}
