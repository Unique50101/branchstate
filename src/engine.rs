use crate::{
    artifacts,
    cas::{Cas, sync_dir},
    config::{self, Adapter, Config},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 20000;
const TOTAL: u64 = 4 * 1024 * 1024 * 1024;
const SQL: &str = "
create table settings(key text primary key, val text not null);
create table snapshots(id text primary key, name text unique not null, branch text not null, created integer not null, manifest text not null);
create table branches(id text primary key, name text unique not null, parent text, source_snapshot text references snapshots(id), generation text not null);
create table operations(id text primary key, kind text not null, target text not null, status text not null, started integer not null, finished integer);
pragma user_version=1;";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub resource: String,
    pub path: String,
    pub adapter: Adapter,
    pub hash: Option<String>,
    pub size: u64,
    pub executable: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub consistency: String,
    pub git_commit: Option<String>,
    pub entries: Vec<Entry>,
}

#[derive(Serialize, Clone)]
pub struct Branch {
    pub name: String,
    pub id: String,
    pub parent: Option<String>,
    pub source_snapshot: Option<String>,
    pub generation: String,
}

pub struct Engine {
    root: PathBuf,
    data: PathBuf,
    cfg: Config,
    pub db: Connection,
    cas: Cas,
    _lock: File,
}
fn uuid() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
pub(crate) fn valid_uuid(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn mkdir_private(p: &Path) -> Result<()> {
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(p)?;
    Ok(())
}

pub fn init(root: &Path, cfg_file: &Path) -> Result<Value> {
    let root = root.canonicalize()?;
    let cfg = Config::parse(cfg_file)?;
    let data = root.join(".branchstate");
    mkdir_private(&data)
        .context("initialize a new .branchstate directory (existing state is never overwritten)")?;
    for s in ["objects", "work"] {
        mkdir_private(&data.join(s))?;
    }
    let lp = data.join("lock");
    OpenOptions::new().write(true).create_new(true).open(&lp)?;
    let mut db = Connection::open(data.join("meta.sqlite3"))?;
    let tx = db.transaction()?;
    tx.execute_batch(SQL)?;
    let pid = uuid();
    tx.execute("insert into settings values ('project_id',?1),('project_name',?2),('active','main'),('resources',?3)",params![pid,cfg.project.name,serde_json::to_string(&cfg.resources)?])?;
    tx.execute(
        "insert into branches values (?1,'main',null,null,'source')",
        [uuid()],
    )?;
    tx.commit()?;
    sync_dir(&data)?;
    sync_dir(&root)?;
    Ok(json!({"project":cfg.project.name,"id":pid,"active":"main"}))
}

fn safe_dir(p: &Path) -> Result<()> {
    ensure!(
        config::metadata(p)?.is_dir(),
        "expected an owned directory: {}",
        p.display()
    );
    Ok(())
}

impl Engine {
    pub fn open(root: &Path, cfg_file: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let cfg = Config::parse(cfg_file)?;
        let data = root.join(".branchstate");
        safe_dir(&data).context("run branchstate init first")?;
        for s in ["objects", "work"] {
            safe_dir(&data.join(s))?;
        }
        for s in ["lock", "meta.sqlite3"] {
            ensure!(
                config::metadata(&data.join(s))?.is_file(),
                "unsafe state file"
            );
        }
        for s in [
            "meta.sqlite3-journal",
            "meta.sqlite3-wal",
            "meta.sqlite3-shm",
        ] {
            let p = data.join(s);
            match fs::symlink_metadata(&p) {
                Ok(_) => ensure!(config::metadata(&p)?.is_file(), "unsafe metadata sidecar"),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .open(data.join("lock"))?;
        fs2::FileExt::try_lock_exclusive(&lock)
            .context("another BranchState operation is active")?;
        let db = Connection::open_with_flags(
            data.join("meta.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        db.execute_batch("pragma foreign_keys=on; pragma synchronous=FULL;")?;
        ensure!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == 1,
            "unsupported metadata version"
        );
        let e = Self {
            root,
            data: data.clone(),
            cfg,
            db,
            cas: Cas(data.join("objects")),
            _lock: lock,
        };
        ensure!(
            e.get("project_name")? == e.cfg.project.name
                && e.get("resources")? == serde_json::to_string(&e.cfg.resources)?,
            "configuration changed after project initialization; use the original resource configuration (config migrations aren't supported)"
        );
        Ok(e)
    }
    fn get(&self, key: &str) -> Result<String> {
        catalog_setting(&self.db, key)
    }
    pub fn active(&self) -> Result<String> {
        self.get("active")
    }
    fn read_journal(&self) -> Result<Vec<Value>> {
        let mut s=self.db.prepare("select id,kind,target,status,started,finished from operations order by rowid desc limit 200")?;
        let rows=s.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"target":r.get::<_,String>(2)?,"status":r.get::<_,String>(3)?,"started":r.get::<_,i64>(4)?,"finished":r.get::<_,Option<i64>>(5)?})))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    fn branch_record(&self, name: &str) -> Result<Branch> {
        catalog_branch(&self.db, name)
    }

    fn is_archived(&self, branch: &Branch) -> Result<bool> {
        catalog_is_archived(&self.db, branch)
    }

    pub fn branch(&self, name: &str) -> Result<Branch> {
        live_catalog_branch(&self.db, name)
    }

    pub fn branches(&self) -> Result<Vec<Branch>> {
        self.branches_by_archived(false)
    }

    pub fn branches_by_archived(&self, archived: bool) -> Result<Vec<Branch>> {
        let mut stmt = self.db.prepare(
            "select name,id,parent,source_snapshot,generation from branches b
             where exists (select 1 from settings where key='archived:' || b.id and val='true')=?1
             order by rowid",
        )?;
        Ok(stmt
            .query_map([archived], row_branch)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn archive_branch(&mut self, name: &str, archive: bool) -> Result<Value> {
        let branch = self.branch_record(name)?;
        if archive {
            ensure!(
                !self.is_protected(&branch)?,
                "protected branch cannot be archived"
            );
            ensure!(
                self.active()? != name,
                "active branch cannot be archived; check out another branch first"
            );
        }
        if self.is_archived(&branch)? == archive {
            return Ok(json!({"name":name,"archived":archive,"changed":false}));
        }
        let op = self.begin(
            if archive {
                "branch-archive"
            } else {
                "branch-unarchive"
            },
            name,
        )?;
        let result = (|| {
            let tx = self.db.transaction()?;
            let key = format!("archived:{}", branch.id);
            if archive {
                tx.execute("insert into settings(key,val) values (?1,'true')", [key])?;
            } else {
                tx.execute("delete from settings where key=?1", [key])?;
            }
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(
                json!({"name":name,"id":branch.id,"archived":archive,"changed":true,"data_retained":true}),
            )
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }

    pub fn provision_service(&mut self, id: &str) -> Result<Value> {
        config::id(id)?;
        let r = self.cfg.resources.get(id).context("unknown resource")?;
        ensure!(
            r.adapter.service(),
            "resource is not a managed native service"
        );
        let kind = r.adapter;
        let existing: i64 = self.db.query_row(
            "select count(*) from settings where key=?1",
            [format!("service:{id}")],
            |r| r.get(0),
        )?;
        ensure!(existing == 0, "resource already provisioned");
        let base = self.data.join("work");
        let op = self.begin("service-provision", id)?;
        let result = (|| {
            let temp = base.join(&op);
            crate::services::provision(&temp, kind)?;
            sync_dir(&base)?;
            let tx = self.db.transaction()?;
            tx.execute(
                "insert into settings(key,val) values (?1,?2)",
                params![format!("service:{id}"), op],
            )?;
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(json!({"resource":id,"adapter":kind,"branch":"main","provisioned":true}))
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }

    pub fn service_target(&self, branch: &str, id: &str) -> Result<(PathBuf, Adapter)> {
        config::id(id)?;
        self.clean_journal()?;
        let adapter = self
            .cfg
            .resources
            .get(id)
            .context("unknown resource")?
            .adapter;
        ensure!(
            adapter.service(),
            "resource is not a managed native service"
        );
        Ok((self.path_for(&self.branch(branch)?, id)?, adapter))
    }

    fn path_for(&self, branch: &Branch, id: &str) -> Result<PathBuf> {
        let r = &self.cfg.resources[id];
        if branch.generation == "source" {
            if r.adapter.service() {
                let generation = self
                    .get(&format!("service:{id}"))
                    .context("run service provision for this resource first")?;
                ensure!(
                    valid_uuid(&generation),
                    "invalid managed service generation"
                );
                let p = self.data.join("work").join(generation);
                safe_dir(&p)?;
                return Ok(p);
            }
            return config::scoped(&self.root, &r.path);
        }
        ensure!(
            valid_uuid(&branch.generation),
            "invalid generation identifier"
        );
        let base = self.data.join("work").join(&branch.generation);
        safe_dir(&base)?;
        let p = base.join(if r.adapter == Adapter::Sqlite {
            format!("{id}.sqlite3")
        } else {
            id.to_owned()
        });
        config::metadata(&p)?;
        Ok(p)
    }
    pub fn inspect(&self, name: &str) -> Result<Value> {
        let branch = self.branch(name)?;
        let resource_paths = self
            .cfg
            .resources
            .keys()
            .map(|id| Ok((id.clone(), self.path_for(&branch, id)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        Ok(
            json!({"branch":branch,"resources":resource_paths,"protected":self.is_protected(&branch)?,"isolation":"separate paths; not a process sandbox"}),
        )
    }
    /// Derive a stable namespace from the catalog rather than shell, Git, or user input.
    fn compose_project(&self, name: &str) -> Result<(Branch, String)> {
        let branch = self.branch(name)?;
        ensure!(
            branch.name != "main" && branch.generation != "source",
            "Compose planning requires an isolated branch; main is not eligible"
        );
        let project_id = self.get("project_id")?;
        ensure!(
            valid_uuid(&project_id) && valid_uuid(&branch.id) && valid_uuid(&branch.generation),
            "invalid project, branch, or generation identifier"
        );
        self.clean_journal()?;
        safe_dir(&self.data.join("work").join(&branch.generation))?;
        // Only lower-case hex, prefixed by a letter. The fixed-width inputs make
        // this unambiguous and independent of both project and branch display names.
        let digest = Sha256::digest(format!("branchstate-compose-v1:{project_id}:{}", branch.id));
        let compose_name = format!("bs-{:x}", digest)[..43].to_owned();
        Ok((branch, compose_name))
    }
    pub fn compose_plan(&self, name: &str) -> Result<Value> {
        let (branch, compose_name) = self.compose_project(name)?;
        let resources = self
            .cfg
            .order()?
            .iter()
            .map(|id| json!({"resource":id,"adapter":self.cfg.resources[id].adapter}))
            .collect::<Vec<_>>();
        Ok(
            json!({"branch":branch.name,"project_name":compose_name,"resources":resources,"docker_invoked":false,"compose_file_written":false,"scope":"namespace preview only; mounts, containers, and service isolation are not configured"}),
        )
    }
    pub fn compose_render(
        &self,
        name: &str,
        image: &str,
        user: &str,
        resources: &[String],
    ) -> Result<Value> {
        let (branch, compose_name) = self.compose_project(name)?;
        Self::verify_branch_catalog(&self.db, &self.active()?)?;
        ensure!(
            !resources.is_empty() && resources.len() <= 64,
            "select between 1 and 64 local-files mounts"
        );
        let mut bindings = BTreeMap::new();
        for id in resources {
            config::id(id)?;
            let resource = self
                .cfg
                .resources
                .get(id)
                .context("unknown Compose mount resource")?;
            ensure!(
                resource.adapter == Adapter::LocalFiles,
                "only local-files directories may be mounted"
            );
            let path = self.path_for(&branch, id)?;
            safe_dir(&path)?;
            ensure!(
                bindings.insert(id.clone(), path).is_none(),
                "duplicate Compose mount resource"
            );
        }
        crate::compose::render(
            &compose_name,
            image,
            user,
            &bindings.into_iter().collect::<Vec<_>>(),
        )
    }
    fn clean_journal(&self) -> Result<()> {
        let n: i64 = self.db.query_row(
            "select count(*) from operations where status='running'",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            n == 0,
            "interrupted operation: run recover list, then recover abort <id>"
        );
        Ok(())
    }
    fn begin(&self, kind: &str, target: &str) -> Result<String> {
        self.clean_journal()?;
        let id = uuid();
        self.db.execute(
            "insert into operations(id,kind,target,status,started) values (?1,?2,?3,'running',?4)",
            params![id, kind, target, now()],
        )?;
        Ok(id)
    }
    fn failed(&self, op: &str) {
        let _ = self.db.execute(
            "update operations set status='failed',finished=?2 where id=?1 and status='running'",
            params![op, now()],
        );
    }
    pub fn journal(&self) -> Result<Value> {
        Ok(json!(self.read_journal()?))
    }
    pub fn recovery_inventory(&self) -> Result<Value> {
        crate::recovery::inventory(&self.db, &self.cfg, &self.data.join("work"))
    }
    pub fn recover_preview(&self, op: &str) -> Result<Value> {
        ensure!(valid_uuid(op), "invalid operation identifier");
        let (kind, target) = self
            .db
            .query_row(
                "select kind,target from operations where id=?1 and status='running'",
                [op],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
            .context("no interrupted operation with that ID")?;
        let work = self.data.join("work").join(op);
        let working_directory = match fs::symlink_metadata(&work) {
            Ok(_) => {
                if config::metadata(&work).is_ok_and(|m| m.is_dir()) {
                    "directory present; retained without inspecting contents"
                } else {
                    "unexpected entry present; retained without following it"
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => "none at this operation ID",
            Err(e) => return Err(e).context("cannot inspect operation working directory"),
        };
        Ok(
            json!({"id":op,"kind":kind,"target":target,"status":"interrupted","working_directory":working_directory,"changes_made":false,"abort_effect":"record aborted status; preserve existing working files and snapshot objects"}),
        )
    }
    pub fn recover(&self, op: &str) -> Result<Value> {
        ensure!(valid_uuid(op), "invalid operation identifier");
        let n = self.db.execute(
            "update operations set status='aborted',finished=?2 where id=?1 and status='running'",
            params![op, now()],
        )?;
        ensure!(n == 1, "no interrupted operation with that ID");
        Ok(
            json!({"id":op,"status":"aborted","note":"published branches unchanged; unreferenced staging retained"}),
        )
    }
    fn capture(&self, b: &Branch) -> Result<Manifest> {
        let mut manifest = Manifest {
            version: 1,
            consistency: if self.cfg.resources.len() > 1 {
                "per-resource; not atomic across resources"
            } else {
                "single resource; filesystem needs quiesced writers"
            }
            .into(),
            git_commit: git(&self.root, "HEAD"),
            entries: vec![],
        };
        let mut total = 0;
        for id in self.cfg.order()? {
            let r = &self.cfg.resources[&id];
            let source = self.path_for(b, &id)?;
            match r.adapter {
                Adapter::LocalFiles => {
                    ensure!(
                        config::metadata(&source)?.is_dir(),
                        "local-files resource must be a directory: {id}"
                    );
                    self.capture_tree(
                        &id,
                        &source,
                        Path::new(""),
                        &mut manifest.entries,
                        &mut total,
                        0,
                    )?;
                }
                Adapter::Sqlite => {
                    ensure!(
                        config::metadata(&source)?.is_file(),
                        "SQLite resource must be a file: {id}"
                    );
                    for suffix in ["-wal", "-shm", "-journal"] {
                        let mut n = source.as_os_str().to_owned();
                        n.push(suffix);
                        let n = PathBuf::from(n);
                        match fs::symlink_metadata(&n) {
                            Ok(_) => {
                                ensure!(config::metadata(&n)?.is_file(), "unsafe SQLite sidecar")
                            }
                            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                            Err(e) => return Err(e.into()),
                        }
                    }
                    let temp = tempfile::tempdir_in(&self.data)?;
                    let dest = temp.path().join("snapshot.sqlite3");
                    artifacts::capture_sqlite(&source, &dest)?;
                    let (hash, size) = self.cas.put(&dest)?;
                    total = total.checked_add(size).context("snapshot size overflow")?;
                    ensure!(total <= TOTAL, "snapshot exceeds 4 GiB limit");
                    manifest.entries.push(Entry {
                        resource: id,
                        path: String::new(),
                        adapter: r.adapter,
                        hash: Some(hash),
                        size,
                        executable: false,
                    });
                }
                kind => {
                    let area = tempfile::tempdir_in(&self.data)?;
                    let backup = area.path().join("native.snapshot");
                    crate::services::capture(&source, &backup, kind)?;
                    crate::services::verify(&backup, kind)?;
                    let (hash, size) = self.cas.put(&backup)?;
                    total = total.checked_add(size).context("snapshot size overflow")?;
                    ensure!(total <= TOTAL, "snapshot exceeds 4 GiB limit");
                    manifest.entries.push(Entry {
                        resource: id,
                        path: String::new(),
                        adapter: kind,
                        hash: Some(hash),
                        size,
                        executable: false,
                    });
                }
            }
        }
        validate(&manifest, &self.cfg)?;
        Ok(manifest)
    }
    fn capture_tree(
        &self,
        id: &str,
        root: &Path,
        rel: &Path,
        entries: &mut Vec<Entry>,
        total: &mut u64,
        depth: usize,
    ) -> Result<()> {
        ensure!(
            depth <= 48 && entries.len() < LIMIT,
            "snapshot exceeds the depth or entry limit"
        );
        let p = root.join(rel);
        let m = config::metadata(&p)?;
        ensure!(
            m.is_file() || m.is_dir(),
            "only ordinary files and directories can be captured"
        );
        let portable = if rel.as_os_str().is_empty() {
            String::new()
        } else {
            config::path(rel)?;
            config::portable(rel)
        };
        let mut e = Entry {
            resource: id.into(),
            path: portable,
            adapter: Adapter::LocalFiles,
            hash: None,
            size: 0,
            executable: false,
        };
        if m.is_file() {
            ensure!(
                m.len() <= crate::cas::MAX,
                "file exceeds the 512 MiB artifact limit"
            );
            let (hash, size) = self.cas.put(&p)?;
            let after = config::metadata(&p)?;
            ensure!(
                after.len() == m.len() && size == m.len() && after.modified()? == m.modified()?,
                "file changed during capture; stop writers and retry"
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                e.executable = m.permissions().mode() & 0o100 != 0;
            }
            *total = total.checked_add(size).context("snapshot size overflow")?;
            ensure!(*total <= TOTAL, "snapshot exceeds 4 GiB limit");
            e.hash = Some(hash);
            e.size = size;
            entries.push(e);
        } else {
            entries.push(e);
            let mut names = vec![];
            for ent in fs::read_dir(&p)? {
                ensure!(names.len() < LIMIT, "directory contains too many entries");
                names.push(ent?.file_name());
            }
            names.sort();
            for n in names {
                self.capture_tree(id, root, &rel.join(n), entries, total, depth + 1)?;
            }
            ensure!(
                config::metadata(&p)?.modified()? == m.modified()?,
                "directory changed during capture; stop writers and retry"
            );
        }
        Ok(())
    }
    pub fn snapshot(&mut self, branch: &str, name: &str, allow_nonatomic: bool) -> Result<Value> {
        config::id(name)?;
        let b = self.branch(branch)?;
        ensure!(
            allow_nonatomic || self.cfg.resources.len() < 2,
            "multi-resource capture is not atomic; stop writers and pass --allow-nonatomic"
        );
        let exists: i64 = self.db.query_row(
            "select count(*) from snapshots where name=?1",
            [name],
            |r| r.get(0),
        )?;
        ensure!(exists == 0, "snapshot name already exists");
        let op = self.begin("snapshot", name)?;
        let result = (|| {
            let m = self.capture(&b)?;
            self.verify_manifest(&m)?;
            let tx = self.db.transaction()?;
            tx.execute(
                "insert into snapshots values (?1,?2,?3,?4,?5)",
                params![op, name, branch, now(), serde_json::to_string(&m)?],
            )?;
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(
                json!({"id":op,"name":name,"verified":true,"consistency":m.consistency,"entries":m.entries.len(),"bytes":m.entries.iter().map(|e|e.size).sum::<u64>()}),
            )
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }
    fn load(&self, name: &str) -> Result<(String, String, Manifest)> {
        self.load_catalog_snapshot(&self.db, name)
    }
    fn load_catalog_snapshot(
        &self,
        db: &Connection,
        name: &str,
    ) -> Result<(String, String, Manifest)> {
        config::id(name)?;
        let (a, b, c) = db
            .query_row(
                "select id,branch,manifest from snapshots where name=?1",
                [name],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?
            .context("snapshot not found")?;
        let m = serde_json::from_str(&c).context("invalid stored manifest")?;
        validate(&m, &self.cfg)?;
        Ok((a, b, m))
    }
    pub fn snap_inspect(&self, name: &str) -> Result<Value> {
        let (id, b, m) = self.load(name)?;
        Ok(json!({"id":id,"branch":b,"name":name,"manifest":m}))
    }
    fn verify_manifest(&self, m: &Manifest) -> Result<()> {
        validate(m, &self.cfg)?;
        let mut seen = BTreeSet::new();
        for e in &m.entries {
            if let Some(h) = &e.hash
                && seen.insert((h, e.size))
            {
                self.cas.read(h, e.size, &mut io::sink())?;
            }
        }
        Ok(())
    }
    pub fn verify(&self, name: &str) -> Result<Value> {
        let (id, _, m) = self.load(name)?;
        self.verify_manifest(&m)?;
        Ok(json!({"id":id,"name":name,"verified":true,"entries":m.entries.len()}))
    }
    fn materialize(&self, m: &Manifest, generation: &str) -> Result<()> {
        self.verify_manifest(m)?;
        let root = self.data.join("work").join(generation);
        mkdir_private(&root)?;
        for e in &m.entries {
            let target = if e.adapter == Adapter::Sqlite {
                root.join(format!("{}.sqlite3", e.resource))
            } else if e.path.is_empty() {
                root.join(&e.resource)
            } else {
                root.join(&e.resource).join(&e.path)
            };
            if e.adapter.service() {
                let area = tempfile::tempdir_in(&self.data)?;
                let backup = area.path().join("native.snapshot");
                let mut f = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&backup)?;
                self.cas.read(
                    e.hash.as_deref().context("native artifact missing")?,
                    e.size,
                    &mut f,
                )?;
                f.sync_all()?;
                drop(f);
                crate::services::restore(&backup, &target, e.adapter)?;
                continue;
            }
            if let Some(h) = &e.hash {
                let mut f = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)?;
                self.cas.read(h, e.size, &mut f)?;
                #[cfg(unix)]
                if e.executable {
                    use std::os::unix::fs::PermissionsExt;
                    f.set_permissions(fs::Permissions::from_mode(0o700))?;
                }
                f.sync_all()?;
                if e.adapter == Adapter::Sqlite {
                    artifacts::verify_sqlite(&target)?;
                }
            } else {
                mkdir_private(&target)?;
            }
        }
        for e in m.entries.iter().rev().filter(|e| e.hash.is_none()) {
            let target = if e.path.is_empty() {
                root.join(&e.resource)
            } else {
                root.join(&e.resource).join(&e.path)
            };
            sync_dir(&target)?;
        }
        sync_dir(&root)?;
        sync_dir(&self.data.join("work"))?;
        Ok(())
    }
    fn is_protected(&self, branch: &Branch) -> Result<bool> {
        if branch.name == "main" {
            return Ok(true);
        }
        let n: i64 = self.db.query_row(
            "select count(*) from settings where key=?1 and val='true'",
            [format!("protected:{}", branch.id)],
            |r| r.get(0),
        )?;
        Ok(n == 1)
    }

    pub fn protect_branch(&mut self, name: &str) -> Result<Value> {
        let branch = self.branch(name)?;
        if self.is_protected(&branch)? {
            return Ok(json!({"name":name,"id":branch.id,"protected":true,"changed":false}));
        }
        let op = self.begin("branch-protect", name)?;
        let result = (|| {
            let tx = self.db.transaction()?;
            tx.execute(
                "insert into settings(key,val) values (?1,'true')",
                [format!("protected:{}", branch.id)],
            )?;
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(json!({"name":name,"id":branch.id,"protected":true,"changed":true}))
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }

    pub fn rename_branch(&mut self, old: &str, new: &str) -> Result<Value> {
        let branch = self.branch(old)?;
        config::id(new)?;
        ensure!(new != "imported", "reserved branch name");
        ensure!(
            !self.is_protected(&branch)?,
            "protected branch cannot be renamed"
        );
        let exists: i64 =
            self.db
                .query_row("select count(*) from branches where name=?1", [new], |r| {
                    r.get(0)
                })?;
        ensure!(exists == 0, "branch name already exists");
        let op = self.begin("branch-rename", old)?;
        let result = (|| {
            let tx = self.db.transaction()?;
            ensure!(
                tx.execute(
                    "update branches set name=?1 where id=?2",
                    params![new, branch.id]
                )? == 1,
                "branch not found"
            );
            tx.execute(
                "update branches set parent=?1 where parent=?2",
                params![new, old],
            )?;
            tx.execute(
                "update snapshots set branch=?1 where branch=?2",
                params![new, old],
            )?;
            tx.execute(
                "update settings set val=?1 where key='active' and val=?2",
                params![new, old],
            )?;
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(
                json!({"previous_name":old,"name":new,"id":branch.id,"generation":branch.generation}),
            )
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }

    pub fn branch_create(
        &mut self,
        name: &str,
        from: Option<&str>,
        snap: Option<&str>,
        allow_nonatomic: bool,
        kind: &str,
    ) -> Result<Value> {
        config::id(name)?;
        ensure!(name != "imported", "reserved branch name");
        let exists: i64 =
            self.db
                .query_row("select count(*) from branches where name=?1", [name], |r| {
                    r.get(0)
                })?;
        ensure!(
            name != "main" && exists == 0,
            "branch already exists or is protected"
        );
        self.clean_journal()?;
        let temporary;
        let snap = match snap {
            Some(s) => s,
            None => {
                let source = match from {
                    Some(x) => x.to_owned(),
                    None => self.active()?,
                };
                temporary = format!("base-{}", uuid());
                self.snapshot(&source, &temporary, allow_nonatomic)?;
                &temporary
            }
        };
        let (sid, parent, m) = self.load(snap)?;
        let op = self.begin(kind, name)?;
        let result = (|| {
            self.materialize(&m, &op)?;
            let tx = self.db.transaction()?;
            tx.execute(
                "insert into branches values (?1,?2,?3,?4,?5)",
                params![uuid(), name, parent, sid, op],
            )?;
            succeed(&tx, &op)?;
            tx.commit()?;
            self.inspect(name)
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }
    pub fn checkout(&self, branch: &str, preview: bool) -> Result<Value> {
        let state = self.inspect(branch)?;
        if !preview {
            self.clean_journal()?;
            self.db
                .execute("update settings set val=?1 where key='active'", [branch])?;
        }
        Ok(
            json!({"preview":preview,"environment":state,"git_changed":false,"env_files_changed":false}),
        )
    }
    pub fn diff(&self, a: &str, b: &str) -> Result<Value> {
        let (_, _, m1) = self.load(a)?;
        let (_, _, m2) = self.load(b)?;
        let groups = |m: Manifest| {
            m.entries
                .into_iter()
                .map(|e| ((e.resource.clone(), e.path.clone()), e))
                .collect::<BTreeMap<_, _>>()
        };
        let x = groups(m1);
        let y = groups(m2);
        let keys = x.keys().chain(y.keys()).collect::<BTreeSet<_>>();
        let entries=keys.into_iter().filter_map(|key| {
            let before=x.get(key);let after=y.get(key);
            if before==after{return None;}
            Some(json!({"resource":key.0,"path":key.1,"change":if before.is_none(){"added"}else if after.is_none(){"removed"}else{"modified"},"before":before,"after":after}))
        }).collect::<Vec<_>>();
        Ok(json!({"from":a,"to":b,"changes":entries,"database_diff":"artifact-level only"}))
    }
    pub fn sql_diff(
        &self,
        left: &str,
        right: &str,
        resource: &str,
        table: Option<&str>,
    ) -> Result<Value> {
        config::id(resource)?;
        let kind = self
            .cfg
            .resources
            .get(resource)
            .context("unknown SQL resource")?
            .adapter;
        ensure!(
            matches!(kind, Adapter::Sqlite | Adapter::Postgresql),
            "SQL diff requires an SQLite or PostgreSQL resource"
        );
        ensure!(
            kind != Adapter::Postgresql || table.is_none(),
            "PostgreSQL schema comparison does not support --table"
        );
        let temp = tempfile::tempdir_in(&self.data)?;
        let before = temp.path().join("before.snapshot");
        let after = temp.path().join("after.snapshot");
        for (name, path) in [(left, &before), (right, &after)] {
            let (_, _, m) = self.load(name)?;
            let entry = m
                .entries
                .iter()
                .find(|e| e.resource == resource && e.adapter == kind)
                .context("SQL resource missing from snapshot")?;
            let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
            self.cas.read(
                entry.hash.as_deref().context("SQL artifact missing")?,
                entry.size,
                &mut f,
            )?;
            f.sync_all()?;
        }
        if kind == Adapter::Sqlite {
            return crate::sqlite_diff::compare(&before, &after, table);
        }
        let changed = crate::services::pg_schema_changed(&before, &after)?;
        Ok(
            json!({"from":left,"to":right,"resource":resource,"adapter":kind,"schema_changed":changed,
                  "scope":"rendered schema comparison only; no table rows, DDL, ownership, grants, or comments"}),
        )
    }
    pub fn merge_preview(&self, base: &str, left: &str, right: &str) -> Result<Value> {
        let index = |m: Manifest| {
            m.entries
                .into_iter()
                .map(|e| ((e.resource.clone(), e.path.clone()), e))
                .collect::<BTreeMap<_, _>>()
        };
        let bases = index(self.load(base)?.2);
        let ours = index(self.load(left)?.2);
        let theirs = index(self.load(right)?.2);
        let keys = bases
            .keys()
            .chain(ours.keys())
            .chain(theirs.keys())
            .collect::<BTreeSet<_>>();
        let entries=keys.into_iter().filter_map(|k|{
            let b=bases.get(k); let o=ours.get(k); let t=theirs.get(k);
            if o==b && t==b{return None;}
            let class=if o==t{"same-change"}else if o==b{"right-only"}else if t==b{"left-only"}else{"conflict"};
            Some(json!({"resource":k.0,"path":k.1,"classification":class,"adapter":o.or(t).or(b).map(|e|e.adapter)}))
        }).collect::<Vec<_>>();
        let conflicts = entries
            .iter()
            .filter(|r| r["classification"] == "conflict")
            .count();
        Ok(
            json!({"base":base,"left":left,"right":right,"preview":true,"changes":entries,"conflicts":conflicts,"note":"artifact-level classifications only; no ancestry inference, structural conflict validation, or writes"}),
        )
    }
    pub fn rehearse_migration(
        &self,
        snapshot: &str,
        resource: &str,
        script: &Path,
    ) -> Result<Value> {
        config::id(resource)?;
        ensure!(
            self.cfg
                .resources
                .get(resource)
                .is_some_and(|r| r.adapter == Adapter::Sqlite),
            "migration rehearsal requires an SQLite resource"
        );
        let path = config::scoped(&self.root, script)?;
        let meta = config::metadata(&path)?;
        ensure!(
            meta.is_file() && (1..=crate::migration::MAX_SCRIPT).contains(&meta.len()),
            "migration script must be a nonempty project file no larger than 256 KiB"
        );
        let mut source = String::new();
        File::open(path)?
            .take(crate::migration::MAX_SCRIPT + 1)
            .read_to_string(&mut source)
            .context("migration script must be UTF-8")?;
        ensure!(
            !source.trim().is_empty() && source.len() as u64 <= crate::migration::MAX_SCRIPT,
            "migration script is empty or exceeds its size limit"
        );
        let (_, _, m) = self.load(snapshot)?;
        let entry = m
            .entries
            .iter()
            .find(|e| e.resource == resource && e.adapter == Adapter::Sqlite)
            .context("SQLite resource missing from snapshot")?;
        ensure!(
            entry.size <= crate::migration::MAX_DATABASE,
            "SQLite snapshot exceeds the 128 MiB rehearsal limit"
        );
        let area = tempfile::tempdir_in(&self.data)?;
        let database = area.path().join("rehearsal.sqlite3");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&database)?;
        self.cas.read(
            entry.hash.as_deref().context("SQLite artifact missing")?,
            entry.size,
            &mut file,
        )?;
        drop(file);
        let mut result = crate::migration::rehearse(&database, &source)?;
        result["snapshot"] = json!(snapshot);
        result["resource"] = json!(resource);
        Ok(result)
    }
    fn snapshot_pinned(&self, id: &str) -> Result<bool> {
        let found: i64 = self.db.query_row(
            "select count(*) from settings where key=?1 and val='true'",
            [format!("pinned:{id}")],
            |r| r.get(0),
        )?;
        Ok(found == 1)
    }

    pub fn snapshot_pin(&mut self, name: &str, pin: bool) -> Result<Value> {
        let (id, _, _) = self.load(name)?;
        if self.snapshot_pinned(&id)? == pin {
            return Ok(json!({"name":name,"pinned":pin,"changed":false}));
        }
        let op = self.begin(
            if pin {
                "snapshot-pin"
            } else {
                "snapshot-unpin"
            },
            name,
        )?;
        let result = (|| {
            let tx = self.db.transaction()?;
            let key = format!("pinned:{id}");
            if pin {
                tx.execute("insert into settings(key,val) values (?1,'true')", [key])?;
            } else {
                tx.execute("delete from settings where key=?1", [key])?;
            }
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(json!({"name":name,"pinned":pin,"changed":true}))
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }

    pub fn retention_preview(&self, keep: usize) -> Result<Value> {
        ensure!(
            keep >= 1,
            "retention must keep at least one recent snapshot"
        );
        let mut query = self.db.prepare(
            "select s.name,
              exists(select 1 from settings where key='pinned:' || s.id and val='true'),
              exists(select 1 from branches where source_snapshot=s.id)
             from snapshots s order by s.rowid desc",
        )?;
        let rows = query.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?;
        let mut retained = vec![];
        let mut candidates = vec![];
        for (i, row) in rows.enumerate() {
            let (name, pinned, needed) = row?;
            let mut reasons = vec![];
            if i < keep {
                reasons.push("recent");
            }
            if pinned {
                reasons.push("pinned");
            }
            if needed {
                reasons.push("branch-reference");
            }
            if reasons.is_empty() {
                candidates.push(name);
            } else {
                retained.push(json!({"name":name,"reasons":reasons}));
            }
        }
        Ok(
            json!({"dry_run":true,"keep_recent":keep,"candidates":candidates,"retained":retained,"deleted":0}),
        )
    }

    pub fn snapshot_delete(&mut self, name: &str) -> Result<Value> {
        let (id, _, _) = self.load(name)?;
        ensure!(
            !self.snapshot_pinned(&id)?,
            "snapshot is pinned; unpin it before deleting"
        );
        let n: i64 = self.db.query_row(
            "select count(*) from branches where source_snapshot=?1",
            [&id],
            |r| r.get(0),
        )?;
        ensure!(n == 0, "snapshot is referenced by a branch");
        let op = self.begin("snapshot-delete", name)?;
        let result = (|| {
            let tx = self.db.transaction()?;
            ensure!(
                tx.execute("delete from snapshots where id=?1", [&id])? == 1,
                "snapshot not found"
            );
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(json!({"name":name,"deleted":true,"objects_retained":true}))
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }
    pub fn export_snapshot(&self, name: &str, out: &Path) -> Result<Value> {
        let out = self.external_output(out)?;
        let (id, _, m) = self.load(name)?;
        ensure!(
            !m.entries.iter().any(|e| e.adapter.service()),
            "portable native service dumps are not supported"
        );
        self.verify_manifest(&m)?;
        let n = crate::portable::export(&self.cas, &m, &out)?;
        Ok(json!({"id":id,"name":name,"path":out,"bytes":n,"plaintext":true}))
    }

    pub fn import_snapshot(&mut self, name: &str, input: &Path) -> Result<Value> {
        config::id(name)?;
        let exists: i64 = self.db.query_row(
            "select count(*) from snapshots where name=?1",
            [name],
            |r| r.get(0),
        )?;
        ensure!(exists == 0, "snapshot name already exists");
        let (f, m) = crate::portable::read_header(input)?;
        validate(&m, &self.cfg)?;
        ensure!(
            !m.entries.iter().any(|e| e.adapter.service()),
            "external native service dumps are not trusted and cannot be imported"
        );
        let op = self.begin("snapshot-import", name)?;
        let result = (|| {
            crate::portable::ingest(f, &m, &self.cas, &self.data)?;
            self.verify_manifest(&m)?;
            let tx = self.db.transaction()?;
            tx.execute(
                "insert into snapshots values (?1,?2,'imported',?3,?4)",
                params![op, name, now(), serde_json::to_string(&m)?],
            )?;
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(
                json!({"id":op,"name":name,"verified":true,"consistency":m.consistency,"entries":m.entries.len()}),
            )
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }

    pub fn snapshots(&self) -> Result<Vec<Value>> {
        let mut stmt = self
            .db
            .prepare("select id,name,branch,created,manifest from snapshots order by rowid desc")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut out = vec![];
        for row in rows {
            let (id, name, branch, created, manifest) = row?;
            let m: Manifest = serde_json::from_str(&manifest)?;
            validate(&m, &self.cfg)?;
            out.push(json!({"name":name,"id":id,"branch":branch,"created":created,"pinned":self.snapshot_pinned(&id)?,"consistency":m.consistency,"files":m.entries.iter().filter(|e|e.hash.is_some()).count(),"bytes":m.entries.iter().map(|e|e.size).sum::<u64>()}));
        }
        Ok(out)
    }
    fn external_output(&self, output: &Path) -> Result<PathBuf> {
        let name = output.file_name().context("output must name a file")?;
        let parent = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .canonicalize()
            .context("output directory was not found")?;
        let target = parent.join(name);
        ensure!(
            !casefolded_path_prefix(&target, &self.data.canonicalize()?),
            "output must be outside the managed state directory"
        );
        // Refuse to write private portable dumps into files that the next
        // checkpoint would capture, or to a missing live SQLite source name.
        for resource in self.cfg.resources.values().filter(|r| !r.adapter.service()) {
            let declared = self.root.join(&resource.path);
            let resolved = declared.canonicalize().ok().or_else(|| {
                Some(
                    declared
                        .parent()?
                        .canonicalize()
                        .ok()?
                        .join(declared.file_name()?),
                )
            });
            ensure!(
                !casefolded_path_prefix(&target, &declared)
                    && resolved
                        .as_ref()
                        .is_none_or(|base| !casefolded_path_prefix(&target, base)),
                "output must be outside configured source resources"
            );
        }
        Ok(target)
    }

    pub fn backup_metadata(&self, output: &Path) -> Result<Value> {
        let target = self.external_output(output)?;
        let parent = target
            .parent()
            .context("metadata backup output must name a file")?;
        match fs::symlink_metadata(&target) {
            Ok(_) => {
                anyhow::bail!("metadata backup destination exists; it will not be overwritten")
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e).context("cannot inspect metadata backup destination"),
        }
        let scratch = tempfile::tempdir_in(parent)?;
        let stage = scratch.path().join("metadata.sqlite3");
        artifacts::capture_sqlite(&self.data.join("meta.sqlite3"), &stage)?;
        let mut checked = File::open(&stage)?;
        let mut candidate = tempfile::NamedTempFile::new_in(parent)?;
        let bytes = io::copy(&mut checked, &mut candidate)?;
        candidate.as_file().sync_all()?;
        candidate
            .persist_noclobber(&target)
            .map_err(|e| e.error)
            .context("cannot publish metadata backup without overwriting the destination")?;
        sync_dir(parent)?;
        Ok(
            json!({"path":target,"bytes":bytes,"verified":true,"scope":"metadata only; snapshot objects and live resources are not included"}),
        )
    }

    fn verify_branch_catalog(db: &Connection, active: &str) -> Result<usize> {
        ensure!(
            valid_uuid(&catalog_setting(db, "project_id")?),
            "invalid project identifier"
        );
        live_catalog_branch(db, active).context("active branch is not available")?;
        let mut stmt = db.prepare(
            "select b.name,b.id,b.parent,b.source_snapshot,b.generation,s.branch
             from branches b left join snapshots s on s.id=b.source_snapshot",
        )?;
        let branches =
            stmt.query_map([], |r| Ok((row_branch(r)?, r.get::<_, Option<String>>(5)?)))?;
        let mut generations = BTreeSet::new();
        let mut parents = BTreeMap::new();
        for row in branches {
            let (branch, snapshot_origin) = row?;
            config::id(&branch.name).context("invalid stored branch name")?;
            ensure!(
                valid_uuid(&branch.id) && branch.name != "imported",
                "invalid branch identifier"
            );
            if branch.name == "main" {
                ensure!(
                    branch.generation == "source"
                        && branch.parent.is_none()
                        && branch.source_snapshot.is_none()
                        && !catalog_is_archived(db, &branch)?,
                    "invalid source branch record"
                );
            } else {
                ensure!(valid_uuid(&branch.generation), "invalid branch generation");
                ensure!(
                    generations.insert(branch.generation),
                    "branches share a working generation"
                );
                ensure!(
                    branch.source_snapshot.as_deref().is_some_and(valid_uuid)
                        && branch.parent.is_some()
                        && branch.parent == snapshot_origin,
                    "branch parent does not match its source snapshot"
                );
            }
            parents.insert(branch.name, branch.parent);
        }
        ensure!(parents.contains_key("main"), "source branch is missing");
        // A single parent exists for each managed branch. Walk all lineage
        // iteratively and reuse already checked paths, including archived branches.
        let mut checked = BTreeSet::new();
        for branch in parents.keys() {
            let mut path = BTreeSet::new();
            let mut next = Some(branch.as_str());
            while let Some(name) = next {
                if checked.contains(name) {
                    break;
                }
                ensure!(path.insert(name), "cycle in branch ancestry");
                next = parents
                    .get(name)
                    .context("branch parent is missing")?
                    .as_deref()
                    .filter(|parent| *parent != "imported");
            }
            checked.extend(path);
        }
        let bad_origins: i64 = db.query_row(
            "select count(*) from snapshots s where s.branch != 'imported'
             and not exists (select 1 from branches b where b.name=s.branch)",
            [],
            |r| r.get(0),
        )?;
        ensure!(bad_origins == 0, "snapshot has no originating branch");
        Ok(parents.len())
    }

    /// Read-only integrity inspection. Unreferenced objects are not live
    /// snapshot history, and intentionally are not treated as corruption.
    pub fn project_verify(&self) -> Result<Value> {
        self.verify_catalog(&self.db)
    }

    pub fn verify_metadata_backup(&self, input: &Path) -> Result<Value> {
        self.with_verified_metadata_backup(input, |_, mut result| {
            result["restored"] = json!(false);
            result["scope"] = json!(
                "backup catalog and referenced objects in this project; not a restore or a live resource check"
            );
            Ok(result)
        })
    }

    pub fn preview_metadata_restore(&self, input: &Path) -> Result<Value> {
        self.with_verified_metadata_backup(input, |backup, checked| {
            let current = self.active()?;
            Self::verify_branch_catalog(&self.db, &current)?;
            let mut missing_work = Vec::new();
            let has_directory = |generation: &str| {
                valid_uuid(generation)
                    && config::metadata(&self.data.join("work").join(generation))
                        .is_ok_and(|meta| meta.is_dir())
            };
            let mut stmt = backup.prepare("select name,generation from branches where name != 'main' order by name")?;
            for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let (branch, generation) = row?;
                if !has_directory(&generation) {
                    missing_work.push(json!({"kind":"branch","name":branch}));
                }
            }
            for (name, _) in self.cfg.resources.iter().filter(|(_, r)| r.adapter.service()) {
                let generation: Option<String> = backup.query_row(
                    "select val from settings where key=?1", [format!("service:{name}")], |r| r.get(0)
                ).optional()?;
                if generation.as_deref().is_some_and(|id| !has_directory(id)) {
                    missing_work.push(json!({"kind":"native-service","name":name}));
                }
            }
            Ok(json!({
                "restored":false,
                "active_branch":{"live":current,"backup":checked["active_branch"]},
                "branches":catalog_name_delta(&self.db, backup, "select id,name from branches order by name")?,
                "snapshots":catalog_name_delta(&self.db, backup, "select id,name from snapshots order by name")?,
                "backup_working_directories_unavailable":missing_work,
                "backup_interrupted_operations":checked["interrupted_operations"],
                "scope":"branch and snapshot names and directory presence only; not a restore, settings diff, or live resource check"
            }))
        })
    }

    fn with_verified_metadata_backup<T>(
        &self,
        input: &Path,
        inspect: impl FnOnce(&Connection, Value) -> Result<T>,
    ) -> Result<T> {
        let parent = input
            .parent()
            .context("metadata backup must name a file")?
            .canonicalize()?;
        ensure!(
            !parent.starts_with(self.data.canonicalize()?),
            "review a backup outside the managed state directory"
        );
        let connection = artifacts::open_standalone_catalog(input)?;
        // Keep all of the backup's queries on one coherent read snapshot.
        let candidate = connection.unchecked_transaction()?;
        let version: i64 = candidate.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(version == 1, "unsupported metadata backup version");
        let mut stmt = candidate.prepare(
            "select name,type from sqlite_schema where substr(name,1,7) != 'sqlite_' order by name",
        )?;
        let schema = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .take(5)
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(
            schema
                .iter()
                .map(|(name, kind)| (name.as_str(), kind.as_str()))
                .eq([
                    ("branches", "table"),
                    ("operations", "table"),
                    ("settings", "table"),
                    ("snapshots", "table")
                ]),
            "metadata backup does not have the expected catalog tables"
        );
        ensure!(
            catalog_setting(&candidate, "project_id")? == self.get("project_id")?,
            "metadata backup belongs to a different project"
        );
        ensure!(
            catalog_setting(&candidate, "project_name")? == self.cfg.project.name
                && catalog_setting(&candidate, "resources")?
                    == serde_json::to_string(&self.cfg.resources)?,
            "metadata backup resource configuration does not match"
        );
        let result = self
            .verify_catalog(&candidate)
            .context("metadata backup verification failed")?;
        inspect(&candidate, result)
    }

    fn verify_catalog(&self, db: &Connection) -> Result<Value> {
        let integrity: String = db
            .query_row("PRAGMA main.quick_check(1)", [], |r| r.get(0))
            .context("metadata integrity check failed")?;
        ensure!(integrity == "ok", "metadata integrity check failed");
        let broken: i64 =
            db.query_row("select count(*) from pragma_foreign_key_check", [], |r| {
                r.get(0)
            })?;
        ensure!(broken == 0, "metadata contains invalid snapshot references");
        let active = catalog_setting(db, "active")?;
        let branches_checked = Self::verify_branch_catalog(db, &active)?;
        let mut names = db.prepare("select name from snapshots order by rowid")?;
        let rows = names.query_map([], |r| r.get::<_, String>(0))?;
        let mut count = 0u64;
        let mut bytes = 0u64;
        let mut verified = BTreeMap::new();
        for name in rows {
            let name = name?;
            let (id, _, m) = self
                .load_catalog_snapshot(db, &name)
                .with_context(|| format!("verify manifest {name}"))?;
            ensure!(valid_uuid(&id), "invalid snapshot identifier");
            count += 1;
            for entry in m.entries {
                if let Some(h) = entry.hash {
                    match verified.entry(h) {
                        std::collections::btree_map::Entry::Occupied(e) => {
                            ensure!(*e.get() == entry.size, "conflicting object sizes")
                        }
                        std::collections::btree_map::Entry::Vacant(e) => {
                            self.cas
                                .read(e.key(), entry.size, &mut io::sink())
                                .with_context(|| {
                                    format!("verify referenced object in snapshot {name}")
                                })?;
                            bytes = bytes
                                .checked_add(entry.size)
                                .context("verified size overflow")?;
                            e.insert(entry.size);
                        }
                    }
                }
            }
        }
        let incomplete: i64 = db.query_row(
            "select count(*) from operations where status='running'",
            [],
            |r| r.get(0),
        )?;
        Ok(
            json!({"verified":true,"active_branch":active,"branches_checked":branches_checked,"snapshots":count,"unique_objects_checked":verified.len(),"logical_unique_bytes_checked":bytes,"interrupted_operations":incomplete,"scope":"SQLite metadata, branch ancestry and referenced objects; not live resource health or durability certification"}),
        )
    }

    pub fn storage(&self) -> Result<Value> {
        let objects = self.cas.objects()?;
        let snapshots = self.snapshots()?;
        let logical = snapshots
            .iter()
            .filter_map(|s| s["bytes"].as_u64())
            .sum::<u64>();
        Ok(
            json!({"objects":objects.len(),"stored_bytes":objects.iter().map(|o|o.1).sum::<u64>(),"referenced_logical_bytes":logical,"includes_unreferenced_objects":true}),
        )
    }
    fn unreferenced_objects(&self) -> Result<Vec<(String, u64)>> {
        self.clean_journal()?;
        let mut used = BTreeSet::new();
        for s in self.snapshots()? {
            let m = self
                .load(s["name"].as_str().context("invalid snapshot record")?)?
                .2;
            self.verify_manifest(&m)?;
            used.extend(m.entries.into_iter().filter_map(|e| e.hash));
        }
        Ok(self
            .cas
            .objects()?
            .into_iter()
            .filter(|(h, _)| !used.contains(h))
            .collect())
    }
    pub fn gc(&mut self, apply: bool) -> Result<Value> {
        let candidates = self.unreferenced_objects()?;
        let count = candidates.len();
        let bytes = candidates.iter().map(|o| o.1).sum::<u64>();
        if !apply {
            return Ok(
                json!({"dry_run":true,"unreferenced_objects":count,"reclaimable_bytes":bytes}),
            );
        }
        let op = self.begin("storage-gc", "objects")?;
        let result = (|| {
            for (h, _) in candidates {
                let p = self.data.join("objects").join(h);
                ensure!(config::metadata(&p)?.is_file(), "unsafe object type");
                fs::remove_file(p)?;
            }
            sync_dir(&self.data.join("objects"))?;
            let tx = self.db.transaction()?;
            succeed(&tx, &op)?;
            tx.commit()?;
            Ok(json!({"dry_run":false,"removed_objects":count,"reclaimed_bytes":bytes}))
        })();
        if result.is_err() {
            self.failed(&op);
        }
        result
    }
    pub fn status(&self) -> Result<Value> {
        Ok(
            json!({"project":{"name":self.cfg.project.name,"id":self.get("project_id")?},"active":self.active()?,"git_commit":git(&self.root,"HEAD"),"branches":self.branches()?,"archived_branches":self.branches_by_archived(true)?,"snapshots":self.snapshots()?,"operations":self.read_journal()?,"storage":self.storage()?}),
        )
    }
}

// Compare path components, not string prefixes, conservatively across
// case-sensitive and case-insensitive development filesystems.
fn casefolded_path_prefix(path: &Path, base: &Path) -> bool {
    let mut components = path.components();
    base.components().all(|prefix| {
        components.next().is_some_and(|current| {
            current == prefix
                || current.as_os_str().to_string_lossy().to_lowercase()
                    == prefix.as_os_str().to_string_lossy().to_lowercase()
        })
    })
}

fn catalog_setting(db: &Connection, key: &str) -> Result<String> {
    Ok(db.query_row("select val from settings where key=?1", [key], |r| r.get(0))?)
}

fn catalog_name_delta(live: &Connection, backup: &Connection, query: &str) -> Result<Value> {
    fn names(db: &Connection, query: &str) -> Result<BTreeMap<String, String>> {
        let mut stmt = db.prepare(query)?;
        Ok(stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    let live = names(live, query)?;
    let backup = names(backup, query)?;
    let mut live_only = live
        .iter()
        .filter_map(|(id, name)| (!backup.contains_key(id)).then_some(name))
        .collect::<Vec<_>>();
    let mut backup_only = backup
        .iter()
        .filter_map(|(id, name)| (!live.contains_key(id)).then_some(name))
        .collect::<Vec<_>>();
    let mut renamed = live
        .iter()
        .filter_map(|(id, name)| {
            let old = backup.get(id)?;
            (name != old).then_some((name, old))
        })
        .collect::<Vec<_>>();
    live_only.sort_unstable();
    backup_only.sort_unstable();
    renamed.sort_unstable();
    Ok(
        json!({"only_in_live":live_only,"only_in_backup":backup_only,
            "name_changes":renamed.into_iter().map(|(current, old)| json!({"live":current,"backup":old})).collect::<Vec<_>>()
        }),
    )
}

fn catalog_branch(db: &Connection, name: &str) -> Result<Branch> {
    config::id(name)?;
    db.query_row(
        "select name,id,parent,source_snapshot,generation from branches where name=?1",
        [name],
        row_branch,
    )
    .optional()?
    .context("branch not found")
}

fn catalog_is_archived(db: &Connection, branch: &Branch) -> Result<bool> {
    let n: i64 = db.query_row(
        "select count(*) from settings where key=?1 and val='true'",
        [format!("archived:{}", branch.id)],
        |r| r.get(0),
    )?;
    Ok(n == 1)
}

fn live_catalog_branch(db: &Connection, name: &str) -> Result<Branch> {
    let branch = catalog_branch(db, name)?;
    ensure!(
        !catalog_is_archived(db, &branch)?,
        "branch is archived; unarchive it first"
    );
    Ok(branch)
}

fn row_branch(r: &rusqlite::Row<'_>) -> rusqlite::Result<Branch> {
    Ok(Branch {
        name: r.get(0)?,
        id: r.get(1)?,
        parent: r.get(2)?,
        source_snapshot: r.get(3)?,
        generation: r.get(4)?,
    })
}
fn succeed(tx: &rusqlite::Transaction<'_>, op: &str) -> Result<()> {
    ensure!(
        tx.execute(
            "update operations set status='complete',finished=?2 where id=?1 and status='running'",
            params![op, now()]
        )? == 1,
        "operation journal inconsistent"
    );
    Ok(())
}

fn validate(m: &Manifest, cfg: &Config) -> Result<()> {
    ensure!(
        m.version == 1 && m.entries.len() <= LIMIT,
        "unsupported or oversized manifest"
    );
    ensure!(
        matches!(
            m.consistency.as_str(),
            "per-resource; not atomic across resources"
                | "single resource; filesystem needs quiesced writers"
        ),
        "unknown snapshot consistency class"
    );
    ensure!(
        m.git_commit
            .as_ref()
            .is_none_or(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())),
        "invalid snapshot Git identifier"
    );

    let mut seen = BTreeMap::new();
    let mut roots = BTreeSet::new();
    let mut total = 0u64;
    for e in &m.entries {
        let r = cfg
            .resources
            .get(&e.resource)
            .context("manifest references an unknown resource")?;
        ensure!(r.adapter == e.adapter, "manifest adapter mismatch");
        total = total
            .checked_add(e.size)
            .context("manifest size overflow")?;
        ensure!(
            total <= TOTAL && e.size <= crate::cas::MAX,
            "unsupported artifact size"
        );
        if let Some(h) = &e.hash {
            ensure!(
                h.len() == 64
                    && h.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "invalid artifact hash"
            );
        } else {
            ensure!(e.size == 0 && !e.executable, "invalid directory entry");
        }
        if e.path.is_empty() {
            ensure!(roots.insert(&e.resource), "duplicate resource root");
            ensure!(
                (e.adapter != Adapter::LocalFiles) == e.hash.is_some(),
                "invalid resource root"
            );
        } else {
            ensure!(e.adapter == Adapter::LocalFiles, "unexpected SQLite path");
            let p = Path::new(&e.path);
            config::path(p)?;
            ensure!(config::portable(p) == e.path, "noncanonical manifest path");
            let parent = p.parent().context("missing entry parent")?;
            ensure!(
                seen.get(&(e.resource.as_str(), config::portable(parent).to_lowercase()))
                    == Some(&true),
                "manifest references a missing directory"
            );
        }
        ensure!(
            seen.insert(
                (e.resource.as_str(), e.path.to_lowercase()),
                e.hash.is_none()
            )
            .is_none(),
            "duplicate or case-colliding snapshot path"
        );
    }
    ensure!(
        roots.len() == cfg.resources.len(),
        "manifest missing resource roots"
    );
    Ok(())
}

fn trusted_git(root: &Path) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    let filename = if cfg!(windows) { "git.exe" } else { "git" };
    for dir in std::env::split_paths(&paths) {
        if !dir.is_absolute() || dir.starts_with(root) {
            continue;
        }
        let Ok(p) = dir.join(filename).canonicalize() else {
            continue;
        };
        if p.starts_with(root) || !p.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if p.metadata().ok()?.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        return Some(p);
    }
    None
}

fn git(root: &Path, rev: &str) -> Option<String> {
    if !root.join(".git").exists() {
        return None;
    }
    let mut cmd = std::process::Command::new(trusted_git(root)?);
    // Inherited Git environment must not silently redirect metadata lookup.
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(key);
        }
    }
    let out = cmd
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["rev-parse", "--verify", rev])
        .output()
        .ok()?;
    let x = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    if out.status.success()
        && matches!(x.len(), 40 | 64)
        && x.bytes().all(|b| b.is_ascii_hexdigit())
    {
        Some(x)
    } else {
        None
    }
}
