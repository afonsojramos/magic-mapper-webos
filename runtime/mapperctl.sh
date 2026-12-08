#!/bin/sh
# Resolve Python 3.7+ on webOS (stock /usr/bin/python3, Entware /opt/bin/python3, PATH, or
# webos-entware-installer's chroot helper on webOS 4-6) and invoke runtime/mapperctl.py.
set -u

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
CONTROLLER="$SCRIPT_DIR/mapperctl.py"
ENTWARE_ROOT="${MAGIC_MAPPER_ENTWARE_ROOT:-/var/lib/webos-entware/webos-entware-root}"
# Works on Python 2 as well, so an old interpreter reports its version instead of a syntax error.
VERSION_CHECK='import sys; sys.stdout.write("Python %d.%d" % sys.version_info[:2]); sys.exit(0 if sys.version_info >= (3, 7) else 1)'

# One "<what>: <why>" entry per rejected candidate, shown in the UI when nothing works. The
# Homebrew Channel runs this outside the SSH login environment, so a Python that works over SSH
# can still fail here, and the reason is the only way to tell why from the TV.
DIAGNOSTICS=""
# Entries are printable ASCII with JSON escapes, so they are safe inside the JSON string below.
note() {
  entry=$(printf '%s' "$1" | tr -cd ' -~' | sed 's/\\/\\\\/g; s/"/\\"/g')
  DIAGNOSTICS="${DIAGNOSTICS}${DIAGNOSTICS:+; }$entry"
}

# First output line, bounded so one noisy interpreter cannot crowd out the others.
summarize() {
  printf '%s' "$1" | head -n 1 | cut -c 1-160
}

# Entware ships its own libc, so webOS preload libraries must not leak into its programs.
is_entware() {
  case "$1" in /opt/*) return 0 ;; esac
  return 1
}

# probe LABEL CLEAN_ENV COMMAND...: runs COMMAND with the version check and records why it was
# rejected. CLEAN_ENV=1 drops the preload variables inside the command substitution only.
probe() {
  label=$1
  clean_env=$2
  shift 2
  output=$(
    if [ "$clean_env" = "1" ]; then unset LD_PRELOAD LD_LIBRARY_PATH; fi
    "$@" -c "$VERSION_CHECK" 2>&1
  )
  status=$?
  [ "$status" -eq 0 ] && return 0
  detail=$(summarize "$output")
  note "$label: exit $status${detail:+ ($detail)}"
  return 1
}

probe_python() {
  if [ ! -e "$1" ]; then
    note "$1: not found"
    return 1
  fi
  if [ ! -f "$1" ] || [ ! -x "$1" ]; then
    note "$1: not an executable file"
    return 1
  fi
  if is_entware "$1"; then
    probe "$1" 1 "$1"
  else
    probe "$1" 0 "$1"
  fi
}

CANDIDATES="${MAGIC_MAPPER_PYTHON_PATHS:-/usr/bin/python3:/opt/bin/python3}"
if [ "${IFS+set}" = "set" ]; then
  OLD_IFS=$IFS
  HAD_IFS=1
else
  HAD_IFS=0
fi
IFS=:
for candidate in $CANDIDATES; do
  # The list was split when the loop started, so the body runs with the caller's IFS.
  if [ "$HAD_IFS" = "1" ]; then IFS=$OLD_IFS; else unset IFS; fi
  [ -n "$candidate" ] || continue
  if probe_python "$candidate"; then
    if is_entware "$candidate"; then unset LD_PRELOAD LD_LIBRARY_PATH; fi
    exec "$candidate" "$CONTROLLER" "$@"
  fi
done
if [ "$HAD_IFS" = "1" ]; then IFS=$OLD_IFS; else unset IFS; fi

if [ "${MAGIC_MAPPER_SKIP_PATH:-0}" != "1" ]; then
  PATH_PYTHON=$(command -v python3 2>/dev/null || true)
  if [ -z "$PATH_PYTHON" ]; then
    note "python3 on PATH: not found"
  elif probe_python "$PATH_PYTHON"; then
    if is_entware "$PATH_PYTHON"; then unset LD_PRELOAD LD_LIBRARY_PATH; fi
    exec "$PATH_PYTHON" "$CONTROLLER" "$@"
  fi
fi

if [ ! -e "$ENTWARE_ROOT" ]; then
  note "$ENTWARE_ROOT: not found"
elif [ ! -f "$ENTWARE_ROOT" ] || [ ! -x "$ENTWARE_ROOT" ]; then
  note "$ENTWARE_ROOT: not an executable file"
else
  # The helper chroots into Entware's own root, where /opt exists on webOS 4-6.
  if probe "$ENTWARE_ROOT run /opt/bin/python3" 1 "$ENTWARE_ROOT" run /opt/bin/python3; then
    unset LD_PRELOAD LD_LIBRARY_PATH
    exec "$ENTWARE_ROOT" run /opt/bin/python3 "$CONTROLLER" "$@"
  fi
fi

printf '{"code":"missing_python3","error":"Python 3.7 or newer was not found on this TV (checked /usr/bin/python3 and /opt/bin/python3). Install Python 3 through Entware and try again. Details: %s (running as uid %s).","ok":false}\n' \
  "$DIAGNOSTICS" "$(id -u 2>/dev/null || echo unknown)"
exit 1
