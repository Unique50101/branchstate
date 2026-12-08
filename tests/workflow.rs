use rusqlite::Connection;
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const CONF: &str = "version: 1\nproject:\n  name: demo\n  environment: development\nresources:\n  uploads:\n    adapter: local-files\n    path: uploads\n  database:\n    adapter: sqlite\n    path: demo.db\n";
fn app(p: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_branchstate"));
    c.current_dir(p).arg("--json");
    c
}
fn go(p: &Path, cmd: &[&str]) -> Value {
    let a = app(p).args(cmd).output().unwrap();
    assert!(
        a.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&a.stderr)
    );
    serde_json::from_slice(&a.stdout).unwrap()
}
fn fail(p: &Path, cmd: &[&str], msg: &str) {
    let a = app(p).args(cmd).output().unwrap();
    assert!(!a.status.success(), "{cmd:?} unexpectedly passed");
    assert!(
        String::from_utf8_lossy(&a.stderr).contains(msg),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&a.stderr)
    );
}
fn fixture() -> TempDir {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("branchstate.yml"), CONF).unwrap();
    fs::create_dir_all(d.path().join("uploads/empty")).unwrap();
    fs::write(d.path().join("uploads/report.txt"), b"original").unwrap();
    let db = Connection::open(d.path().join("demo.db")).unwrap();
    db.execute_batch("pragma journal_mode=WAL; create table messages(body text not null); insert into messages values('base');").unwrap();
    d
}
fn resource(p: &Path, b: &str, key: &str) -> PathBuf {
    PathBuf::from(
        go(p, &["branch", "inspect", b])["resources"][key]
            .as_str()
            .unwrap(),
    )
}
fn rows(p: &Path) -> Vec<String> {
    Connection::open(p)
        .unwrap()
        .prepare("select body from messages order by rowid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}
#[test]
fn compose_names_are_distinct_stable_and_never_use_the_source() {
    let first = fixture();
    let second = fixture();
    for d in [&first, &second] {
        let p = d.path();
        fs::write(p.join("compose.yml"), "invalid YAML: [").unwrap();
        fs::write(p.join(".env"), "COMPOSE_PROJECT_NAME=not-a-branch\n").unwrap();
        fs::write(
            p.join("branchstate.yml"),
            CONF.replace("path: demo.db", "path: demo.db\n    depends_on: [uploads]"),
        )
        .unwrap();
        go(p, &["init"]);
        go(
            p,
            &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
        );
        go(p, &["branch", "create", "experiment", "--snapshot", "base"]);
        go(p, &["branch", "create", "control", "--snapshot", "base"]);
    }
    let p = first.path();
    fail(p, &["compose", "plan", "--branch", "main"], "not eligible");
    fail(
        p,
        &["compose", "plan", "--branch", "unknown"],
        "branch not found",
    );
    let plan = go(p, &["compose", "plan", "--branch", "experiment"]);
    let name = plan["project_name"].as_str().unwrap();
    assert_eq!(name.len(), 43);
    assert!(name.starts_with("bs-") && name[3..].bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(plan["docker_invoked"], false);
    assert_eq!(plan["compose_file_written"], false);
    assert_eq!(plan["resources"][0]["resource"], "uploads");
    assert_eq!(plan["resources"][1]["resource"], "database");
    assert_ne!(
        go(p, &["compose", "plan", "--branch", "control"])["project_name"],
        name
    );
    assert_ne!(
        go(
            second.path(),
            &["compose", "plan", "--branch", "experiment"]
        )["project_name"],
        name
    );
    go(p, &["branch", "rename", "experiment", "renamed"]);
    assert_eq!(
        go(p, &["compose", "plan", "--branch", "renamed"])["project_name"],
        name
    );
    go(p, &["branch", "archive", "renamed", "--yes"]);
    fail(p, &["compose", "plan", "--branch", "renamed"], "archived");
    go(p, &["branch", "unarchive", "renamed"]);
    assert_eq!(
        go(p, &["compose", "plan", "--branch", "renamed"])["project_name"],
        name
    );
    assert_eq!(
        fs::read_to_string(p.join("compose.yml")).unwrap(),
        "invalid YAML: ["
    );
    assert_eq!(
        fs::read_to_string(p.join(".env")).unwrap(),
        "COMPOSE_PROJECT_NAME=not-a-branch\n"
    );
    assert_eq!(go(p, &["status"])["active"], "main");
}

#[cfg(unix)]
#[test]
fn compose_render_outputs_only_explicit_readonly_managed_mounts() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    go(p, &["branch", "create", "one", "--snapshot", "base"]);
    go(p, &["branch", "create", "two", "--snapshot", "base"]);
    let image = format!(
        "registry.example/project/test-image@sha256:{}",
        "1".repeat(64)
    );
    let args = |branch| {
        [
            "compose",
            "render",
            "--branch",
            branch,
            "--image",
            &image,
            "--run-as",
            "1000:1001",
            "--mount",
            "uploads",
        ]
    };
    let a = go(p, &args("one"));
    let b = go(p, &args("two"));
    assert_eq!(
        a["name"],
        go(p, &["compose", "plan", "--branch", "one"])["project_name"]
    );
    assert_ne!(a["name"], b["name"]);
    let service = &a["services"]["app"];
    assert_eq!(service["image"], image);
    assert_eq!(service["network_mode"], "none");
    assert_eq!(service["pull_policy"], "never");
    assert_eq!(service["user"], "1000:1001");
    assert_eq!(service["cap_drop"], serde_json::json!(["ALL"]));
    assert_eq!(service["volumes"].as_array().unwrap().len(), 1);
    assert_eq!(service["volumes"][0]["read_only"], true);
    assert_eq!(service["volumes"][0]["bind"]["create_host_path"], false);
    assert_eq!(service["volumes"][0]["target"], "/branchstate/uploads");
    let branch_mount = resource(p, "one", "uploads");
    assert_eq!(
        PathBuf::from(service["volumes"][0]["source"].as_str().unwrap()),
        branch_mount
    );
    assert_ne!(
        service["volumes"][0]["source"],
        b["services"]["app"]["volumes"][0]["source"]
    );
    for key in [
        "build",
        "environment",
        "env_file",
        "ports",
        "privileged",
        "devices",
    ] {
        assert!(service.get(key).is_none());
    }
    assert!(a.get("include").is_none());
    fail(p, &args("main"), "not eligible");
    for (position, value, reason) in [
        (5, "registry.example/project/image:latest", "pinned"),
        (5, "${IMAGE}", "pinned"),
        (7, "0:1001", "non-root"),
        (7, "1000:0", "non-root"),
        (9, "database", "only local-files"),
        (9, "unknown", "unknown Compose mount"),
        (9, "../uploads", "use lowercase"),
    ] {
        let mut command = args("one");
        command[position] = value;
        fail(p, &command, reason);
    }
    let mut duplicate = args("one").to_vec();
    duplicate.extend(["--mount", "uploads"]);
    fail(p, &duplicate, "duplicate Compose mount");
    fs::rename(p.join("uploads"), p.join("separate-source")).unwrap();
    go(p, &args("one")); // Source directories are not needed to render an existing branch.
    fs::remove_dir_all(&branch_mount).unwrap();
    std::os::unix::fs::symlink(p.join("separate-source"), branch_mount).unwrap();
    fail(p, &args("one"), "symlink is not allowed");
}

#[cfg(unix)]
#[test]
fn compose_render_rejects_interpolation_in_host_paths() {
    let d = tempfile::Builder::new()
        .prefix("literal-$HOME-")
        .tempdir()
        .unwrap();
    fs::write(d.path().join("branchstate.yml"), CONF).unwrap();
    fs::create_dir(d.path().join("uploads")).unwrap();
    Connection::open(d.path().join("demo.db"))
        .unwrap()
        .execute_batch("create table test(a)")
        .unwrap();
    go(d.path(), &["init"]);
    go(
        d.path(),
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    go(d.path(), &["branch", "create", "one", "--snapshot", "base"]);
    let image = format!("docker.io/library/debian@sha256:{}", "1".repeat(64));
    fail(
        d.path(),
        &[
            "compose",
            "render",
            "--branch",
            "one",
            "--image",
            &image,
            "--run-as",
            "1000:1000",
            "--mount",
            "uploads",
        ],
        "no interpolation characters",
    );
}
#[test]
fn branch_isolation_verified_restore_and_diff() {
    let d = fixture();
    let p = d.path();
    go(p, &["config", "validate"]);
    go(p, &["init"]);
    fail(p, &["snapshot", "create", "--name", "base"], "not atomic");
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    let first = go(p, &["storage", "status"]);
    go(
        p,
        &["snapshot", "create", "--name", "same", "--allow-nonatomic"],
    );
    let same = go(p, &["storage", "status"]);
    assert_eq!(first["objects"], same["objects"]);
    assert_eq!(first["stored_bytes"], same["stored_bytes"]);
    go(p, &["snapshot", "verify", "base"]);
    go(p, &["branch", "create", "one", "--snapshot", "base"]);
    go(p, &["branch", "create", "two", "--snapshot", "base"]);
    let first_files = resource(p, "one", "uploads");
    let second_files = resource(p, "two", "uploads");
    assert_ne!(first_files, second_files);
    assert!(first_files.join("empty").is_dir());
    fs::write(first_files.join("report.txt"), "first edit").unwrap();
    fs::write(second_files.join("second.txt"), "second edit").unwrap();
    for (branch, body) in [("one", "first"), ("two", "second")] {
        Connection::open(resource(p, branch, "database"))
            .unwrap()
            .execute("insert into messages values(?1)", [body])
            .unwrap();
    }
    assert_eq!(rows(&resource(p, "one", "database")), ["base", "first"]);
    assert_eq!(rows(&resource(p, "two", "database")), ["base", "second"]);
    assert_eq!(rows(&p.join("demo.db")), ["base"]);
    assert_eq!(
        fs::read_to_string(p.join("uploads/report.txt")).unwrap(),
        "original"
    );
    assert_eq!(
        fs::read_to_string(second_files.join("report.txt")).unwrap(),
        "original"
    );
    go(p, &["checkout", "one", "--dry-run"]);
    assert_eq!(go(p, &["status"])["active"], "main");
    go(p, &["checkout", "one"]);
    go(
        p,
        &["snapshot", "create", "--name", "after", "--allow-nonatomic"],
    );
    let diff = go(p, &["diff", "base", "after"]);
    assert_eq!(diff["changes"].as_array().unwrap().len(), 2);
    go(p, &["restore", "base", "--new-branch", "recovered"]);
    assert_eq!(rows(&resource(p, "recovered", "database")), ["base"]);
    assert_eq!(
        fs::read_to_string(resource(p, "recovered", "uploads").join("report.txt")).unwrap(),
        "original"
    );
    fail(p, &["restore", "base", "--new-branch", "main"], "protected");
}
#[test]
fn corrupt_artifact_blocks_verify_restore_and_gc() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    let obj = fs::read_dir(p.join(".branchstate/objects"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(obj, b"corrupt").unwrap();
    fail(p, &["snapshot", "verify", "base"], "branchstate:");
    fail(
        p,
        &["restore", "base", "--new-branch", "broken"],
        "branchstate:",
    );
    fail(p, &["storage", "gc", "--dry-run"], "branchstate:");
    assert_eq!(go(p, &["branch", "list"]).as_array().unwrap().len(), 1);
    assert_eq!(rows(&p.join("demo.db")), ["base"]);
}
#[test]
fn rejects_unsafe_configuration_without_echoing_credential() {
    let d = fixture();
    let p = d.path();
    for (conf, msg) in [
        (CONF.replace("development", "production"), "development"),
        (
            CONF.replace("path: uploads", "path: ../uploads"),
            "traversal",
        ),
        (CONF.replace("path: uploads", "path: .env"), "protected"),
        (
            CONF.replace("path: uploads", "path: uploads\n    depends_on: [database]")
                .replace("path: demo.db", "path: demo.db\n    depends_on: [uploads]"),
            "cycle",
        ),
    ] {
        fs::write(p.join("branchstate.yml"), conf).unwrap();
        fail(p, &["config", "validate"], msg);
    }
    fs::write(
        p.join("branchstate.yml"),
        format!("{CONF}    connection: sample-credential-do-not-echo\n"),
    )
    .unwrap();
    let a = app(p).args(["config", "validate"]).output().unwrap();
    assert!(!a.status.success());
    assert!(!String::from_utf8_lossy(&a.stderr).contains("sample-credential"));
}
#[cfg(unix)]
#[test]
fn refuses_links_in_configured_file_tree() {
    let d = fixture();
    let p = d.path();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::os::unix::fs::symlink(outside.path(), p.join("uploads/link")).unwrap();
    go(p, &["init"]);
    fail(
        p,
        &["snapshot", "create", "--name", "bad", "--allow-nonatomic"],
        "symlink",
    );
    assert!(go(p, &["snapshot", "list"]).as_array().unwrap().is_empty());
}
#[test]
fn interrupted_capture_never_publishes_and_can_be_aborted() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    fs::File::create(p.join("uploads/large.bin"))
        .unwrap()
        .set_len(192 * 1024 * 1024)
        .unwrap();
    let mut c = app(p)
        .args([
            "snapshot",
            "create",
            "--name",
            "interrupted",
            "--allow-nonatomic",
        ])
        .spawn()
        .unwrap();
    let db = Connection::open(p.join(".branchstate/meta.sqlite3")).unwrap();
    let start = Instant::now();
    let op = loop {
        if let Ok(value) = db.query_row(
            "select id from operations where target='interrupted' and status='running'",
            [],
            |r| r.get::<_, String>(0),
        ) {
            break value;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(1));
    };
    c.kill().unwrap();
    c.wait().unwrap();
    assert!(go(p, &["snapshot", "list"]).as_array().unwrap().is_empty());
    let preview = go(p, &["recover", "preview", &op]);
    assert_eq!(preview["target"], "interrupted");
    assert_eq!(preview["kind"], "snapshot");
    assert_eq!(preview["status"], "interrupted");
    assert_eq!(preview["changes_made"], false);
    assert_eq!(preview["working_directory"], "none at this operation ID");
    fail(
        p,
        &[
            "snapshot",
            "create",
            "--name",
            "blocked",
            "--allow-nonatomic",
        ],
        "interrupted operation",
    );
    go(p, &["recover", "abort", &op, "--yes"]);
    fail(p, &["recover", "preview", &op], "no interrupted operation");
    fs::remove_file(p.join("uploads/large.bin")).unwrap();
    go(
        p,
        &["snapshot", "create", "--name", "retry", "--allow-nonatomic"],
    );
    go(p, &["snapshot", "verify", "retry"]);
}

#[test]
fn recovery_previews_partial_branch_staging_without_opening_or_removing_it() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    let id = "0abc1234567890123456789012345678";
    let stage = p.join(".branchstate/work").join(id);
    fs::create_dir(&stage).unwrap();
    let partial = stage.join("partial.txt");
    fs::write(&partial, b"do not remove").unwrap();
    let db = Connection::open(p.join(".branchstate/meta.sqlite3")).unwrap();
    db.execute(
        "insert into operations(id, kind, target, status, started) values(?1,'branch-create','experiment','running',1)",
        [id],
    ).unwrap();
    let preview = go(p, &["recover", "preview", id]);
    assert_eq!(
        preview["working_directory"],
        "directory present; retained without inspecting contents"
    );
    assert_eq!(preview["kind"], "branch-create");
    assert_eq!(go(p, &["recover", "list"])[0]["status"], "running");
    assert_eq!(go(p, &["branch", "list"]).as_array().unwrap().len(), 1);
    fail(
        p,
        &["recover", "preview", "../outside"],
        "invalid operation identifier",
    );
    go(p, &["recover", "abort", id, "--yes"]);
    assert_eq!(fs::read(partial).unwrap(), b"do not remove");
}

#[test]
fn recovery_inventory_distinguishes_owned_missing_and_retained_directories() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    go(p, &["branch", "create", "present", "--snapshot", "base"]);
    let missing = go(p, &["branch", "create", "older", "--snapshot", "base"]);
    go(p, &["branch", "archive", "older", "--yes"]);
    let work = p.join(".branchstate/work");
    fs::remove_dir_all(work.join(missing["branch"]["generation"].as_str().unwrap())).unwrap();
    let interrupted = "1".repeat(32);
    let failed = "2".repeat(32);
    let unclassified = "3".repeat(32);
    for id in [&interrupted, &failed, &unclassified] {
        fs::create_dir(work.join(id)).unwrap();
        fs::write(
            work.join(id).join("secret-child.txt"),
            "do not inspect or remove",
        )
        .unwrap();
    }
    fs::write(work.join("private-unknown-name"), "not working storage").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(p.join("uploads"), work.join("4".repeat(32))).unwrap();
    let db = Connection::open(p.join(".branchstate/meta.sqlite3")).unwrap();
    for (id, status) in [(&interrupted, "running"), (&failed, "aborted")] {
        db.execute("insert into operations(id,kind,target,status,started) values(?1,'restore','synthetic',?2,1)", rusqlite::params![id,status]).unwrap();
    }
    let out = go(p, &["recover", "inventory"]);
    assert_eq!(out["changes_made"], false);
    assert_eq!(out["owned_directories_present"], 1);
    assert_eq!(out["working_directory_problems"][0]["reason"], "missing");
    assert_eq!(
        out["working_directory_problems"][0]["owners"][0],
        serde_json::json!({"kind":"branch","name":"older","archived":true})
    );
    assert_eq!(
        out["unreferenced_directories"],
        serde_json::json!([
            {"generation":interrupted,"classification":"interrupted-staging"},
            {"generation":failed,"classification":"retained-staging"},
            {"generation":unclassified,"classification":"unclassified"}
        ])
    );
    assert_eq!(out["unexpected_entries"], if cfg!(unix) { 2 } else { 1 });
    assert!(!out.to_string().contains("secret-child.txt"));
    assert!(!out.to_string().contains("private-unknown-name"));
    let journal = go(p, &["recover", "list"]);
    let interrupted_entry = journal
        .as_array()
        .unwrap()
        .iter()
        .find(|op| op["id"] == interrupted)
        .unwrap();
    assert_eq!(interrupted_entry["status"], "running");
    go(p, &["recover", "abort", &interrupted, "--yes"]);
    let after = go(p, &["recover", "inventory"]);
    assert_eq!(
        after["unreferenced_directories"][0]["classification"],
        "retained-staging"
    );
    assert!(work.join(interrupted).join("secret-child.txt").is_file());
}

#[test]
fn recovery_inventory_flags_duplicate_native_service_storage_without_running_it() {
    let d = fixture();
    let p = d.path();
    fs::write(p.join("branchstate.yml"), format!("{CONF}  pg:\n    adapter: postgresql\n    path: services/pg\n  cache:\n    adapter: redis\n    path: services/cache\n")).unwrap();
    go(p, &["init"]);
    let generation = "5".repeat(32);
    fs::create_dir(p.join(".branchstate/work").join(&generation)).unwrap();
    let db = Connection::open(p.join(".branchstate/meta.sqlite3")).unwrap();
    db.execute(
        "insert into settings values ('service:pg', ?1), ('service:cache', ?1)",
        [&generation],
    )
    .unwrap();
    let out = go(p, &["recover", "inventory"]);
    assert_eq!(out["owned_directories_present"], 0);
    assert_eq!(
        out["working_directory_problems"][0]["reason"],
        "shared-generation"
    );
    assert_eq!(
        out["working_directory_problems"][0]["owners"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(out["unreferenced_directories"], serde_json::json!([]));
}
#[test]
fn loopback_api_uses_real_project_and_refuses_other_origins() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    let mut child = app(p)
        .args(["dashboard"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    struct Guard(std::process::Child);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut rd = BufReader::new(child.stdout.take().unwrap());
    let _g = Guard(child);
    let mut a = String::new();
    rd.read_line(&mut a).unwrap();
    let addr: SocketAddr = a
        .trim()
        .strip_prefix("http://")
        .expect("build dashboard assets before running full test suite")
        .parse()
        .unwrap();
    let req = |method: &str, path: &str, host: &str, extra: &str| {
        let mut tcp = TcpStream::connect(addr).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            tcp,
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{extra}\r\n"
        )
        .unwrap();
        let mut s = String::new();
        tcp.read_to_string(&mut s).unwrap();
        s
    };
    let expected = addr.to_string();
    let read = req("GET", "/api/v1/status", &expected, "");
    assert!(read.starts_with("HTTP/1.1 200"));
    assert!(read.contains("\"name\":\"demo\""));
    assert!(req("GET", "/", &expected, "").contains("Content-Security-Policy"));
    assert!(req("GET", "/app.js", &expected, "").starts_with("HTTP/1.1 200"));
    assert!(req("GET", "/api/v1/status", "other.invalid", "").starts_with("HTTP/1.1 403"));
    assert!(
        req(
            "GET",
            "/api/v1/status",
            &expected,
            "Origin: https://other.invalid\r\n"
        )
        .starts_with("HTTP/1.1 403")
    );
    assert!(req("POST", "/api/v1/status", &expected, "").starts_with("HTTP/1.1 405"));
}

#[test]
fn three_way_preview_and_gc_preserve_all_referenced_objects() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    for (branch, body) in [("left", "edit left"), ("right", "edit right")] {
        go(p, &["branch", "create", branch, "--snapshot", "base"]);
        fs::write(resource(p, branch, "uploads").join("report.txt"), body).unwrap();
        go(
            p,
            &[
                "snapshot",
                "create",
                "--name",
                branch,
                "--branch",
                branch,
                "--allow-nonatomic",
            ],
        );
    }
    let m = go(p, &["merge", "base", "left", "right", "--dry-run"]);
    assert_eq!(m["conflicts"], 1);
    fail(p, &["snapshot", "delete", "base", "--yes"], "referenced");
    go(p, &["snapshot", "delete", "left", "--yes"]);
    assert_eq!(
        go(p, &["storage", "gc", "--dry-run"])["unreferenced_objects"],
        1
    );
    assert_eq!(go(p, &["storage", "gc", "--yes"])["removed_objects"], 1);
    go(p, &["snapshot", "verify", "base"]);
    go(p, &["snapshot", "verify", "right"]);
    assert_eq!(
        fs::read_to_string(resource(p, "left", "uploads").join("report.txt")).unwrap(),
        "edit left"
    );
}

#[test]
fn portable_bundle_round_trip_and_truncated_import_is_not_published() {
    let source = fixture();
    let target = fixture();
    let bundle = source.path().join("demo.bsnap");
    let b = bundle.to_str().unwrap();
    go(source.path(), &["init"]);
    go(
        source.path(),
        &[
            "snapshot",
            "create",
            "--name",
            "baseline",
            "--allow-nonatomic",
        ],
    );
    go(
        source.path(),
        &["export", "baseline", "--output", b, "--allow-plaintext"],
    );
    fail(
        source.path(),
        &["export", "baseline", "--output", b, "--allow-plaintext"],
        "never overwritten",
    );
    go(target.path(), &["init"]);
    go(target.path(), &["import", b, "--name", "portable"]);
    go(
        target.path(),
        &["restore", "portable", "--new-branch", "recovered"],
    );
    assert_eq!(
        rows(&resource(target.path(), "recovered", "database")),
        ["base"]
    );
    assert_eq!(
        go(target.path(), &["project", "verify"])["branches_checked"],
        2
    );
    let bytes = fs::read(bundle).unwrap();
    for (name, content, error) in [
        ("truncated", bytes[..bytes.len() - 1].to_vec(), "truncated"),
        (
            "tampered",
            {
                let mut x = bytes.clone();
                *x.last_mut().unwrap() ^= 1;
                x
            },
            "hash mismatch",
        ),
    ] {
        let f = target.path().join(name);
        fs::write(&f, content).unwrap();
        fail(
            target.path(),
            &["import", f.to_str().unwrap(), "--name", name],
            error,
        );
        fail(target.path(), &["snapshot", "verify", name], "not found");
    }
}

#[test]
fn sqlite_schema_and_keyed_data_diffs_do_not_return_data_values() {
    let d = fixture();
    let p = d.path();
    let db = Connection::open(p.join("demo.db")).unwrap();
    db.execute_batch("create table stock(sku text primary key, qty integer not null); insert into stock values('private-key',5),('deleted',2);").unwrap();
    go(p, &["init"]);
    go(
        p,
        &[
            "snapshot",
            "create",
            "--name",
            "before",
            "--allow-nonatomic",
        ],
    );
    db.execute_batch("update stock set qty=1 where sku='private-key'; delete from stock where sku='deleted'; insert into stock values('added',3); create index stockqty on stock(qty);").unwrap();
    go(
        p,
        &["snapshot", "create", "--name", "after", "--allow-nonatomic"],
    );
    let schema = go(
        p,
        &["sql-diff", "before", "after", "--resource", "database"],
    );
    assert_eq!(schema["changes"].as_array().unwrap().len(), 1);
    assert_eq!(schema["changes"][0]["name"], "stockqty");
    let counts = go(
        p,
        &[
            "sql-diff",
            "before",
            "after",
            "--resource",
            "database",
            "--table",
            "stock",
        ],
    );
    assert_eq!(counts["added"], 1);
    assert_eq!(counts["removed"], 1);
    assert_eq!(counts["changed"], 1);
    assert!(!counts.to_string().contains("private-key"));
    fail(
        p,
        &[
            "sql-diff",
            "before",
            "after",
            "--resource",
            "database",
            "--table",
            "messages",
        ],
        "primary key",
    );
}

#[test]
fn sql_diff_rejects_unsupported_adapters_and_postgres_table_mode_before_loading_snapshots() {
    let d = fixture();
    let p = d.path();
    fs::write(
        p.join("branchstate.yml"),
        format!("{CONF}  native:\n    adapter: postgresql\n    path: services/native\n"),
    )
    .unwrap();
    go(p, &["init"]);
    fail(
        p,
        &[
            "sql-diff",
            "missing",
            "also-missing",
            "--resource",
            "uploads",
        ],
        "requires an SQLite or PostgreSQL resource",
    );
    fail(
        p,
        &[
            "sql-diff",
            "missing",
            "also-missing",
            "--resource",
            "native",
            "--table",
            "items",
        ],
        "does not support --table",
    );
    fail(
        p,
        &[
            "sql-diff",
            "missing",
            "also-missing",
            "--resource",
            "unknown",
        ],
        "unknown SQL resource",
    );
}

#[test]
fn renaming_preserves_branch_identity_state_and_parent_links() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    go(p, &["branch", "create", "working", "--snapshot", "base"]);
    go(p, &["checkout", "working"]);
    go(
        p,
        &[
            "snapshot",
            "create",
            "--name",
            "working-state",
            "--allow-nonatomic",
        ],
    );
    go(
        p,
        &["branch", "create", "child", "--snapshot", "working-state"],
    );
    let before = go(p, &["branch", "inspect", "working"]);
    let renamed = go(p, &["branch", "rename", "working", "experiment"]);
    assert_eq!(renamed["id"], before["branch"]["id"]);
    assert_eq!(renamed["generation"], before["branch"]["generation"]);
    assert_eq!(
        go(p, &["branch", "inspect", "experiment"])["resources"],
        before["resources"]
    );
    assert_eq!(
        go(p, &["branch", "inspect", "child"])["branch"]["parent"],
        "experiment"
    );
    assert_eq!(
        go(p, &["snapshot", "inspect", "working-state"])["branch"],
        "experiment"
    );
    assert_eq!(go(p, &["status"])["active"], "experiment");
    fail(p, &["branch", "inspect", "working"], "branch not found");
    fail(p, &["branch", "rename", "main", "old-main"], "protected");
    fail(
        p,
        &["branch", "rename", "experiment", "child"],
        "already exists",
    );
    assert_eq!(go(p, &["branch", "protect", "experiment"])["changed"], true);
    assert_eq!(
        go(p, &["branch", "protect", "experiment"])["changed"],
        false
    );
    assert_eq!(
        go(p, &["branch", "inspect", "experiment"])["protected"],
        true
    );
    fail(
        p,
        &["branch", "rename", "experiment", "new-exp"],
        "protected",
    );
    assert_eq!(rows(&resource(p, "experiment", "database")), ["base"]);
}

#[test]
fn archive_hides_a_branch_without_discarding_state_or_snapshot_references() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    go(p, &["branch", "create", "experiment", "--snapshot", "base"]);
    let path = resource(p, "experiment", "uploads").join("report.txt");
    fs::write(&path, "unique changes").unwrap();
    fail(p, &["branch", "archive", "main", "--yes"], "protected");
    go(p, &["checkout", "experiment"]);
    fail(
        p,
        &["branch", "archive", "experiment", "--yes"],
        "active branch",
    );
    go(p, &["checkout", "main"]);
    go(p, &["branch", "archive", "experiment", "--yes"]);
    assert_eq!(go(p, &["branch", "list"]).as_array().unwrap().len(), 1);
    assert_eq!(go(p, &["branch", "archived"])[0]["name"], "experiment");
    assert_eq!(
        go(p, &["status"])["archived_branches"][0]["name"],
        "experiment"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "unique changes");
    fail(p, &["checkout", "experiment"], "archived");
    fail(
        p,
        &["branch", "create", "experiment", "--snapshot", "base"],
        "already exists",
    );
    fail(p, &["snapshot", "delete", "base", "--yes"], "referenced");
    go(p, &["branch", "unarchive", "experiment"]);
    assert_eq!(
        resource(p, "experiment", "uploads").join("report.txt"),
        path
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "unique changes");
}

