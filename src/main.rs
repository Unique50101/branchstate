mod artifacts;
mod cas;
mod compose;
mod config;
mod engine;
mod migration;
mod portable;
mod recovery;
mod services;
mod sqlite_diff;
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use engine::Engine;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(version,about="Branch application state locally without overwriting the original.",long_about=None)]
struct Cli {
    #[arg(long, global = true, default_value = ".")]
    project_dir: PathBuf,
    #[arg(long, global = true, default_value = "branchstate.yml")]
    config: PathBuf,
    #[arg(
        long,
        global = true,
        help = "Print compact JSON rather than formatted JSON"
    )]
    json: bool,
    #[command(subcommand)]
    cmd: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Initialize a development project without capturing or modifying source resources.
    Init,
    /// List possible resource hints without opening credentials or connecting to services.
    Discover {
        /// Discovery is always read-only.
        #[arg(long)]
        dry_run: bool,
    },
    /// Project, branch, snapshot and operation status.
    Status,
    /// Inspect local tool availability.
    Doctor,
    #[command(subcommand)]
    Config(ConfigCmd),
    #[command(subcommand)]
    Project(ProjectCmd),
    #[command(subcommand)]
    Branch(BranchCmd),
    #[command(subcommand)]
    Compose(ComposeCmd),
    /// Switch the managed context only, not Git or user .env files.
    Checkout {
        name: String,
        #[arg(long)]
        dry_run: bool,
    },
    #[command(subcommand)]
    Snapshot(SnapshotCmd),
    /// Verify and restore a snapshot into a new isolated branch.
    Restore {
        snapshot: String,
        #[arg(long)]
        new_branch: String,
    },
    /// Export verified artifacts into a portable bundle. The bundle is NOT encrypted.
    Export {
        snapshot: String,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, required = true)]
        allow_plaintext: bool,
    },
    /// Verify a portable bundle and register it without restoring or overwriting live state.
    Import {
        bundle: PathBuf,
        #[arg(long)]
        name: String,
    },
    /// Compare snapshot artifacts. SQLite comparison is byte-level, not row-level.
    Diff { before: String, after: String },
    /// Compare SQLite schema or keyed rows, or detect PostgreSQL schema changes.
    SqlDiff {
        before: String,
        after: String,
        #[arg(long)]
        resource: String,
        #[arg(long)]
        table: Option<String>,
    },
    #[command(subcommand)]
    Migration(MigrationCmd),
    /// Compare three snapshots without writing or merging resources.
    Merge {
        base: String,
        left: String,
        right: String,
        #[arg(long, required = true)]
        dry_run: bool,
    },
    #[command(subcommand)]
    Service(ServiceCmd),
    #[command(subcommand)]
    Storage(StorageCmd),
    #[command(subcommand)]
    Recover(RecoverCmd),
    /// Open the read-only localhost dashboard. Port 0 chooses an available port.
    Dashboard {
        #[arg(long, default_value_t = 0)]
        port: u16,
    },
}
#[derive(Subcommand)]
enum ConfigCmd {
    Validate,
}
#[derive(Subcommand)]
enum MigrationCmd {
    /// Run a trusted SQLite migration on a disposable snapshot copy and roll it back.
    Rehearse {
        snapshot: String,
        #[arg(long)]
        resource: String,
        #[arg(long)]
        script: PathBuf,
    },
}
#[derive(Subcommand)]
enum ProjectCmd {
    /// Check project metadata and every unique referenced snapshot object.
    Verify,
    /// Export and verify the metadata catalog only; never copies live resource contents.
    BackupMetadata {
        #[arg(long)]
        output: PathBuf,
    },
    /// Verify a standalone catalog backup against the current project's objects; never restores it.
    VerifyMetadataBackup {
        #[arg(long)]
        input: PathBuf,
    },
    /// Compare a verified backup with the live catalog without applying it.
    PreviewMetadataRestore {
        #[arg(long)]
        input: PathBuf,
    },
}
#[derive(Subcommand)]
enum BranchCmd {
    List,
    /// List archived branches without revealing data paths.
    Archived,
    /// Hide a branch and retain its working data. Doesn't stop existing sessions.
    Archive {
        name: String,
        #[arg(long, required = true)]
        yes: bool,
    },
    /// Make an archived branch available again without moving data.
    Unarchive {
        name: String,
    },
    /// Rename a branch without moving or altering its working files.
    Rename {
        name: String,
        new_name: String,
    },
    /// Mark a branch as protected against renaming. Main is always protected.
    Protect {
        name: String,
    },
    Inspect {
        name: String,
    },
    Create {
        name: String,
        #[arg(long, conflicts_with = "snapshot")]
        from: Option<String>,
        #[arg(long)]
        snapshot: Option<String>,
        #[arg(long)]
        allow_nonatomic: bool,
    },
}
#[derive(Subcommand)]
enum ComposeCmd {
    /// Preview a branch-scoped Docker Compose project name without running Docker.
    Plan {
        #[arg(long)]
        branch: String,
    },
    /// Emit a Compose document for a trusted, local, digest-pinned container; never starts it.
    Render {
        #[arg(long)]
        branch: String,
        #[arg(long)]
        image: String,
        #[arg(long)]
        run_as: String,
        /// Read-only local-files resource to mount at /branchstate/<resource>; repeat as needed.
        #[arg(long, required = true)]
        mount: Vec<String>,
    },
}
#[derive(Subcommand)]
enum SnapshotCmd {
    List,
    /// Protect a verified snapshot against deletion.
    Pin {
        name: String,
    },
    /// Remove explicit protection; references still prevent deletion.
    Unpin {
        name: String,
    },
    /// Preview which snapshots an age/order policy may remove. Never deletes.
    Retention {
        #[arg(long, default_value_t = 10)]
        keep: usize,
        #[arg(long, required = true)]
        dry_run: bool,
    },
    Inspect {
        name: String,
    },
    Verify {
        name: String,
    },
    Delete {
        name: String,
        #[arg(long, required = true)]
        yes: bool,
    },
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        allow_nonatomic: bool,
    },
}
#[derive(Subcommand)]
enum ServiceCmd {
    /// Explicitly create the configured main-branch development service.
    Provision { resource: String },
    /// Run a managed service on loopback while waiting for Enter or EOF.
    Run {
        resource: String,
        #[arg(long)]
        branch: Option<String>,
        /// Expose the ephemeral app-only password to the terminal. Never pipe to shared logs.
        #[arg(long, required = true)]
        show_endpoint: bool,
    },
}
#[derive(Subcommand)]
enum StorageCmd {
    Status,
    Gc {
        #[arg(long, required_unless_present = "yes", conflicts_with = "yes")]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
    },
}
#[derive(Subcommand)]
enum RecoverCmd {
    List,
    /// Check for missing working directories and retained staging without deleting anything.
    Inventory,
    /// Show what aborting an interrupted operation preserves, without changing state.
    Preview {
        id: String,
    },
    Abort {
        id: String,
        #[arg(long, required = true)]
        yes: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    match execute(&cli) {
        Ok(Some(v)) => println!(
            "{}",
            if cli.json {
                v.to_string()
            } else {
                serde_json::to_string_pretty(&v).expect("valid JSON")
            }
        ),
        Ok(None) => (),
        Err(e) => {
            eprintln!("branchstate: {e:#}");
            std::process::exit(1);
        }
    }
}

fn execute(cli: &Cli) -> Result<Option<Value>> {
    let root = cli
        .project_dir
        .canonicalize()
        .context("project directory not found")?;
    let cfg = root.join(&cli.config);
    let v = match &cli.cmd {
        Command::Init => engine::init(&root, &cfg)?,
        Command::Config(ConfigCmd::Validate) => {
            let c = config::Config::parse(&cfg)?;
            json!({"valid":true,"version":c.version,"resources":c.order()?})
        }
        Command::Discover { .. } => discover(&root),
        Command::Doctor => {
            json!({"branchstate":env!("CARGO_PKG_VERSION"),"platform":std::env::consts::OS,"adapters":["local-files","sqlite","postgresql","redis","valkey"],"native_services_require_matching_host_tools":true,"dashboard_assets":!UI.is_empty(),"connections_made":false})
        }
        Command::Service(ServiceCmd::Run {
            resource, branch, ..
        }) => {
            let project = Engine::open(&root, &cfg)?;
            let b = branch.clone().map(Ok).unwrap_or_else(|| project.active())?;
            let (directory, kind) = project.service_target(&b, resource)?;
            drop(project);
            services::with_running(&directory, kind, |endpoint| {
                use std::io::Write;
                println!(
                    "{}",
                    json!({"host":"127.0.0.1","port":endpoint.port,"username":endpoint.user,"database":endpoint.database,"password":endpoint.password(),"notice":"Ephemeral app credentials; press Enter to checkpoint and stop."})
                );
                std::io::stdout().flush()?;
                let mut line = String::new();
                std::io::stdin().read_line(&mut line)?;
                Ok(())
            })?;
            return Ok(None);
        }
        Command::Dashboard { port } => {
            let _ = Engine::open(&root, &cfg)?;
            dashboard(&root, &cfg, *port)?;
            return Ok(None);
        }
        other => {
            let mut e = Engine::open(&root, &cfg)?;
            match other {
                Command::Status => e.status()?,
                Command::Project(ProjectCmd::Verify) => e.project_verify()?,
                Command::Project(ProjectCmd::BackupMetadata { output }) => {
                    e.backup_metadata(&root.join(output))?
                }
                Command::Project(ProjectCmd::VerifyMetadataBackup { input }) => {
                    e.verify_metadata_backup(&root.join(input))?
                }
                Command::Project(ProjectCmd::PreviewMetadataRestore { input }) => {
                    e.preview_metadata_restore(&root.join(input))?
                }
                Command::Branch(BranchCmd::List) => json!(e.branches()?),
                Command::Branch(BranchCmd::Archived) => json!(e.branches_by_archived(true)?),
                Command::Branch(BranchCmd::Archive { name, .. }) => e.archive_branch(name, true)?,
                Command::Branch(BranchCmd::Unarchive { name }) => e.archive_branch(name, false)?,

                Command::Branch(BranchCmd::Rename { name, new_name }) => {
                    e.rename_branch(name, new_name)?
                }
                Command::Branch(BranchCmd::Protect { name }) => e.protect_branch(name)?,
                Command::Branch(BranchCmd::Inspect { name }) => e.inspect(name)?,
                Command::Compose(ComposeCmd::Plan { branch }) => e.compose_plan(branch)?,
                Command::Compose(ComposeCmd::Render {
                    branch,
                    image,
                    run_as,
                    mount,
                }) => e.compose_render(branch, image, run_as, mount)?,
                Command::Branch(BranchCmd::Create {
                    name,
                    from,
                    snapshot,
                    allow_nonatomic,
                }) => e.branch_create(
                    name,
                    from.as_deref(),
                    snapshot.as_deref(),
                    *allow_nonatomic,
                    "branch-create",
                )?,
                Command::Checkout { name, dry_run } => e.checkout(name, *dry_run)?,
                Command::Snapshot(SnapshotCmd::Create {
                    name,
                    branch,
                    allow_nonatomic,
                }) => {
                    let b = branch.clone().map(Ok).unwrap_or_else(|| e.active())?;
                    e.snapshot(&b, name, *allow_nonatomic)?
                }
                Command::Snapshot(SnapshotCmd::List) => json!(e.snapshots()?),
                Command::Snapshot(SnapshotCmd::Pin { name }) => e.snapshot_pin(name, true)?,
                Command::Snapshot(SnapshotCmd::Unpin { name }) => e.snapshot_pin(name, false)?,
                Command::Snapshot(SnapshotCmd::Retention { keep, .. }) => {
                    e.retention_preview(*keep)?
                }

                Command::Snapshot(SnapshotCmd::Inspect { name }) => e.snap_inspect(name)?,
                Command::Snapshot(SnapshotCmd::Verify { name }) => e.verify(name)?,
                Command::Snapshot(SnapshotCmd::Delete { name, .. }) => e.snapshot_delete(name)?,
                Command::Restore {
                    snapshot,
                    new_branch,
                } => e.branch_create(new_branch, None, Some(snapshot), false, "restore")?,
                Command::Diff { before, after } => e.diff(before, after)?,
                Command::SqlDiff {
                    before,
                    after,
                    resource,
                    table,
                } => e.sql_diff(before, after, resource, table.as_deref())?,
                Command::Migration(MigrationCmd::Rehearse {
                    snapshot,
                    resource,
                    script,
                }) => e.rehearse_migration(snapshot, resource, script)?,

                Command::Export {
                    snapshot, output, ..
                } => e.export_snapshot(snapshot, &root.join(output))?,
                Command::Import { bundle, name } => e.import_snapshot(name, &root.join(bundle))?,

                Command::Service(ServiceCmd::Provision { resource }) => {
                    e.provision_service(resource)?
                }
                Command::Storage(StorageCmd::Status) => e.storage()?,
                Command::Storage(StorageCmd::Gc { yes, .. }) => e.gc(*yes)?,
                Command::Merge {
                    base, left, right, ..
                } => e.merge_preview(base, left, right)?,
                Command::Recover(RecoverCmd::List) => e.journal()?,
                Command::Recover(RecoverCmd::Inventory) => e.recovery_inventory()?,
                Command::Recover(RecoverCmd::Preview { id }) => e.recover_preview(id)?,
                Command::Recover(RecoverCmd::Abort { id, .. }) => e.recover(id)?,
                _ => unreachable!(),
            }
        }
    };
    Ok(Some(v))
}

fn discover(root: &Path) -> Value {
    let known = [
        (".git", "git"),
        ("Dockerfile", "docker"),
        ("compose.yaml", "compose"),
        ("compose.yml", "compose"),
        ("docker-compose.yml", "compose"),
        (".devcontainer", "devcontainer"),
        ("firebase.json", "firebase-emulator"),
        ("supabase/config.toml", "supabase-local"),
        ("uploads", "local-files"),
        ("storage", "local-files"),
        ("migrations", "migration-hints"),
        ("package.json", "node"),
        ("pyproject.toml", "python"),
        ("Cargo.toml", "rust"),
    ];
    let mut hints = vec![];
    for (path, kind) in known {
        if fs::symlink_metadata(root.join(path)).is_ok_and(|m| !m.file_type().is_symlink()) {
            hints.push(json!({"path":path,"kind":kind,"status":"hint only; not registered"}));
        }
    }
    for f in fs::read_dir(root).into_iter().flatten().flatten().take(256) {
        if f.file_type().is_ok_and(|t| t.is_file())
            && f.path()
                .extension()
                .is_some_and(|e| matches!(e.to_str(), Some("sqlite" | "sqlite3" | "db")))
        {
            hints.push(json!({"path":f.file_name().to_string_lossy(),"kind":"sqlite-candidate","status":"extension only; not verified"}));
        }
    }
    json!({"hints":hints,"connected":false,"changes_made":false})
}

const UI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/index.html"));
const CSS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/style.css"));
const JS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.js"));

fn dashboard(root: &Path, cfg: &Path, port: u16) -> Result<()> {
    use tiny_http::{Header, Method, Response, Server, StatusCode};
    ensure!(
        !UI.is_empty() && !CSS.is_empty() && !JS.is_empty(),
        "dashboard assets not built; run npm --prefix packages/dashboard run build and rebuild BranchState"
    );
    let server = Server::http(("127.0.0.1", port))
        .map_err(|e| anyhow::anyhow!("dashboard bind failed: {e}"))?;
    let addr = server.server_addr().to_ip().context("not a TCP address")?;
    let expected = format!("127.0.0.1:{}", addr.port());
    println!("http://{expected}");
    for r in server.incoming_requests() {
        let hosts = r
            .headers()
            .iter()
            .filter(|h| h.field.equiv("Host"))
            .collect::<Vec<_>>();
        let safe_host = hosts.len() == 1 && hosts[0].value.as_str() == expected;
        let origin = r.headers().iter().find(|h| h.field.equiv("Origin"));
        let safe_origin = origin.is_none_or(|o| o.value.as_str() == format!("http://{expected}"));
        let (code, mime, data) = if !safe_host || !safe_origin {
            (403, "text/plain", b"Forbidden".to_vec())
        } else if r.method() != &Method::Get {
            (405, "text/plain", b"Read only".to_vec())
        } else {
            match r.url() {
                "/" => (200, "text/html; charset=utf-8", UI.to_vec()),
                "/style.css" => (200, "text/css; charset=utf-8", CSS.to_vec()),
                "/app.js" => (200, "text/javascript; charset=utf-8", JS.to_vec()),
                "/api/v1/status" => match Engine::open(root, cfg).and_then(|e| e.status()) {
                    Ok(x) => (200, "application/json", x.to_string().into_bytes()),
                    Err(_) => (
                        503,
                        "application/json",
                        br#"{"error":"Project unavailable or busy; try refreshing"}"#.to_vec(),
                    ),
                },
                _ => (404, "text/plain", b"Not found".to_vec()),
            }
        };
        let mut resp = Response::from_data(data).with_status_code(StatusCode(code));
        for (n, v) in [
            ("Content-Type", mime),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
            (
                "Content-Security-Policy",
                "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
            ),
            ("Cross-Origin-Resource-Policy", "same-origin"),
            ("Referrer-Policy", "no-referrer"),
        ] {
            if let Ok(h) = Header::from_bytes(n, v) {
                resp.add_header(h);
            }
        }
        let _ = r.respond(resp);
    }
    Ok(())
}
