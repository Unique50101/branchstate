//! A narrow generated Compose model; never parse or combine user Compose files.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::PathBuf;

fn pinned_image(s: &str) -> bool {
    let Some((name, digest)) = s.split_once("@sha256:") else {
        return false;
    };
    if name.len() > 255
        || digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return false;
    }
    let mut parts = name.split('/');
    // Fully qualified registry, with no implicit Docker Hub resolution or registry port.
    let Some(registry) = parts.next() else {
        return false;
    };
    registry.contains('.')
        && registry.split('.').all(|p| {
            !p.is_empty()
                && p.bytes().all(|b| simple(b) || b == b'-')
                && p.as_bytes().first().is_some_and(|b| simple(*b))
                && p.as_bytes().last().is_some_and(|b| simple(*b))
        })
        && parts.clone().next().is_some()
        && parts.all(|p| {
            p.split(['.', '_', '-'])
                .all(|word| !word.is_empty() && word.bytes().all(simple))
        })
}

fn simple(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

fn run_as(s: &str) -> Option<(u32, u32)> {
    let (uid, gid) = s.split_once(':')?;
    let parse = |p: &str| {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse::<u32>()
            .ok()
            .filter(|n| *n > 0 && *n <= i32::MAX as u32)
    };
    Some((parse(uid)?, parse(gid)?))
}

pub fn render(
    project: &str,
    image: &str,
    user: &str,
    bindings: &[(String, PathBuf)],
) -> Result<Value> {
    ensure!(
        cfg!(unix),
        "Compose rendering currently requires a POSIX host path"
    );
    ensure!(
        pinned_image(image),
        "use a fully qualified image pinned with @sha256: and 64 lower-case hex digits"
    );
    let (uid, gid) = run_as(user).context("use a non-root numeric UID:GID")?;
    let mut volumes = Vec::with_capacity(bindings.len());
    for (resource, path) in bindings {
        let source = path.to_str().context("Compose mount paths must be UTF-8")?;
        ensure!(
            source.starts_with('/')
                && !source
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '$' | '\\')),
            "Compose mount paths must be absolute and contain no interpolation characters or escapes"
        );
        volumes.push(json!({
            "type":"bind", "source":source, "target":format!("/branchstate/{resource}"),
            "read_only":true, "bind":{"create_host_path":false,"propagation":"rprivate"}
        }));
    }
    Ok(json!({"name":project,"services":{"app":{
        "image":image, "pull_policy":"never", "network_mode":"none", "user":format!("{uid}:{gid}"),
        "read_only":true, "cap_drop":["ALL"], "security_opt":["no-new-privileges:true"],
        "init":true, "pids_limit":64, "mem_limit":"512m", "cpus":1, "tmpfs":["/tmp:rw,nosuid,nodev,noexec,size=16777216,mode=1777"],
        "volumes":volumes
    }}}))
}
