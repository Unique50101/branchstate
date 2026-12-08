//! Native local service adapters. State directories and artifacts are owned by
//! the engine; the caller must validate parent paths and stage/commit them.
//! Never pass untrusted or externally sourced SQL dumps to these helpers.

use crate::config::Adapter;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::{NamedTempFile, TempDir};
use uuid::Uuid;

const MAGIC: &[u8] = b"BranchState-Service-1\n";
const MARKER: &str = "branchstate-service.json";
const MAX_PAYLOAD: u64 = 512 * 1024 * 1024;
const MAX_SCHEMA_BYTES: u64 = 32 * 1024 * 1024;
const NATIVE_TIMEOUT: Duration = Duration::from_secs(45);
const START_TIMEOUT: Duration = Duration::from_secs(8);
const PG_ADMIN: &str = "branchstate_admin";
const PG_USER: &str = "branchstate_app";
const PG_DATABASE: &str = "postgres";

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Identity {
    adapter: Adapter,
    version: String,
}

/// Ephemeral application-only endpoint. It deliberately does not implement Debug
/// or Serialize. Never include the password in default output, logs or reports.
pub struct Endpoint {
    pub port: u16,
    pub user: Option<&'static str>,
    pub database: Option<&'static str>,
    password: String,
}

impl Endpoint {
    pub fn password(&self) -> &str {
        &self.password
    }
}

fn cache_programs(kind: Adapter) -> Result<(&'static str, &'static str, &'static str)> {
    match kind {
        Adapter::Redis => Ok(("redis-server", "redis-cli", "redis-check-rdb")),
        Adapter::Valkey => Ok(("valkey-server", "valkey-cli", "valkey-check-rdb")),
        _ => bail!("this resource is not a Redis-compatible service"),
    }
}

fn secret() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn native(program: &str) -> Command {
    let mut command = Command::new(program);
    // No caller-provided host, passwords, DSNs or service config reach the tools.
    for (key, _) in std::env::vars_os() {
        let keystr = key.to_string_lossy().to_ascii_uppercase();
        if keystr.starts_with("PG") || keystr.starts_with("REDIS") || keystr.starts_with("VALKEY") {
            command.env_remove(key);
        }
    }
    command.env("LC_ALL", "C").env("PGCONNECT_TIMEOUT", "2");
    command
}

fn run(cmd: &mut Command, input: Option<&str>, timeout: Duration) -> Result<String> {
    let mut output = tempfile::tempfile()?;
    let program = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::from(output.try_clone()?))
        .spawn()
        .with_context(|| format!("cannot execute native tool {program}; check PATH"))?;
    if let Some(input) = input {
        let written = child
            .stdin
            .take()
            .context("native tool input unavailable")
            .and_then(|mut pipe| Ok(pipe.write_all(input.as_bytes())?));
        if let Err(error) = written {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    }
    let status = wait_for_native(&mut child, &program, timeout)?;
    ensure!(
        status.success(),
        "{program} failed ({status}); use trusted local fixtures and matching tools"
    );
    output.seek(SeekFrom::Start(0))?;
    let mut head = Vec::new();
    output.take(16 * 1024).read_to_end(&mut head)?;
    Ok(String::from_utf8_lossy(&head).into_owned())
}

fn wait_for_native(child: &mut Child, program: &str, timeout: Duration) -> Result<ExitStatus> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(25)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                bail!("{program} timed out");
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e).context("waiting for a native tool");
            }
        }
    }
}

fn parsed_version(text: &str) -> Result<String> {
    let trimmed = text
        .trim()
        .split(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
        .find(|v| {
            let parts: Vec<_> = v.split('.').collect();
            (2..=3).contains(&parts.len())
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.parse::<u32>().is_ok())
        })
        .context("unrecognized native service version")?;
    Ok(trimmed.into())
}

fn identity(kind: Adapter) -> Result<Identity> {
    let version = if kind == Adapter::Postgresql {
        let version = parsed_version(&run(
            native("postgres").arg("--version"),
            None,
            START_TIMEOUT,
        )?)?;
        ensure!(
            version.starts_with("17."),
            "supported PostgreSQL major version is 17"
        );
        for bin in ["initdb", "pg_ctl", "psql", "pg_dump", "pg_restore"] {
            let other = parsed_version(&run(native(bin).arg("--version"), None, START_TIMEOUT)?)?;
            ensure!(
                other == version,
                "PostgreSQL tools do not match the server version"
            );
        }
        version
    } else {
        let (server, cli, _) = cache_programs(kind)?;
        let version = parsed_version(&run(native(server).arg("--version"), None, START_TIMEOUT)?)?;
        let client = parsed_version(&run(native(cli).arg("--version"), None, START_TIMEOUT)?)?;
        ensure!(
            version.starts_with("8."),
            "supported Redis/Valkey major version is 8"
        );
        ensure!(
            client == version,
            "cache client does not match the server version"
        );
        version
    };
    Ok(Identity {
        adapter: kind,
        version,
    })
}

