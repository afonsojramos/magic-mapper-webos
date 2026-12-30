#!/bin/sh
# Read only the key capability masks. No event device is opened or grabbed.
set -eu
case ${1-} in
    ''|*[!0-9]*) echo "Usage: sh check-replay-key.sh KEY_CODE" >&2; exit 2 ;;
esac

for device in /sys/class/input/event*/device; do
    name=$(cat "$device/name" 2>/dev/null) || continue
    case "$name" in
        'LGE RCU'|'LGE M-RCU - Builtin [1]'|'LGE M-RCU - Builtin [2]') ;;
        *) continue ;;
    esac
    printf '%s: key %s: ' "$name" "$1"
    awk -v key="$1" '
        # sysfs prints the least significant word last. Inspect a single
        # hex digit so even 64-bit masks work with BusyBox awk.
        function supports(width, word, digit, value) {
            word = NF - int(key / width)
            if (word < 1) return "no"
            digit = length($word) - int((key % width) / 4)
            if (digit < 1) return "no"
            value = index("0123456789abcdef", tolower(substr($word, digit, 1))) - 1
            return int(value / (2 ^ (key % 4))) % 2 ? "yes" : "no"
        }
        {
            # A 32-bit reader can get 32-bit words even on a 64-bit kernel.
            for (i = 1; i <= NF; i++) if (length($i) > 8) wide = 1
            a = supports(32)
            b = supports(64)
            if (wide || a == b) print b
            else print "32-bit words: " a ", 64-bit words: " b
        }
    ' "$device/capabilities/key" || echo "unavailable"
done
