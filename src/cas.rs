use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
pub const MAX: u64 = 512 * 1024 * 1024;

pub struct Cas(pub PathBuf);

impl Cas {
    fn path(&self, hash: &str) -> Result<PathBuf> {
        ensure!(
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "invalid object identifier"
        );
        Ok(self.0.join(hash))
    }
    pub fn put(&self, p: &Path) -> Result<(String, u64)> {
        let mut source = File::open(p)?;
        let mut t = tempfile::NamedTempFile::new_in(&self.0)?;
        let mut enc = zstd::stream::Encoder::new(t.as_file_mut(), 3)?;
        let (hash, size) = stream(&mut source, &mut enc)?;
        enc.finish()?;
        t.as_file().sync_all()?;
        let target = self.path(&hash)?;
        match t.persist_noclobber(&target) {
            Ok(_) => sync_dir(&self.0)?,
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {
                self.read(&hash, size, &mut io::sink())?
            }
            Err(e) => return Err(e.error.into()),
        }
        Ok((hash, size))
    }
    pub fn read(&self, hash: &str, size: u64, out: &mut impl Write) -> Result<()> {
        ensure!(size <= MAX, "object exceeds supported limit");
        let p = self.path(hash)?;
        let m = crate::config::metadata(&p).context("missing or unsafe object")?;
        ensure!(m.is_file(), "object is not a regular file");
        let mut reader = zstd::stream::Decoder::new(File::open(p)?)?.take(size + 1);
        let (actual, n) = stream(&mut reader, out)?;
        ensure!(
            hash == actual && n == size,
            "corrupt artifact: checksum or length mismatch ({hash})"
        );
        Ok(())
    }
    pub fn objects(&self) -> Result<Vec<(String, u64)>> {
        let mut ret = vec![];
        for ent in fs::read_dir(&self.0)? {
            let e = ent?;
            if let Some(s) = e.file_name().to_str()
                && self.path(s).is_ok()
            {
                let metadata = crate::config::metadata(&e.path())?;
                ensure!(metadata.is_file(), "unsafe object type");
                ret.push((s.to_string(), metadata.len()));
            }
        }
        Ok(ret)
    }
}

pub fn sync_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn stream(input: &mut impl Read, output: &mut impl Write) -> Result<(String, u64)> {
    let mut h = Sha256::new();
    let mut b = [0_u8; 65536];
    let mut total = 0;
    loop {
        let n = input.read(&mut b)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= MAX, "file exceeds the 512 MiB artifact limit");
        h.update(&b[..n]);
        output.write_all(&b[..n])?;
    }
    Ok((format!("{:x}", h.finalize()), total))
}