fn vacant(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(_) => bail!("managed service destination must not exist"),
        Err(e) => Err(e).context("cannot inspect service destination"),
    }
}

fn protected_new(path: &Path) -> Result<File> {
    let mut create = OpenOptions::new();
    create.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        create.mode(0o600);
    }
    Ok(create.open(path)?)
}

fn private_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    Ok(())
}

fn regular(path: &Path) -> Result<fs::Metadata> {
    let meta = crate::config::metadata(path)?;
    ensure!(
        meta.is_file(),
        "managed service entry must be a regular file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.nlink() == 1,
            "managed service files may not be externally hard-linked"
        );
    }
    Ok(meta)
}

fn dir(path: &Path) -> Result<()> {
    ensure!(
        crate::config::metadata(path)?.is_dir(),
        "managed service directory required"
    );
    Ok(())
}

fn write(path: &Path, value: &[u8]) -> Result<()> {
    let mut f = protected_new(path)?;
    f.write_all(value)?;
    f.sync_all()?;
    Ok(())
}

fn marker(directory: &Path) -> Result<Identity> {
    dir(directory)?;
    let path = directory.join(MARKER);
    ensure!(
        regular(&path)?.len() <= 256,
        "invalid managed service marker"
    );
    serde_json::from_slice(&fs::read(path)?).context("invalid managed service marker")
}

fn lock(directory: &Path) -> Result<File> {
    let p = directory.join("service.lock");
    regular(&p)?;
    let f = OpenOptions::new().write(true).open(p)?;
    fs2::FileExt::try_lock_exclusive(&f).context("managed service is in use")?;
    Ok(f)
}

fn maintenance_port() -> Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}

struct Server {
    child: Child,
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

impl Server {
    fn spawn(cmd: &mut Command) -> Result<Self> {
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("managed service did not start; check matching local executables")?;
        Ok(Self { child })
    }

    fn ready(&mut self, mut probe: impl FnMut(u32) -> Result<bool>) -> Result<()> {
        let started = Instant::now();
        while started.elapsed() < START_TIMEOUT && self.child.try_wait()?.is_none() {
            if probe(self.child.id()).unwrap_or(false) && self.child.try_wait()?.is_none() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(60));
        }
        bail!(
            "managed service failed readiness or ownership verification; it may be busy or its port unavailable"
        );
    }

