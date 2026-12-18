<p align="center">
  <img src="assets/icon.svg" width="88" height="88" alt="">
</p>

<h1 align="center">Magic Mapper</h1>

<p align="center">
  <strong>Remap your LG Magic Remote on webOS.</strong><br>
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
  <a href="assets/screenshots/action-picker.png"><img src="assets/screenshots/action-picker.png" width="32%" alt="Action picker for an unnamed Bluetooth key"></a>
  <a href="assets/screenshots/app-rules.png"><img src="assets/screenshots/app-rules.png" width="32%" alt="App rules for Red with a default webhook for other apps"></a>
</p>

Magic Mapper requires a **rooted LG webOS TV** and **Homebrew Channel** running as root.
The app uses Rust and SDL-webOS and runs without Python. Your mappings stay active when
you close the editor.

## Installing from Homebrew Channel

1. Open **Homebrew Channel** with root access and choose **Add repository**.
2. Enter this address.

   ```text
   https://raw.githubusercontent.com/afonsojramos/magic-mapper-webos/feed/repo.json
   ```

3. Find **Magic Mapper** in the app list and install it. Homebrew Channel checks the same
   repository for updates.
4. Launch **Magic Mapper** and choose **Set up mapper** to start it now and at boot.

If you previously added `mm.afonsojramos.me` or the GitHub Releases URL, replace it with the
direct address above. Older versions of Homebrew Channel can block redirects.

