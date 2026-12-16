//! webOS uses an ar container with two gzipped tar archives. Construct from
//! an allowlist so old build products cannot enter an update.
use crate::Result;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    collections::BTreeMap, ffi::OsString, io::Read, path::Path, process::Command, time::UNIX_EPOCH,
};

// webOS rejects packages where every data entry has a zero mtime. Use one
// source timestamp for both archives so rebuilding never reads the clock.
fn source_mtime(root: &Path, epoch: Option<OsString>) -> Result<u64> {
    let mtime = if let Some(value) = epoch {
        value
            .to_str()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or("Invalid SOURCE_DATE_EPOCH")?
    } else if root.join(".git").exists() {
        let output = crate::command(
            Command::new("git")
                .current_dir(root)
                .args(["log", "-1", "--format=%ct"]),
            10,
        )?;
        std::str::from_utf8(&output.stdout)?.trim().parse()?
    } else {
        root.join("Cargo.toml")
            .metadata()?
            .modified()?
            .duration_since(UNIX_EPOCH)?
            .as_secs()
    };
    if mtime == 0 {
        return Err("webOS requires a positive timestamp. Set SOURCE_DATE_EPOCH to a positive Unix timestamp.".into());
    }
    Ok(mtime)
}

#[derive(Default)]
pub struct Files(BTreeMap<String, (u32, Vec<u8>)>);

impl Files {
    pub fn add(&mut self, path: &str, data: Vec<u8>, executable: bool) -> Result<()> {
        if data.is_empty() || self.0.contains_key(path) {
            return Err(format!("Empty or duplicate package file {path}").into());
        }
        for parent in Path::new(path).ancestors().skip(1) {
            if !parent.as_os_str().is_empty() {
                self.0
                    .entry(format!("{}/", parent.display()))
                    .or_insert((0o755, vec![]));
            }
        }
        self.0.insert(
            path.to_owned(),
            (if executable { 0o755 } else { 0o644 }, data),
        );
        Ok(())
    }

    pub fn size(&self) -> usize {
        self.0.values().map(|(_, data)| data.len()).sum()
    }

    fn encode(&self, mtime: u64) -> Result<Vec<u8>> {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::best()));
        for (path, (mode, data)) in &self.0 {
            let mut h = tar::Header::new_ustar();
            h.set_entry_type(if path.ends_with('/') {
                tar::EntryType::Directory
            } else {
                tar::EntryType::Regular
            });
            h.set_mode(*mode);
            h.set_size(data.len() as u64);
            h.set_uid(0);
            h.set_gid(0);
            h.set_mtime(mtime);
            tar.append_data(&mut h, path, data.as_slice())?;
        }
        Ok(tar.into_inner()?.finish()?)
    }

    fn verify(&self, reader: impl Read) -> Result<()> {
        let mut archive = tar::Archive::new(GzDecoder::new(reader));
        let mut expected = self.0.iter();
        for entry in archive.entries()? {
            let mut entry = entry?;
            let (path, (mode, data)) = expected.next().ok_or("Unexpected tar entry")?;
            let mut actual = vec![];
            entry.read_to_end(&mut actual)?;
            let kind = entry.header().entry_type();
            if entry.header().mtime()? == 0 {
                return Err(format!("Zero timestamp for {path}").into());
            }
            if entry.path()?.as_ref() != Path::new(path)
                || entry.header().mode()? != *mode
                || !(if path.ends_with('/') {
                    kind.is_dir()
                } else {
                    kind.is_file()
                })
                || &actual != data
            {
                return Err(format!("Packaged content or permissions differ for {path}").into());
            }
        }
        if expected.next().is_some() {
            return Err("Incomplete IPK contents".into());
        }
        // Consume the gzip trailer, including its CRC.
        std::io::copy(&mut archive.into_inner(), &mut std::io::sink())?;
        Ok(())
    }
}

pub fn build(control: &Files, data: &Files) -> Result<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mtime = source_mtime(root, std::env::var_os("SOURCE_DATE_EPOCH"))?;
    let mut archive = ar::Builder::new(Vec::new());
    for (name, bytes) in [
        ("debian-binary", b"2.0\n".to_vec()),
        ("control.tar.gz", control.encode(mtime)?),
        ("data.tar.gz", data.encode(mtime)?),
    ] {
        let mut h = ar::Header::new(name.as_bytes().to_vec(), bytes.len() as u64);
        h.set_mode(0o100644);
        archive.append(&h, bytes.as_slice())?;
    }
    Ok(archive.into_inner()?)
}

pub fn verify(bytes: &[u8], control: &Files, data: &Files) -> Result<()> {
    let mut archive = ar::Archive::new(bytes);
    for (name, files) in [
        ("debian-binary", None),
        ("control.tar.gz", Some(control)),
        ("data.tar.gz", Some(data)),
    ] {
        let mut entry = archive.next_entry().ok_or("Missing IPK member")??;
        if entry.header().identifier() != name.as_bytes() {
            return Err("Incorrect IPK structure".into());
        }
        if let Some(files) = files {
            files.verify(entry)?;
        } else {
            let mut version = String::new();
            entry.read_to_string(&mut version)?;
            if version != "2.0\n" {
                return Err("Incorrect IPK version".into());
            }
        }
    }
    if archive.next_entry().is_some() {
        return Err("Unexpected IPK member".into());
    }
    Ok(())
}

#[test]
fn source_epoch_overrides_exported_tree_timestamp() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert_eq!(
        source_mtime(root, Some("1700000000".into())).unwrap(),
        1_700_000_000
    );
    for bad in ["0", "-1", "invalid"] {
        assert!(source_mtime(root, Some(bad.into())).is_err());
    }
    let manifest = std::fs::File::create(root.join("Cargo.toml")).unwrap();
    let modified = manifest.metadata().unwrap().modified().unwrap();
    assert_eq!(
        source_mtime(root, None).unwrap(),
        modified.duration_since(UNIX_EPOCH).unwrap().as_secs()
    );
}

#[test]
fn tar_entries_use_source_time_and_reject_zero() {
    let mut files = Files::default();
    files.add("usr/palm/app", vec![42], true).unwrap();
    let bytes = files.encode(1_700_000_000).unwrap();
    let mut archive = tar::Archive::new(GzDecoder::new(bytes.as_slice()));
    for entry in archive.entries().unwrap() {
        assert_eq!(entry.unwrap().header().mtime().unwrap(), 1_700_000_000);
    }
    assert!(files.verify(files.encode(0).unwrap().as_slice()).is_err());
}

#[test]
fn round_trip_rejects_truncation_and_mode_changes() {
    let mut control = Files::default();
    control
        .add("control", b"Architecture: arm\n".to_vec(), false)
        .unwrap();
    let mut files = Files::default();
    files.add("usr/palm/app", vec![42], true).unwrap();
    let ipk = build(&control, &files).unwrap();
    verify(&ipk, &control, &files).unwrap();
    assert_eq!(ipk, build(&control, &files).unwrap());
    assert!(verify(&ipk[..ipk.len() - 10], &control, &files).is_err());
    files.0.get_mut("usr/palm/app").unwrap().0 = 0o644;
    assert!(verify(&ipk, &control, &files).is_err());
}
