use crate::{Result, Value, json};
use magic_mapper_core::{Config, Settings};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub const ID: &str = "com.github.afonsojramos.magicmapper";
pub const CONFIG: &str = "config.json";
pub const SETTINGS: &str = "settings.json";
pub const SOCKET: &str = "control.sock";
pub const STATUS: &str = "status.json";
pub const RESULT: &str = "discover-result.json";
pub const LOG: &str = "magic-mapper.log";
pub const HOOK: &str = "z-magic-mapper";
pub const LUMA_HOOK: &str = "66-luma-shortcut";
pub const OLD: [&str; 2] = ["70-magic-mapper", "50-magic-mapper"];
pub const LIMIT: u64 = 1024 * 1024;

#[derive(PartialEq)]
enum Hook {
    Missing,
    Owned,
    Foreign,
}

pub fn validate_host_hook(hook: &str) -> Result<()> {
    if hook.is_empty()
        || hook.len() > 255
        || hook.starts_with('.')
        || !hook
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || matches!(
            hook,
            HOOK | crate::cleanup::CHECK | "start_magic_mapper" | "inputhook"
        )
        || OLD.contains(&hook)
    {
        return Err("Invalid launcher hook name".into());
    }
    Ok(())
}

#[derive(Clone)]
pub struct Store {
    pub controller: PathBuf,
    pub host_hook: Option<String>,
    pub dir: PathBuf,
    pub hooks: PathBuf,
    pub legacy: PathBuf,
    pub preview: bool,
}