#[test]
fn project_verify_deduplicates_and_detects_missing_active_snapshot_objects() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    assert_eq!(go(p, &["project", "verify"])["unique_objects_checked"], 0);
    go(
        p,
        &["snapshot", "create", "--name", "one", "--allow-nonatomic"],
    );
    go(
        p,
        &["snapshot", "create", "--name", "two", "--allow-nonatomic"],
    );
    let v = go(p, &["project", "verify"]);
    assert_eq!(v["snapshots"], 2);
    assert_eq!(
        v["unique_objects_checked"],
        go(p, &["storage", "status"])["objects"]
    );
    let objects = p.join(".branchstate/objects");
    let missing = std::fs::read_dir(objects)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::remove_file(missing).unwrap();
    fail(p, &["project", "verify"], "verify referenced object");
    assert_eq!(go(p, &["snapshot", "list"]).as_array().unwrap().len(), 2);
}

#[test]
fn project_verify_checks_archived_lineage_and_distinct_managed_generations() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    go(p, &["branch", "create", "parent", "--snapshot", "base"]);
    go(
        p,
        &[
            "branch",
            "create",
            "child",
            "--from",
            "parent",
            "--allow-nonatomic",
        ],
    );
    go(
        p,
        &[
            "snapshot",
            "create",
            "--name",
            "child-state",
            "--branch",
            "child",
            "--allow-nonatomic",
        ],
    );
    go(p, &["branch", "archive", "parent", "--yes"]);
    assert_eq!(go(p, &["project", "verify"])["branches_checked"], 3);
    let db = Connection::open(p.join(".branchstate/meta.sqlite3")).unwrap();
    let update = |sql| {
        assert_eq!(db.execute(sql, []).unwrap(), 1);
    };
    let original_generation: String = db
        .query_row(
            "select generation from branches where name='child'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    update(
        "update branches set generation=(select generation from branches where name='parent') where name='child'",
    );
    fail(p, &["project", "verify"], "share a working generation");
    db.execute(
        "update branches set generation=?1 where name='child'",
        [&original_generation],
    )
    .unwrap();
    update("update branches set parent='unknown' where name='child'");
    fail(
        p,
        &["project", "verify"],
        "does not match its source snapshot",
    );
    update("update branches set parent='parent' where name='child'");
    update("update snapshots set branch='missing' where name='child-state'");
    fail(p, &["project", "verify"], "no originating branch");
    update("update snapshots set branch='child' where name='child-state'");
    update(
        "update branches set parent='child',source_snapshot=(select id from snapshots where name='child-state') where name='parent'",
    );
    fail(p, &["project", "verify"], "cycle in branch ancestry");
    update(
        "update branches set parent='main',source_snapshot=(select id from snapshots where name='base') where name='parent'",
    );
    assert_eq!(go(p, &["project", "verify"])["branches_checked"], 3);
    assert_eq!(rows(&p.join("demo.db")), ["base"]);
}

