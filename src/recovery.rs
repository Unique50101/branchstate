//! Read-only examination of the private working directory, without walking its contents.
use crate::{
    config::{self, Config},
    engine::valid_uuid,
};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

const LIMIT: usize = 20_000;

pub fn inventory(db: &Connection, cfg: &Config, work: &Path) -> Result<Value> {
    let mut refs = BTreeMap::<String, Vec<Value>>::new();
    let mut problems = Vec::new();
    let mut add = |generation: String, owner: Value| {
        if valid_uuid(&generation) {
            refs.entry(generation).or_default().push(owner);
        } else {
            problems.push(json!({"owner":owner,"reason":"invalid-generation"}));
        }
    };
    let mut stmt = db.prepare(
        "select b.name,b.generation,exists(select 1 from settings where key='archived:' || b.id and val='true')
         from branches b where b.name != 'main' order by b.name limit 20001",
    )?;
    for (i, row) in stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?
        .enumerate()
    {
        ensure!(
            i < LIMIT,
            "working-directory inventory exceeds branch limit"
        );
        let (name, generation, archived) = row?;
        config::id(&name)?;
        add(
            generation,
            json!({"kind":"branch","name":name,"archived":archived}),
        );
    }
    for name in cfg
        .resources
        .iter()
        .filter(|(_, r)| r.adapter.service())
        .map(|(name, _)| name)
    {
        let generation: Option<String> = db
            .query_row(
                "select val from settings where key=?1",
                [format!("service:{name}")],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(generation) = generation {
            add(generation, json!({"kind":"native-service","name":name}));
        }
    }

    // Only managed UUID directory names are eligible to be reported as working
    // generations. Unknown names are counted, never returned or traversed.
    let mut entries = BTreeMap::new();
    let mut unexpected = 0usize;
    for (i, entry) in fs::read_dir(work)?.enumerate() {
        ensure!(i < LIMIT, "working-directory inventory exceeds entry limit");
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            unexpected += 1;
            continue;
        };
        if !valid_uuid(&name) {
            unexpected += 1;
            continue;
        }
        let is_dir = config::metadata(&entry.path()).is_ok_and(|m| m.is_dir());
        entries.insert(name, is_dir);
    }
    let mut present = 0usize;
    for (generation, owners) in refs {
        let directory = entries.remove(&generation);
        let reason = match (owners.len(), directory) {
            (1, Some(true)) => {
                present += 1;
                continue;
            }
            (_, Some(false)) => "unsafe-entry",
            (_, None) => "missing",
            (_, Some(true)) => "shared-generation",
        };
        problems.push(json!({"generation":generation,"owners":owners,"reason":reason}));
    }

    let mut stmt = db.prepare("select kind,status from operations where id=?1")?;
    let mut unreferenced = Vec::new();
    for (generation, is_dir) in entries {
        if !is_dir {
            unexpected += 1;
            continue;
        }
        let op = stmt
            .query_row([&generation], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .optional()?;
        let classification = match op
            .as_ref()
            .map(|(kind, status)| (kind.as_str(), status.as_str()))
        {
            Some(("branch-create" | "restore" | "service-provision", "running")) => {
                "interrupted-staging"
            }
            Some(("branch-create" | "restore" | "service-provision", "failed" | "aborted")) => {
                "retained-staging"
            }
            _ => "unclassified",
        };
        unreferenced.push(json!({"generation":generation,"classification":classification}));
    }
    Ok(
        json!({"owned_directories_present":present,"working_directory_problems":problems,
              "unreferenced_directories":unreferenced,"unexpected_entries":unexpected,"changes_made":false,
              "scope":"directory presence only; no children opened, no service health check, no deletion"}),
    )
}
