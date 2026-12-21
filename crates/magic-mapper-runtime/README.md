# magic-mapper-runtime

Run Magic Mapper in a privileged Unix helper on a rooted webOS TV. Keep requests off the UI thread.

## Host the daemon in a launcher

Give your launcher a fixed hook in `/var/lib/webosbrew/init.d`. Verify ownership and stop
any previous input worker. In this example the hook runs `mapper-start`. The runtime then
starts a child helper with `mapper-daemon`. Dispatch it before taking launcher locks.

```no_run
use magic_mapper_runtime::Runtime;

fn main() -> magic_mapper_runtime::Result<()> {
	let runtime = Runtime::embedded_with_hook("66-example-launcher")?;
	match std::env::args().nth(1).as_deref() {
		Some("mapper-daemon") => runtime.run_daemon()?,
		Some("mapper-start") => runtime.start()?,
		_ => return Err("Unknown command".into()),
	};
	Ok(())
}
```

- Luma uses [Runtime::embedded] (`66-luma-shortcut`) and [run_embedded_daemon].
- Manage your own hook. Only the standalone app calls [Runtime::install]. To release the
  remote, call [Runtime::stop] and remove your hook.
- To keep shared mappings when the standalone app is removed, ship an empty
  `magic-mapper-runtime` file beside `appinfo.json`. Cleanup checks for this file even when
  your hook is disabled. It recognizes Luma by its app ID, `com.ecklf.luma`.

## Connect to the standalone app

```no_run
use magic_mapper_runtime::Runtime;

fn main() -> magic_mapper_runtime::Result<()> {
    let runtime = Runtime::installed()?;
    let status = runtime.status()?;
    if status["active"] == true {
        runtime.discover("picker-1")?;
    }
    Ok(())
}
```

[Runtime::installed] uses the installed app's controller, files, locks, and boot hook.
For your own input loop, use [magic-mapper-webos](https://crates.io/crates/magic-mapper-webos).

Desktop tests use [Runtime::preview] or [Runtime::embedded_preview] with an isolated state
directory and `mapperctl` (plus `init.d/66-luma-shortcut` when embedded). Preview never opens
TV input devices or services.

## Control the mapper

Run [run_controller] in a dedicated process. It owns the daemon and signal handlers.
Expose only typed operations. Never pass arbitrary input to the dispatcher.

### Startup conflicts

[Runtime::mapper_diagnostics] returns a read-only [diagnostics::Report] on Python processes,
startup scripts, and LG Input Hook markers. Markers can outlive processes. Use
[Runtime::diagnostics] for JSON, or call [diagnostics::startup_mapper] and
[diagnostics::python_running] separately.

1. List safe changes with [Runtime::startup_actions]. An empty list can still mean a conflict.
2. Show the operation and filename. Keep the digest on the trusted host.
3. Require confirmation before [Runtime::change_startup]. Refresh on success or error.

The controller rechecks scripts under lock. It backs up only recognized Python and LG Input
Hook scripts. Restore requires an intact backup, a free destination, and no active mapper or
launcher hook. Fully restart the TV after changing another mapper's startup script.

After reboot, call [Runtime::inspect_startup_backup] for `start_magic_mapper` or `inputhook`.
Retire the pause record only if [recovery::StartupBackup::is_present] and
[recovery::StartupBackup::hook_present] both return false. Keep the guard during the update.
Drop it before another controller call. Keep the record on any inspection error.

### Actions and backups

- [Runtime::test_action] runs the action on the TV without saving. Preview only validates it.
- [Runtime::export] overwrites `mappings.json`. Keep it private.
- Pass `configDigest` from [Runtime::status] to [Runtime::import]. Reload on `"stale":true`.
  Import preserves settings and leaves a stopped mapper stopped.

## Embed the editor

Call [editor::Model::launcher]. Render [editor::Model::rows] or the active keyboard
and forward navigation. Handle each [editor::Request] once. Run privileged work off the UI
thread and pass the result to [editor::Model::complete]. Reject standalone uninstall requests.
Never expose raw status, action inputs, or webhook URLs to unauthenticated clients.

- For `Request::Status`, return `Ok(json!({"status": runtime.status()?, "piccap": false}))`.
  Set `piccap` to the actual capability when known.
- Wrap [Runtime::apps] as `{"apps": [...]}` and [Runtime::logs] as `{"log": "..."}`.
- `Request::Configure(edit)` is a single-button edit. Call
  `runtime.edit(key, &edit["previous"], &edit["binding"])` for `edit["key"]` and return the
  object, including `stale`.
- Include `"firstSetup": true` alongside `status` in a successful `Request::Install` reply
  only for a fresh install. Omit it on resume or migration.

### Button discovery

1. Recheck `model.next` after completion. Setup can queue discovery immediately.
   For asynchronous input, call [editor::Model::take_request] before drawing the next frame.
2. Poll [Runtime::discovery_result] by request ID. When that request reports `"armed": true`,
   call [editor::Model::discovery_ready] with its `target` flag. Keep polling until completion.
   A fast press can finish before you see the armed state. After arming, dismiss the prompt
   if a pending reply reports `"current": false`. Another request has replaced it.
3. Forward `button` and `code` to the editor. Use `source` for diagnostics. Pass through
   `timeout`, `remote_missing`, `ir_busy`, and `unsupported` as errors. Back returns `cancelled`.

Bluetooth and infrared work by default. When both report the same key less than 100 ms
apart, the runtime discards the duplicate press, repeats, and release.

Upgrades enable infrared because older settings saved Off even when nobody chose it.
To disable it across restarts, pass `{"ir_input_enabled":false}` to [Runtime::configure_settings].
Set the same field to `true` to restore it.
