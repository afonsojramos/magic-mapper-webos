#!/bin/sh
# Magic Mapper shared data. Never start a mapper from this check.
state=/var/lib/webosbrew/magic-mapper
hooks=/var/lib/webosbrew/init.d
apps=@DEVELOPER@
present() { [ -e "$1" ] || [ -L "$1" ]; }

# A copied script or a desktop preview must never clean the TV's store.
[ "$0" = "$hooks/@CHECK@" ] && [ ! -L "$0" ] || exit 0
# Homebrew runs early. A missing developer mount is not evidence of removal.
present "$apps/@STANDALONE@" && exit 0
[ -f "$apps/org.webosbrew.hbchannel/appinfo.json" ] || exit 0
if ! present "$state"; then
    rm -f "$0"
    exit 0
fi
[ ! -L "$state" ] && [ -d "$state" ] || exit 0
cd "$state" || exit 0
exec 8< .
flock -n 8 || exit 0
[ . -ef "$state" ] || exit 0
if present daemon.lock; then
    [ ! -L daemon.lock ] && [ -f daemon.lock ] || exit 0
    exec 9< daemon.lock
    flock -n 9 || exit 0
fi
present "$hooks/@HOOK@" && exit 0
present "$hooks/@LUMA_HOOK@" && exit 0
[ -f @VOLUMES@ ] && [ ! -L @VOLUMES@ ] || exit 0
IFS= read -r required < @VOLUMES@ || exit 0
case "$required" in @MASK@) ;; *) exit 0 ;; esac
for root in @ROOTS@; do
    case "$required" in 1*) [ -d "$root" ] || exit 0 ;; esac
    required=${required#?}
    present "$root" || continue
    [ -d "$root" ] && [ -r "$root" ] && [ -x "$root" ] || exit 0
    present "$root/@STANDALONE@" && exit 0
    present "$root/@LUMA@" && exit 0
    for app in "$root"/*; do
        if [ -L "$app" ] && [ ! -d "$app" ]; then exit 0; fi
        [ -d "$app" ] || continue
        [ -x "$app" ] || exit 0
        present "$app/@MARKER@" && exit 0
    done
done
# Only these filenames belong to the mapper. rmdir preserves nonempty backups.
[ . -ef "$state" ] || exit 0
rm -f @FILES@ || exit 0
rm -f @VOLUMES@ || exit 0
rmdir paused-startup 2>/dev/null || :
rmdir "$state" 2>/dev/null || :
rm -f "$0"
