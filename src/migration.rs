//! Local rehearsal of trusted application SQL on a disposable SQLite copy.
use crate::sqlite_diff;
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{
    Connection, OpenFlags,
    config::DbConfig,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub const MAX_SCRIPT: u64 = 256 * 1024;
pub const MAX_DATABASE: u64 = 128 * 1024 * 1024;

fn authorize(ctx: AuthContext<'_>) -> Authorization {
    let allowed = match ctx.action {
        // `ALTER TABLE` can consult temporary schema bookkeeping internally.
        AuthAction::Read { .. } | AuthAction::Select | AuthAction::Recursive => true,
        AuthAction::CreateIndex { .. }
        | AuthAction::CreateTable { .. }
        | AuthAction::CreateTrigger { .. }
        | AuthAction::CreateView { .. }
        | AuthAction::Delete { .. }
        | AuthAction::DropIndex { .. }
        | AuthAction::DropTable { .. }
        | AuthAction::DropTrigger { .. }
        | AuthAction::DropView { .. }
        | AuthAction::Insert { .. }
        | AuthAction::Update { .. }
        | AuthAction::Reindex { .. } => ctx.database_name == Some("main"),
        AuthAction::AlterTable { database_name, .. } => database_name == "main",
        AuthAction::Function { function_name } => {
            !["load_extension", "readfile", "writefile", "fts3_tokenizer"]
                .iter()
                .any(|name| function_name.eq_ignore_ascii_case(name))
        }
        _ => false,
    };
    if allowed {
        Authorization::Allow
    } else {
        Authorization::Deny
    }
}

pub fn rehearse(staged: &Path, sql: &str) -> Result<Value> {
    let mut c = Connection::open_with_flags(
        staged,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    c.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    c.execute_batch("pragma trusted_schema=off; pragma foreign_keys=on;")?;
    c.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
    c.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_SCRIPT as i32)?;
    c.set_limit(Limit::SQLITE_LIMIT_LENGTH, 16 * 1024 * 1024)?;
    let page_size: i64 = c.pragma_query_value(None, "page_size", |r| r.get(0))?;
    ensure!(
        page_size > 0,
        "SQLite rehearsal could not determine page size"
    );
    let pages = (MAX_DATABASE + 32 * 1024 * 1024) as i64 / page_size;
    c.pragma_update(None, "max_page_count", pages)?;
    let started = Instant::now();
    let mut checks = 0u32;
    c.progress_handler(
        1000,
        Some(move || {
            checks += 1;
            checks >= 10_000 || started.elapsed() >= Duration::from_secs(5)
        }),
    )?;

    let before = sqlite_diff::schema(&c)?;
    c.execute_batch("BEGIN IMMEDIATE")?;
    c.authorizer(Some(authorize))?;
    let result = c.execute_batch(sql);
    c.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    if let Err(error) = result {
        if error.sqlite_error_code() == Some(rusqlite::ErrorCode::AuthorizationForStatementDenied) {
            bail!("migration attempted an operation not allowed in rehearsal");
        }
        // SQLite parser/constraint errors may contain SQL literals or data.
        bail!("migration failed or exceeded rehearsal limits; no changes applied to the project");
    }
    let check: String = c
        .query_row("PRAGMA main.quick_check(1)", [], |r| r.get(0))
        .map_err(|_| {
            anyhow::anyhow!("post-migration integrity check failed or exceeded rehearsal limits")
        })?;
    ensure!(
        check == "ok",
        "post-migration SQLite integrity check failed"
    );
    let has_foreign_key_error = c
        .prepare("PRAGMA main.foreign_key_check")?
        .query([])?
        .next()?
        .is_some();
    ensure!(
        !has_foreign_key_error,
        "post-migration foreign key check found a violation"
    );
    let after = sqlite_diff::schema(&c)?;
    c.progress_handler(0, None::<fn() -> bool>)?;
    c.execute_batch("ROLLBACK")
        .context("cannot roll back the disposable migration copy")?;
    Ok(
        json!({"schema_changes":sqlite_diff::schema_changes(&before, &after),"integrity_checked":true,
              "rolled_back":true,"source_modified":false,"sql_and_rows_returned":false}),
    )
}
