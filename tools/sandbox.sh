#!/bin/bash
# tools/sandbox.sh COMMAND...: runs a command as the user "mas", without network and with a clean environment.
# The engines are other people's code. Building and running them this way keeps them away from your files and keys.
# Needs root and Linux. Makes the user the first time.
set -e
[ "$(id -u)" = 0 ] || { echo 'tools/sandbox.sh needs root (or leave MAS_SANDBOX unset)' >&2; exit 1; }
id mas > /dev/null 2>&1 || useradd -m mas
: "${MAS_WORK:?}"
mkdir -p "$MAS_WORK"
[ -z "$MAS_CHOWN" ] || chown -R mas:mas "$MAS_CHOWN"
exec unshare -n sh -c 'python3 -I "$0"; exec "$@"' "$(dirname "$0")/lo.py" setpriv --reuid=mas --regid=mas --clear-groups env -i HOME="$(eval echo ~mas)" PATH="$PATH" LANG=C.UTF-8 \
  ${RUSTUP_HOME:+RUSTUP_HOME="$RUSTUP_HOME"} ${JAVA_HOME:+JAVA_HOME="$JAVA_HOME"} MAS_WORK="$MAS_WORK" MAS_INSIDE=1 "$@"
