//! webOS uses an ar container with two gzipped tar archives. Construct from
//! an allowlist so old build products cannot enter an update.
use crate::Result;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{collections::BTreeMap, io::Read, path::Path};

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

    fn encode(&self) -> Result<Vec<u8>> {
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
            h.set_mtime(0);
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
    let mut archive = ar::Builder::new(Vec::new());
    for (name, bytes) in [
        ("debian-binary", b"2.0\n".to_vec()),
        ("control.tar.gz", control.encode()?),
        ("data.tar.gz", data.encode()?),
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
