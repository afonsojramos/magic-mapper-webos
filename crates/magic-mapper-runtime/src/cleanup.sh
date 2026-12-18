#!/bin/sh
# Magic Mapper shared data. Never start a mapper from this check.
export LC_ALL=C
state=/var/lib/webosbrew/magic-mapper
hooks=/var/lib/webosbrew/init.d
apps=@DEVELOPER@
present() { [ -e "$1" ] || [ -L "$1" ]; }

# A copied script or a desktop preview must never clean the TV's store.
[ "$0" = "$hooks/@CHECK@" ] && [ ! -L "$0" ] || exit 0
# Homebrew runs early. A missing developer mount is not evidence of removal.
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
# Remember a volume even when its launcher arrived after setup. Never
# mistake a temporarily unmounted volume for an uninstalled launcher.
[ -f @VOLUMES@ ] && [ ! -L @VOLUMES@ ] || exit 0
IFS= read -r required < @VOLUMES@ || exit 0
case "$required" in @MASK@) ;; *) exit 0 ;; esac
remaining=$required
seen=
for root in @ROOTS@; do
    if present "$root"; then
        seen=${seen}1
    else
        case "$remaining" in 1*) seen=${seen}1 ;; *) seen=${seen}0 ;; esac
    fi
    remaining=${remaining#?}
done
if [ "$seen" != "$required" ]; then
    tmp=$(mktemp .mm-roots.XXXXXX) || exit 0
    if ! printf '%s\n' "$seen" > "$tmp" || ! mv -f "$tmp" @VOLUMES@; then
        rm -f "$tmp"
        exit 0
    fi
fi
present "$apps/@STANDALONE@" && exit 0
if present daemon.lock; then
    [ ! -L daemon.lock ] && [ -f daemon.lock ] || exit 0
    exec 9< daemon.lock
    flock -n 9 || exit 0
    # Older launchers identify themselves only by their startup filename.
    if [ -s daemon.lock ]; then
        size=$(wc -c < daemon.lock) || exit 0
        [ "$size" -le 255 ] || exit 0
        owner=$(head -c 255 daemon.lock) || exit 0
        [ "${#owner}" -eq "$size" ] || exit 0
        case "$owner" in
            .*|*[!A-Za-z0-9._-]*|@HOOK@|@CHECK@|50-magic-mapper|70-magic-mapper|start_magic_mapper|inputhook) exit 0 ;;
        esac
        present "$hooks/$owner" && exit 0
    fi
fi
present "$hooks/@HOOK@" && exit 0
present "$hooks/@LUMA_HOOK@" && exit 0
required=$seen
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
