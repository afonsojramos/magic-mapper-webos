#!/bin/sh
set -eu

# The TV uses ARMv7 EABI with soft-float calling convention even on VFP CPUs.
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
: "${WEBOS_NDK:=$ROOT/build/toolchain/arm-webos-linux-gnueabi_sdk-buildroot}"
CC="$WEBOS_NDK/bin/arm-webos-linux-gnueabi-gcc"
[ -x "$CC" ] || { echo "Set WEBOS_NDK to the relocated webOS native SDK." >&2; exit 1; }
SYSROOT=$("$CC" -print-sysroot)
if [ ! -f "$SYSROOT/usr/include/stdint.h" ]; then
  SYSROOT="$WEBOS_NDK/arm-webos-linux-gnueabi/sysroot"
fi
[ -f "$SYSROOT/usr/include/stdint.h" ] || { echo "Missing webOS sysroot." >&2; exit 1; }
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_LINKER="$CC"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_RUSTFLAGS="-C target-cpu=cortex-a9 -C target-feature=-neon,-soft-float -C link-arg=--sysroot=$SYSROOT -C link-arg=-Wl,-rpath,\$ORIGIN/lib"
export CC_armv7_unknown_linux_gnueabi="$CC"
export AR_armv7_unknown_linux_gnueabi="$WEBOS_NDK/bin/arm-webos-linux-gnueabi-ar"
export CFLAGS_armv7_unknown_linux_gnueabi="--sysroot=$SYSROOT"
export PKG_CONFIG_ALLOW_CROSS=1
export PKG_CONFIG_PATH=
export PKG_CONFIG_SYSROOT_DIR=
export PKG_CONFIG_LIBDIR="$ROOT/build/sdl-webos/pkgconfig"
cd "$ROOT"
mbx build --target-dir target --locked --release --target armv7-unknown-linux-gnueabi -p magic-mapper-cli -p magic-mapper-ui
