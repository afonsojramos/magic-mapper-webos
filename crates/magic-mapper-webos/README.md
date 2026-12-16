# magic-mapper-webos

Use this crate to integrate an LG Magic Remote with a native launcher on a rooted webOS TV.
It re-exports [magic-mapper-core](https://crates.io/crates/magic-mapper-core) as [core].
The library does not install an app or start a daemon.

## Run a mapped action

Add `magic-mapper-webos` and `serde_json` to your dependencies. On a TV, run blocking service
calls on a worker thread. This example shows the current display mode.

```no_run
use magic_mapper_webos::{Tv, core::Action, execute};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tv = Tv::detect(Default::default())?;
    let action = Action::parse(&json!({"function": "show_display_info"}))?;
    execute(&tv, &action)?;
    Ok(())
}
```

Validate configuration with [core::Config::parse] before processing events. Use [core::Engine]
to get actions on release. The [Services] trait lets you test dispatch without calling TV services.
Call [Tv::stop] to cancel work when shutting down.

## Read the remote

Choose [input::Mode::Observe] to leave normal button handling active. Only one mapper should
use [input::Mode::Replace] on a given device. When replacing input, use [input::Devices::forward]
for unmapped events, including synchronization reports. Handle disconnects and reconnects in
your input loop. The standalone [daemon](https://github.com/afonsojramos/magic-mapper-webos/blob/main/crates/magic-mapper-runtime/src/daemon.rs)
shows the complete event loop.

The device adapter targets ARMv7 webOS Linux. Device access and privileged Luna methods require
appropriate permissions. The application is responsible for startup, configuration storage, and
root access. Keep untrusted input away from raw service calls.

Action behavior derives from [Andy Fraley's Magic Mapper](https://github.com/andrewfraley/magic_mapper)
under the MIT license.
