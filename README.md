<p align="center">
  <img src="assets/icon.svg" width="88" height="88" alt="">
</p>

<h1 align="center">Magic Mapper</h1>

<p align="center">
  <strong>Remap your LG TV remote.</strong><br>
  Map a tap, hold, or double press to an app, a TV control, or a Home Assistant automation.
</p>

<p align="center">
  <a href="https://github.com/afonsojramos/magic-mapper-webos/releases/latest"><img alt="Latest webOS release" src="https://img.shields.io/github/v/release/afonsojramos/magic-mapper-webos?label=release&amp;color=e4ff43&amp;labelColor=252b29"></a>
  <a href="https://github.com/afonsojramos/magic-mapper-webos/releases"><img alt="Release downloads" src="https://img.shields.io/github/downloads/afonsojramos/magic-mapper-webos/total?label=downloads&amp;color=e4ff43&amp;labelColor=252b29"></a>
  <a href="https://github.com/afonsojramos/magic-mapper-webos/actions/workflows/webos-app.yml"><img alt="Build and tests on main" src="https://img.shields.io/github/actions/workflow/status/afonsojramos/magic-mapper-webos/webos-app.yml?branch=main&amp;label=build&amp;labelColor=252b29"></a>
</p>

<p align="center">
  <a href="#installing-from-homebrew-channel"><strong>Install</strong></a> ·
  <a href="https://github.com/afonsojramos/magic-mapper-webos/releases/latest">IPK</a> ·
  <a href="#rust-libraries">Rust crates</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <a href="assets/screenshots/gestures.png"><img src="assets/screenshots/gestures.png" width="32%" alt="Red button with separate actions for single, long and double presses"></a>
  <a href="assets/screenshots/action-picker.png"><img src="assets/screenshots/action-picker.png" width="32%" alt="Action picker for an unnamed remote button"></a>
  <a href="assets/screenshots/app-rules.png"><img src="assets/screenshots/app-rules.png" width="32%" alt="App rules for Red with a default webhook for other apps"></a>
</p>

## Requirements

Magic Mapper targets rooted LG TVs running **webOS 4 or newer**.
**Homebrew Channel** must run as root.

<details>
<summary>Root access and safety</summary>

## Rooting the TV

LG Developer Mode alone cannot provide the required access. Root changes can damage
your TV. Check firmware compatibility before updates. Keep SSH and Telnet off the public
internet and avoid installing LG's Developer Mode app on a rooted TV.

</details>