#[test]
fn retention_preview_respects_pins_and_archived_branch_references() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    for n in ["pinned", "base", "candidate", "recent"] {
        go(p, &["snapshot", "create", "--name", n, "--allow-nonatomic"]);
    }
    go(p, &["branch", "create", "old-branch", "--snapshot", "base"]);
    go(p, &["branch", "archive", "old-branch", "--yes"]);
    assert_eq!(go(p, &["snapshot", "pin", "pinned"])["changed"], true);
    assert_eq!(go(p, &["snapshot", "pin", "pinned"])["changed"], false);
    assert!(
        go(p, &["snapshot", "list"])
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["name"] == "pinned" && x["pinned"] == true)
    );
    fail(p, &["snapshot", "delete", "pinned", "--yes"], "pinned");
    let plan = go(p, &["snapshot", "retention", "--keep", "1", "--dry-run"]);
    assert_eq!(plan["candidates"], serde_json::json!(["candidate"]));
    assert_eq!(plan["deleted"], 0);
    assert_eq!(go(p, &["snapshot", "list"]).as_array().unwrap().len(), 4);
    fail(
        p,
        &["snapshot", "retention", "--keep", "0", "--dry-run"],
        "at least one",
    );
    go(p, &["snapshot", "unpin", "pinned"]);
    assert_eq!(
        go(p, &["snapshot", "retention", "--keep", "1", "--dry-run"])["candidates"],
        serde_json::json!(["candidate", "pinned"])
    );
    go(p, &["snapshot", "delete", "pinned", "--yes"]);
    fail(p, &["snapshot", "delete", "base", "--yes"], "referenced");
}

