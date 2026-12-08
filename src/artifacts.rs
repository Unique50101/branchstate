//! SQLite uses its live backup API rather than copying the main file out from under WAL.

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{
    Connection, OpenFlags,
    backup::{Backup, StepResult},
};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const BACKUP_DEADLINE: Duration = Duration::from_secs(30);
const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_millis(250);
const RETRY_DELAY: Duration = Duration::from_millis(40);
const MAX_REVIEW_CATALOG: u64 = 256 * 1024 * 1024;

fn sidecars(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    ["-journal", "-wal", "-shm"].into_iter().map(|suffix| {
        let mut name = OsString::from(path.as_os_str());
        name.push(suffix);
        PathBuf::from(name)
    })
}

fn require_regular_database(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path).context("cannot read SQLite source metadata")?;
    ensure!(
        metadata.file_type().is_file(),
        "SQLite source must be a regular file, not a link"
    );
    // A zero-length file opens successfully in SQLite but has no durable database.
    ensure!(
        metadata.len() >= 100,
        "SQLite file has no complete database header"
    );
    for sidecar in sidecars(path) {
        match fs::symlink_metadata(sidecar) {
            Ok(metadata) => ensure!(
                metadata.file_type().is_file(),
                "SQLite journal files must be regular files, not links"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e).context("cannot inspect SQLite journal files"),
        }
    }
    Ok(())
}

// Keep the final name unresolved so SQLite can still reject a symlink at
// that boundary. On Unix, trusted project/temp parents can have an OS-level
// alias (for example macOS /var -> /private/var). SQLite NOFOLLOW rejects the
// alias unless the parent spelling is normalized first.
fn normalize_parent(path: &Path) -> Result<PathBuf> {
    #[cfg(unix)]
    {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let name = path
            .file_name()
            .context("SQLite database path must name a file")?;
        Ok(parent
            .canonicalize()
            .context("cannot resolve SQLite parent directory")?
            .join(name))
    }
    #[cfg(not(unix))]
    Ok(path.to_path_buf())
}

fn open_source(path: &Path) -> Result<Connection> {
    let path = normalize_parent(path)?;
    require_regular_database(&path)?;
    // Do not enable URI handling, immutable reads, shared cache, or READ_WRITE.
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .context("cannot open SQLite database read-only")?;
    connection.busy_timeout(SQLITE_BUSY_TIMEOUT)?;
    connection.pragma_update(None, "trusted_schema", false)?;
    Ok(connection)
}

fn quick_check(connection: &Connection) -> Result<()> {
    let outcome: String = connection
        .query_row("PRAGMA main.quick_check(1)", [], |row| row.get(0))
        .context("SQLite quick_check could not run")?;
    ensure!(
        outcome == "ok",
        "SQLite quick_check detected an integrity problem"
    );
    Ok(())
}

/// Check the structural integrity of a SQLite database. This does not certify
/// domain invariants or validate constraints outside the scope of quick_check.
pub fn verify_sqlite(path: &Path) -> Result<()> {
    quick_check(&open_source(path)?)
}

/// Open only a self-contained rollback-mode file, never a live WAL database.
/// Used for offline review of a previously exported BranchState catalog.
pub fn open_standalone_catalog(path: &Path) -> Result<Connection> {
    let path = normalize_parent(path)?;
    let metadata = crate::config::metadata(&path)?;
    ensure!(
        metadata.is_file() && (100..=MAX_REVIEW_CATALOG).contains(&metadata.len()),
        "metadata backup must be a regular SQLite file between 100 bytes and 256 MiB"
    );
    for sidecar in sidecars(&path) {
        match fs::symlink_metadata(sidecar) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Ok(_) => bail!("metadata backup must not have SQLite journal or WAL sidecars"),
            Err(e) => return Err(e).context("cannot inspect metadata backup sidecars"),
        }
    }
    let mut header = [0; 100];
    File::open(&path)?.read_exact(&mut header)?;
    ensure!(
        &header[..16] == b"SQLite format 3\0" && header[18..20] == [1, 1],
        "metadata backup must be a self-contained SQLite database in rollback mode"
    );
    let c = open_source(&path)?;
    c.pragma_update(None, "query_only", true)?;
    Ok(c)
}