    fn stopped(&mut self) -> Result<()> {
        let started = Instant::now();
        while started.elapsed() < START_TIMEOUT {
            if let Some(status) = self.child.try_wait()? {
                ensure!(status.success(), "managed service exited unsuccessfully");
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        bail!("controlled service shutdown timed out");
    }
}

struct PgSession {
    server: Server,
    data: PathBuf,
    runtime: TempDir,
    endpoint: Endpoint,
}

fn pg_client(program: &str, runtime: &Path, port: u16, admin: bool) -> Command {
    let mut cmd = native(program);
    cmd.args([
        "-h",
        "127.0.0.1",
        "-p",
        &port.to_string(),
        "-U",
        if admin { PG_ADMIN } else { PG_USER },
        "-d",
        PG_DATABASE,
        "-w",
    ])
    .env(
        "PGPASSFILE",
        runtime.join(if admin { "admin.pass" } else { "app.pass" }),
    )
    .env("HOME", runtime);
    cmd
}

fn pg_query(
    runtime: &Path,
    port: u16,
    admin: bool,
    sql: &str,
    timeout: Duration,
) -> Result<String> {
    run(
        pg_client("psql", runtime, port, admin).args(["-XqAt", "-v", "ON_ERROR_STOP=1", "-c", sql]),
        None,
        timeout,
    )
}

fn pg_tree(root: &Path) -> Result<()> {
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut count = 0usize;
    while let Some((path, depth)) = stack.pop() {
        ensure!(depth <= 16, "excessively nested managed PostgreSQL storage");
        dir(&path)?;
        for item in fs::read_dir(path)? {
            let path = item?.path();
            let meta = crate::config::metadata(&path)?;
            count += 1;
            ensure!(
                count <= 250_000,
                "too many files in managed PostgreSQL storage"
            );
            if meta.is_dir() {
                stack.push((path, depth + 1));
            } else {
                regular(&path)?;
            }
        }
    }
    Ok(())
}

fn pg_assert_offline(data: &Path) -> Result<()> {
    // Never adopt or clean a stale postmaster.pid: it could name an unrelated
    // process or represent a cluster needing explicit native recovery.
    for forbidden in ["postmaster.pid", "standby.signal", "recovery.signal"] {
        match fs::symlink_metadata(data.join(forbidden)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Ok(_) => bail!("managed PostgreSQL source is active or requires native recovery"),
            Err(e) => return Err(e.into()),
        }
    }
    let auto = data.join("postgresql.auto.conf");
    ensure!(
        regular(&auto)?.len() <= 4096,
        "unsafe PostgreSQL auto-configuration"
    );
    let source = fs::read_to_string(auto)?;
    ensure!(
        source
            .lines()
            .all(|line| line.trim().is_empty() || line.starts_with('#')),
        "managed PostgreSQL disallows ALTER SYSTEM configuration"
    );
    let ver = data.join("PG_VERSION");
    ensure!(
        regular(&ver)?.len() <= 16 && fs::read_to_string(ver)?.trim() == "17",
        "PostgreSQL data directory version does not match"
    );
    pg_tree(data)
}

impl PgSession {
    fn start(directory: &Path) -> Result<Self> {
        let data = directory.join("pgdata");
        pg_assert_offline(&data)?;
        let runtime = tempfile::tempdir_in(directory)?;
        let conf = runtime.path().join("postgresql.conf");
        write(&conf, b"listen_addresses = '127.0.0.1'\nunix_socket_directories = ''\nallow_alter_system = off\nmax_connections = 12\nshared_buffers = '16MB'\nlogging_collector = off\n")?;
        let hba = runtime.path().join("hba.conf");
        write(&hba, b"host postgres all 127.0.0.1/32 scram-sha-256\n")?;
        let ident = runtime.path().join("ident.conf");
        write(&ident, b"")?;
        let config_arg = format!("config_file={}", conf.display());
        let hba_arg = format!("hba_file={}", hba.display());
        let ident_arg = format!("ident_file={}", ident.display());
        let admin_password = secret();
        let app_password = secret();
        // Single-user offline mode rotates per-launch SCRAM credentials without
        // keeping an administrator secret at rest or allowing a trust listener.
        let maintenance = format!(
            "ALTER ROLE {PG_ADMIN} PASSWORD '{admin_password}';\n             DO $$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname='{PG_USER}') THEN CREATE ROLE {PG_USER}; END IF; END $$;\n             ALTER ROLE {PG_USER} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS PASSWORD '{app_password}';\n             ALTER DATABASE {PG_DATABASE} OWNER TO {PG_USER};\n"
        );
        let output = run(
            native("postgres")
                .arg("--single")
                .arg("-D")
                .arg(&data)
                .args([
                    "-c",
                    &config_arg,
                    "-c",
                    &hba_arg,
                    "-c",
                    &ident_arg,
                    PG_DATABASE,
                ]),
            Some(&maintenance),
            START_TIMEOUT,
        )?;
        ensure!(
            !["ERROR:", "FATAL:", "PANIC:"]
                .iter()
                .any(|s| output.contains(s)),
            "could not prepare ephemeral PostgreSQL credentials"
        );
        let port = maintenance_port()?;
        write(
            &runtime.path().join("admin.pass"),
            format!("127.0.0.1:{port}:{PG_DATABASE}:{PG_ADMIN}:{admin_password}\n").as_bytes(),
        )?;
        write(
            &runtime.path().join("app.pass"),
            format!("127.0.0.1:{port}:{PG_DATABASE}:{PG_USER}:{app_password}\n").as_bytes(),
        )?;
        let mut server = Server::spawn(native("postgres").arg("-D").arg(&data).args([
            "-p",
            &port.to_string(),
            "-c",
            &config_arg,
            "-c",
            &hba_arg,
            "-c",
            &ident_arg,
        ]))?;
        server.ready(|pid| {
            let observed = pg_query(
                runtime.path(),
                port,
                true,
                "SELECT split_part(pg_catalog.pg_read_file('postmaster.pid'), chr(10), 1)",
                Duration::from_secs(2),
            )?;
            Ok(observed.trim() == pid.to_string())
        })?;
        Ok(Self {
            server,
            data,
            runtime,
            endpoint: Endpoint {
                port,
                user: Some(PG_USER),
                database: Some(PG_DATABASE),
                password: app_password,
            },
        })
    }

    fn stop(&mut self) -> Result<()> {
        let path = self.data.join("postmaster.pid");
        ensure!(
            self.server.child.try_wait()?.is_none() && regular(&path)?.len() <= 4096,
            "cannot verify PostgreSQL shutdown ownership"
        );
        let child = self.server.child.id().to_string();
        ensure!(
            fs::read_to_string(path)?.lines().next() == Some(&child),
            "refusing to stop a process not owned by BranchState"
        );
        run(
            native("pg_ctl")
                .args(["stop", "-m", "fast", "-w", "-t", "6", "-D"])
                .arg(&self.data),
            None,
            START_TIMEOUT,
        )?;
        self.server.stopped()
    }
}

const CACHE_ADMIN: &str = "branchstate_admin";
const CACHE_USER: &str = "branchstate_app";

struct CacheSession {
    server: Server,
    _runtime: TempDir,
    endpoint: Endpoint,
    cli: &'static str,
    admin_password: String,
}

fn cache_cmd(cli: &str, port: u16, user: &str, password: &str) -> Command {
    let mut cmd = native(cli);
    cmd.args([
        "-h",
        "127.0.0.1",
        "-p",
        &port.to_string(),
        "--user",
        user,
        "--raw",
    ])
    .env("REDISCLI_AUTH", password)
    .env("VALKEYCLI_AUTH", password);
    cmd
}

fn cache_path_arg(path: &Path) -> Result<String> {
    let path = path.to_str().context("cache path must use UTF-8")?;
    ensure!(
        !path.chars().any(char::is_control),
        "unsupported cache path"
    );
    Ok(format!(
        "\"{}\"",
        path.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

impl CacheSession {
    fn start(directory: &Path, kind: Adapter) -> Result<Self> {
        dir(directory)?;
        let rdb = directory.join("dump.rdb");
        match fs::symlink_metadata(&rdb) {
            Ok(_) => {
                ensure!(
                    regular(&rdb)?.len() <= MAX_PAYLOAD,
                    "managed RDB exceeds adapter limit"
                );
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        };
        let (server_prog, cli, _) = cache_programs(kind)?;
        let runtime = tempfile::tempdir_in(directory)?;
        let port = maintenance_port()?;
        let password = secret();
        let admin_password = secret();
        let acl = runtime.path().join("users.acl");
        write(&acl, format!(
            "user default off\n             user {CACHE_ADMIN} on >{admin_password} ~* &* +@all\n             user {CACHE_USER} on >{password} ~* &* +@read +@write +@connection +@transaction +@pubsub -@admin -@dangerous -@scripting\n"
        ).as_bytes())?;
        let config = runtime.path().join("cache.conf");
        write(&config, format!(
            "bind 127.0.0.1\nport {port}\nprotected-mode yes\n             daemonize no\nappendonly no\nsave \"\"\ndir {}\ndbfilename dump.rdb\naclfile {}\n             maxclients 32\n",
            cache_path_arg(directory)?, cache_path_arg(&acl)?
        ).as_bytes())?;
        let mut server = Server::spawn(native(server_prog).arg(config))?;
        server.ready(|pid| {
            let status = run(
                cache_cmd(cli, port, CACHE_ADMIN, &admin_password).args(["INFO", "server"]),
                None,
                Duration::from_secs(2),
            )?;
            Ok(status
                .lines()
                .any(|line| line.trim() == format!("process_id:{pid}")))
        })?;
        Ok(Self {
            server,
            _runtime: runtime,
            cli,
            admin_password,
            endpoint: Endpoint {
                port,
                user: Some(CACHE_USER),
                database: None,
                password,
            },
        })
    }

    fn command(&self, words: &[&str]) -> Result<String> {
        run(
            cache_cmd(
                self.cli,
                self.endpoint.port,
                CACHE_ADMIN,
                &self.admin_password,
            )
            .args(words),
            None,
            NATIVE_TIMEOUT,
        )
    }

    fn save(&self) -> Result<()> {
        ensure!(
            self.command(&["SAVE"])?.trim() == "OK",
            "the cache did not confirm its RDB snapshot"
        );
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        let identity = self.command(&["INFO", "server"])?;
        let pid = self.server.child.id();
        ensure!(
            self.server.child.try_wait()?.is_none()
                && identity
                    .lines()
                    .any(|line| line.trim() == format!("process_id:{pid}")),
            "refusing to stop a cache process not owned by BranchState"
        );
        let shutdown = self.command(&["SHUTDOWN", "NOSAVE"]);
        // Some CLI builds return a nonzero exit when successful shutdown
        // disconnects their connection, so require the owned child to exit.
        self.server
            .stopped()
            .and(shutdown.map(|_| ()))
            .or_else(|error| {
                if self
                    .server
                    .child
                    .try_wait()?
                    .is_some_and(|status| status.success())
                {
                    Ok(())
                } else {
                    Err(error)
                }
            })
    }
}

fn provision_inner(destination: &Path, current: &Identity) -> Result<()> {
    if current.adapter == Adapter::Postgresql {
        let data = destination.join("pgdata");
        run(
            native("initdb").arg("-D").arg(&data).args([
                "--auth=reject",
                "--username",
                PG_ADMIN,
                "--locale=C",
                "--encoding=UTF8",
            ]),
            None,
            NATIVE_TIMEOUT,
        )?;
        pg_assert_offline(&data)?;
    }
    write(&destination.join("service.lock"), b"")?;
    write(&destination.join(MARKER), &serde_json::to_vec(current)?)?;
    Ok(())
}

/// Create an empty managed service. The destination must not already exist.
/// On failure the partial directory is left to the caller's staging recovery.
pub fn provision(destination: &Path, kind: Adapter) -> Result<()> {
    vacant(destination)?;
    let current = identity(kind)?;
    private_dir(destination)?;
    provision_inner(destination, &current)?;
    if kind != Adapter::Postgresql {
        // Ensure that even a newly provisioned empty cache is capturable.
        let mut session = CacheSession::start(destination, kind)?;
        let result = session.save();
        let stop = session.stop();
        result.and(stop)?;
    }
    Ok(())
}

fn unmanaged_payload(path: &Path) -> Result<u64> {
    let len = regular(path)?.len();
    ensure!(
        (9..=MAX_PAYLOAD).contains(&len),
        "service payload has an invalid size"
    );
    Ok(len)
}

fn native_verify(raw: &Path, current: &Identity) -> Result<()> {
    unmanaged_payload(raw)?;
    let mut header = [0_u8; 5];
    File::open(raw)?.read_exact(&mut header)?;
    if current.adapter == Adapter::Postgresql {
        ensure!(&header == b"PGDMP", "invalid PostgreSQL custom dump");
        let output = run(
            native("pg_restore").arg("--list").arg(raw),
            None,
            NATIVE_TIMEOUT,
        )?;
        let dumped_version = output
            .lines()
            .find_map(|line| line.split_once("Dumped from database version:"))
            .map(|(_, tail)| tail)
            .context("missing PostgreSQL dump version")?;
        ensure!(
            parsed_version(dumped_version)? == current.version,
            "PostgreSQL dump version mismatch"
        );
        // Decode all selected archive members as SQL into the null device.
        // This is non-executing validation and catches corruption outside the
        // TOC without keeping expanded SQL or private row values on disk.
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        run(
            native("pg_restore")
                .args(["--file", null, "--no-owner", "--no-privileges"])
                .arg(raw),
            None,
            NATIVE_TIMEOUT,
        )?;
    } else {
        ensure!(
            &header == b"REDIS" || (current.adapter == Adapter::Valkey && &header == b"VALKE"),
            "invalid cache RDB header"
        );
        let (_, _, check) = cache_programs(current.adapter)?;
        run(native(check).arg(raw), None, NATIVE_TIMEOUT)?;
    }
    Ok(())
}

fn close_result<T>(result: Result<T>, shutdown: Result<()>) -> Result<T> {
    match result {
        Ok(v) => { shutdown?; Ok(v) }
        Err(e) => Err(e).with_context(|| if shutdown.is_err() {
            "service failed and required forced termination; inspect managed state before retrying"
        } else {
            "service operation failed"
        }),
    }
}

fn envelope(raw: &Path, artifact: &Path, ident: &Identity) -> Result<()> {
    let parent = artifact.parent().context("artifact parent is required")?;
    let mut staged = NamedTempFile::new_in(parent)?;
    staged.write_all(MAGIC)?;
    serde_json::to_writer(staged.as_file_mut(), ident)?;
    staged.write_all(b"\n")?;
    let len = unmanaged_payload(raw)?;
    let copied = io::copy(&mut File::open(raw)?.take(MAX_PAYLOAD + 1), &mut staged)?;
    ensure!(len == copied, "service payload changed during capture");
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(artifact)
        .context("cannot publish new service artifact")?;
    Ok(())
}

fn unseal(artifact: &Path, target: &mut File, current: &Identity) -> Result<()> {
    ensure!(
        regular(artifact)?.len() <= MAX_PAYLOAD + 256,
        "service artifact exceeds adapter limit"
    );
    let mut input = BufReader::new(File::open(artifact)?);
    let mut magic = vec![0; MAGIC.len()];
    input.read_exact(&mut magic)?;
    ensure!(magic == MAGIC, "unknown native service artifact format");
    let mut header = Vec::new();
    (&mut input).take(192).read_until(b'\n', &mut header)?;
    ensure!(header.ends_with(b"\n"), "invalid service artifact header");
    let declared: Identity = serde_json::from_slice(&header)?;
    ensure!(
        &declared == current,
        "service artifact adapter or exact native server version does not match"
    );
    let bytes = io::copy(&mut input.take(MAX_PAYLOAD + 1), target)?;
    ensure!(
        (9..=MAX_PAYLOAD).contains(&bytes),
        "invalid unpacked service artifact size"
    );
    target.sync_all()?;
    Ok(())
}

fn hash_schema(mut output: impl Read, limit: u64) -> Result<[u8; 32]> {
    let mut buffer = [0; 64 * 1024];
    let mut size = 0;
    let mut digest = Sha256::new();
    loop {
        let n = output.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        ensure!(
            size <= limit,
            "PostgreSQL schema exceeds the comparison size limit"
        );
        digest.update(&buffer[..n]);
    }
    ensure!(size != 0, "PostgreSQL rendered an empty schema stream");
    Ok(digest.finalize().into())
}

fn pg_schema_fingerprint(artifact: &Path, current: &Identity, key: &str) -> Result<[u8; 32]> {
    let mut raw = NamedTempFile::new_in(artifact.parent().context("artifact parent is required")?)?;
    unseal(artifact, raw.as_file_mut(), current)?;
    let mut child = native("pg_restore")
        .args([
            "--file=-",
            "--schema-only",
            "--no-owner",
            "--no-privileges",
            "--no-comments",
        ])
        .arg(format!("--restrict-key={key}"))
        .arg(raw.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("cannot start PostgreSQL schema comparison tool")?;
    let stdout = child.stdout.take().expect("spawned with a piped stdout");
    let reader = match thread::Builder::new().spawn(move || hash_schema(stdout, MAX_SCHEMA_BYTES)) {
        Ok(reader) => reader,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e).context("cannot stream PostgreSQL schema comparison");
        }
    };
    let status = wait_for_native(&mut child, "pg_restore", NATIVE_TIMEOUT);
    let digest = reader
        .join()
        .map_err(|_| anyhow::anyhow!("schema reader stopped unexpectedly"));
    let status = status?;
    let digest = digest?.context("unable to fingerprint the PostgreSQL schema")?;
    ensure!(
        status.success(),
        "pg_restore could not render the PostgreSQL schema"
    );
    Ok(digest)
}

/// Compare two verified local archive envelopes without a server connection or
/// running SQL. The same unpredictable key makes the pre/post frames comparable
/// within this comparison only; rendered SQL is never exposed to a caller.
pub fn pg_schema_changed(before: &Path, after: &Path) -> Result<bool> {
    let current = identity(Adapter::Postgresql)?;
    let minor: u32 = current
        .version
        .split('.')
        .nth(1)
        .context("missing PostgreSQL minor version")?
        .parse()?;
    ensure!(
        minor >= 6,
        "schema comparison requires matching PostgreSQL 17.6 or newer 17.x tools"
    );
    let key = secret();
    Ok(pg_schema_fingerprint(before, &current, &key)?
        != pg_schema_fingerprint(after, &current, &key)?)
}

/// Capture a native dump or RDB from a BranchState-owned offline resource.
/// The helper starts only its own short-lived loopback service. The artifact
/// filename must not exist. No attempt is made to connect to any other DB.
pub fn capture(source: &Path, artifact: &Path, kind: Adapter) -> Result<()> {
    vacant(artifact)?;
    let current = identity(kind)?;
    ensure!(
        marker(source)? == current,
        "source was not provisioned for this exact service version"
    );
    let _lock = lock(source)?;
    let temp = tempfile::tempdir_in(artifact.parent().context("artifact parent is required")?)?;
    let raw = temp.path().join(if kind == Adapter::Postgresql {
        "capture.dump"
    } else {
        "dump.rdb"
    });
    if kind == Adapter::Postgresql {
        let mut session = PgSession::start(source)?;
        let result = run(
            pg_client(
                "pg_dump",
                session.runtime.path(),
                session.endpoint.port,
                false,
            )
            .args(["--format=custom", "--no-owner", "--no-privileges", "--file"])
            .arg(&raw),
            None,
            NATIVE_TIMEOUT,
        )
        .map(|_| ());
        let shutdown = session.stop();
        close_result(result, shutdown)?;
    } else {
        let mut session = CacheSession::start(source, kind)?;
        let result = session.save();
        let shutdown = session.stop();
        close_result(result, shutdown)?;
        let rdb = source.join("dump.rdb");
        let len = unmanaged_payload(&rdb)?;
        let mut out = protected_new(&raw)?;
        let copied = io::copy(&mut File::open(rdb)?.take(MAX_PAYLOAD + 1), &mut out)?;
        ensure!(len == copied, "native cache dump changed during copy");
        out.sync_all()?;
    }
    native_verify(&raw, &current)?;
    envelope(&raw, artifact, &current)
}

/// Check the versioned artifact envelope and native structure. For PostgreSQL
/// this checks the TOC and decodes the full archive without executing SQL.
/// The engine separately verifies its artifact digests, and restore executes the
/// archive as a local app role and checks health.
pub fn verify(artifact: &Path, kind: Adapter) -> Result<()> {
    let current = identity(kind)?;
    let mut raw = NamedTempFile::new()?;
    unseal(artifact, raw.as_file_mut(), &current)?;
    native_verify(raw.path(), &current)
}

/// Restore into a new BranchState-owned service directory. PostgreSQL import
/// uses the non-admin app role and a single transaction. No destination is
/// overwritten. The native source archive must be a trusted engine artifact.
pub fn restore(artifact: &Path, destination: &Path, kind: Adapter) -> Result<()> {
    vacant(destination)?;
    let current = identity(kind)?;
    let mut raw = NamedTempFile::new()?;
    unseal(artifact, raw.as_file_mut(), &current)?;
    native_verify(raw.path(), &current)?;
    private_dir(destination)?;
    provision_inner(destination, &current)?;
    let _lock = lock(destination)?;
    if kind == Adapter::Postgresql {
        let mut session = PgSession::start(destination)?;
        let port = session.endpoint.port;
        let result = run(
            pg_client("pg_restore", session.runtime.path(), port, false)
                .args([
                    "--single-transaction",
                    "--exit-on-error",
                    "--no-owner",
                    "--no-privileges",
                ])
                .arg(raw.path()),
            None,
            NATIVE_TIMEOUT,
        )
        .and_then(|_| {
            ensure!(
                pg_query(
                    session.runtime.path(),
                    port,
                    false,
                    "SELECT 1",
                    START_TIMEOUT
                )?
                .trim()
                    == "1",
                "restored PostgreSQL application connection failed verification"
            );
            Ok(())
        });
        let shutdown = session.stop();
        close_result(result, shutdown)?;
    } else {
        let mut out = protected_new(&destination.join("dump.rdb"))?;
        raw.as_file_mut().seek(SeekFrom::Start(0))?;
        io::copy(raw.as_file_mut(), &mut out)?;
        out.sync_all()?;
        drop(out);
        let mut session = CacheSession::start(destination, kind)?;
        let result = session.command(&["DBSIZE"]).and_then(|reply| {
            reply
                .trim()
                .parse::<u64>()
                .context("restored cache failed verification")?;
            Ok(())
        });
        let shutdown = session.stop();
        close_result(result, shutdown)?;
    }
    Ok(())
}

/// Keep an owned, authenticated foreground service alive only for the callback.
/// No registration is left for future invocations. The callback must finish
/// before BranchState stops the service. Cache contents are checkpointed on
/// normal exit. A callback error does not roll back writes made by the client.
pub fn with_running<T>(
    directory: &Path,
    kind: Adapter,
    callback: impl FnOnce(&Endpoint) -> Result<T>,
) -> Result<T> {
    let current = identity(kind)?;
    ensure!(
        marker(directory)? == current,
        "resource was not provisioned for this exact service version"
    );
    let _lock = lock(directory)?;
    if kind == Adapter::Postgresql {
        let mut session = PgSession::start(directory)?;
        let result = callback(&session.endpoint);
        let shutdown = session.stop();
        close_result(result, shutdown)
    } else {
        let mut session = CacheSession::start(directory, kind)?;
        let result = callback(&session.endpoint);
        let persist = session.save();
        let shutdown = session.stop();
        close_result(result, persist.and(shutdown))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_digest_rejects_empty_or_oversized_streams() -> Result<()> {
        assert!(hash_schema(&b""[..], 4).is_err());
        assert!(hash_schema(&b"abcde"[..], 4).is_err());
        assert_eq!(
            hash_schema(&b"abcd"[..], 4)?,
            <[u8; 32]>::from(Sha256::digest(b"abcd"))
        );
        assert_ne!(hash_schema(&b"abcd"[..], 4)?, hash_schema(&b"dcba"[..], 4)?);
        Ok(())
    }

    fn pg_app_query(endpoint: &Endpoint, sql: &str) -> Result<String> {
        // A client gets only app privileges, never the adapter's maintenance role.
        let area = tempfile::tempdir()?;
        write(
            &area.path().join("app.pass"),
            format!(
                "127.0.0.1:{}:{PG_DATABASE}:{PG_USER}:{}\n",
                endpoint.port,
                endpoint.password()
            )
            .as_bytes(),
        )?;
        pg_query(area.path(), endpoint.port, false, sql, START_TIMEOUT)
    }

    #[test]
    fn artifact_envelope_is_bounded_bound_to_engine_version_and_nonclobbering() -> Result<()> {
        let root = tempfile::tempdir()?;
        let raw = root.path().join("raw");
        let artifact = root.path().join("artifact");
        let ident = Identity {
            adapter: Adapter::Redis,
            version: "8.0.2".into(),
        };
        let different_engine = Identity {
            adapter: Adapter::Valkey,
            version: "8.0.2".into(),
        };
        let different_version = Identity {
            adapter: Adapter::Redis,
            version: "8.0.3".into(),
        };
        write(&raw, b"REDIS0012fixture-data")?;
        envelope(&raw, &artifact, &ident)?;
        assert!(envelope(&raw, &artifact, &ident).is_err());
        let mut output = tempfile::tempfile()?;
        assert!(unseal(&artifact, &mut output, &different_engine).is_err());
        assert!(unseal(&artifact, &mut output, &different_version).is_err());
        assert_eq!(output.metadata()?.len(), 0);
        unseal(&artifact, &mut output, &ident)?;
        output.seek(SeekFrom::Start(0))?;
        let mut decoded = Vec::new();
        output.read_to_end(&mut decoded)?;
        assert_eq!(decoded, b"REDIS0012fixture-data");
        let invalid = root.path().join("long-header");
        let malformed = [MAGIC, &vec![b'X'; 300]].concat();
        write(&invalid, &malformed)?;
        assert!(unseal(&invalid, &mut output, &ident).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires matching PostgreSQL 17 server and native tooling on PATH"]
    fn postgres_native_capture_restore() -> Result<()> {
        let work = tempfile::tempdir()?;
        let original = work.path().join("postgres-source");
        let artifact = work.path().join("snapshot.bsv");
        let alpha = work.path().join("postgres-alpha");
        let beta = work.path().join("postgres-beta");
        provision(&original, Adapter::Postgresql)?;
        let original_pass = with_running(&original, Adapter::Postgresql, |endpoint| {
            pg_app_query(
                endpoint,
                "CREATE TABLE fixture (id integer GENERATED ALWAYS AS IDENTITY PRIMARY KEY, value text UNIQUE NOT NULL); INSERT INTO fixture(value) VALUES ('baseline');",
            )?;
            assert!(
                pg_app_query(endpoint, "SELECT pg_catalog.pg_read_file('postmaster.pid')").is_err()
            );
            Ok(endpoint.password().to_owned())
        })?;
        capture(&original, &artifact, Adapter::Postgresql)?;
        verify(&artifact, Adapter::Postgresql)?;
        restore(&artifact, &alpha, Adapter::Postgresql)?;
        restore(&artifact, &beta, Adapter::Postgresql)?;
        assert!(restore(&artifact, &beta, Adapter::Postgresql).is_err());
        with_running(&alpha, Adapter::Postgresql, |endpoint| {
            assert_ne!(endpoint.password(), original_pass);
            assert_eq!(
                pg_app_query(endpoint, "SELECT value FROM fixture WHERE id=1")?.trim(),
                "baseline"
            );
            assert_eq!(
                pg_app_query(
                    endpoint,
                    "INSERT INTO fixture(value) VALUES ('alpha') RETURNING id"
                )?
                .trim(),
                "2"
            );
            Ok(())
        })?;
        with_running(&beta, Adapter::Postgresql, |endpoint| {
            assert_eq!(
                pg_app_query(endpoint, "SELECT count(*) FROM fixture")?.trim(),
                "1"
            );
            assert!(
                pg_app_query(endpoint, "INSERT INTO fixture(value) VALUES ('baseline')").is_err()
            );
            Ok(())
        })?;
        with_running(&original, Adapter::Postgresql, |endpoint| {
            assert_eq!(
                pg_app_query(endpoint, "SELECT count(*) FROM fixture")?.trim(),
                "1"
            );
            Ok(())
        })?;
        Ok(())
    }

    fn cache_native(kind: Adapter) -> Result<()> {
        let work = tempfile::tempdir()?;
        let original = work.path().join("cache-source");
        let artifact = work.path().join("snapshot.bsv");
        let alpha = work.path().join("cache-alpha");
        let beta = work.path().join("cache-beta");
        let (_, cli, _) = cache_programs(kind)?;
        let fixture = |ep: &Endpoint, args: &[&str]| {
            run(
                cache_cmd(cli, ep.port, CACHE_USER, ep.password()).args(args),
                None,
                START_TIMEOUT,
            )
        };
        provision(&original, kind)?;
        let first_secret = with_running(&original, kind, |endpoint| {
            assert_eq!(
                fixture(endpoint, &["SET", "sample", "baseline"])?.trim(),
                "OK"
            );
            assert_eq!(
                fixture(endpoint, &["RPUSH", "names", "one", "two"])?.trim(),
                "2"
            );
            assert!(fixture(endpoint, &["CONFIG", "GET", "dir"])?.contains("NOPERM"));
            Ok(endpoint.password().to_owned())
        })?;
        capture(&original, &artifact, kind)?;
        verify(&artifact, kind)?;
        restore(&artifact, &alpha, kind)?;
        restore(&artifact, &beta, kind)?;
        assert!(capture(&original, &artifact, kind).is_err());
        with_running(&alpha, kind, |endpoint| {
            assert_ne!(endpoint.password(), first_secret);
            assert_eq!(
                fixture(endpoint, &["LRANGE", "names", "0", "-1"])?.trim(),
                "one\ntwo"
            );
            assert_eq!(fixture(endpoint, &["SET", "sample", "alpha"])?.trim(), "OK");
            Ok(())
        })?;
        for resource in [&original, &beta] {
            with_running(resource, kind, |endpoint| {
                assert_eq!(fixture(endpoint, &["GET", "sample"])?.trim(), "baseline");
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires matching Redis 8 server and native tooling on PATH"]
    fn redis_native_capture_restore() -> Result<()> {
        cache_native(Adapter::Redis)
    }

    #[test]
    #[ignore = "requires matching Valkey 8 server and native tooling on PATH"]
    fn valkey_native_capture_restore() -> Result<()> {
        cache_native(Adapter::Valkey)
    }
}