#[test]
fn metadata_backup_is_standalone_and_never_replaces_files() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    go(p, &["snapshot", "pin", "base"]);
    go(p, &["branch", "create", "experiment", "--snapshot", "base"]);
    let backup = go(
        p,
        &["project", "backup-metadata", "--output", "backup.sqlite3"],
    );
    assert_eq!(backup["verified"], true);
    let copy = Connection::open_with_flags(
        p.join("backup.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let different: String = copy
        .query_row("pragma quick_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(different, "ok");
    let stored: i64 = copy
        .query_row("select count(*) from branches", [], |r| r.get(0))
        .unwrap();
    let pinned: i64 = copy
        .query_row(
            "select count(*) from settings where key like 'pinned:%' and val='true'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!((stored, pinned), (2, 1));
    assert!(!p.join("backup.sqlite3-wal").exists());
    let original = std::fs::read(p.join("backup.sqlite3")).unwrap();
    fail(
        p,
        &["project", "backup-metadata", "--output", "backup.sqlite3"],
        "will not be overwritten",
    );
    assert_eq!(std::fs::read(p.join("backup.sqlite3")).unwrap(), original);
    fail(
        p,
        &[
            "project",
            "backup-metadata",
            "--output",
            ".branchstate/output",
        ],
        "outside the managed",
    );
}

#[test]
fn verifies_backup_catalog_and_its_objects_without_replacing_the_live_catalog() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    go(p, &["branch", "create", "experiment", "--snapshot", "base"]);
    go(
        p,
        &["project", "backup-metadata", "--output", "backup.sqlite3"],
    );
    let bytes = fs::read(p.join("backup.sqlite3")).unwrap();
    go(p, &["checkout", "experiment"]);
    fs::write(p.join("uploads/report.txt"), "different live bytes").unwrap();
    go(
        p,
        &[
            "snapshot",
            "create",
            "--name",
            "later",
            "--branch",
            "main",
            "--allow-nonatomic",
        ],
    );
    let cmd = [
        "project",
        "verify-metadata-backup",
        "--input",
        "backup.sqlite3",
    ];
    let reviewed = go(p, &cmd);
    assert_eq!(reviewed["verified"], true);
    assert_eq!(reviewed["restored"], false);
    assert_eq!(reviewed["active_branch"], "main");
    assert_eq!(reviewed["branches_checked"], 2);
    assert_eq!(reviewed["snapshots"], 1);
    assert_eq!(go(p, &["status"])["active"], "experiment");
    assert_eq!(go(p, &["project", "verify"])["snapshots"], 2);
    assert_eq!(fs::read(p.join("backup.sqlite3")).unwrap(), bytes);
    assert!(!p.join("backup.sqlite3-journal").exists());
    assert!(!p.join("backup.sqlite3-wal").exists());
    assert!(!p.join("backup.sqlite3-shm").exists());

    let backup_snapshot = go(p, &["snapshot", "inspect", "base"]);
    let file = backup_snapshot["manifest"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"] == "report.txt")
        .unwrap();
    let object = p
        .join(".branchstate/objects")
        .join(file["hash"].as_str().unwrap());
    fs::remove_file(object).unwrap();
    fail(p, &cmd, "verify referenced object in snapshot base");
    assert_eq!(fs::read(p.join("backup.sqlite3")).unwrap(), bytes);
}

#[test]
fn refuses_unrelated_catalogs_journal_sidecars_and_non_catalog_databases() {
    let d = fixture();
    let other = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(other.path(), &["init"]);
    go(
        other.path(),
        &["project", "backup-metadata", "--output", "foreign.sqlite3"],
    );
    let review = |file| ["project", "verify-metadata-backup", "--input", file];
    let foreign = other.path().join("foreign.sqlite3");
    fail(p, &review(foreign.to_str().unwrap()), "different project");
    fail(
        p,
        &review(".branchstate/meta.sqlite3"),
        "outside the managed state directory",
    );
    go(
        p,
        &["project", "backup-metadata", "--output", "backup.sqlite3"],
    );
    fs::write(p.join("backup.sqlite3-wal"), "an unexpected sidecar").unwrap();
    fail(
        p,
        &review("backup.sqlite3"),
        "must not have SQLite journal or WAL sidecars",
    );
    assert_eq!(
        fs::read_to_string(p.join("backup.sqlite3-wal")).unwrap(),
        "an unexpected sidecar"
    );
    let fake = Connection::open(p.join("different.sqlite3")).unwrap();
    fake.execute_batch("pragma user_version=1; create table unrelated(data);")
        .unwrap();
    drop(fake);
    fail(p, &review("different.sqlite3"), "expected catalog tables");
}

#[test]
fn export_destinations_never_create_files_in_managed_or_source_storage() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    for (target, expected) in [
        (
            "uploads/empty/output",
            "outside configured source resources",
        ),
        ("uploads/output", "outside configured source resources"),
        (
            ".branchstate/work/output",
            "outside the managed state directory",
        ),
    ] {
        fail(
            p,
            &["project", "backup-metadata", "--output", target],
            expected,
        );
        fail(
            p,
            &["export", "base", "--output", target, "--allow-plaintext"],
            expected,
        );
        assert!(!p.join(target).exists());
    }
    fs::remove_file(p.join("demo.db")).unwrap();
    fail(
        p,
        &["project", "backup-metadata", "--output", "demo.db"],
        "outside configured source resources",
    );
    assert!(!p.join("demo.db").exists());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(p.join("uploads"), p.join("alias")).unwrap();
        fail(
            p,
            &[
                "export",
                "base",
                "--output",
                "alias/output",
                "--allow-plaintext",
            ],
            "outside configured source resources",
        );
        assert!(!p.join("uploads/output").exists());
    }
    fs::create_dir(p.join("uploads-other")).unwrap();
    go(
        p,
        &[
            "project",
            "backup-metadata",
            "--output",
            "uploads-other/catalog.sqlite3",
        ],
    );
    go(
        p,
        &[
            "export",
            "base",
            "--output",
            "uploads-other/public-name.bsnap",
            "--allow-plaintext",
        ],
    );
    assert_eq!(
        fs::read_to_string(p.join("uploads/report.txt")).unwrap(),
        "original"
    );
    assert!(p.join("uploads-other/catalog.sqlite3").is_file());
}

#[test]
fn metadata_restore_preview_reports_catalog_differences_and_missing_work_without_changing_state() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    for snapshot in ["base", "backup-only"] {
        go(
            p,
            &[
                "snapshot",
                "create",
                "--name",
                snapshot,
                "--allow-nonatomic",
            ],
        );
    }
    let branch = go(p, &["branch", "create", "previous", "--snapshot", "base"]);
    go(
        p,
        &["project", "backup-metadata", "--output", "backup.sqlite3"],
    );
    go(p, &["branch", "rename", "previous", "renamed"]);
    go(p, &["branch", "create", "new-branch", "--snapshot", "base"]);
    go(p, &["checkout", "new-branch"]);
    go(p, &["snapshot", "delete", "backup-only", "--yes"]);
    go(
        p,
        &[
            "snapshot",
            "create",
            "--name",
            "live-only",
            "--allow-nonatomic",
        ],
    );
    fs::remove_dir_all(
        p.join(".branchstate/work")
            .join(branch["branch"]["generation"].as_str().unwrap()),
    )
    .unwrap();
    let live_before = go(p, &["status"]);
    let backup_before = fs::read(p.join("backup.sqlite3")).unwrap();
    let plan = go(
        p,
        &[
            "project",
            "preview-metadata-restore",
            "--input",
            "backup.sqlite3",
        ],
    );
    assert_eq!(plan["restored"], false);
    assert_eq!(
        plan["active_branch"],
        serde_json::json!({"live":"new-branch","backup":"main"})
    );
    assert_eq!(
        plan["branches"]["only_in_live"],
        serde_json::json!(["new-branch"])
    );
    assert_eq!(
        plan["branches"]["name_changes"],
        serde_json::json!([{"live":"renamed","backup":"previous"}])
    );
    assert_eq!(
        plan["snapshots"]["only_in_live"],
        serde_json::json!(["live-only"])
    );
    assert_eq!(
        plan["snapshots"]["only_in_backup"],
        serde_json::json!(["backup-only"])
    );
    assert_eq!(
        plan["backup_working_directories_unavailable"],
        serde_json::json!([{"kind":"branch","name":"previous"}])
    );
    assert_eq!(go(p, &["status"]), live_before);
    assert_eq!(fs::read(p.join("backup.sqlite3")).unwrap(), backup_before);
}

