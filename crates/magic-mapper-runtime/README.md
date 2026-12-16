# magic-mapper-runtime

Manage the shared Magic Mapper daemon, JSON mappings, remote discovery and upgrades on a rooted
webOS TV. Use this crate in a privileged Unix helper. Keep requests off the UI thread.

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
Desktop tests can use [Runtime::preview] with an isolated state directory and a built
`mapperctl` executable. Preview mode never opens TV input devices or calls TV services.

The controller owns the daemon process and its signal handlers. Only call [run_controller] in a
dedicated process. Expose a narrow set of typed operations to clients. Never pass arbitrary
user input to the controller command dispatcher.
