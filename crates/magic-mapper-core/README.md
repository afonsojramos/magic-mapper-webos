# magic-mapper-core

Use this crate to validate LG Magic Remote mappings and decide what to do with each button
event. It runs without a TV, a background service, or a graphics runtime. For webOS device
access, use [magic-mapper-webos](https://crates.io/crates/magic-mapper-webos), which re-exports
this crate as `core`.

## Route a button press

Add `magic-mapper-core` and `serde_json` to your dependencies. Pass monotonic milliseconds to
the engine. Key values are 1 for press, 2 for repeat, and 0 for release.

```rust
use magic_mapper_core::{Config, Effect, Engine, Key, Settings, Source, code};
use serde_json::json;

fn main() -> Result<(), String> {
    let config = Config::parse(&json!({
        "red": {"function": "show_display_info"}
    }))?;
    let mut engine = Engine::new(config, Settings::default());
    let key = Key(Source::Bluetooth, code("red").unwrap());
    assert_eq!(engine.key(key, 1, 100, None), Effect::Suppress);
    let Effect::Launch(actions) = engine.key(key, 0, 250, None) else {
        panic!("expected a mapped action");
    };
    assert_eq!(actions[0].function(), "show_display_info");
    Ok(())
}
```

Forward events that produce [Effect::Pass]. Suppress the original event for other effects.
Pass monotonic milliseconds to [Engine::key] and [Engine::requires_app_at]. When the latter
returns true, supply the foreground app ID for that press. After processing input and while
idle, drain [Engine::take_due] until it returns `None`. Dispatch each returned effect just
like one from [Engine::key]. Otherwise a single press with a double-press binding never runs.
If an app lookup has buffered events, cap the drain time at the oldest unprocessed timestamp.
Use [Engine::detach] when a remote disconnects.

## Identify a button

Call [Engine::discover], continue feeding events, and call [Engine::tick] while idle.
Read [Engine::take_result] for the detected key and source. Back cancels discovery.
Use [name] for known codes. An unnamed key such as 1040 uses `code_1040` if [code] accepts
it. Brand labels vary by region.

The button table and action behavior derive from
[Andy Fraley's Magic Mapper](https://github.com/andrewfraley/magic_mapper) under the MIT license.
