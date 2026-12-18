//! Shared mappings outlive the standalone app when another launcher can use them.
//! Homebrew can remove the app without ever calling its controller.
use crate::{
    Result,
    store::{
        CONFIG, HOOK, ID, LOG, LUMA_HOOK, RESULT, SETTINGS, SOCKET, STATUS, Store, remove, write,
    },
};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub(crate) const BACKUP: &str = "mappings.json";
pub(crate) const CHECK: &str = "zz-magic-mapper-cleanup";
const LUMA: &str = "com.ecklf.luma";
const MARKER: &str = "magic-mapper-runtime";
const VOLUMES: &str = "cleanup-roots";
// Order is part of the on-disk format. Each digit records whether we have
// seen that application directory, never which applications are installed.
const ROOTS: [&str; 5] = [
    "/media/developer/apps/usr/palm/applications",
    "/media/cryptofs/apps/usr/palm/applications",
    "/usr/palm/applications",
    "/media/system/apps/usr/palm/applications",
    "/mnt/otncabi/usr/palm/applications",
];
const OWNED: &[&str] = &[
    CONFIG,
    BACKUP,
    SETTINGS,
    STATUS,
    LOG,
    RESULT,
    SOCKET,
    "discover-request.json",
    "magic-mapper.pid",
    "daemon.lock",
];

// Only fixed, compile-time names go into the startup script. In particular,
// never interpolate a preview path, a launcher hook or an app ID from disk.
fn script() -> String {
    include_str!("cleanup.sh")
        .replace("@DEVELOPER@", ROOTS[0])
        .replace("@STANDALONE@", ID)
        .replace("@LUMA@", LUMA)
        .replace("@MARKER@", MARKER)
        .replace("@ROOTS@", &ROOTS.join(" "))
        .replace("@VOLUMES@", VOLUMES)
        .replace("@MASK@", &"[01]".repeat(ROOTS.len()))
        .replace("@FILES@", &OWNED.join(" "))
        .replace("@HOOK@", HOOK)
        .replace("@LUMA_HOOK@", LUMA_HOOK)
        .replace("@CHECK@", CHECK)
}

// A damaged or unavailable cleanup check must not break normal startup,
// prevent disabling the mapper, or turn an accepted uninstall into a failure.
pub(crate) fn arrange(store: &Store) {
    let _ = install(store);
}

fn install(store: &Store) -> Result<()> {
    let path = store.hooks.join(CHECK);
    let existing = store.hook_script(CHECK)?;
    if existing.as_ref().is_some_and(|body| *body != script()) {
        return Ok(());
    }
    let previous = volumes(store)?;
    let mut seen = previous.unwrap_or([b'0'; ROOTS.len()]);
    for (flag, path) in seen.iter_mut().zip(ROOTS) {
        if present(&root(store, path))? {
            *flag = b'1';
        }
    }
    if previous != Some(seen) {
        let mut bytes = seen.to_vec();
        bytes.push(b'\n');
        write(&store.path(VOLUMES), &bytes, 0o600)?;
    }
    if existing.is_some() {
        return Ok(());
    }
    // Publish the complete executable without replacing a concurrent writer.
    // run-parts ignores temporary filenames containing a dot.
    let mut temp = store
        .hooks
        .join(format!(".mm-check-{}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut suffix = 0;
    let mut file = loop {
        match options.open(&temp) {
            Ok(file) => break file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && suffix < 8 => {
                suffix += 1;
                temp.set_extension(suffix.to_string());
            }
            Err(e) => return Err(e.into()),
        }
    };
    let result = file
        .write_all(script().as_bytes())
        .and_then(|_| file.set_permissions(fs::Permissions::from_mode(0o755)))
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::hard_link(&temp, path));
    remove(&temp)?;
    Ok(result?)
}

fn volumes(store: &Store) -> io::Result<Option<[u8; ROOTS.len()]>> {
    let path = store.path(VOLUMES);
    if !present(&path)? {
        return Ok(None);
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)?;
    let mut bytes = [0; ROOTS.len() + 1];
    let info = file.metadata()?;
    if !info.is_file() || info.len() != bytes.len() as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    file.read_exact(&mut bytes)?;
    let (flags, end) = bytes.split_at(ROOTS.len());
    if end != b"\n" || !flags.iter().all(|b| matches!(b, b'0' | b'1')) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(flags.try_into().unwrap()))
}

fn present(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn root(store: &Store, path: &str) -> PathBuf {
    if store.preview {
        store.dir.join(path.trim_start_matches('/'))
    } else {
        path.into()
    }
}

// This runs after the standalone hooks have been retired. The app directory
// can still exist while webOS processes the accepted removal request.
fn last_consumer(store: &Store) -> io::Result<bool> {
    if present(&store.hooks.join(HOOK))? || present(&store.hooks.join(LUMA_HOOK))? {
        return Ok(false);
    }
    if !store.preview
        && !root(store, ROOTS[0])
            .join("org.webosbrew.hbchannel/appinfo.json")
            .is_file()
    {
        return Ok(false);
    }
    let flags = volumes(store)?;
    if flags.is_none() && present(&store.hooks.join(CHECK))? {
        return Ok(false);
    }
    let required = flags.unwrap_or([b'0'; ROOTS.len()]);
    for (path, flag) in ROOTS.into_iter().zip(required) {
        let apps = root(store, path);
        if !present(&apps)? {
            if flag == b'1' {
                return Ok(false);
            }
            continue;
        }
        for entry in fs::read_dir(apps)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() && !fs::metadata(entry.path())?.is_dir() {
                return Ok(false);
            }
            if entry.file_name() == LUMA
                || (path != ROOTS[0] && entry.file_name() == ID)
                || ((kind.is_dir() || kind.is_symlink()) && present(&entry.path().join(MARKER))?)
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub(crate) fn retire(store: &Store, standalone: bool) -> Result<()> {
    if !last_consumer(store).unwrap_or(false) {
        // Upgrades can reach uninstall before the first boot with this version.
        if standalone && store.path(CONFIG).is_file() {
            arrange(store);
        }
        return Ok(());
    }
    for name in OWNED {
        remove(&store.path(name))?;
    }
    remove(&store.path(VOLUMES))?;
    if store
        .hook_script(CHECK)?
        .is_some_and(|body| body == script())
    {
        remove(&store.hooks.join(CHECK))?;
    }
    // Never recurse into another mapper's backups or a user-supplied directory.
    let _ = fs::remove_dir(store.path("paused-startup"));
    if !store.preview {
        let _ = fs::remove_dir(&store.dir);
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "arm")))]
mod tests;