#[test]
fn sqlite_migration_rehearsal_reports_schema_changes_without_applying_data_or_sql() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    fs::create_dir(p.join("migrations")).unwrap();
    fs::write(p.join("migrations/change.sql"), "alter table messages add column note text default 'private-schema-default';\nupdate messages set body='private-row-after';\ncreate index note_idx on messages(note);").unwrap();
    let r = go(
        p,
        &[
            "migration",
            "rehearse",
            "base",
            "--resource",
            "database",
            "--script",
            "migrations/change.sql",
        ],
    );
    assert_eq!(r["rolled_back"], true);
    assert_eq!(r["integrity_checked"], true);
    assert_eq!(r["schema_changes"].as_array().unwrap().len(), 2);
    assert!(
        r["schema_changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["name"] == "note_idx" && e["change"] == "added")
    );
    assert!(!r.to_string().contains("private-schema-default"));
    assert!(!r.to_string().contains("private-row-after"));
    assert_eq!(rows(&p.join("demo.db")), ["base"]);
    go(p, &["restore", "base", "--new-branch", "unchanged"]);
    let stored = Connection::open(resource(p, "unchanged", "database")).unwrap();
    assert!(stored.prepare("select note from messages").is_err());
    assert_eq!(rows(&resource(p, "unchanged", "database")), ["base"]);
}

