# Third-party notices

## Magic Mapper

- Project: https://github.com/andrewfraley/magic_mapper
- Author: Andy Fraley and contributors
- License: MIT
- Pinned source: `native/upstream.json`

The native button table and action behavior derive from Magic Mapper 1.3.0. The package includes the
upstream copyright and MIT license in `LICENSE`.

## Luma

The ARM compatibility code in `native/webos-compat.rs` comes from
[Luma](https://github.com/ecklf/lg-luma/tree/c0402a6b806ead869347c5a29ebefcfbd4b7797f). The MIT
license is in `native/LICENSE.luma`.

The native SDL event decoder, Luna client, SDK setup and SDL verification also adapt Luma code
from the revision above. The package includes the license in
`licenses/LICENSE.luma`.

The startup recovery flow, button capture dialog and menu labels adapt
[Florentin Eckl's work on Luma](https://github.com/ecklf/lg-luma/pull/469).

## SDL-webOS

The package includes SDL-webOS 2.30.12-webos.5 from
[webosbrew/SDL-webOS](https://github.com/webosbrew/SDL-webOS) under the zlib license
(`licenses/sdl2.txt`).

## Inter

The application embeds Inter from the Luma font build. Copyright 2016 The Inter Project Authors. The
SIL Open Font License is in `licenses/ofl.txt`.
