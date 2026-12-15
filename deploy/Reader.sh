#!/bin/sh
# Name: Reader
# Author: Primitive AI
# DontUseFBInk
# PrimitiveUSBLease
# PrimitiveViewportHandoff: 2
# Wake: redraw

# Under the launcher SIGUSR1 asks the app to redraw: this script ignores it (a shell ends on it otherwise); the
# app sets its own handler.
[ "${PRIMITIVE_LAUNCHER:-0}" = 1 ] && trap '' USR1
home=${PRIMITIVE_READER_HOME:-/mnt/us/reader}
binary=$home/bin/reader-kindle
[ -x "$binary" ] || exit 1
[ -n "${KL_NATIVE_APP_RUN:-}" ] || exit 1

# The program must not run from the FAT storage (USB export unmounts it). The 64 MiB /var tmpfs cannot hold
# a copy beside the system's own files, so the copy lives on the ext3 /var/local and is replaced only when an
# installed program changes (size and modification time). The WOFF 2 worker is found beside the running binary.
cache=${PRIMITIVE_READER_CACHE:-/var/local/primitive-reader}
worker=$home/bin/reader-woff2-worker
stamp=$(stat -c '%s %Y' "$binary") || exit 1
[ -x "$worker" ] && stamp="$stamp $(stat -c '%s %Y' "$worker")"
if [ ! -x "$cache/reader-kindle" ] || [ "$(cat "$cache/stamp" 2>/dev/null)" != "$stamp" ]; then
    mkdir -p "$cache" &&
        rm -f "$cache/stamp" "$cache/reader-kindle" "$cache/reader-woff2-worker" "$cache"/*.new &&
        cp "$binary" "$cache/reader-kindle.new" &&
        chmod 755 "$cache/reader-kindle.new" &&
        { [ ! -x "$worker" ] || { cp "$worker" "$cache/reader-woff2-worker.new" &&
            chmod 755 "$cache/reader-woff2-worker.new"; }; } &&
        sync &&
        { [ ! -x "$worker" ] || mv "$cache/reader-woff2-worker.new" "$cache/reader-woff2-worker"; } &&
        mv "$cache/reader-kindle.new" "$cache/reader-kindle" &&
        echo "$stamp" > "$cache/stamp" || {
        rm -f "$cache"/*.new
        exit 1
    }
fi
cd / || exit 1
exec "$cache/reader-kindle" "$@"