**Using [Luma](https://github.com/ecklf/lg-luma)?** If **Settings → Remote** has a mapper,
[use it directly](#using-the-mapper-from-a-launcher). Only one mapper can run at a time.

## Installing from Homebrew Channel

1. In **Homebrew Channel**, install **Magic Mapper** from the app list.
2. Open it and choose **Set up mapper**. It starts now and at boot.

The official Homebrew Channel listing requires webOS 7.4 or newer. On an older TV, choose
**Add repository** in Homebrew Channel and enter this URL first:

```text
https://raw.githubusercontent.com/afonsojramos/magic-mapper-webos/feed/repo.json
```

On webOS 4, Homebrew Channel cannot load repositories hosted on GitHub yet
([webos-homebrew-channel#307](https://github.com/webosbrew/webos-homebrew-channel/issues/307)).
Use [manual installation](#manual-installation) there.

[Manual installation](#manual-installation) · [Switching mappers](#check-for-other-mappers)

## Map your first button

Magic Mapper listens on first setup. Press **Back** to skip. Choose **Map Button** to try later.

1. Press and release an unused button, such as Red.
2. Choose **Open an app**, highlight an app, and press **OK** to save.
3. Close Magic Mapper and press the same button to open the app.

If the TV misses the press, choose **Retry** or **Choose a button by name**.
To remove a mapping, open the button and choose **Restore default action**.

## What it can do

Use a tap, hold, or double press to open apps, control playback, or trigger a
[Home Assistant automation](#trigger-a-home-assistant-automation). **App rules** let the
same button do different things in different apps.

[All actions](crates/magic-mapper-core/action_catalog.json) · [Back up mappings](#back-up-and-restore-mappings)

<details>
<summary>Buttons and TV controls</summary>

- Use **Settings → Choose a button by name** for Back or a missing key.
- Disable branded shortcuts. Use **Basic → Copy a button by name** to copy another button.
- Test a launch before saving with **Basic → Open an app with parameters**.
- Play media from a URL, show display info, or adjust picture and screen settings.
- Send IR, HDMI-CEC, TCP, or webhook commands. Toggle PicCap, Bluetooth, or the Magic Remote pointer.

Press **Right** to open a menu and **Back** to return. Use **Left** and **Right** to change values.
When copying a button, press **OK** to listen. **Back** cancels.

</details>

<details>
<summary>View full TV screenshots</summary>

![Remote buttons and their assigned actions](assets/screenshots/remote-buttons.png)

![Map Button prompt waiting for a remote press](assets/screenshots/map-button.png)

![Action picker beside the list of mapped buttons](assets/screenshots/action-catalog.png)

</details>

<details>
<summary>Playback, gestures, app rules, and regional buttons</summary>

### Playback controls

Map Red to **Basic → Copy a button by name → Previous**, Green to **Play**, Yellow to **Pause**,
and Blue to **Next** (or **Play/Pause**). Support depends on the app. Use **App rules** to keep
color buttons normal elsewhere.

### Assign gestures and app rules

A **Long press** runs when you release the button after more than one second.
For a **Double press**, press it again less than 300 ms after release.
Only a matching double-press rule delays a tap. Unmapped taps keep their usual action.

Choose **App rules** for a gesture, then pick an app. Other apps use **Default action**
if set, or the button's usual action.

This example shows display info on a tap, disables a hold, and turns off the screen
on a double press in Luma.

```json
{
  "red": {
    "short": {"function": "show_display_info"},
    "long": "disabled",
    "double": {"function": "screen_off", "appId": "com.ecklf.luma"}
  }
}
```

Each gesture takes an action, a list, or `"disabled"`. Put `"appId":"!"` last in a list.
It runs when the foreground app is known and no earlier rule matched.

### Identify a regional remote button

Press the key during discovery to see its code. Suggested brand names can differ from the
printed label, and remotes sharing a code share the mapping. Unknown keys save by code (such as
`code_1040`). Power and pointer events are excluded.

</details>

### Trigger a Home Assistant automation

1. In Home Assistant, create an automation with a local POST webhook trigger.
   Add an action such as `button.press`.
2. In **Devices & automation → Home Assistant**, enter your webhook URL.
   For example, use `http://homeassistant.local:8123/api/webhook/<id>` with your host and ID.
3. **Test action → Run test** triggers the automation immediately. Check its trace, then
   choose **Save action**.

Keep the URL private. Anyone who can reach it can trigger the automation without a token.
The TV sends a direct HTTP request using `/usr/bin/curl`. It doesn't publish MQTT events.

### Back up and restore mappings

Open **Settings → Backup and restore**. Export overwrites
`/var/lib/webosbrew/magic-mapper/mappings.json`. Copy it over SSH before uninstalling.
Keep it private. It can contain webhook URLs and headers.

To restore, put a trusted backup at the same path with owner-only permissions.
**Import mappings** replaces all mappings, keeps your settings, and leaves a paused mapper stopped.

<details>
<summary>Luna methods and example mappings</summary>

### Call a Luna service

Open **Devices & automation → Call a Luna service**, pick a method, and edit its JSON payload.
Mappings support only these methods and fields. They cannot run shell commands.

| Method | Payload |
| --- | --- |
| `luna://com.webos.service.tvpower/power/turnOnScreen` | `{}` |
| `luna://com.webos.service.tvpower/power/turnOffScreen` | `{}` |
| `luna://com.webos.notification/createToast` | `{"message":"Hello"}` (1 to 512 bytes) |
| `luna://com.webos.audio/setVolume` | `{"volume":20}` (integer from 0 to 100) |
| `luna://com.webos.audio/setMute` | `{"mute":true}` (true or false) |
| `luna://com.webos.audio/volumeUp` | `{}` |
| `luna://com.webos.audio/volumeDown` | `{}` |
| `luna://com.webos.settingsservice/setSystemSettings` | `{"category":"picture","settings":{"backlight":50}}` (integer from 0 to 100) |
| `luna://com.webos.notification/disable` | `{}` |
| `luna://com.webos.notification/enable` | `{}` |

This example sets volume to 20 on Red and plays a video on Green.

```json
{
  "red": {
    "function": "luna_call",
    "inputs": {"endpoint": "luna://com.webos.audio/setVolume", "payload": {"volume": 20}}
  },
  "green": {
    "function": "play_media",
    "inputs": {"url": "https://example.org/video.mp4", "media_type": "VIDEO"}
  }
}
```

Media types are `VIDEO` (default), `AUDIO`, and `IMAGE`. **Picture & screen → Show display info**
runs `show_display_info` with no inputs.

</details>

## Manual installation

Download an IPK from the
[GitHub releases page](https://github.com/afonsojramos/magic-mapper-webos/releases/latest).

<details>
<summary>Install the IPK with webOS Dev Manager or the command line</summary>

### webOS Dev Manager (documented, not yet tested)

[webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop) works on Windows, macOS,
and Linux without the LG SDK.

1. Enable SSH in Homebrew Channel and add your TV in Dev Manager.
2. Choose **Install app** and select the IPK.
3. Open Magic Mapper on your TV.

### Command line

Set up your TV with the
[webOS Homebrew SDK guide](https://www.webosbrew.org/pages/sdk-configuration.html). Download
the latest ARM package.

```sh
gh release download --repo afonsojramos/magic-mapper-webos --pattern '*.ipk'
```

Replace `webos` with your device name and `<package.ipk>` with the downloaded file.
The same command updates the app and keeps your mappings.

```sh
ares-install --device webos <package.ipk>
```

</details>

## How it works

The native Rust editor uses SDL-webOS, Wayland, and GLES2. Homebrew Channel starts
`runtime/mapperctl` as root. Mappings stay active after you close the editor.
Unmapped buttons pass through to the TV.

Bluetooth and infrared work by default, including after upgrades. If infrared is busy or
missing, Bluetooth keeps working while the mapper retries. The same key on both receivers
less than 100 ms apart counts once, even if two people pressed it.

<details>
<summary>Logs and troubleshooting</summary>

### Troubleshoot an action

Check **Settings → View recent log** for key codes, input sources, and action results.
After an update, choose **Stop mapper** then **Start mapper** to load the new version.

If a button is logged as `unchanged` but does nothing, copy
[`scripts/check-replay-key.sh`](scripts/check-replay-key.sh) to the TV and run
`sh check-replay-key.sh 897` with the decimal key code from the log.
This reads the keys advertised by the infrared receiver (`LGE RCU`) and the
replay devices. On internal webOS 10 and newer, compare the receiver with
`LGE M-RCU - Builtin [1]`. Older versions prefer `[2]` and fall back to `[1]`.
If the mask word size is ambiguous, the script shows both interpretations.
`yes` means the device advertises the key. It does not confirm that webOS
handled the press.

For more detail, open a root shell on the TV.

```sh
cd /media/developer/apps/usr/palm/applications/com.github.afonsojramos.magicmapper/runtime
```

- `./mapperctl debug apps` tests the app picker (returns count or error only).
- `./mapperctl debug actions` logs actions for 60 seconds (`./mapperctl debug off` stops early).
  Press the button, then check **View recent log**.

Detailed logging stops on restart. Entries remain until the log rotates.
Luna failures omit payloads and response text. Share only the relevant failure lines.

</details>

### Check for other mappers

Magic Mapper detects other mappers on launch without changing files. Open **Review startup** or
**Settings → Startup and conflicts**.

- Pause Python Magic Mapper or LG Input Hook with **Disable at startup**, confirm the filename,
  and fully restart the TV (standby keeps it active). Choose **Check again** to refresh.
- Stop Magic Mapper and remove its boot hook without losing mappings via
  **Disable Magic Mapper at startup**. Choose **Set up mapper** to turn it back on.
- To restore a paused mapper, disable Magic Mapper at startup and stop Luma's mapper if active.
  Choose **Restore at startup**, confirm the filename, then fully restart the TV.

Only recognized `start_magic_mapper` and `inputhook` scripts move to
`/var/lib/webosbrew/magic-mapper/paused-startup`. Restore needed scripts before uninstalling.

### Using the mapper from a launcher

Install [Luma](https://github.com/ecklf/lg-luma) **before** removing Magic Mapper to keep
your mappings. In Luma, select **Settings → Remote → Set up mapper**. Use **Open Luma with**
for a shortcut or **Map button** for other actions. To switch back, choose
**Remote → Settings → Disable mapper** first.

<details>
<summary>Launcher shortcut commands</summary>

`mapperctl luma-shortcut status` shows the button. Replace `status` with `home`, a color key,
a supported app key, or `off` to change it. `"button":"conflict"` means another mapping owns it.
Turn off Luma's own shortcut before setting up Magic Mapper.

</details>

## Rust libraries

**[magic-mapper-core](https://crates.io/crates/magic-mapper-core)** [![magic-mapper-core on crates.io](https://img.shields.io/crates/v/magic-mapper-core?color=e4ff43&labelColor=252b29)](https://crates.io/crates/magic-mapper-core)

Validate mappings, gestures, and app rules without a TV.
[Example](crates/magic-mapper-core) · [API reference](https://docs.rs/magic-mapper-core/)

**[magic-mapper-webos](https://crates.io/crates/magic-mapper-webos)** [![magic-mapper-webos on crates.io](https://img.shields.io/crates/v/magic-mapper-webos?color=e4ff43&labelColor=252b29)](https://crates.io/crates/magic-mapper-webos)

Read remote input and run webOS actions (re-exports core).
[Example](crates/magic-mapper-webos) · [API reference](https://docs.rs/magic-mapper-webos/)

**[magic-mapper-runtime](https://crates.io/crates/magic-mapper-runtime)** [![magic-mapper-runtime on crates.io](https://img.shields.io/crates/v/magic-mapper-runtime?color=e4ff43&labelColor=252b29)](https://crates.io/crates/magic-mapper-runtime)

Host the mapper in a launcher or manage the standalone service.
[Example](crates/magic-mapper-runtime) · [API reference](https://docs.rs/magic-mapper-runtime/)

<details>
<summary>Integrate with a launcher or your own input loop</summary>

### Embed the mapper

Add the runtime to your launcher's privileged helper.

```sh
cargo add magic-mapper-runtime@1
```

Use [`Runtime::embedded_with_hook`](crates/magic-mapper-runtime/README.md#host-the-daemon-in-a-launcher)
to host the daemon, or
[`Runtime::installed`](crates/magic-mapper-runtime/README.md#connect-to-the-standalone-app) to
share the standalone app's controller and files. Only one process can own the remote.

### Use your own input loop

If your launcher manages input itself, add the webOS adapter.

```toml
[dependencies]
magic-mapper-webos = "1"
```

Open `input::Devices` once. Send key events to `core::Engine::key` and forward `Effect::Pass`
with `Devices::forward`. Drain `Engine::take_due` during input and idle periods.
Run `Effect::Launch` actions in order on a worker. See the
[standalone daemon](crates/magic-mapper-runtime/src/daemon.rs) for discovery and shutdown.

</details>

## Development

<details>
<summary>Build, test, and preview locally</summary>

Install rustup (Rust 1.93.0, Clippy, rustfmt), SDL2 dev libs, `pkg-config`, `curl`, `tar`,
`flock` (`brew install flock` on macOS), and [mbx](https://mr-boxington.jdx.dev/) 2.x
(`mise install`).

```sh
rustup target add armv7-unknown-linux-gnueabi
mbx xtask sdk
mbx xtask check
mbx xtask test-native
mbx xtask package
```

`mbx xtask sdk` installs the SDK under `build/toolchain`. Set `WEBOS_NDK` only to reuse
an existing, relocated SDK. `mbx xtask package` writes the IPK, manifest, and feed to `dist/`.
Use `mbx xtask build-tv` for TV binaries or
`mbx xtask deploy DEVICE` to deploy with the webOS CLI. Choose a device from
`ares-setup-device --list` and keep `ares-install` on your PATH.

### Desktop preview and controller

```sh
mbx build --locked --workspace
state=$(mktemp -d)
target/debug/magic-mapper --preview "$state"
target/debug/mapperctl --preview "$state" status
target/debug/mapperctl --preview "$state" remove
```

Preview simulates apps and logs actions locally. `mbx xtask test-native` saves captures in
`build/preview/` (use `xvfb-run -a mbx xtask test-native` on headless Linux).

Run `mapperctl --help` for commands. Pass base64-encoded JSON to `configure` (full button map)
or `configure-settings` (settings patch). For troubleshooting, patch `{"ir_input_enabled":false}`
to disable infrared or `{"ir_input_enabled":true}` to restore it.

This mapping opens Luma with Red.

```json
{ "red": { "function": "launch_app", "inputs": { "app_id": "com.ecklf.luma" } } }
```

### Compatibility tests

`mbx xtask check` checks parity with `crates/magic-mapper-core/tests/python-rules.json`,
`crates/magic-mapper-webos/tests/python-webos*.json`, and native Luna tests. Fixtures match
commit [47b0f2a](https://github.com/afonsojramos/magic-mapper-webos/tree/47b0f2ae66b097b0074e6820dcdbc6a800ed5bd0/runtime)
and the [pinned upstream revision](native/upstream.json). Review both before updating fixtures.

</details>

## Releasing

<details>
<summary>TV releases and crate publishing</summary>

[Release Please](https://github.com/googleapis/release-please) reads conventional commits on
`main`, updates `CHANGELOG.md`, `version.txt`, the manifest, and `appinfo.json`, and tags on
merge. Local builds read `appinfo.json`. CI uses `RELEASE_TAG`, uploads the IPK, manifest,
icon, and `repo.json`, and copies the latest verified index to the `feed` branch.

### Publish a Rust library

Release Please opens one PR per crate with releasable changes. Merge dependencies first and
wait for each on crates.io before merging dependents. Merging creates a tag (such as
`magic-mapper-runtime-v1.2.0`) and runs **Publish Rust crate** via Trusted Publishing without
changing the TV release.

- Retry failed GitHub Actions jobs after checking crates.io for the version.
- For manual checks, run **Actions → Publish Rust crate** on `main` with the crate and exact
  version. **Publish to crates.io after verification** requires the original release tag.
- For a new crate, use `cargo login` with a token allowed to create crates. From clean
  `main`, run `cargo publish --locked -p <crate>` in dependency order (core, webos, runtime).
  Register `afonsojramos/magic-mapper-webos` and `publish-crate.yml` under **Trusted Publishing**
  without an environment. Revoke the bootstrap token.

</details>

## State and removal

[Back up your mappings](#back-up-and-restore-mappings) before removing the last compatible
app. Removal deletes mappings, settings, exports, and logs. Luma and other
[compatible launchers](crates/magic-mapper-runtime/README.md#host-the-daemon-in-a-launcher)
keep the shared data even when their mapper is off.

Choose **Settings → Uninstall Magic Mapper**. If webOS refuses, choose **Start mapper**.
If you remove the app through webOS, cleanup runs on the next full restart.

<details>
<summary>File paths, boot hooks, and webOS uninstall cleanup</summary>

- Data lives in `/var/lib/webosbrew/magic-mapper`.
- `/var/lib/webosbrew/init.d/z-magic-mapper` runs after Luma's `64-luma-home` and migrates older
  `50-magic-mapper` and `70-magic-mapper` hooks.
- At boot, the mapper waits up to 60 seconds for late input devices (**Check again** refreshes,
  **Stop mapper** cancels).
- `zz-magic-mapper-cleanup` stays in the same directory even when the mapper is disabled.
  It never starts the mapper or reads input. If another app needs the data or removal
  cannot be verified, it retries next boot. It removes itself after cleanup and leaves
  paused startup backups and unrelated files alone.

</details>

## Credits

This independent Homebrew app implements the button and action rules of
[Andy Fraley’s Magic Mapper](https://github.com/andrewfraley/magic_mapper) 1.3.0.

## License

<a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-e4ff43?labelColor=252b29"></a>

Released under the [MIT License](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for
attribution and upstream versions.
