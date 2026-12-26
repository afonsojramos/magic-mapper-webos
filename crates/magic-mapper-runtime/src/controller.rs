use crate::{Result, Value, cleanup::BACKUP, json, store::*};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use magic_mapper_webos::{
    Services, Tv,
    core::{Action, Config, Settings, code},
};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Seek, SeekFrom},
    os::unix::{net::UnixDatagram, process::CommandExt},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn decode(value: Option<&str>) -> Result<Value> {
    let bytes = STANDARD.decode(value.ok_or("Missing configuration")?)?;
    if bytes.len() as u64 > LIMIT {
        return Err("Configuration exceeds 1 MiB".into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn signal(store: &Store, command: &str) -> io::Result<()> {
    let socket = UnixDatagram::unbound()?;
    socket.set_write_timeout(Some(Duration::from_millis(300)))?;
    socket.send_to(command.as_bytes(), store.path(SOCKET))?;
    Ok(())
}

// Socket delivery is neither proof of readiness nor proof of shutdown.
// In particular a full datagram queue must never authorize cleanup.
pub(crate) fn active(store: &Store) -> Result<bool> {
    let Some(lock) = store.daemon_lock()? else {
        return Ok(false);
    };
    match lock.try_lock() {
        Ok(()) => {
            lock.unlock()?;
            Ok(false)
        }
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

// Check under the same controller transaction that stops or edits the mapper.
// The status file can lag behind a failed disk write, so use the daemon lock.
pub(crate) fn check_owner(store: &Store, cmd: &str) -> Result<()> {
    let owner = store.last_host()?;
    if owner != store.host_hook
        && (active(store)?
            || owner
                .as_ref()
                .is_some_and(|name| store.hooks.join(name).is_file()))
    {
        return Err("Another application owns the mapper".into());
    }
    // A host can release its own daemon even if its hook has disappeared.
    if !matches!(cmd, "stop" | "discovery-result") {
        store.check_host()?;
    }
    Ok(())
}

pub(crate) fn status(store: &Store) -> Result<Value> {
    let active = active(store)?;
    let mut state = if active {
        read(&store.path(STATUS))?
    } else {
        json!({"pid":null,"embedded":false})
    };
    state["installed"] = json!(store.installed()?);
    state["active"] = json!(active && state["active"] == true);
    state["config"] = store.config()?;
    state["configDigest"] = json!(digest(&state["config"]));
    state["settings"] = json!(store.settings()?);
    Ok(state)
}

/// Lists the open descriptors after the standard streams.
fn inherited_descriptors() -> io::Result<Vec<libc::c_int>> {
    let dir = if cfg!(target_os = "linux") {
        "/proc/self/fd"
    } else {
        "/dev/fd"
    };
    let mut open = Vec::new();
    for entry in fs::read_dir(dir)? {
        if let Some(fd) = entry?.file_name().to_str().and_then(|n| n.parse().ok())
            && fd > libc::STDERR_FILENO
        {
            open.push(fd);
        }
    }
    Ok(open)
}

fn spawn(store: &Store, cmd: &str) -> Result<std::process::Child> {
    let mut child = Command::new(&store.controller);
    if store.preview {
        child.arg("--preview").arg(&store.dir);
    }
    child
        .arg(if cmd == "daemon" && store.host_hook.is_some() {
            "mapper-daemon"
        } else {
            cmd
        })
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Homebrew Channel's service leaks its Luna sockets into commands it runs.
    // If the mapper kept them, the hub would treat the service as alive after it
    // exits and never start it again. List them here because reading a directory
    // allocates, which is unsafe between fork and exec.
    let inherited = inherited_descriptors()?;
    // SAFETY: fcntl and setsid are async-signal-safe and touch no Rust shared state.
    unsafe {
        child.pre_exec(move || {
            for &fd in &inherited {
                // Closing would break the pipe that reports a failed exec. Ignore
                // errors: the listed directory handle is already closed.
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            }
            if libc::setsid() == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    Ok(child.spawn()?)
}

pub(crate) fn stop(store: &Store) -> Result<bool> {
    let previous = store.host_hook.is_none() && crate::legacy::stop(store, false)?;
    if !active(store)? {
        return Ok(previous);
    }
    signal(store, "stop")?;
    let deadline = Instant::now() + Duration::from_secs(4);
    while active(store)? {
        if Instant::now() >= deadline {
            return Err("Mapper did not stop".into());
        }
        thread::sleep(Duration::from_millis(40));
    }
    Ok(true)
}

fn start(store: &Store) -> Result<bool> {
    start_mapper(store, false)
}

fn start_mapper(store: &Store, boot: bool) -> Result<bool> {
    if active(store)? {
        return Ok(false);
    }
    let config = store.config()?;
    let settings = stored_settings(store.next_settings()?);
    if !store.path(SETTINGS).try_exists()? || read(&store.path(SETTINGS))? != settings {
        store.save(SETTINGS, &settings)?;
    }
    if !store.path(CONFIG).exists() {
        store.save(CONFIG, &config)?;
    }
    if store.host_hook.is_none() {
        crate::legacy::stop(store, false)?;
    }
    remove(&store.path(STATUS))?;
    let mut child = spawn(store, if boot { "boot-daemon" } else { "daemon" })?;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if child.try_wait()?.is_some() {
            let detail = read(&store.path(STATUS)).unwrap_or_default();
            return Err(detail["error"]
                .as_str()
                .unwrap_or("Mapper exited during startup")
                .to_string()
                .into());
        }
        if let Ok(state) = read(&store.path(STATUS))
            && (state["active"] == true || (boot && state["waitingForRemote"] == true))
            && state["pid"] == child.id()
            && active(store)?
        {
            // setsid detaches the terminal, but a long-lived launcher still
            // owns this child and must wait for it after shutdown.
            thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(true);
        }
        thread::sleep(Duration::from_millis(40));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("Mapper startup timed out".into())
}

fn configure(store: &Store, file: &str, next: &Value) -> Result<()> {
    let old = if store.path(file).try_exists()? {
        Some(read(&store.path(file))?)
    } else {
        None
    };
    if active(store)? {
        if old.as_ref() == Some(next) {
            return Ok(());
        }
        // An interactive restart would discard the boot retry window.
        if store.host_hook.is_none()
            && read(&store.path(STATUS)).is_ok_and(|s| s["waitingForRemote"] == true)
        {
            return Err("Wait for the remote to connect before making changes.".into());
        }
    }
    store.check_runtime()?;
    let running = stop(store)?;
    if let Err(e) = store.save(file, next).and_then(|_| start(store)) {
        if let Some(previous) = old {
            store.save(file, &previous)?
        } else {
            remove(&store.path(file))?;
        }
        if running {
            start(store)?;
        }
        return Err(e);
    }
    Ok(())
}

// Only the exact tagged short press belongs to Luma. Other gestures,
// app-specific actions and sequences remain user-owned.
fn luma_shortcut(store: &Store, value: Option<&str>) -> Result<Value> {
    const BUTTONS: &[&str] = &[
        "red",
        "green",
        "yellow",
        "blue",
        "netflix",
        "prime",
        "disney",
        "lg_channels",
        "rakuten",
        "alexa",
        "home",
    ];
    let button = value.ok_or("Missing shortcut")?;
    if store.host_hook.is_none() && (!store.installed()? || !store.hooks.join(HOOK).is_file()) {
        return Err("Set up native Magic Mapper first".into());
    }
    let action = json!({"function":"launch_app","inputs":{"app_id":"com.ecklf.luma","app_title":"Luma (remote shortcut)"}});
    let mut config = store.config()?;
    let map = config.as_object_mut().ok_or("Invalid configuration")?;
    let mut owned = BUTTONS.iter().copied().filter(|key| {
        map.get(*key)
            .is_some_and(|binding| binding == &action || binding.get("short") == Some(&action))
    });
    let current = owned.next();
    if owned.next().is_some() {
        return Ok(json!({"button":"conflict"}));
    }
    let running = active(store)?;
    if !running
        && ((button == "status" && current.is_some())
            || (store.host_hook.is_none() && BUTTONS.contains(&button)))
    {
        return Ok(json!({"button":"inactive"}));
    }
    if button == "status" {
        return Ok(json!({"button":current.unwrap_or("off")}));
    }
    if button != "off" && !BUTTONS.contains(&button) {
        return Err("Invalid shortcut".into());
    }
    if button == current.unwrap_or("off") {
        if !running && button != "off" {
            store.check_runtime()?;
            start(store)?;
        }
        return Ok(json!({"button":button}));
    }
    let has_siblings =
        |binding: &Value| binding.get("long").is_some() || binding.get("double").is_some();
    if button != "off" {
        if let Some(binding) = map.get_mut(button) {
            if binding.get("short").is_some() || !has_siblings(binding) {
                return Ok(json!({"button":"conflict"}));
            }
            binding["short"] = action;
        } else {
            map.insert(button.to_owned(), action);
        }
    }
    if let Some(old) = current {
        if let Some(gestures) = map
            .get_mut(old)
            .filter(|b| has_siblings(b))
            .and_then(Value::as_object_mut)
        {
            gestures.remove("short");
        } else {
            map.remove(old);
        }
    }
    Config::parse(&config)?;
    if running || button != "off" {
        configure(store, CONFIG, &config)?;
    } else {
        store.save(CONFIG, &config)?;
    }
    Ok(json!({"button":button}))
}

fn visible_app_id(app: &Value) -> Option<&str> {
    let id = app["id"].as_str()?;
    // Live TV is a foreground app even on firmware that hides its launcher tile.
    if id == "com.webos.app.livetv" {
        return Some(id);
    }
    if id.len() > 128
        || !id
            .split(['.', '_', '-'])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
        || matches!(id, "com.webos.app.home" | "com.webos.app.fullhome")
        || id.starts_with("com.webos.app.hdmi")
        || id.starts_with("com.webos.app.externalinput.")
        || app["noDisplay"] == true
        || app["visible"] == false
        || app["visible"] == "false"
    {
        return None;
    }
    // LG also lists background services. Third-party apps often omit visibility.
    let system = ["com.webos.", "com.palm.", "com.lge."]
        .iter()
        .any(|prefix| id.starts_with(prefix));
    (!system || app["visible"] == true).then_some(id)
}

fn visible_apps(reply: &Value) -> magic_mapper_webos::Result<Value> {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for app in reply["apps"]
        .as_array()
        .ok_or(magic_mapper_webos::Error::InvalidResponse)?
    {
        let Some(id) = visible_app_id(app).filter(|id| seen.insert(*id)) else {
            continue;
        };
        let title = ["title", "appDescription"]
            .iter()
            .find_map(|k| app[k].as_str().filter(|v| !v.is_empty()))
            .unwrap_or(id);
        apps.push(json!({"id":id,"title":title,"removable":app["removable"]==true}));
    }
    apps.sort_by_cached_key(|a| {
        (
            a["removable"] != true,
            a["title"].as_str().unwrap().to_lowercase(),
        )
    });
    Ok(json!(apps))
}

fn cleanup(store: &Store, request_removal: impl FnOnce() -> Result<()>) -> Result<()> {
    stop(store)?;
    // Older Homebrew versions can reap detached children when exec returns.
    // Wait for Luna to accept removal before deleting the user's mappings.
    request_removal()?;
    let standalone = store.standalone()?;
    // Only install takes over a standalone upstream mapper. Removing the
    // editor before migration must leave its supervisor and hook together.
    for hook in [HOOK, OLD[0], OLD[1]] {
        store.remove_hook(hook)?;
    }
    crate::cleanup::retire(store, standalone)
}

fn import_mappings(store: &Store, expected: Option<&str>) -> Result<Value> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(expected) = expected
        && digest(&store.config()?) != expected
    {
        return Ok(json!({"stale":true, "status":status(store)?}));
    }
    // A manually transferred file can be a symlink, pipe or oversized document.
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(store.path(BACKUP))
        .map_err(|_| "Place mappings.json in the mapper data folder first.")?;
    if !file.metadata()?.is_file() {
        return Err("Expected a regular mappings.json file.".into());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("Backup exceeds 1 MiB.".into());
    }
    let next: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid mappings.json file.")?;
    Config::parse(&next)?;
    if active(store)? {
        configure(store, CONFIG, &next)?;
    } else {
        store.save(CONFIG, &next)?;
    }
    Ok(json!({"status":status(store)?}))
}

fn action_error(error: magic_mapper_webos::Error) -> &'static str {
    use magic_mapper_webos::Error;
    match error {
        Error::Cancelled => "Action cancelled.",
        Error::Deadline => "No response in time. Check whether the action worked before retrying.",
        Error::Missing => "This action needs a service or device that is unavailable.",
        Error::Rejected => "The request was refused. Check the action settings.",
        Error::InvalidResponse | Error::TooLarge => {
            "Could not read the response. Check whether the action worked."
        }
        Error::Io(_) => "Could not complete the request. Check whether the action worked.",
    }
}

pub(crate) fn test_action(store: &Store, value: &Value) -> Result<Value> {
    let action = Action::parse(value)?;
    if !store.preview {
        let tv =
            Tv::detect(Default::default()).map_err(|_| "Could not identify the webOS version.")?;
        magic_mapper_webos::execute(&tv, &action).map_err(action_error)?;
    }
    Ok(json!({"preview":store.preview}))
}

// Another thread can fork while we hold a flock. Closing our descriptor
// alone would leave the lock held until that child reaches exec.
pub(crate) struct Transaction(fs::File);

pub(crate) fn transaction(store: &Store) -> Result<Transaction> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let lock = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(&store.dir)?;
    lock.try_lock()
        .map_err(|_| "Another Magic Mapper operation is in progress")?;
    // An uninstall can retire the empty directory between open and flock.
    if lock.metadata()?.nlink() == 0 {
        return Err("The mapping directory was removed".into());
    }
    Ok(Transaction(lock))
}

impl Drop for Transaction {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

// A broken configuration must not block startup recovery or turn a
// completed startup change into a reported failure.
fn recovery_status(store: &Store) -> Value {
    match status(store) {
        Ok(state) => json!({"status":state}),
        Err(error) => json!({"status":null,"statusError":error.to_string()}),
    }
}

pub fn handle(store: &Store, cmd: &str, value: Option<&str>) -> Result<Value> {
    let mut reply = json!({});
    if cmd == "apps" || (cmd == "debug" && value == Some("apps")) {
        let apps = if store.preview {
            visible_apps(&json!({"apps":[
                {"id":"com.ecklf.luma","title":"Luma","removable":true},
                {"id":"com.webos.app.browser","title":"Browser","visible":true},
                {"id":"com.webos.app.hdmi1","visible":true},
                {"id":"com.webos.service.hidden"}
            ]}))?
        } else {
            let list = |tv: &Tv| {
                visible_apps(&tv.luna("com.webos.service.applicationmanager/listApps", json!({}))?)
            };
            if cmd == "debug" {
                Tv::detect(Default::default())?.diagnose(list)?
            } else {
                Tv::detect(Default::default())
                    .and_then(|tv| list(&tv))
                    .map_err(|_| "Could not load installed apps. Try opening the list again.")?
            }
        };
        if cmd == "debug" {
            return Ok(json!({"count":apps.as_array().unwrap().len(),"preview":store.preview}));
        }
        return Ok(json!({"apps":apps}));
    }
    if cmd == "capabilities" {
        let piccap = store.preview
            || Tv::detect(Default::default())?
                .luna("org.webosbrew.piccap.service/status", json!({}))
                .is_ok();
        return Ok(json!({"capabilities":{"piccap":piccap}}));
    }
    if cmd == "test-action" {
        return test_action(store, &decode(value)?);
    }
    if cmd == "diagnose" {
        return Ok(json!({"diagnostics": crate::legacy::diagnostics(store)?}));
    }
    if cmd == "logs" {
        let mut bytes = vec![];
        if let Ok(mut log) = fs::File::open(store.path(LOG)) {
            log.seek(SeekFrom::Start(log.metadata()?.len().saturating_sub(8000)))?;
            log.take(8000).read_to_end(&mut bytes)?;
        }
        return Ok(json!({"log":String::from_utf8_lossy(&bytes)}));
    }
    if cmd == "status" && value == Some("diagnostics") {
        return Ok(recovery_status(store));
    }
    if cmd == "status" {
        return Ok(json!({"status":status(store)?}));
    }
    // Serialize the entire stop / replace / restart transaction across controllers.
    let _transaction = transaction(store)?;
    if cmd == "change-startup" {
        let changed = crate::recovery::apply(store, value.ok_or("Missing startup confirmation")?)?;
        let mut result = recovery_status(store);
        result["startupChanged"] = json!(changed);
        return Ok(result);
    }
    check_owner(store, cmd)?;
    match cmd {
        "debug" => {
            let command = match value {
                Some("actions") => "debug actions",
                Some("off") => "debug off",
                _ => return Err("Choose debug apps, debug actions or debug off.".into()),
            };
            if !active(store)? {
                return Err("Start the mapper first.".into());
            }
            // An in-place upgrade can leave an older daemon listening. A
            // successful socket write alone does not mean it knows this command.
            let state = read(&store.path(STATUS))?;
            if state["waitingForRemote"] == true
                || (value == Some("actions") && state["active"] != true)
            {
                return Err("Wait for the remote to connect first.".into());
            }
            if !state["debugActions"].is_boolean() {
                return Err("Restart the mapper to use the updated diagnostics.".into());
            }
            signal(store, command)?;
            return Ok(json!({"requested":value}));
        }
        "export" => {
            let config = store.config()?;
            store.save(BACKUP, &config)?;
            return Ok(json!({"file":BACKUP,"count":config.as_object().unwrap().len()}));
        }
        "import" => return import_mappings(store, value),
        "luma-shortcut" => return luma_shortcut(store, value),
        "install" => {
            if store.host_hook.is_some() {
                return Err("The launcher manages its own startup hook".into());
            }
            store.check_runtime()?;
            if store.has_luma_hook()? {
                return Err(
                    "Turn off the remote shortcut in Luma Settings before setting up Magic Mapper"
                        .into(),
                );
            }
            store.check_hook()?;
            if value == Some("diagnostics")
                && (store.owns_legacy_hook()?
                    || store.hook_script("inputhook")?.is_some_and(|s| {
                        crate::diagnostics::startup_mapper("inputhook", &s).is_some()
                    }))
            {
                return Err("Disable the other mapper in Startup and conflicts first.".into());
            }
            let fresh = !store.path(CONFIG).try_exists()?;
            let migrate = fresh && store.legacy.is_file();
            reply["firstSetup"] = json!(fresh && !migrate && !store.path(SETTINGS).try_exists()?);
            if migrate {
                let mut legacy = read(&store.legacy)?;
                legacy
                    .as_object_mut()
                    .ok_or("Invalid legacy configuration")?
                    .retain(|name, _| code(name).is_some());
                Config::parse(&legacy)?;
                store.save(CONFIG, &legacy)?;
            }
            reply["migrated"] = json!(migrate);
            store.hook()?;
            crate::legacy::stop(store, true)?;
            store.remove_hook("start_magic_mapper")?;
            reply["started"] = json!(start(store)?);
        }
        "boot" => {
            if store.host_hook.is_some() || !store.standalone()? {
                return Err("Set up Magic Mapper before starting at boot".into());
            }
            store.check_runtime()?;
            store.hook()?;
            reply["started"] = json!(start_mapper(store, true)?);
        }
        "start" | "restart" => {
            store.check_runtime()?;
            if store.host_hook.is_none() && store.installed()? {
                store.hook()?;
            }
            if cmd == "restart" {
                stop(store)?;
            }
            reply["started"] = json!(start(store)?);
        }
        "stop" => reply["stopped"] = json!(stop(store)?),
        "edit-button" => {
            // An open editor can outlive a change made from Luma or another controller.
            let edit = decode(value)?;
            let key = edit["key"]
                .as_str()
                .filter(|s| code(s).is_some())
                .ok_or("Invalid button")?;
            let mut config = store.config()?;
            if edit.get("previous") != Some(&config[key]) {
                reply["stale"] = json!(true);
            } else {
                let binding = edit.get("binding").ok_or("Missing button value")?;
                if binding.is_null() {
                    config
                        .as_object_mut()
                        .ok_or("Invalid configuration")?
                        .remove(key);
                } else {
                    config[key] = binding.clone();
                }
                Config::parse(&config)?;
                configure(store, CONFIG, &config)?;
            }
        }
        "configure" => {
            let next = decode(value)?;
            Config::parse(&next)?;
            configure(store, CONFIG, &next)?;
            reply["config"] = next;
        }
        "configure-settings" => {
            let patch = decode(value)?;
            let _: Settings = serde_json::from_value(patch.clone())?;
            let mut next = json!(store.next_settings()?);
            for (key, val) in patch.as_object().ok_or("Expected settings object")? {
                next[key] = val.clone();
            }
            configure(
                store,
                SETTINGS,
                &stored_settings(serde_json::from_value(next.clone())?),
            )?;
            reply["settings"] = next;
        }
        "discover" | "discovery-result" => {
            let id = value
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 100
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                })
                .ok_or("Invalid discovery id")?;
            if cmd == "discover" {
                signal(store, &format!("discover {id}"))
                    .map_err(|_| "Start Magic Mapper before discovering a button")?;
                return Ok(json!({"requestId":id}));
            }
            if let Ok(result) = read(&store.path(RESULT))
                && result["requestId"] == id
            {
                return Ok(result);
            }
            // The initiating OK must settle before the TV can intercept a new
            // press. A previous capture's status cannot arm this prompt.
            if !active(store)? {
                return Ok(json!({"ok":false,"error":"remote_missing","requestId":id}));
            }
            let state = read(&store.path(STATUS))?;
            let current = state["discovery"]["requestId"] == id;
            if current && state["active"] != true {
                return Ok(json!({"ok":false,"error":"remote_missing","requestId":id}));
            }
            let armed = current && state["discovery"]["phase"] == "armed";
            // Capturing a held key or flushing its result is still the same
            // request. A replaced request must withdraw its prompt instead.
            return Ok(json!({"pending":true,"armed":armed,"current":current,"requestId":id}));
        }
        "remove" | "uninstall" => {
            cleanup(store, || {
                if cmd == "uninstall" && !store.preview {
                    let reply = Tv::detect(Default::default())?.luna(
                        "com.webos.appInstallService/dev/remove",
                        json!({"id":ID,"subscribe":true}),
                    )?;
                    if reply["returnValue"] != true {
                        return Err("TV did not confirm the uninstall request".into());
                    }
                }
                Ok(())
            })?;
            if cmd == "uninstall" {
                return Ok(json!({"uninstalling":true}));
            }
            return Ok(json!({"removed":true}));
        }
        _ => return Err("Unknown command".into()),
    }
    reply["status"] = status(store)?;
    reply["pid"] = reply["status"]["pid"].clone();
    Ok(reply)
}

#[test]
fn transaction_releases_lock_even_with_inherited_descriptor() {
    // try_clone shares the same open file description, just like fork.
    let directory = std::env::current_dir().unwrap();
    let file = fs::File::open(&directory).unwrap();
    file.try_lock().unwrap();
    let inherited = file.try_clone().unwrap();
    drop(Transaction(file));
    fs::File::open(directory).unwrap().try_lock().unwrap();
    drop(inherited);
}

#[cfg(all(test, not(target_arch = "arm")))]
#[test]
fn uninstall_keeps_mappings_and_hook_until_the_service_accepts() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("mm-uninstall-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let store = Store::new(Some(dir.clone()), std::env::current_exe()?)?;
    store.hook()?;
    let config = json!({"netflix":"disabled"});
    store.save(CONFIG, &config)?;
    for error in [
        magic_mapper_webos::Error::Rejected,
        magic_mapper_webos::Error::Deadline,
        magic_mapper_webos::Error::Cancelled,
    ] {
        let result = cleanup(&store, || Err(error.into()));
        assert_eq!(result.unwrap_err().to_string(), error.to_string());
        assert_eq!(store.config()?, config);
        assert!(store.installed()?);
    }
    cleanup(&store, || {
        assert_eq!(store.config()?, config);
        assert!(store.installed()?);
        Ok(())
    })?;
    assert!(!store.installed()?);
    assert!(!store.path(CONFIG).exists());
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn pickers_offer_visible_apps_and_keep_live_tv() -> Result<()> {
    let list = visible_apps(&json!({"apps":[
        {"id":"com.webos.app.livetv","title":"Live TV","visible":false,"noDisplay":true},
        {"id":"com.webos.app.browser","visible":true,"appDescription":"Browser"},
        {"id":"com.ecklf.luma","visible":false},
        {"id":"com.ecklf.luma","title":"Luma","removable":true},
        {"id":"com.ecklf.luma","title":"Duplicate"},
        {"id":"netflix"},
        {"id":"hidden","visible":"false"},
        {"id":"service","noDisplay":true},
        {"id":"com.webos.app.home","visible":true},
        {"id":"com.webos.app.fullhome","visible":true},
        {"id":"com.webos.app.hdmi1","visible":true},
        {"id":"com.webos.app.externalinput.av1","visible":true},
        {"id":"com.palm.background"},
        {"id":"com.webos.unlisted","visible":"true"},
        {"id":"com.lge.unlisted"},
        {"id":"invalid..id"},
        {"id":"!"}, {"id":5}, {}
    ]}))?;
    assert_eq!(
        list,
        json!([
            {"id":"com.ecklf.luma","title":"Luma","removable":true},
            {"id":"com.webos.app.browser","title":"Browser","removable":false},
            {"id":"com.webos.app.livetv","title":"Live TV","removable":false},
            {"id":"netflix","title":"netflix","removable":false}
        ])
    );
    assert!(visible_apps(&json!({"apps":null})).is_err());
    Ok(())
}
