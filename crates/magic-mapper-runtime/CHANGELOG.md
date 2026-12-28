# Changelog

## [1.6.0](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.5.1...magic-mapper-runtime-v1.6.0) (2026-12-28)


### Features

* add set_sound_output action ([#86](https://github.com/afonsojramos/magic-mapper-webos/issues/86)) ([b4ddcce](https://github.com/afonsojramos/magic-mapper-webos/commit/b4ddcce42859b28db6344504044a67c4fbd2a87a))

## [1.5.1](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.5.0...magic-mapper-runtime-v1.5.1) (2026-12-26)


### Bug Fixes

* **runtime:** release descriptors inherited from the mapper's launcher ([#74](https://github.com/afonsojramos/magic-mapper-webos/issues/74)) ([45e892b](https://github.com/afonsojramos/magic-mapper-webos/commit/45e892ba576d811a26606a3a935f96e8260eb0a3))

## [1.5.0](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.4.0...magic-mapper-runtime-v1.5.0) (2026-12-21)


### Features

* **runtime:** map the first button during setup and enable both receivers ([#61](https://github.com/afonsojramos/magic-mapper-webos/issues/61)) ([8ff25e9](https://github.com/afonsojramos/magic-mapper-webos/commit/8ff25e9f96e2b39de1acb4c0c57ccbda295ad952))

## [1.4.0](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.3.4...magic-mapper-runtime-v1.4.0) (2026-12-18)


### Features

* **runtime:** add Previous, Next, Play/Pause, Mute and Inputs to the button picker ([#57](https://github.com/afonsojramos/magic-mapper-webos/issues/57)) ([9d64941](https://github.com/afonsojramos/magic-mapper-webos/commit/9d649411465dea54f6aca39b9aab83dbc959c137))

## [1.3.4](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.3.3...magic-mapper-runtime-v1.3.4) (2026-12-18)


### Bug Fixes

* **runtime:** clean up mappings after the last compatible app is removed ([#54](https://github.com/afonsojramos/magic-mapper-webos/issues/54)) ([968d662](https://github.com/afonsojramos/magic-mapper-webos/commit/968d6624b9759709ab76e42b4da814d9a1706a8a))

## [1.3.3](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.3.2...magic-mapper-runtime-v1.3.3) (2026-12-17)


### Bug Fixes

* **runtime:** make detailed Luna diagnostics opt-in ([#48](https://github.com/afonsojramos/magic-mapper-webos/issues/48)) ([7c3ebab](https://github.com/afonsojramos/magic-mapper-webos/commit/7c3ebab0cb43142fa2fc99e43956e83d5e785886))

## [1.3.2](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.3.1...magic-mapper-runtime-v1.3.2) (2026-12-17)


### Bug Fixes

* **runtime:** report Luna failures for mapped actions and app selection ([#43](https://github.com/afonsojramos/magic-mapper-webos/issues/43)) ([b0a6d15](https://github.com/afonsojramos/magic-mapper-webos/commit/b0a6d154a05e093be2609cdbdaa4675c538e6078))

## [1.3.1](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.3.0...magic-mapper-runtime-v1.3.1) (2026-12-17)


### Bug Fixes

* **runtime:** filter hidden services and input wrappers from app pickers ([b9aa3e6](https://github.com/afonsojramos/magic-mapper-webos/commit/b9aa3e672b867fb07d73e7f917a7498197617959))

## [1.3.0](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.2.0...magic-mapper-runtime-v1.3.0) (2026-12-17)


### Features

* **runtime:** inspect startup backups under the controller lock ([bc87ceb](https://github.com/afonsojramos/magic-mapper-webos/commit/bc87ceb9dc0e7dcc175ba1824f192dfe92898cc1))

## [1.2.0](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.1.1...magic-mapper-runtime-v1.2.0) (2026-12-17)


### Features

* **runtime:** support confirmed startup recovery for remote mappers ([e5a1276](https://github.com/afonsojramos/magic-mapper-webos/commit/e5a127697f58b2770754b040be9d3676f87e5c04))
* **ui:** prioritize startup recovery and simplify button capture ([13f2458](https://github.com/afonsojramos/magic-mapper-webos/commit/13f24582d9771d131e38569a31590e5cefb1f0a8))

## [1.1.1](https://github.com/afonsojramos/magic-mapper-webos/compare/magic-mapper-runtime-v1.1.0...magic-mapper-runtime-v1.1.1) (2026-12-17)


### Bug Fixes

* **runtime:** preserve startup retries and refresh after refused removal ([b688f3e](https://github.com/afonsojramos/magic-mapper-webos/commit/b688f3e738ca2277a55c981f916e691f0adad071))
* **runtime:** wait for remote input at boot and confirm removal before cleanup ([4b3140c](https://github.com/afonsojramos/magic-mapper-webos/commit/4b3140ceb1eb2f903da4acd3c24a214a861cb30b))
