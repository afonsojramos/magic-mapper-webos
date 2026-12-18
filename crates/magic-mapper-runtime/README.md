# magic-mapper-runtime

Manage the shared Magic Mapper daemon, JSON mappings, remote discovery and upgrades on a rooted
webOS TV. Use this crate in a privileged Unix helper. Keep requests off the UI thread.

## Host the daemon in a launcher

The launcher can run Magic Mapper without the standalone app. Give the launcher a fixed
startup hook in `/var/lib/webosbrew/init.d`. Verify that the hook belongs to the launcher
before you use it. Stop any previous input worker before you start the mapper.

The runtime starts a child copy of your helper with one argument, `mapper-daemon`.
Dispatch that command before the helper takes any launcher locks. This example uses
`mapper-start` as the command that the launcher's boot hook runs.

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

For Luma, [Runtime::embedded] selects `66-luma-shortcut` and [run_embedded_daemon]
runs its child. The host manages the hook. [Runtime::install] is reserved for the
standalone app. To release ownership, call [Runtime::stop] and remove your hook.
The next host can reuse the mappings and settings.

If your launcher shares mappings with the standalone app, package an empty file named
`magic-mapper-runtime` next to your launcher's `appinfo.json`. The standalone uninstaller
and its boot check use this file to keep the shared data while your app is installed,
even when your startup hook is disabled. Luma is recognized by its app ID, `com.ecklf.luma`.
The check never executes or reads the marker's contents.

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

[Runtime::installed] shares the standalone app's files, locks, controller executable and boot
hook. The standalone app must be installed for its background service to start. For a launcher
with its own input loop, use [magic-mapper-webos](https://crates.io/crates/magic-mapper-webos).
Desktop tests can use [Runtime::preview] or [Runtime::embedded_preview] with an isolated
state directory and a built `mapperctl` executable. For embedded tests, create the
`init.d/66-luma-shortcut` file under the state directory. Preview mode never opens TV
input devices or calls TV services.

## Control the mapper

The controller owns the daemon process and its signal handlers. Only call [run_controller] in a
dedicated process. Expose a narrow set of typed operations to clients. Never pass arbitrary
user input to the controller command dispatcher.

Use [Runtime::mapper_diagnostics] for a read-only [diagnostics::Report] of Python processes,
startup scripts and LG Input Hook session markers. [Runtime::diagnostics] retains the original
JSON response. A marker can outlive a process. A launcher that checks its own startup files
can use [diagnostics::startup_mapper] and [diagnostics::python_running] independently.
Use [Runtime::startup_actions] to list available changes. Show the operation and
filename, keep the digest on the trusted host and require explicit confirmation
before calling [Runtime::change_startup]. Refresh after every change or error.
An empty list means no safe operation is available. Use diagnostics separately
to display unfamiliar files and session markers.

Use [Runtime::inspect_startup_backup] to check a saved pause record for
`start_magic_mapper` or `inputhook`. A launcher can retire its record after
a reboot if both [recovery::StartupBackup::is_present] and
[recovery::StartupBackup::hook_present] return false. Keep the guard in scope
through that update and drop it before requesting another controller operation.
Keep the record if inspection fails. A busy controller, unsafe directory or
damaged backup prevents verification.

The runtime checks the file again under the controller lock. It moves only known
Python and LG Input Hook startup scripts to a private backup. A restore requires
an intact backup, an unused destination and no active mapper or launcher hook.
Changes to another mapper take effect after a full restart. Only the standalone
controller can disable its own native hook and stop its daemon. Launchers remain
responsible for their own startup files.

[Runtime::test_action] executes the action on a TV even if you never save the mapping.
In preview it only validates the action.

[Runtime::export] replaces the private `mappings.json` in the state directory. Treat this
file as sensitive. Pass the `configDigest` from [Runtime::status] to [Runtime::import].
If the result contains `"stale":true`, reload the mappings before asking the user to retry.
An import preserves the mapper settings and whether it was stopped.

## Embed the editor

Use [editor::Model::launcher] to present the same action catalog, gestures and app rules
in your own interface. Render [editor::Model::rows] or the active keyboard and forward
navigation to the model. Take each pending [editor::Request] once, perform the privileged
operation off the UI thread, then call [editor::Model::complete] with the result. The host
handles startup and must reject requests to uninstall the standalone app. Do not send raw
mapper status, action inputs or webhook URLs to unauthenticated clients.

For `Request::Status`, pass `Ok(json!({"status": runtime.status()?, "piccap": false}))`
with the actual PicCap capability when available. Wrap [Runtime::apps] as `{"apps": [...]}`
and [Runtime::logs] as `{"log": "..."}`. For `Request::Configure(edit)`, call
`runtime.edit(key, &edit["previous"], &edit["binding"])` with the string in `edit["key"]`.
It is a single-button edit, not a full configuration. Forward the returned object including
any `stale` flag. For discovery, pass the completed result after polling the request ID.