[Check TV requirements](#requirements) · [Install an IPK manually](#manual-installation) · [Back up your mappings](#back-up-and-restore-mappings)

## Map your first button

Try opening a favorite app with Red.

1. Choose **Map Button** and press Red once. Check the detected key and input source.
2. If Red already has a mapping, press **Back** and choose an unused button instead.
3. Choose **Basic → Open an app**, select the app, then choose **Save action**.
4. Close the editor and press the button to try it. To undo the change, open the mapped
   button and choose **Restore default action**.

Press **Right** to open a menu and **Back** to return. Use **Left** and **Right** to adjust
values. When copying a button, press **OK** to start listening. Press **Back** to cancel
discovery. An arrow key can become the button you copy.

## What it can do

| Try this | Where to start |
| --- | --- |
| Open an app on a tap and turn off the screen on a hold | [Gestures and app rules](#assign-gestures-and-app-rules) |
| Remap a streaming button whose label varies by country | [Button discovery](#identify-a-regional-remote-button) |
| Trigger a lighting scene from the sofa | [Home Assistant webhooks](#trigger-a-home-assistant-automation) |
| Set a specific volume or mute the TV | [Luna services](#call-a-luna-service) |
| Launch Luma with one button | [Launcher integration](#using-the-mapper-from-a-launcher) |
| Build a remote editor or input service | [Rust libraries](#rust-libraries) |

[Browse the action catalog](crates/magic-mapper-core/action_catalog.json) or expand the list below.

<details>
<summary>Supported buttons, actions and input options</summary>

- Discover a remote button while suppressing its normal action. Back cancels discovery.
- In **Settings**, use **Choose a button by name** under **Remote** to select one of 59 buttons.
  Use **Basic → Copy a button by name** to copy Back, Mute, Inputs, or a key missing from your remote.
- Disable branded shortcuts such as Netflix, Prime Video, Disney+, Rakuten TV, or Alexa.
- Open an installed app or play a video, audio file, or image from an HTTP or HTTPS URL.
- Show the current app or input, resolution, refresh rate, and dynamic range when available.
- Turn the color buttons into playback controls with **Basic → Copy a button by name**.
  Map Red to Previous, Green to Play, Yellow to Pause, and Blue to Next.
  Use Play/Pause to free up a button. Each app decides which playback buttons it supports.
- Adjust OLED light, energy saving, eye comfort, Dynamic Tone Mapping, and screen power.
- Send IR, HDMI-CEC, TCP, and webhook commands, toggle PicCap, or toggle Bluetooth.
- Turn the Magic Remote pointer on or off across the TV in **Settings**.
- Listen to infrared remote input alongside Bluetooth so mapped buttons keep working when Bluetooth
  is off.
- Restore individual buttons or remove Magic Mapper cleanly from the TV.

</details>

<details>
<summary>View full TV screenshots</summary>

![Remote buttons and their assigned actions](assets/screenshots/remote-buttons.png)

![Map Button prompt waiting for a remote press](assets/screenshots/map-button.png)

![Action picker beside the list of mapped buttons](assets/screenshots/action-catalog.png)

</details>

### Assign gestures and app rules

Choose a button to set its single press, or open **Long press** or **Double press**.
A hold runs on release after more than one second. For a double press, press the same key
on the same input again less than 300 ms after the first release. Only an applicable double
press delays a single tap. Without a single-press mapping, a tap replays the original key.
In IR observation mode the TV already receives the key.

Open **App rules** for the gesture and choose an installed app. If no rule matches, the button
keeps its usual behavior. Adding a rule to an existing action keeps that action under
**Default action** for other apps. Editing a rule keeps the other rules and
gestures. For example, this mapping shows display information on a tap, disables a hold,
and turns off the screen on a double press in Luma.

```json
{
  "red": {
    "short": {"function": "show_display_info"},
    "long": "disabled",
    "double": {"function": "screen_off", "appId": "com.ecklf.luma"}
  }
}
```

Existing bindings still work. Each gesture accepts a single action, an action list or
`"disabled"`. In a list, place an `"appId":"!"` fallback after the specific app rules.
It runs when the foreground app is known and no earlier app rule matched.

### Identify a regional remote button

Press the actual key during discovery. The screen shows its numeric code and whether it came from
Bluetooth or IR. A suggested brand can differ from the label on your remote. The mapper uses the
code for both transports. For example, an unnamed key with code 1040 is saved as `code_1040`.
Known keys keep their existing names. Power and pointer events are excluded from discovery.

### Trigger a Home Assistant automation

1. Create a Home Assistant automation with a webhook trigger. Keep it local and allow POST.
2. Add the action you want, such as pressing a button entity with `button.press`.
3. Choose **Devices & automation → Home Assistant**. The preset selects POST. Append your
   webhook ID to `http://homeassistant.local:8123/api/webhook/` and adjust the server address.
4. Choose **Test action → Run test** and check the automation trace. This sends a real request
   from the TV without saving. Choose **Save action** to keep the mapping.

The TV must be able to reach the server. Keep the webhook ID private. Anyone who can reach the
webhook and knows its URL can trigger the automation. No Home Assistant access token is needed.

### Back up and restore mappings

In **Settings**, open **Backup and restore** under **Mapper**. Export overwrites
`/var/lib/webosbrew/magic-mapper/mappings.json`. Copy the file to private storage over SSH
before uninstalling. It can contain webhook URLs and headers. To restore, transfer a trusted
backup to the same path with owner-only permissions and choose **Import mappings**.
Import replaces all button mappings, keeps pointer and IR settings, and leaves a paused
mapper stopped.

### Call a Luna service

Under **Devices & automation → Call a Luna service**, choose a method and edit its JSON payload.
The mapper runs as root, so it accepts only the following methods and fields. It cannot run arbitrary
shell commands from a mapping.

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

For example, this controller configuration assigns volume 20 to Red and plays a video on Green.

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

Media types are `VIDEO` (default), `AUDIO`, and `IMAGE`. Player selection follows upstream's
estimate for webOS 5 and 6. **Picture & screen → Show display info** uses `show_display_info`
with no inputs.

## Requirements

- A rooted LG webOS TV.
- Homebrew Channel running as root.
- The native ARM package uses the webOS Wayland and GLES2 libraries. Webhooks also require
  `/usr/bin/curl`. The app bundles SDL-webOS and runs without Python.
- Older `_all.ipk` releases need Python 3.7 or newer at `/usr/bin/python3` or `/opt/bin/python3`
  through Entware.

On an LG C3 running webOS 25 (internal 10.3.1), an isolated native build displayed the editor,
listed installed apps, discovered simulated presses on both Bluetooth and IR input devices, and
opened Luma four times from the red button, including three rapid relaunches. These checks used a
separate app ID and temporary state. A separate in-place upgrade from 1.1.3 preserved all seven saved
mappings and the mapper settings. Cold boot remains untested.

On webOS 10, the TV can ignore launch requests during Luma startup. For a plain Luma launch, the
mapper waits until the current Luma process is 3.2 seconds old and drops the request if another app
takes focus during that wait. Launches with parameters skip this check.

The earlier Python build was also tested on the C3.
[SiriosDev reported](https://github.com/afonsojramos/magic-mapper-webos/issues/8) that the earlier
build also worked on a 55NANO776PA running webOS 6.5.3 after several reboots.

### webOS 4

Version 2 uses Rust and SDL-webOS. It runs without Chromium or Python. The 2.2.0 package passed
static compatibility checks for webOS 4.4.2 and 4.10.0. We have not tested installation, launch,
or remote input on webOS 4 hardware.

## Rooting the TV

Magic Mapper cannot run through LG Developer Mode alone: intercepting remote input and starting the
mapper at boot require root access.

Rooting support depends on the exact TV model and firmware, not only the marketed webOS version.
Before trying an exploit:

1. Check your model and firmware with [CanI.RootMy.TV](https://cani.rootmy.tv/).
2. Read the maintained [webOS Homebrew rooting guide](https://www.webosbrew.org/rooting/), including
   its risks and method-specific compatibility notes.
3. Follow the method recommended for that exact combination, then enable SSH from Homebrew Channel.

Useful methods and references:

- [SlopBro](https://github.com/throwaway96/slopbro) is a newer proof-of-concept for the `jsserver`
  vulnerability. Its author reports successful use on webOS 6 and webOS 7–10 (22–25), but describes
  it as lightly tested. From a computer on the same network, its basic flow is:

  ```sh
  git clone https://github.com/throwaway96/slopbro.git
  cd slopbro
  python3 slopbro.py <TV_IP>
  ```

  Accept the pairing prompt on the TV and follow the status shown on screen. Use the repository's
  current instructions and troubleshooting notes rather than copying commands from third-party
  guides.

- [faultmanager](https://github.com/throwaway96/faultmanager-autoroot) and
  [DejaVuln](https://www.webosbrew.org/guides/rooting/dejavuln/) cover other firmware generations.
  The compatibility checker should decide which one you use.
- [RootMy.TV](https://github.com/RootMyTV/RootMyTV.github.io) documents the older browser-based
  method and its technical background. It was patched on newer firmware and is mainly relevant to
  older TVs.
- The [webOS Homebrew SDK guide](https://www.webosbrew.org/pages/sdk-configuration.html) explains
  how to configure SSH and the webOS CLI after rooting.

Software exploits generally fail without harming the TV, but careless changes made with root can
brick it. Do not expose SSH or Telnet to the internet, re-check compatibility before installing
firmware updates, and do not install LG's Developer Mode app on an already rooted TV.

## Manual installation

Magic Mapper can be installed without the webOS Homebrew repository. The TV still needs
root access and Homebrew Channel running as root.

Download the IPK from the
[GitHub releases page](https://github.com/afonsojramos/magic-mapper-webos/releases/latest).

### webOS Dev Manager (documented, not yet tested)

webOS Dev Manager officially supports rooted TVs and installing local IPKs, but this project has not
yet tested the following path with Magic Mapper:

1. Enable SSH in Homebrew Channel and add the rooted TV to
   [webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop).
2. Choose **Install app**, select the downloaded IPK, and wait for installation to finish.
3. Launch Magic Mapper from the TV's app list.

Dev Manager works on Windows, macOS, and Linux and does not require the LG SDK.

### Command line

The earlier LG C3 tests used the command line. Local native builds end in `_arm.ipk`. Earlier
releases end in `_all.ipk`.

Configure the TV as a rooted device by following the
[webOS Homebrew SDK guide](https://www.webosbrew.org/pages/sdk-configuration.html). Once
`ares-install` can reach the device, download the latest IPK with the GitHub CLI:

```sh
gh release download --repo afonsojramos/magic-mapper-webos --pattern '*.ipk'
```

Replace `<package.ipk>` with the downloaded filename or the local build in `dist/`.

```sh
ares-install --device webos <package.ipk>
```

Installing an update uses the same command and preserves mappings stored under
`/var/lib/webosbrew/magic-mapper`.

## How it works

The native app opens an SDL-webOS window and draws its controls with the GLES2 renderer. It asks
Homebrew Channel to run `runtime/mapperctl` as root. The controller starts a separate mapper
process, so closing the editor leaves the mappings active.

The mapper listens to Bluetooth and optionally IR. It forwards unmapped events to the TV, preserving
press, repeat, release and synchronization events. On internal webOS 10 and later it selects the
output device that preserves Back behavior. It checks the current app on conditional key presses.
In **Settings**, choose **View recent log** under **Mapper** to see sampled key codes, input
sources and action results.

### Troubleshoot an action

If you updated while the mapper was running, choose **Stop mapper** and then **Start mapper** in Settings to load the new version.

On the TV, open a root shell and go to the controller directory.

```sh
cd /media/developer/apps/usr/palm/applications/com.github.afonsojramos.magicmapper/runtime
```

- Run `./mapperctl debug apps` to check the app picker once. It returns an app count or an error. It omits app names.
- Run `./mapperctl debug actions` with the mapper running. Press the mapped button within 60 seconds, then check **View recent log**. Run `./mapperctl debug off` to stop early.

Detailed action logging ends after 60 seconds or when the mapper restarts. Entries stay in the local log until it rotates. A failed Luna call can include the method, numeric error code, webOS version, command flags, exit status, and output sizes. The mapper omits request payloads and response text. Share only the relevant failure lines.

### Check for other mappers

Magic Mapper checks for other mappers when it opens. If it finds a conflict, choose
**Review startup** before setup or open **Settings → Startup and conflicts**.
Checking leaves files and running services unchanged.

- To pause Python Magic Mapper or LG Input Hook, choose **Disable at startup**.
  Check the filename, choose **Confirm**, then fully restart the TV. Standby keeps
  the current session alive. Choose **Check again** to refresh the results.
- To stop Magic Mapper and remove its boot hook, choose **Disable Magic Mapper at startup**.
  This works even if the mapper failed to start. Your mappings stay saved.
  Choose **Set up mapper** to enable it again.
- To switch back to a paused mapper, disable Magic Mapper at startup first. Stop
  Luma's mapper in **Remote → Settings** if enabled. Choose **Restore at startup**,
  confirm the filename and fully restart the TV.

Only recognized `start_magic_mapper` and `inputhook` scripts can be moved to
`/var/lib/webosbrew/magic-mapper/paused-startup`. The app leaves unfamiliar scripts
alone and refuses to overwrite a replacement. Restore any script you want to use
again before uninstalling. A session marker can outlast the app that created it.

### Using the mapper from a launcher

In [Luma](https://github.com/ecklf/lg-luma) builds with the built-in mapper, open
**Settings → Remote** on the TV or a paired device. Install Luma before removing
the standalone app so Luma can keep your mappings. Choose **Set up mapper**.
Once it runs, choose **Open Luma with** to assign a shortcut or **Map Button** to map a key.
When the capture dialog appears, press the button you want to change.
To switch back, stop the built-in mapper under **Remote → Settings** first.

Earlier Luma builds list **Open Luma with** under **System**.

`mapperctl luma-shortcut status` reports the assigned button. Pass `home`, a color button or
a supported app button to move the shortcut, or `off` to remove it. The controller returns
`"button":"conflict"` if another mapping owns the button. If Luma already runs its own
shortcut, turn it off before setting up Magic Mapper, then choose the button again.

## Rust libraries

**[magic-mapper-core](https://crates.io/crates/magic-mapper-core)** [![magic-mapper-core on crates.io](https://img.shields.io/crates/v/magic-mapper-core?color=e4ff43&labelColor=252b29)](https://crates.io/crates/magic-mapper-core)

Validate mappings and resolve gestures and app rules without a TV.
[Example](crates/magic-mapper-core) · [API reference](https://docs.rs/magic-mapper-core/)

**[magic-mapper-webos](https://crates.io/crates/magic-mapper-webos)** [![magic-mapper-webos on crates.io](https://img.shields.io/crates/v/magic-mapper-webos?color=e4ff43&labelColor=252b29)](https://crates.io/crates/magic-mapper-webos)

Read remote input and run actions through webOS services. This crate re-exports the core engine.
[Example](crates/magic-mapper-webos) · [API reference](https://docs.rs/magic-mapper-webos/)

**[magic-mapper-runtime](https://crates.io/crates/magic-mapper-runtime)** [![magic-mapper-runtime on crates.io](https://img.shields.io/crates/v/magic-mapper-runtime?color=e4ff43&labelColor=252b29)](https://crates.io/crates/magic-mapper-runtime)

Host the mapper in a launcher or manage the standalone service from a privileged helper.
[Example](crates/magic-mapper-runtime) · [API reference](https://docs.rs/magic-mapper-runtime/)

### Embed the mapper

Add the runtime to your launcher’s privileged helper.

```sh
cargo add magic-mapper-runtime@1
```

Use [`Runtime::embedded_with_hook`](crates/magic-mapper-runtime/README.md#host-the-daemon-in-a-launcher)
to host the daemon without installing the standalone app. If the TV already runs Magic Mapper,
[`Runtime::installed`](crates/magic-mapper-runtime/README.md#connect-to-the-standalone-app) shares its
controller, files and locks. Only one process can own the remote exclusively.

### Use your own input loop

If your launcher already manages input, add the webOS adapter.

```toml
[dependencies]
magic-mapper-webos = "1"
```

Open `input::Devices` once for the selected sources. Feed key events to `core::Engine::key` and call
`Devices::forward` for `Effect::Pass`. Drain `Engine::take_due` during input and idle periods for delayed
taps. Run the actions in `Effect::Launch` in order on a worker. See
the [standalone daemon](crates/magic-mapper-runtime/src/daemon.rs) for discovery, disconnect handling
and shutdown.

## Development

Install Rust through rustup, SDL2 development files, pkg-config, curl and tar. The cleanup
tests also use `flock` (on macOS, run `brew install flock`). The repository
pins Rust 1.93.0 with Clippy and rustfmt. Use [mbx](https://mr-boxington.jdx.dev/) 2.x for
cached builds. If you use mise, `mise install` installs the pinned mbx version.

```sh
rustup target add armv7-unknown-linux-gnueabi
mbx xtask sdk
mbx xtask check
mbx xtask test-native
mbx xtask package
```

The SDK installs under `build/toolchain`. Set `WEBOS_NDK` to reuse a relocated SDK. The
`package` task cross-compiles the editor and controller, verifies the SDL-webOS library, and
checks the IPK contents and permissions. It writes the IPK, manifest and Homebrew Channel
index to `dist/`. Use `mbx xtask build-tv` to build just the TV binaries.

For optional deployment, install the webOS CLI separately and choose a configured device from
`ares-setup-device --list`. Running `mbx xtask deploy DEVICE` builds and installs the package
using `ares-install` from your PATH.

### Desktop preview and controller

```sh
mbx build --locked --workspace
state=$(mktemp -d)
target/debug/magic-mapper --preview "$state"
target/debug/mapperctl --preview "$state" status
target/debug/mapperctl --preview "$state" remove
```

The preview uses a local configuration directory and simulated apps. It logs requested actions
without sending them to the TV. `mbx xtask test-native` supplies synthetic button events and saves SDL
captures in `build/preview/`. Use `xvfb-run -a mbx xtask test-native` on headless Linux.

Run `mapperctl --help` for the controller commands. Each returns JSON. `configure` takes the full
button map as base64-encoded JSON. `configure-settings` takes a base64-encoded settings patch. For
example, this mapping opens Luma with the red button.

```json
{ "red": { "function": "launch_app", "inputs": { "app_id": "com.ecklf.luma" } } }
```

### Compatibility tests

`mbx xtask check` compares the Rust implementation with results recorded from the Python mapper. The
fixtures in `crates/magic-mapper-core/tests/python-rules.json` cover button codes, validation, app
conditions and discovery. The two `python-webos*.json` fixtures in `crates/magic-mapper-webos/tests`
record service calls for the 19 shared actions on simulated webOS 4 and 10 devices. Separate tests
cover the native Luna action and its allowed payloads.

The reference uses the managed runtime at
[47b0f2a](https://github.com/afonsojramos/magic-mapper-webos/tree/47b0f2ae66b097b0074e6820dcdbc6a800ed5bd0/runtime)
and the [pinned upstream revision](native/upstream.json). Review any change to expected behavior
against those sources before updating the fixtures.

## Releasing

Releases are managed by [Release Please](https://github.com/googleapis/release-please). It reads the
conventional commits on `main`, keeps a release pull request open carrying the next version and a
generated `CHANGELOG.md`, and tags the release once that pull request is merged.

Release Please updates `version.txt`, the release manifest and `appinfo.json` in the same pull
request. Local builds read the version from `appinfo.json`. CI passes the release tag through
`RELEASE_TAG` to set the version in the IPK, package metadata and feed. CI uploads the IPK,
manifest, `repo.json`, and icon to the release. For the latest release, CI also copies the
verified index to the `feed` branch. That branch contains only `repo.json`.

### Publish a Rust library

Release Please opens a separate pull request for each library with releasable changes.
It updates the crate manifest, changelog, workspace lockfile and any workspace version
requirement. Merge dependency releases first and wait for each version to appear on
crates.io before merging a dependent release.

Merging a library release creates a tag such as `magic-mapper-runtime-v1.2.0`.
**Publish Rust crate** tests and packages the tagged source, then publishes through
crates.io Trusted Publishing. Library tags leave the latest TV release and Homebrew
feed unchanged.

To retry a failed publish, rerun the failed GitHub Actions jobs. For a manual check,
run **Actions → Publish Rust crate** on `main` with the crate and its exact version.
The workflow only publishes a manual run if you select **Publish to crates.io after
verification**. In that case it resolves the original release tag and stops if the
tag is missing. Check crates.io first to avoid uploading an existing version.

For the first release of a new crate, crates.io requires an API token with permission to publish
new crates. Use `cargo login` and publish from a clean checkout of `main`. Publish
the required `magic-mapper-core` version first, then `magic-mapper-webos` if it changed.
Publish `magic-mapper-runtime` last. Use `cargo publish --locked -p <crate>` for each first release.
In each crate's **Trusted Publishing** settings, register the GitHub repository
`afonsojramos/magic-mapper-webos` and workflow filename `publish-crate.yml` without an environment.
Revoke the bootstrap token once setup is complete.

## State and removal

Mappings and runtime state live under `/var/lib/webosbrew/magic-mapper`. The startup hook lives at
`/var/lib/webosbrew/init.d/z-magic-mapper`. Homebrew runs startup hooks one at a time in name order.
The hook starts the native controller after Luma's `64-luma-home` hook. Starting the controller
moves an earlier `50-magic-mapper` or `70-magic-mapper` hook to the current name.
If the TV registers its input devices late, the mapper waits in the background for up to
60 seconds. Choose **Check again** to refresh the status or **Stop mapper** in Settings
to cancel the wait. The package keeps
the previous controller entry points so older hooks can start the native mapper on upgrade.

In **Settings**, choose **Uninstall Magic Mapper** under **Maintenance**. Confirming stops the
mapper and asks webOS to remove the app. If webOS refuses, choose **Start mapper** to resume
using your mappings. Once webOS accepts, Magic Mapper removes its startup hook.

Luma and other [compatible launchers](crates/magic-mapper-runtime/README.md#host-the-daemon-in-a-launcher)
keep using the same mappings, even if you have turned off their mapper. Removing the last
compatible app deletes the mappings, settings, local export and log. To keep a copy,
[back up your mappings](#back-up-and-restore-mappings) first.

If you remove the app through webOS, cleanup runs on the next full restart. Setup installs
`zz-magic-mapper-cleanup` in the same startup directory. This check stays available when
you disable the mapper. It never starts the mapper or reads remote input. If another app
still uses the data or the check cannot verify that removal is safe, it tries again on
the next full restart. After cleanup it removes itself. Backups of paused startup scripts
and unrelated files stay in place.

## Credits

This independent Homebrew app implements the button and action rules of
[Andy Fraley’s Magic Mapper](https://github.com/andrewfraley/magic_mapper) 1.3.0.

## License

<a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-e4ff43?labelColor=252b29"></a>

Released under the [MIT License](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for
attribution and upstream versions.
