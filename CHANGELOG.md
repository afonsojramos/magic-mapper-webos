# Changelog

## [2.10.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.9.3...v2.10.0) (2026-12-28)


### Features

* add set_sound_output action ([#86](https://github.com/afonsojramos/magic-mapper-webos/issues/86)) ([b4ddcce](https://github.com/afonsojramos/magic-mapper-webos/commit/b4ddcce42859b28db6344504044a67c4fbd2a87a))
* **core:** add notification disable and enable to luna_call ([#85](https://github.com/afonsojramos/magic-mapper-webos/issues/85)) ([778a9bb](https://github.com/afonsojramos/magic-mapper-webos/commit/778a9bb5c6112e9d32e94e4d6dcf1c94d1a74686))

## [2.9.3](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.9.2...v2.9.3) (2026-12-27)


### Bug Fixes

* **webos:** describe the Luna call behind the final error in debug output ([#81](https://github.com/afonsojramos/magic-mapper-webos/issues/81)) ([91e03bd](https://github.com/afonsojramos/magic-mapper-webos/commit/91e03bd88ac568d31dad6d51be6113f513c61151))

## [2.9.2](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.9.1...v2.9.2) (2026-12-26)


### Bug Fixes

* **webos:** route Bluetooth audio through LG Sound Out on connect ([#75](https://github.com/afonsojramos/magic-mapper-webos/issues/75)) ([5ca4717](https://github.com/afonsojramos/magic-mapper-webos/commit/5ca4717d7a438dd0560a602c8298f4c8ba010ae5))

## [2.9.1](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.9.0...v2.9.1) (2026-12-26)


### Bug Fixes

* **runtime:** release descriptors inherited from the mapper's launcher ([#74](https://github.com/afonsojramos/magic-mapper-webos/issues/74)) ([45e892b](https://github.com/afonsojramos/magic-mapper-webos/commit/45e892ba576d811a26606a3a935f96e8260eb0a3))

## [2.9.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.8.1...v2.9.0) (2026-12-26)


### Features

* add toggle_bluetooth_audio action for paired A2DP devices ([#66](https://github.com/afonsojramos/magic-mapper-webos/issues/66)) ([432be59](https://github.com/afonsojramos/magic-mapper-webos/commit/432be59fd3befde83364430284689b185e9b9fbc))

## [2.8.1](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.8.0...v2.8.1) (2026-12-26)


### Bug Fixes

* **webos:** skip energy modes the TV refuses when cycling ([#67](https://github.com/afonsojramos/magic-mapper-webos/issues/67)) ([75febdb](https://github.com/afonsojramos/magic-mapper-webos/commit/75febdb27d07da54237db1658c7cca7fd7ff37d5))

## [2.8.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.7.0...v2.8.0) (2026-12-21)


### Features

* **runtime:** map the first button during setup and enable both receivers ([#61](https://github.com/afonsojramos/magic-mapper-webos/issues/61)) ([8ff25e9](https://github.com/afonsojramos/magic-mapper-webos/commit/8ff25e9f96e2b39de1acb4c0c57ccbda295ad952))

## [2.7.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.6.5...v2.7.0) (2026-12-18)


### Features

* **runtime:** add Previous, Next, Play/Pause, Mute and Inputs to the button picker ([#57](https://github.com/afonsojramos/magic-mapper-webos/issues/57)) ([9d64941](https://github.com/afonsojramos/magic-mapper-webos/commit/9d649411465dea54f6aca39b9aab83dbc959c137))

## [2.6.5](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.6.4...v2.6.5) (2026-12-18)


### Bug Fixes

* **runtime:** clean up mappings after the last compatible app is removed ([#54](https://github.com/afonsojramos/magic-mapper-webos/issues/54)) ([968d662](https://github.com/afonsojramos/magic-mapper-webos/commit/968d6624b9759709ab76e42b4da814d9a1706a8a))

## [2.6.4](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.6.3...v2.6.4) (2026-12-18)


### Bug Fixes

* **webos:** keep Luna requests alive during uninstall on webOS 7–9 ([#51](https://github.com/afonsojramos/magic-mapper-webos/issues/51)) ([4bf996f](https://github.com/afonsojramos/magic-mapper-webos/commit/4bf996fd2cfa1f4c038190581acba7d5a12bf830))

## [2.6.3](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.6.2...v2.6.3) (2026-12-17)


### Bug Fixes

* **runtime:** make detailed Luna diagnostics opt-in ([#48](https://github.com/afonsojramos/magic-mapper-webos/issues/48)) ([7c3ebab](https://github.com/afonsojramos/magic-mapper-webos/commit/7c3ebab0cb43142fa2fc99e43956e83d5e785886))

## [2.6.2](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.6.1...v2.6.2) (2026-12-17)


### Bug Fixes

* **runtime:** report Luna failures for mapped actions and app selection ([#43](https://github.com/afonsojramos/magic-mapper-webos/issues/43)) ([b0a6d15](https://github.com/afonsojramos/magic-mapper-webos/commit/b0a6d154a05e093be2609cdbdaa4675c538e6078))
* **webos:** read multiline Luna replies and expose scoped diagnostics ([#44](https://github.com/afonsojramos/magic-mapper-webos/issues/44)) ([7c93fca](https://github.com/afonsojramos/magic-mapper-webos/commit/7c93fca617127cda88fc1497a682c0356fdd629e))

## [2.6.1](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.6.0...v2.6.1) (2026-12-17)


### Bug Fixes

* **runtime:** filter hidden services and input wrappers from app pickers ([b9aa3e6](https://github.com/afonsojramos/magic-mapper-webos/commit/b9aa3e672b867fb07d73e7f917a7498197617959))

## [2.6.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.5.0...v2.6.0) (2026-12-17)


### Features

* **runtime:** inspect startup backups under the controller lock ([bc87ceb](https://github.com/afonsojramos/magic-mapper-webos/commit/bc87ceb9dc0e7dcc175ba1824f192dfe92898cc1))

## [2.5.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.4.0...v2.5.0) (2026-12-17)


### Features

* **runtime:** support confirmed startup recovery for remote mappers ([e5a1276](https://github.com/afonsojramos/magic-mapper-webos/commit/e5a127697f58b2770754b040be9d3676f87e5c04))
* **ui:** prioritize startup recovery and simplify button capture ([13f2458](https://github.com/afonsojramos/magic-mapper-webos/commit/13f24582d9771d131e38569a31590e5cefb1f0a8))

## [2.4.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.3.0...v2.4.0) (2026-12-17)


### Features

* **runtime:** share read-only mapper diagnostics in 1.1.0 ([d499c98](https://github.com/afonsojramos/magic-mapper-webos/commit/d499c98ba6c0e31d58ad1df9bd76ca0c2353f78c))
* **ui:** group remote settings and preserve focus across menus ([879a6fd](https://github.com/afonsojramos/magic-mapper-webos/commit/879a6fd27d3aeead552c47b5607531820e8fa55e))
* **ui:** show other mapper startup and session details ([aad279e](https://github.com/afonsojramos/magic-mapper-webos/commit/aad279eaa0d8b71fd85e5f8adee9fb21d3b097b3))


### Bug Fixes

* **release:** refresh pending PRs and retry from tagged commits ([0c34914](https://github.com/afonsojramos/magic-mapper-webos/commit/0c34914b9986dcb4d2451bf521aeb6ef4ef4faa0))
* **release:** update appinfo.json in release pull requests ([09d8176](https://github.com/afonsojramos/magic-mapper-webos/commit/09d81763d842bf74db7972354ff55754c041075d))
* **runtime:** preserve startup retries and refresh after refused removal ([b688f3e](https://github.com/afonsojramos/magic-mapper-webos/commit/b688f3e738ca2277a55c981f916e691f0adad071))
* **runtime:** report unknown startup scripts and clear stale diagnostics ([526afeb](https://github.com/afonsojramos/magic-mapper-webos/commit/526afeb46237c13f6cd546096633b3b7f9bf7ec7))
* **runtime:** wait for remote input at boot and confirm removal before cleanup ([4b3140c](https://github.com/afonsojramos/magic-mapper-webos/commit/4b3140ceb1eb2f903da4acd3c24a214a861cb30b))

## [2.3.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.2.0...v2.3.0) (2026-12-17)

Open a mapped button to see its single, long and double press actions together. Press Right to
open a menu and Left to go back. When copying another button, press OK to start listening for
the target. In **Settings**, toggle the Magic Remote pointer directly and see backup results
on the export or import button.

### Features

* **runtime:** embed the mapper daemon and editor in native launchers ([0b42751](https://github.com/afonsojramos/magic-mapper-webos/commit/0b427511fd695486fd7b1b2d267107e0e711906e))
* **ui:** group button gestures and simplify remote navigation ([329711d](https://github.com/afonsojramos/magic-mapper-webos/commit/329711d6eb8d668d5d294d30d19ee1e4fe9dbbaa))

### Bug Fixes

* **runtime:** support Home shortcuts and show saved app defaults ([bcd787e](https://github.com/afonsojramos/magic-mapper-webos/commit/bcd787e8e34524fbfa1d38490d60b548f8520f73))
* serve a direct Homebrew index for older webOS clients ([69a0e7e](https://github.com/afonsojramos/magic-mapper-webos/commit/69a0e7e885feb9a23d7783258457a50b44ba6f35))

## [2.2.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.1.0...v2.2.0) (2026-12-16)

Assign separate actions to single, long and double presses. Use **App rules** to change what a
button does in a particular app. Try an action before saving, or use the Home Assistant preset
to send a webhook. **Settings → Backup and restore** saves your mappings on the TV.

### Features

* **core:** resolve per-app press gestures and validate more Luna controls ([8c7d16a](https://github.com/afonsojramos/magic-mapper-webos/commit/8c7d16a2121edd33a66e1abb377a5e3f1fef9cc5))
* **runtime:** dispatch gestures and share mapper controls with launchers ([5cf4b65](https://github.com/afonsojramos/magic-mapper-webos/commit/5cf4b65859acaf70116240edea6f00d299dea1f7))
* **ui:** edit gestures and app rules, test actions and restore backups ([bd5943f](https://github.com/afonsojramos/magic-mapper-webos/commit/bd5943f531268a683e8430546f25147f1ddad557))

### Bug Fixes

* **packaging:** give webOS archives reproducible source timestamps ([da132dc](https://github.com/afonsojramos/magic-mapper-webos/commit/da132dce480f818cd9d09034f63910118d72b5fd))

## [2.1.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v2.0.0...v2.1.0) (2026-12-16)

Press a remote button to see its key code and whether it uses Bluetooth or IR. You can now map
unnamed keys, play media from a URL, and show the current display mode. Under **Devices & automation**,
use **Call a Luna service** to control the screen, volume, mute, or notifications.

### Features

* add media playback, display info and validated Luna calls ([9fa71a4](https://github.com/afonsojramos/magic-mapper-webos/commit/9fa71a429293be6d48885616645f4c4d7b326949))
* identify and map regional remote keys by code ([0c61f91](https://github.com/afonsojramos/magic-mapper-webos/commit/0c61f91c663c9d5259566de0ccd695abc7b10c6a))

## [2.0.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v1.2.1...v2.0.0) (2026-12-16)

Magic Mapper now runs natively on rooted LG TVs. Install the ARM package over your existing
installation to keep your mappings and settings. The editor and background mapper no longer
require Python. Homebrew Channel still needs root access.

### Features

* add the native SDL2 remote button editor ([7d88e34](https://github.com/afonsojramos/magic-mapper-webos/commit/7d88e348c92cd54cb246fb891001a92fdc79855e))
* run the mapper as a native daemon with a Rust controller ([b8a2ff7](https://github.com/afonsojramos/magic-mapper-webos/commit/b8a2ff7f913d3e0b2ae3c0f3c44880d4bd4733fb))
* share the Rust mapping engine and webOS input handling ([cfb4ab8](https://github.com/afonsojramos/magic-mapper-webos/commit/cfb4ab828c5493188165c82fb99956a9fa446408))

## [1.2.1](https://github.com/afonsojramos/magic-mapper-webos/compare/v1.2.0...v1.2.1) (2026-12-08)


### Bug Fixes

* load the UI on older webOS and explain missing Python 3 ([#11](https://github.com/afonsojramos/magic-mapper-webos/issues/11)) ([37c9332](https://github.com/afonsojramos/magic-mapper-webos/commit/37c93327f5e39c0132aef1d595ac15496a5af7c2))

## [1.2.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v1.1.3...v1.2.0) (2026-11-23)


### Features

* support Entware Python 3, older webOS, IR input, and Bluetooth toggle ([#9](https://github.com/afonsojramos/magic-mapper-webos/issues/9)) ([7ea7f15](https://github.com/afonsojramos/magic-mapper-webos/commit/7ea7f15375b9e79fe58cc84bb5cd0f6f29bc75ce))

## [1.1.3](https://github.com/afonsojramos/magic-mapper-webos/compare/v1.1.2...v1.1.3) (2026-11-16)


### Bug Fixes

* **runtime:** run the startup hook after Luma's Home takeover ([#5](https://github.com/afonsojramos/magic-mapper-webos/issues/5)) ([37a8f24](https://github.com/afonsojramos/magic-mapper-webos/commit/37a8f248966efa185aaaae1c14c2f3e2b0fe60fa))

## [1.1.2](https://github.com/afonsojramos/magic-mapper-webos/compare/v1.1.1...v1.1.2) (2026-10-04)


### Bug Fixes

* **runtime:** adopt upstream 1.1.0 Back passthrough ([292a03f](https://github.com/afonsojramos/magic-mapper-webos/commit/292a03fd3a1b52dd745cdca8916fefeab659d809))

## [1.1.1](https://github.com/afonsojramos/magic-mapper-webos/compare/v1.1.0...v1.1.1) (2026-08-26)


### Bug Fixes

* read the remote input device unbuffered so no event is delayed ([a79b53f](https://github.com/afonsojramos/magic-mapper-webos/commit/a79b53fc1cc3e4ef01a0705c772eac8229e53a3f))

## [1.1.0](https://github.com/afonsojramos/magic-mapper-webos/compare/v1.0.0...v1.1.0) (2026-08-26)


### Features

* add splash screen ([a8c9645](https://github.com/afonsojramos/magic-mapper-webos/commit/a8c9645ce77e6bf0b71f86ce8b5bb26fcb21eebb))
* publish a Homebrew Channel repository index ([8d103f9](https://github.com/afonsojramos/magic-mapper-webos/commit/8d103f9aff21363c047210fb0d6f3d935dac5324))


### Bug Fixes

* recover passthrough writes when the input device node resets ([b8c020d](https://github.com/afonsojramos/magic-mapper-webos/commit/b8c020df663e211f7e05b1c8fe5c0de3adc57225))
