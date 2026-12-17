//! Read-only mapper detection shared by the standalone app and launcher helpers.
//! Evidence of startup or a past session does not establish device ownership.
use crate::{
    Result, legacy,
    store::{HOOK, ID, OLD, Store},
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyMapper {
    Python,
    InputHook,
}

/// Recognize a legacy startup script by filename and contents. In particular,
/// the native mapper also uses z-magic-mapper. Callers must still validate
/// their files and ownership independently before making any changes.
pub fn startup_mapper(name: &str, script: &str) -> Option<LegacyMapper> {
    let has = |line: &str| script.lines().any(|s| s.trim() == line);
    let recognized = match name {
        "inputhook" => {
            has(r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#)
        }
        "start_magic_mapper" => {
            (has("SCRIPT=/home/root/magic_mapper.py")
                && has(r#""$PYTHON" -u "$SCRIPT" &"#)
                && has(r#"nohup "$0" run >> "$LOG" 2>&1 &"#))
                || script.lines().map(str::trim).any(|line| {
                    let mut args = line
                        .strip_prefix("nohup ")
                        .unwrap_or(line)
                        .split_whitespace();
                    matches!(args.next(), Some("/usr/bin/python" | "/usr/bin/python3"))
                        && args.find(|s| *s != "-u") == Some("/home/root/magic_mapper.py")
                })
        }
        HOOK => {
            has(&format!(
                "APP_DIR=/media/developer/apps/usr/palm/applications/{ID}"
            )) && has("STATE_DIR=/var/lib/webosbrew/magic-mapper")
                && has(r#"if [ ! -f "$APP_DIR/runtime/mapperctl.py" ]; then"#)
                && has(r#"/bin/sh "$APP_DIR/runtime/mapperctl.sh" start >/dev/null 2>&1"#)
        }
        "50-magic-mapper" | "70-magic-mapper" => {
            has(&format!(
                "APP_DIR=/media/developer/apps/usr/palm/applications/{ID}"
            )) && script.lines().any(|line| {
                !line.trim_start().starts_with('#')
                    && (line.contains(r#""$APP_DIR/runtime/mapperctl.py" start"#)
                        || line.contains(r#""$APP_DIR/runtime/mapperctl.sh" start"#))
            })
        }
        _ => false,
    };
    recognized.then_some(if name == "inputhook" {
        LegacyMapper::InputHook
    } else {
        LegacyMapper::Python
    })
}

/// Read-only process matching accepts manually started copies. Never use
/// this broader test to select a process to stop.
pub fn python_running(proc_dir: &Path) -> std::io::Result<bool> {
    for entry in fs::read_dir(proc_dir)?.flatten() {
        if entry.file_name().to_string_lossy().parse::<u32>().is_err() {
            continue;
        }
        let Ok(cmd) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        if is_python_mapper(&cmd)
            || legacy::supervisor(
                &cmd,
                Path::new("/var/lib/webosbrew/init.d/start_magic_mapper"),
            )
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_python_mapper(cmd: &[u8]) -> bool {
    let mut args = cmd.split(|b| *b == 0);
    let Some(version) = args
        .next()
        .and_then(|s| s.rsplit(|b| *b == b'/').next())
        .and_then(|s| s.strip_prefix(b"python"))
    else {
        return false;
    };
    if !version.iter().all(|b| b.is_ascii_digit() || *b == b'.') {
        return false;
    }
    let script = args.find(|arg| !matches!(*arg, b"-u" | b"-B" | b"--"));
    matches!(
        script.and_then(|s| s.rsplit(|b| *b == b'/').next()),
        Some(b"managed_mapper.py" | b"magic_mapper.py")
    )
}

/// Observations, never instructions to remove a file or stop an application.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct Report {
    pub python_running: bool,
    pub python_startup: bool,
    pub input_hook_marker: bool,
    pub input_hook_startup: bool,
    pub luma_startup: bool,
    pub unknown_startup: bool,
}

impl Report {
    pub fn detected(&self) -> bool {
        *self != Self::default()
    }
}

pub(crate) fn inspect(store: &Store) -> Result<Report> {
    let mut report = Report {
        python_running: !store.preview && python_running(Path::new("/proc"))?,
        input_hook_marker: if store.preview {
            store.path("inputhook")
        } else {
            "/tmp/inputhook".into()
        }
        .try_exists()?,
        luma_startup: store.has_luma_hook()?,
        ..Report::default()
    };
    for name in ["start_magic_mapper", "inputhook", HOOK, OLD[0], OLD[1]] {
        let Some(script) = store.hook_script(name)? else {
            continue;
        };
        match startup_mapper(name, &script) {
            Some(LegacyMapper::Python) => report.python_startup = true,
            Some(LegacyMapper::InputHook) => report.input_hook_startup = true,
            // Upgrade ownership includes old Python scripts. Only the current
            // native script is safe to omit from a diagnostic report.
            None if name == HOOK && script.trim() == Store::native_startup().trim() => {}
            None => report.unknown_startup = true,
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_python_script_argument_counts() {
        for cmd in [
            b"python3.11\0-B\0-u\0/opt/managed_mapper.py\0".as_slice(),
            b"/bin/python3\0--\0magic_mapper.py\0",
        ] {
            assert!(is_python_mapper(cmd));
        }
        for cmd in [
            b"python3\0-c\0magic_mapper.py\0".as_slice(),
            b"vim\0magic_mapper.py\0",
            b"python3\0other.py\0magic_mapper.py\0",
        ] {
            assert!(!is_python_mapper(cmd));
        }
    }
    #[test]
    fn native_and_foreign_scripts_are_not_legacy_mappers() {
        assert_eq!(
            startup_mapper(
                HOOK,
                &format!(
                    "APP_DIR=/media/developer/apps/usr/palm/applications/{ID}\nexec /bin/sh \"$APP_DIR/runtime/mapperctl.sh\" start"
                )
            ),
            None
        );
        assert_eq!(startup_mapper("inputhook", "echo inputhook"), None);
        assert_eq!(
            startup_mapper(
                "start_magic_mapper",
                "/usr/bin/python3 -u /home/root/magic_mapper.py"
            ),
            Some(LegacyMapper::Python)
        );
    }
}