/// Write a self-contained copy to a new file in the caller's private staging area.
/// The caller owns parent-directory validation, atomic publication, and durability
/// of directory entries. SQLite may use normal WAL shared-memory coordination when
/// reading a live source. It does not checkpoint or write to the source database.
pub fn capture_sqlite(source: &Path, destination: &Path) -> Result<()> {
    let source = open_source(source)?;
    let destination = normalize_parent(destination)?;
    let destination = destination.as_path();
    for sidecar in sidecars(destination) {
        match fs::symlink_metadata(sidecar) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Ok(_) => bail!("SQLite backup staging contains a pre-existing journal or sidecar"),
            Err(e) => return Err(e).context("cannot inspect SQLite backup staging"),
        }
    }

    // Reserve the name without overwriting a destination or following a final
    // symlink. Caller guarantees the staging directory is private and managed.
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(destination)
        .context("cannot create new SQLite backup")?;
    let outcome = (|| -> Result<()> {
        let mut target = Connection::open_with_flags(
            destination,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .context("cannot open SQLite backup staging database")?;
        target.busy_timeout(SQLITE_BUSY_TIMEOUT)?;
        target.pragma_update(None, "trusted_schema", false)?;

        {
            let backup =
                Backup::new(&source, &mut target).context("cannot start SQLite online backup")?;
            let start = Instant::now();
            loop {
                ensure!(
                    start.elapsed() < BACKUP_DEADLINE,
                    "SQLite backup timed out; close busy writers and retry"
                );
                match backup
                    .step(256)
                    .context("SQLite online backup step failed")?
                {
                    StepResult::Done => break,
                    StepResult::More => (),
                    StepResult::Busy | StepResult::Locked => thread::sleep(RETRY_DELAY),
                    _ => bail!("unexpected SQLite online backup step result"),
                }
            }
        }

        // Artifacts are single files. Explicitly ensure that the copy is not in
        // WAL mode and never relies on coordinated sidecar capture.
        let journal: String = target
            .query_row("PRAGMA main.journal_mode=DELETE", [], |row| row.get(0))
            .context("cannot make the SQLite copy self-contained")?;
        ensure!(
            journal.eq_ignore_ascii_case("delete"),
            "SQLite copy depends on journal state"
        );
        quick_check(&target)?;
        target
            .close()
            .map_err(|(_, error)| error)
            .context("could not close SQLite backup")?;
        for sidecar in sidecars(destination) {
            match fs::symlink_metadata(sidecar) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Ok(_) => bail!("SQLite backup unexpectedly left a journal sidecar"),
                Err(e) => return Err(e).context("cannot verify SQLite backup staging"),
            }
        }
        file.sync_all()
            .context("cannot flush SQLite backup to disk")?;
        Ok(())
    })();
    drop(file);
    if outcome.is_err() {
        // This name was created exclusively above. Leave journal handling to
        // SQLite and the caller's abandoned-staging cleanup.
        let _ = fs::remove_file(destination);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            loop {
                let path = std::env::temp_dir().join(format!(
                    "branchstate-sqlite-{}-{}",
                    std::process::id(),
                    COUNTER.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("cannot create test directory: {e}"),
                }
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn copies_committed_wal_and_excludes_uncommitted_records() -> Result<()> {
        let scratch = Scratch::new();
        let main = scratch.0.join("main.sqlite");
        let copy = scratch.0.join("copy.sqlite");
        let writer = Connection::open(&main)?;
        writer.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
            CREATE TABLE fixture (id INTEGER PRIMARY KEY, value TEXT UNIQUE NOT NULL);
            INSERT INTO fixture VALUES (1, 'committed');
            BEGIN IMMEDIATE; INSERT INTO fixture VALUES (2, 'uncommitted');",
        )?;
        let wal = scratch.0.join("main.sqlite-wal");
        ensure!(
            fs::metadata(wal)?.len() > 32,
            "WAL fixture did not produce committed frames"
        );

        capture_sqlite(&main, &copy)?;
        verify_sqlite(&copy)?;
        let branch = Connection::open(&copy)?;
        let row: (i64, String) = branch.query_row("SELECT id, value FROM fixture", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        assert_eq!(row, (1, "committed".to_string()));
        let count: i64 = branch.query_row("SELECT count(*) FROM fixture", [], |row| row.get(0))?;
        assert_eq!(count, 1);
        writer.execute_batch("ROLLBACK;")?;

        branch.execute("UPDATE fixture SET value='branch change' WHERE id=1", [])?;
        let original: String =
            writer.query_row("SELECT value FROM fixture WHERE id=1", [], |r| r.get(0))?;
        assert_eq!(original, "committed");
        let mode: String = writer.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        assert_eq!(mode, "wal");
        Ok(())
    }

    #[test]
    fn never_overwrites_preexisting_output() -> Result<()> {
        let scratch = Scratch::new();
        let source = scratch.0.join("source.sqlite");
        let target = scratch.0.join("output.sqlite");
        let writer = Connection::open(&source)?;
        writer.execute("CREATE TABLE t(x)", [])?;
        fs::write(&target, b"owned by caller")?;
        assert!(capture_sqlite(&source, &target).is_err());
        assert_eq!(fs::read(&target)?, b"owned by caller");
        Ok(())
    }

    #[test]
    fn corrupt_or_missing_source_cannot_publish_copy() -> Result<()> {
        let scratch = Scratch::new();
        let source = scratch.0.join("source.sqlite");
        let target = scratch.0.join("output.sqlite");
        assert!(capture_sqlite(&source, &target).is_err());
        fs::write(&source, [0x44; 1024])?;
        assert!(verify_sqlite(&source).is_err());
        assert!(capture_sqlite(&source, &target).is_err());
        assert!(!target.exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_database_and_sidecar() -> Result<()> {
        let scratch = Scratch::new();
        let source = scratch.0.join("source.sqlite");
        let target = scratch.0.join("output.sqlite");
        let alias = scratch.0.join("alias.sqlite");
        Connection::open(&source)?.execute("CREATE TABLE t(x)", [])?;
        std::os::unix::fs::symlink(&source, &alias)?;
        assert!(verify_sqlite(&alias).is_err());
        std::os::unix::fs::symlink(&source, scratch.0.join("source.sqlite-wal"))?;
        assert!(capture_sqlite(&source, &target).is_err());
        assert!(!target.exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn canonical_parent_aliases_work_without_allowing_database_symlinks() -> Result<()> {
        let parent = tempfile::tempdir()?;
        let real = parent.path().join("real");
        let alias = parent.path().join("alias");
        fs::create_dir(&real)?;
        std::os::unix::fs::symlink(&real, &alias)?;
        let primary = real.join("primary.sqlite");
        let live = Connection::open(&primary)?;
        live.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE records(id INTEGER PRIMARY KEY); INSERT INTO records VALUES(42);")?;
        let copy = alias.join("backup.sqlite");
        capture_sqlite(&alias.join("primary.sqlite"), &copy)?;
        verify_sqlite(&copy)?;
        let stored = Connection::open(real.join("backup.sqlite"))?;
        let number: i64 = stored.query_row("SELECT id FROM records", [], |r| r.get(0))?;
        assert_eq!(number, 42);
        std::os::unix::fs::symlink(&primary, real.join("not-a-regular-source.sqlite"))?;
        assert!(verify_sqlite(&alias.join("not-a-regular-source.sqlite")).is_err());
        Ok(())
    }
}