#[test]
fn sqlite_migration_refuses_external_writes_transactions_and_foreign_key_violations() {
    let d = fixture();
    let p = d.path();
    go(p, &["init"]);
    go(
        p,
        &["snapshot", "create", "--name", "base", "--allow-nonatomic"],
    );
    let args = [
        "migration",
        "rehearse",
        "base",
        "--resource",
        "database",
        "--script",
        "input.sql",
    ];
    for sql in [
        "ATTACH DATABASE 'outside.sqlite' AS external;",
        "VACUUM INTO 'outside.sqlite';",
        "COMMIT;",
        "PRAGMA writable_schema=ON;",
        "CREATE TEMP TABLE elsewhere(value);",
        "CREATE VIRTUAL TABLE search USING fts5(body);",
    ] {
        fs::write(p.join("input.sql"), sql).unwrap();
        let output = app(p).args(args).output().unwrap();
        assert!(!output.status.success(), "unexpected acceptance of {sql}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("outside.sqlite"));
        assert!(!p.join("outside.sqlite").exists());
    }
    fs::write(p.join("input.sql"), "create table parent(id integer primary key); create table child(id references parent(id) deferrable initially deferred); insert into child values(46);").unwrap();
    fail(p, &args, "foreign key check found a violation");
    fs::write(
        p.join("input.sql"),
        "INSERT INTO not_a_table VALUES('must-not-appear-in-errors');",
    )
    .unwrap();
    let output = app(p).args(args).output().unwrap();
    assert!(!output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("must-not-appear-in-errors"));
    assert_eq!(rows(&p.join("demo.db")), ["base"]);
    assert_eq!(go(p, &["snapshot", "list"]).as_array().unwrap().len(), 1);
}
