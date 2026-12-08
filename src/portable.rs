use crate::{artifacts, cas::Cas, config::Adapter, engine::Manifest};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

pub const MAGIC: &[u8; 8] = b"BSNAP001";
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;

// Sorted by digest, independent of source path and system locale.
fn objects(manifest: &Manifest) -> Result<BTreeMap<&str, (u64, bool)>> {
    let mut objects = BTreeMap::new();
    for e in &manifest.entries {
        if let Some(digest) = &e.hash {
            let value = objects.entry(digest.as_str()).or_insert((e.size, false));
            ensure!(value.0 == e.size, "conflicting lengths for the same digest");
            value.1 |= e.adapter == Adapter::Sqlite;
        }
    }
    Ok(objects)
}

pub fn export(cas: &Cas, manifest: &Manifest, output: &Path) -> Result<u64> {
    let out_dir = output
        .parent()
        .filter(|x| !x.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut buffer = tempfile::NamedTempFile::new_in(out_dir)?;
    let payload = serde_json::to_vec(manifest)?;
    ensure!(
        (payload.len() as u64) <= MAX_MANIFEST,
        "manifest exceeds bundle limit"
    );
    buffer.write_all(MAGIC)?;
    buffer.write_all(&(payload.len() as u64).to_le_bytes())?;
    buffer.write_all(&payload)?;
    for (digest, (len, _)) in objects(manifest)? {
        cas.read(digest, len, &mut buffer)?;
    }
    buffer.as_file().sync_all()?;
    let out = buffer
        .persist_noclobber(output)
        .map_err(|e| e.error)
        .context("cannot create bundle (existing destination is never overwritten)")?;
    let bytes = out.metadata()?.len();
    crate::cas::sync_dir(out_dir)?;
    Ok(bytes)
}

pub fn read_header(input: &Path) -> Result<(File, Manifest)> {
    let m = crate::config::metadata(input)?;
    ensure!(m.is_file(), "bundle must be a regular file");
    // The additional bytes are header and manifest; raw artifacts are bounded by the engine.
    ensure!(
        m.len() <= (4u64 << 30) + MAX_MANIFEST + 16,
        "bundle exceeds size limit"
    );
    let mut f = File::open(input)?;
    let mut tag = [0u8; 8];
    let mut len = [0u8; 8];
    f.read_exact(&mut tag).context("truncated bundle header")?;
    ensure!(&tag == MAGIC, "unsupported bundle format");
    f.read_exact(&mut len).context("truncated bundle header")?;
    let len = u64::from_le_bytes(len);
    ensure!(len <= MAX_MANIFEST, "manifest exceeds bundle limit");
    let mut body = vec![0u8; len as usize];
    f.read_exact(&mut body)
        .context("truncated bundle manifest")?;
    let m = serde_json::from_slice(&body).context("invalid bundle manifest")?;
    Ok((f, m))
}

pub fn ingest(mut input: File, manifest: &Manifest, cas: &Cas, staging: &Path) -> Result<()> {
    for (digest, (len, is_database)) in objects(manifest)? {
        let mut temp = tempfile::NamedTempFile::new_in(staging)?;
        let written = io::copy(&mut (&mut input).take(len), &mut temp)?;
        ensure!(written == len, "truncated bundle artifact");
        temp.as_file().sync_all()?;
        let (actual, n) = cas.put(temp.path())?;
        ensure!(
            actual == digest && n == len,
            "bundle artifact hash mismatch"
        );
        if is_database {
            artifacts::verify_sqlite(temp.path())
                .context("bundle SQLite integrity verification failed")?;
        }
    }
    let mut trailing = [0];
    ensure!(
        input.read(&mut trailing)? == 0,
        "unexpected trailing bytes after bundle"
    );
    Ok(())
}
