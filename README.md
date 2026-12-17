# Magic Mapper for webOS

A TV-native interface for changing what the buttons on an LG Magic Remote do. Discover, disable, or
redirect a button without editing JSON over SSH.

![Magic Mapper remote buttons screen](assets/screenshots/remote-buttons.png)

This independent Homebrew app implements the button and action rules of
[Magic Mapper](https://github.com/andrewfraley/magic_mapper) 1.3.0. The app uses Rust and SDL-webOS.

## What it can do

- Discover a remote button while suppressing its normal action. Back cancels discovery.
- Select any of the 54 named buttons under **Settings → Choose a button by name**. To copy Back or a
  key missing from your remote, use **Everyday actions → Copy a button by name**.
- Disable branded shortcuts such as Netflix, Prime Video, Disney+, Rakuten TV, or Alexa.
- Open an installed app or play a video, audio file, or image from an HTTP or HTTPS URL.
- Show the current app or input, resolution, refresh rate, and dynamic range when available.
- Make one remote button behave like another.
- Adjust OLED light, energy saving, eye comfort, Dynamic Tone Mapping, and screen power.
- Send IR, HDMI-CEC, TCP, and webhook commands, toggle PicCap, or toggle Bluetooth.
- Disable the Magic Remote pointer globally through a guarded, reversible setting.
- Listen to infrared remote input alongside Bluetooth so mapped buttons keep working when Bluetooth
  is off.
- Restore individual buttons or remove Magic Mapper cleanly from the TV.

The supported actions are available through remote-friendly screens with strict input validation and
one-level-at-a-time Back navigation.

![Magic Mapper action catalogue](assets/screenshots/action-catalog.png)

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

Open **Settings → Backup and restore**. Export overwrites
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

## Installing from Homebrew Channel

On a rooted TV, run Homebrew Channel as root. Open **Add repository** and enter this address.

```
https://raw.githubusercontent.com/afonsojramos/magic-mapper-webos/feed/repo.json
```

Find Magic Mapper in the app list. Homebrew Channel checks this repository for updates.

If you added `mm.afonsojramos.me` or the GitHub Releases URL, replace it with the address above.
Older versions of Homebrew Channel can block the redirected download. The direct address serves
the index with cross-origin access enabled.

### webOS 4

Version 2 uses Rust and SDL-webOS. It runs without Chromium or Python. The 2.2.0 package passed
static compatibility checks for webOS 4.4.2 and 4.10.0. We have not tested installation, launch,
or remote input on webOS 4 hardware.

## Manual installation

Magic Mapper can be installed without the webOS Homebrew repository. This only replaces the app's
distribution path: the TV still needs root access and Homebrew Channel running as root.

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
Use **View recent log** for sampled key codes, input sources and action results. Run
`mapperctl diagnose` to check Python processes, LG Input Hook markers and Luma's startup hook.
A marker can outlive a process. This check leaves other mappers untouched.

### Using the mapper from a launcher

Luma builds with **Settings → System → Open Luma with** can use the installed mapper.
`mapperctl luma-shortcut status` reports the assigned button. Pass a color or supported
app button to move the shortcut, or `off` to remove it. The controller returns
`"button":"conflict"` if another mapping owns the button. If Luma already runs its own
shortcut, turn it off before setting up Magic Mapper, then choose the button again.

### Rust libraries

A privileged launcher helper can use [magic-mapper-runtime](crates/magic-mapper-runtime)
to manage the installed standalone mapper, discover buttons and edit mappings under the
same lock as `mapperctl`. This requires the standalone app and its controller.

Use [magic-mapper-core](https://docs.rs/magic-mapper-core) for the button table, configuration
validation, discovery, and mapping rules. [magic-mapper-webos](https://docs.rs/magic-mapper-webos)
re-exports the core and supplies the TV services and input devices. A native launcher can use both
through a single Cargo dependency.

```toml
[dependencies]
magic-mapper-webos = "0.1"
```

Open `input::Devices` once for the selected sources. Feed key events to `core::Engine::key` and call
`Devices::forward` for `Effect::Pass`. Drain `Engine::take_due` during input and idle periods for delayed
taps. Run the actions in `Effect::Launch` in order on a worker. See
the [standalone daemon](crates/magic-mapper-runtime/src/daemon.rs) for discovery, disconnect handling
and shutdown. Only one process can own a remote exclusively. When the standalone mapper is active,
bind a button to **Open an app** to start a launcher.

## Development

Install Rust through rustup, SDL2 development files, pkg-config, curl and tar. The repository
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

Release Please tracks the version in `version.txt` and its release manifest. CI passes the
tag to the packager through `RELEASE_TAG`. The packager writes the version into the IPK,
package metadata and feed without changing the source `appinfo.json`. CI uploads the IPK,
manifest, `repo.json`, and icon to the release. For the latest release, CI also copies the
verified index to the `feed` branch. That branch contains only `repo.json`.

### Publish a Rust library

The three libraries have their own versions in their crate manifests. App tags only release the TV
package. For a library release, update its version and lockfile, adjust the workspace dependency
on `magic-mapper-core` if needed, and merge the change to `main`.

Run **Actions → Publish Rust crate** on `main`. Choose the library and enter its exact version.
The default run checks the selection, tests, documentation, and package archives. Select **Publish
to crates.io after verification** to publish. If the adapter needs a new core version, publish
the core first. GitHub obtains a temporary token for the publish job. docs.rs builds the API
reference from the published archive.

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
moves an earlier `50-magic-mapper` or `70-magic-mapper` hook to the current name. The package keeps
the previous controller entry points so older hooks can start the native mapper on upgrade.

Uninstalling from the app stops the process, releases the exclusive input grab, removes the startup
hook and state, and asks webOS to remove the application.

## License

Released under the [MIT License](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for
attribution and upstream versions.