pub fn read(path: &Path) -> Result<Value> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("Configuration exceeds 1 MiB".into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn write(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let tmp = path.with_file_name(format!(
        ".mapper-{}-{}",
        std::process::id(),
        path.file_name().unwrap().to_string_lossy()
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&tmp)?;
    let result = file
        .write_all(bytes)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = remove(&tmp);
    }
    Ok(result?)
}

pub fn digest(config: &Value) -> String {
    // Match json.dumps(sort_keys=True, ensure_ascii=True, separators=(',',':')).
    let mut canonical = String::new();
    for ch in config.to_string().chars() {
        if ch < '\u{7f}' {
            canonical.push(ch)
        } else {
            for word in ch.encode_utf16(&mut [0; 2]) {
                canonical.push_str(&format!("\\u{word:04x}"));
            }
        }
    }
    format!("{:x}", Sha256::digest(canonical.as_bytes()))[..12].to_owned()
}

// Keep the existing strict schema readable by older controllers. Omit the
// default exclusive mode so a new explicit Off is distinct from legacy files.
pub fn stored_settings(settings: Settings) -> Value {
    if !settings.ir_input_enabled && settings.ir_exclusive_mode {
        json!({"block_mouse":settings.block_mouse, "ir_input_enabled":false})
    } else {
        json!(settings)
    }
}

impl Store {
    pub fn new(preview: Option<PathBuf>, controller: PathBuf) -> Result<Self> {
        if let Some(dir) = preview {
            if cfg!(all(target_os = "linux", target_arch = "arm")) {
                return Err("Preview is desktop only".into());
            }
            fs::create_dir_all(&dir)?;
            let dir = dir.canonicalize()?;
            return Ok(Self {
                controller,
                host_hook: None,
                hooks: dir.join("init.d"),
                legacy: dir.join("legacy.json"),
                dir,
                preview: true,
            });
        }
        // SAFETY: geteuid has no arguments.
        if !cfg!(all(target_os = "linux", target_arch = "arm")) || unsafe { libc::geteuid() } != 0 {
            return Err("Run as root on webOS or use --preview DIRECTORY on desktop".into());
        }
        let dir = PathBuf::from("/var/lib/webosbrew/magic-mapper");
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            controller,
            host_hook: None,
            hooks: "/var/lib/webosbrew/init.d".into(),
            legacy: "/home/root/magic_mapper_config.json".into(),
            preview: false,
        })
    }

    // A launcher can outlive an app removal. Check again under the transaction
    // lock before replacing hooks or stopping a working mapper.
    pub fn check_runtime(&self) -> Result<()> {
        fn executable(path: &Path) -> Result<()> {
            let metadata = fs::symlink_metadata(path).map_err(|error| {
                format!(
                    "Reinstall Magic Mapper. Cannot inspect {} ({error})",
                    path.display()
                )
            })?;
            if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
                return Err(format!(
                    "Reinstall Magic Mapper. {} must be a regular executable file.",
                    path.display()
                )
                .into());
            }
            Ok(())
        }
        executable(&self.controller)?;
        if !self.preview && self.host_hook.is_none() {
            executable(&self.controller.with_file_name("mapperctl.sh"))?;
        }
        Ok(())
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    pub fn save(&self, name: &str, value: &Value) -> Result<()> {
        write(&self.path(name), &serde_json::to_vec(value)?, 0o600)
    }
    pub fn config(&self) -> Result<Value> {
        if !self.path(CONFIG).try_exists()? {
            return Ok(json!({}));
        }
        let config = read(&self.path(CONFIG))?;
        Config::parse(&config)?;
        Ok(config)
    }
    pub fn settings(&self) -> Result<Settings> {
        self.read_settings(false)
    }

    /// Migrate on the next start or settings edit, never during a status
    /// check of an older running mapper. Preserve hand-written overrides.
    pub fn next_settings(&self) -> Result<Settings> {
        self.read_settings(true)
    }

    fn read_settings(&self, upgrade: bool) -> Result<Settings> {
        let mut value = if self.path(SETTINGS).try_exists()? {
            read(&self.path(SETTINGS))?
        } else {
            json!({})
        };
        if let Some(fields) = value.as_object_mut() {
            // Previous controllers always wrote all three fields, even when
            // nobody touched the toggle. An explicit new Off omits the default mode.
            if upgrade
                && fields.contains_key("block_mouse")
                && fields.get("ir_exclusive_mode") == Some(&Value::Bool(true))
                && fields.get("ir_input_enabled") == Some(&Value::Bool(false))
            {
                fields.insert("ir_input_enabled".into(), json!(true));
            }
            fields.entry("ir_input_enabled").or_insert(json!(true));
        }
        Ok(serde_json::from_value(value)?)
    }

    pub(crate) fn hook_script(&self, name: &str) -> Result<Option<String>> {
        let path = self.hooks.join(name);
        // A non-regular or invalid script occupies the name but can never
        // pass a signature check. Do not open devices or follow symlinks.
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
            Ok(meta) if !meta.is_file() || meta.len() > LIMIT => return Ok(Some(String::new())),
            Ok(_) => {}
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        Ok(Some(if bytes.len() as u64 > LIMIT {
            String::new()
        } else {
            String::from_utf8(bytes).unwrap_or_default()
        }))
    }

    fn inspect_hook(&self, name: &str) -> Result<Hook> {
        let Some(script) = self.hook_script(name)? else {
            return Ok(Hook::Missing);
        };
        let owned = (name == HOOK && script == Self::native_startup())
            || crate::diagnostics::startup_mapper(name, &script).is_some();
        Ok(if owned { Hook::Owned } else { Hook::Foreign })
    }

    pub fn owns_legacy_hook(&self) -> Result<bool> {
        Ok(self.inspect_hook("start_magic_mapper")? == Hook::Owned)
    }

    pub fn installed(&self) -> Result<bool> {
        if let Some(hook) = &self.host_hook {
            return match fs::symlink_metadata(self.hooks.join(hook)) {
                Ok(meta) => Ok(meta.is_file()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(e.into()),
            };
        }
        self.standalone()
    }

    pub fn standalone(&self) -> Result<bool> {
        for name in [HOOK, OLD[0], OLD[1]] {
            if self.inspect_hook(name)? == Hook::Owned {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn has_luma_hook(&self) -> Result<bool> {
        let hook = self.hooks.join(LUMA_HOOK);
        Ok(hook.is_symlink() || hook.try_exists()?)
    }

    pub fn daemon_lock(&self) -> Result<Option<fs::File>> {
        let file = match fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.path("daemon.lock"))
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if !file.metadata()?.is_file() {
            return Err("Invalid daemon lock".into());
        }
        Ok(Some(file))
    }

    // A paused launcher keeps its mappings until it releases its own hook.
    // The lock contents identify the last host. Never treat them as a path.
    pub fn last_host(&self) -> Result<Option<String>> {
        let Some(file) = self.daemon_lock()? else {
            return Ok(None);
        };
        let mut name = String::new();
        file.take(256).read_to_string(&mut name)?;
        if name.is_empty() {
            return Ok(None);
        }
        validate_host_hook(&name)?;
        Ok(Some(name))
    }

    pub fn check_host(&self) -> Result<()> {
        if self.host_hook.is_none() {
            if self.has_luma_hook()? && !self.standalone()? {
                return Err("Turn off the remote shortcut in Luma Settings first".into());
            }
            return Ok(());
        }
        self.check_hook()?;
        if self.standalone()? {
            return Err("Another mapper has a startup hook".into());
        }
        if self.host_hook.as_deref() != Some(LUMA_HOOK) && self.has_luma_hook()? {
            return Err("Luma owns the remote shortcut".into());
        }
        if !self.installed()? {
            return Err("Set up the launcher's startup hook first".into());
        }
        let worker = if self.preview {
            self.path("luma-shortcut/worker.lock")
        } else {
            PathBuf::from("/var/lib/webosbrew/luma-shortcut/worker.lock")
        };
        match fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(worker)
        {
            Ok(file) if file.metadata()?.is_file() && file.try_lock().is_ok() => {
                file.unlock()?;
            }
            Ok(_) => return Err("Stop the previous Luma shortcut worker first".into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        let d = crate::legacy::diagnostics(self)?;
        if d["inputHookMarker"] == true || d["inputHookStartup"] == true {
            return Err(
                "Disable LG Input Hook and restart the TV before starting the mapper".into(),
            );
        }
        if [
            "pythonRunning",
            "managedPythonRunning",
            "supervisorRunning",
            "pythonHook",
        ]
        .iter()
        .any(|key| d[key] == true)
        {
            return Err("Stop the Python mapper before starting the launcher mapper".into());
        }
        Ok(())
    }

    pub fn check_hook(&self) -> Result<()> {
        if self.inspect_hook(HOOK)? == Hook::Foreign {
            return Err("Another boot script uses z-magic-mapper".into());
        }
        Ok(())
    }

    pub(crate) fn native_startup() -> String {
        format!(
            r#"#!/bin/sh
APP_DIR=/media/developer/apps/usr/palm/applications/{ID}
if [ ! -f "$APP_DIR/runtime/mapperctl.sh" ]; then
  rm -f "$0"
  exit 0
fi
exec /bin/sh "$APP_DIR/runtime/mapperctl.sh" start >/dev/null 2>&1
"#
        )
    }

    pub fn hook(&self) -> Result<()> {
        fs::create_dir_all(&self.hooks)?;
        self.check_hook()?;
        crate::cleanup::arrange(self);
        let dest = self.hooks.join(HOOK);
        let hook = Self::native_startup();
        write(&dest, hook.as_bytes(), 0o755)?;
        for name in OLD {
            self.remove_hook(name)?;
        }
        Ok(())
    }
    pub fn remove_hook(&self, name: &str) -> Result<()> {
        if self.inspect_hook(name)? == Hook::Owned {
            remove(&self.hooks.join(name))?;
        }
        Ok(())
    }
}
