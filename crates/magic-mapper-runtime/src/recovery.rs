//! Reversible startup changes for a local, trusted controller. Clients confirm a
//! fingerprint, never a path. No script is executed and no process is selected by name.
use crate::{
    Result, controller,
    diagnostics::startup_mapper,
    store::{HOOK, LIMIT, Store},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
};

// Older app wrappers can delete the mapping store if the installed runtime
// changes. Only the independent Python mapper and Input Hook can be restored.
const LEGACY: [&str; 2] = ["start_magic_mapper", "inputhook"];
const BACKUPS: &str = "paused-startup";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Change {
    Disable,
    Restore,
    DisableMapper,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Action {
    pub change: Change,
    pub filename: String,
    /// Opaque confirmation bound to this operation and this exact file.
    pub digest: String,
}

struct Script {
    body: String,
    hash: String,
    changed: (i64, i64),
}

fn script(path: &Path) -> Result<Option<Script>> {
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => return Err("Expected a regular startup file.".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        _ => (),
    }
    let file = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let m = file.metadata()?;
    // SAFETY: geteuid has no arguments.
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o022 != 0
        || m.len() > LIMIT
    {
        return Err("Check startup file ownership and permissions.".into());
    }
    let mut body = String::new();
    file.take(LIMIT + 1).read_to_string(&mut body)?;
    if body.len() as u64 > LIMIT {
        return Err("Startup script too large.".into());
    }
    let hash = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(
            m.dev(),
            m.ino(),
            m.mode(),
            m.uid(),
            m.gid(),
            &body
        ))?)
    );
    Ok(Some(Script {
        body,
        hash,
        changed: (m.ctime(), m.ctime_nsec()),
    }))
}

fn action(change: Change, name: &str, s: &Script) -> Action {
    let digest = format!(
        "{:x}",
        Sha256::digest(format!("{change:?}/{name}/{:?}/{}", s.changed, s.hash))
    );
    Action {
        change,
        filename: name.into(),
        digest,
    }
}

fn private_dir(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
        // SAFETY: geteuid has no arguments.
        Ok(m) if m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0 => {
            Ok(true)
        }
        _ => Err("Invalid startup backup directory.".into()),
    }
}

fn backup_hash<'a>(file: &'a std::ffi::OsStr, prefix: &str) -> Option<&'a [u8]> {
    // A non-UTF-8 suffix is a corrupt backup, not an unrelated file.
    file.as_encoded_bytes().strip_prefix(prefix.as_bytes())
}

#[test]
fn malformed_backup_name_cannot_be_mistaken_for_absence() {
    use std::os::unix::ffi::OsStrExt;
    let file = std::ffi::OsStr::from_bytes(b"inputhook.\xff");
    assert!(backup_hash(file, "inputhook.").is_some());
    assert!(backup_hash(file, "start_magic_mapper.").is_none());
}

fn backup(store: &Store, name: &str) -> Result<Option<Script>> {
    let dir = store.path(BACKUPS);
    if !private_dir(&dir)? {
        return Ok(None);
    }
    let prefix = format!("{name}.");
    let mut found = None;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file = entry.file_name();
        let Some(expected) = backup_hash(&file, &prefix) else {
            continue;
        };
        let saved = script(&entry.path())?.ok_or("Missing startup backup.")?;
        if found.is_some()
            || expected != saved.hash.as_bytes()
            || startup_mapper(name, &saved.body).is_none()
        {
            return Err("Startup backup changed. Review it before restoring.".into());
        }
        found = Some(saved);
    }
    Ok(found)
}

/// A read-only check of one legacy mapper's files. Keep this guard alive
/// while updating launcher bookkeeping, then drop it to release the controller
/// lock. Other controller writes fail immediately while the guard is held.
#[must_use]
pub struct StartupBackup {
    _transaction: controller::Transaction,
    present: bool,
    hook_present: bool,
}

impl StartupBackup {
    /// Whether a validated backup exists, even if restoration is currently blocked.
    pub fn is_present(&self) -> bool {
        self.present
    }

    /// Whether the original startup path is occupied, including by a dangling symlink.
    /// This does not establish ownership or authorize changing that path.
    pub fn hook_present(&self) -> bool {
        self.hook_present
    }
}

pub(crate) fn inspect_backup(store: &Store, name: &str) -> Result<StartupBackup> {
    if !LEGACY.contains(&name) {
        return Err("Unknown startup script.".into());
    }
    let transaction = controller::transaction(store)?;
    let hook_present = match fs::symlink_metadata(store.hooks.join(name)) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    Ok(StartupBackup {
        _transaction: transaction,
        present: backup(store, name)?.is_some(),
        hook_present,
    })
}

fn inspect(store: &Store, name: &str) -> Result<Option<(Action, Script)>> {
    let current = script(&store.hooks.join(name))?;
    if name == HOOK {
        return Ok(current
            .filter(|s| s.body == Store::native_startup() && store.host_hook.is_none())
            .map(|s| (action(Change::DisableMapper, name, &s), s)));
    }
    let saved = backup(store, name)?;
    match (current, saved) {
        (Some(s), None) if startup_mapper(name, &s.body).is_some() => {
            Ok(Some((action(Change::Disable, name, &s), s)))
        }
        (None, Some(s))
            if !store.standalone()?
                && !store.has_luma_hook()?
                && !controller::active(store)?
                && store.hook_script(HOOK)?.is_none()
                && store
                    .host_hook
                    .as_ref()
                    .is_none_or(|h| !store.hooks.join(h).exists()) =>
        {
            controller::check_owner(store, "stop")?;
            Ok(Some((action(Change::Restore, name, &s), s)))
        }
        _ => Ok(None),
    }
}

pub(crate) fn actions(store: &Store) -> Vec<Action> {
    LEGACY
        .into_iter()
        .chain([HOOK])
        .filter_map(|name| inspect(store, name).ok().flatten().map(|(a, _)| a))
        .collect()
}

// The destination must never be replaced, even if another app creates it
// between confirmation and transfer. Keep both paths on the same filesystem.
fn transfer(from: &Path, to: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both paths are live, NUL-terminated strings. Use the syscall
    // directly on older webOS versions whose libc predates renameat2.
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let result = { return Err("Startup recovery requires webOS, Linux or macOS.".into()) };
    if result != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

pub(crate) fn apply(store: &Store, expected: &str) -> Result<Change> {
    let stale = "Startup files changed. Check again before confirming.";
    let choice = actions(store)
        .into_iter()
        .find(|a| a.digest == expected)
        .ok_or(stale)?;
    let name = &choice.filename;
    if choice.change == Change::DisableMapper {
        controller::check_owner(store, "stop")?;
        // An older installation may not have had the cleanup check yet.
        crate::cleanup::arrange(store);
        controller::stop(store)?;
    }
    let dir = store.path(BACKUPS);
    if choice.change == Change::Disable && !private_dir(&dir)? {
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
    }
    let (fresh, s) = inspect(store, name)?.ok_or(stale)?;
    if fresh != choice {
        return Err(stale.into());
    }
    let live = store.hooks.join(name);
    let saved = dir.join(format!("{name}.{}", s.hash));
    match choice.change {
        Change::Disable => transfer(&live, &saved)?,
        Change::Restore => transfer(&saved, &live)?,
        Change::DisableMapper => fs::remove_file(live)?,
    }
    Ok(choice.change)
}
