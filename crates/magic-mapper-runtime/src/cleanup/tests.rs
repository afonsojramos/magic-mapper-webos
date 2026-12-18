use super::*;
use std::{os::unix::fs::symlink, process::Command};

struct Tv {
    base: PathBuf,
    state: PathBuf,
    hooks: PathBuf,
}

impl Tv {
    fn new(name: &str) -> Self {
        let base = PathBuf::from(format!("/tmp/mm-clean-{}-{name}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let state = base.join("var/lib/webosbrew/magic-mapper");
        let hooks = base.join("var/lib/webosbrew/init.d");
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&hooks).unwrap();
        let tv = Self { base, state, hooks };
        // Relocate every absolute TV data path. Exercise the real script with
        // real flock contention and no access to the machine's installed apps.
        let mut body = script();
        for prefix in ["=/", " /"] {
            body = body.replace(
                prefix,
                &format!("{}{}{}", &prefix[..1], tv.base.display(), "/"),
            );
        }
        let check = tv.hooks.join(CHECK);
        fs::write(&check, body).unwrap();
        fs::set_permissions(&check, fs::Permissions::from_mode(0o755)).unwrap();
        for name in OWNED {
            fs::write(tv.state.join(name), b"").unwrap();
        }
        fs::write(tv.state.join(CONFIG), b"saved").unwrap();
        fs::write(tv.state.join(VOLUMES), b"10000\n").unwrap();
        tv
    }

    fn apps(&self, index: usize) -> PathBuf {
        self.base.join(ROOTS[index].trim_start_matches('/'))
    }

    fn ready(&self) {
        let channel = self.apps(0).join("org.webosbrew.hbchannel");
        fs::create_dir_all(&channel).unwrap();
        fs::write(channel.join("appinfo.json"), "{}").unwrap();
    }

    fn boot(&self) {
        let status = Command::new(self.hooks.join(CHECK)).status().unwrap();
        assert!(status.success());
    }

    fn kept(&self) {
        self.boot();
        assert_eq!(fs::read(self.state.join(CONFIG)).unwrap(), b"saved");
        assert!(self.hooks.join(CHECK).is_file());
    }
}

impl Drop for Tv {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.base).unwrap();
    }
}

#[test]
fn interrupted_install_does_not_block_a_reused_pid() {
    let tv = Tv::new("interrupted");
    let store = Store::new(Some(tv.state.clone()), std::env::current_exe().unwrap()).unwrap();
    fs::create_dir(&store.hooks).unwrap();
    let stale = store
        .hooks
        .join(format!(".mm-check-{}", std::process::id()));
    fs::write(&stale, "interrupted").unwrap();
    install(&store).unwrap();
    assert_eq!(store.hook_script(CHECK).unwrap(), Some(script()));
    assert_eq!(fs::read(stale).unwrap(), b"interrupted");
}

#[test]
fn remove_after_the_last_installed_consumer_disappears() {
    let tv = Tv::new("consumers");
    tv.kept(); // developer applications not mounted yet
    tv.ready();
    let standalone = tv.apps(0).join(ID);
    fs::create_dir(&standalone).unwrap();
    tv.kept();
    fs::remove_dir(standalone).unwrap();
    for index in 0..ROOTS.len() {
        let luma = tv.apps(index).join(LUMA);
        fs::create_dir_all(&luma).unwrap();
        tv.kept();
        fs::remove_dir(luma).unwrap();
    }
    let app = tv.apps(1).join("other.launcher");
    fs::create_dir_all(&app).unwrap();
    fs::write(app.join(MARKER), "").unwrap();
    tv.kept();
    fs::rename(tv.apps(1), tv.base.join("offline")).unwrap();
    tv.kept();
    fs::rename(tv.base.join("offline"), tv.apps(1)).unwrap();
    fs::remove_file(app.join(MARKER)).unwrap();
    fs::create_dir(tv.state.join("paused-startup")).unwrap();
    tv.boot();
    assert!(!tv.state.exists());
    assert!(!tv.hooks.join(CHECK).exists());
    assert!(app.exists());
}

#[test]
fn keep_paused_launcher_state_and_reject_invalid_owners() {
    let tv = Tv::new("other-launcher");
    tv.ready();
    let owner = tv.state.join("daemon.lock");
    let hook = tv.hooks.join("66-other");
    fs::write(&hook, "paused").unwrap();
    for data in ["66-other", "../invalid", "invalid\n", "z-magic-mapper"] {
        fs::write(&owner, data).unwrap();
        tv.kept();
    }
    fs::remove_file(hook).unwrap();
    fs::write(owner, "66-other").unwrap();
    tv.boot();
    assert!(!tv.state.exists());
}

#[test]
fn keep_busy_or_uncertain_state_and_preserve_backups() {
    let tv = Tv::new("busy");
    tv.ready();
    fs::write(tv.state.join(VOLUMES), b"11000\n").unwrap();
    tv.kept();
    fs::write(tv.state.join(VOLUMES), b"broken\n").unwrap();
    tv.kept();
    fs::write(tv.state.join(VOLUMES), b"10000\n").unwrap();
    for path in [tv.state.clone(), tv.state.join("daemon.lock")] {
        let file = fs::File::open(path).unwrap();
        file.try_lock().unwrap();
        tv.kept();
    }
    let link = tv.hooks.join(LUMA_HOOK);
    symlink("missing", &link).unwrap();
    tv.kept();
    fs::remove_file(link).unwrap();
    let broken = tv.apps(1);
    fs::create_dir_all(broken.parent().unwrap()).unwrap();
    symlink("unknown", &broken).unwrap();
    tv.kept();
    fs::remove_file(&broken).unwrap();
    tv.kept(); // the observed application directory is still unavailable
    fs::create_dir(&broken).unwrap();
    let old = tv.base.join("old");
    fs::rename(&tv.state, &old).unwrap();
    symlink(&old, &tv.state).unwrap();
    tv.kept();
    fs::remove_file(&tv.state).unwrap();
    fs::rename(old, &tv.state).unwrap();
    let paused = tv.state.join("paused-startup");
    fs::create_dir(&paused).unwrap();
    fs::write(paused.join("inputhook.original"), "user script").unwrap();
    fs::write(tv.state.join("unknown"), "keep").unwrap();
    tv.boot();
    assert!(!tv.state.join(CONFIG).exists());
    assert!(!tv.hooks.join(CHECK).exists());
    assert_eq!(
        fs::read(paused.join("inputhook.original")).unwrap(),
        b"user script"
    );
    assert_eq!(fs::read(tv.state.join("unknown")).unwrap(), b"keep");
}
