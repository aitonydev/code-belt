use std::time::Duration;

pub(super) const WAIT: Duration = Duration::from_secs(10);

pub(super) const CLOSE_BOUND: Duration = Duration::from_secs(1);

pub(super) const REPLY_READ_STEP: Duration = Duration::from_secs(5);

pub(super) const POLL: Duration = Duration::from_millis(20);

pub(super) const PROVIDER: &str = r#"#!/bin/sh
set -eu
: > "$CODE_BELT_KEEPER_DIR/provider-starts/$$"
cr=$(printf '\r')
read_size() {
    IFS= read -r header
    size=${header#Content-Length: }
    size=${size%$cr}
    IFS= read -r blank
    test "$blank" = "$cr"
}
read_frame() {
    read_size
    frame=$(dd bs=1 count="$size" status=none)
}
read_frame
case "$frame" in *'"method":"initialize"'*) ;; *) exit 2 ;; esac
answer='{"jsonrpc":"2.0","id":1,"result":{"serverInfo":{"name":"tsrs","version":"7.1.0-beta"},"capabilities":{"referencesProvider":true,"definitionProvider":true}}}'
printf 'Content-Length: %s\r\n\r\n%s' "${#answer}" "$answer"
read_frame
case "$frame" in *'"method":"initialized"'*) ;; *) exit 2 ;; esac
if test "$DRAIN_PHASE" = didOpen; then
    read_size
    prefix=$(dd bs=1 count=160 status=none)
    case "$prefix" in *'textDocument/didOpen'*) ;; *) exit 2 ;; esac
    declared=$size
else
    read_frame
    case "$frame" in *'textDocument/didOpen'*) ;; *) exit 2 ;; esac
    read_frame
    case "$frame" in *'textDocument/references'*) ;; *) exit 2 ;; esac
    declared=0
fi
if test "$DRAIN_PHASE" = detached; then
    setsid sh -c '
        echo $$ > "$CODE_BELT_KEEPER_DIR/detached.pid"
        for attempt in $(seq 300); do
            test -d "$CODE_BELT_KEEPER_DIR" && test ! -e "$CODE_BELT_KEEPER_DIR/release" || exit 0
            sleep 0.1
        done
    ' &
fi
printf '%s %s\n' "$$" "$declared" > "$CODE_BELT_KEEPER_DIR/witness.new"
mv "$CODE_BELT_KEEPER_DIR/witness.new" "$CODE_BELT_KEEPER_DIR/witness"
if test "$DRAIN_PHASE" = pending_cleanup; then
    python3 -c 'import os
import pathlib
import time
root = pathlib.Path(os.environ["CODE_BELT_KEEPER_DIR"])
pid = os.fork()
if pid:
    os._exit(0)
os.setsid()
root.joinpath("helper-ready").write_text(str(os.getpid()))
while not root.joinpath("release").exists():
    time.sleep(0.01)
root.joinpath("helper-done").write_text("done")
'
fi
for attempt in $(seq 300); do
    test -d "$CODE_BELT_KEEPER_DIR" && test ! -e "$CODE_BELT_KEEPER_DIR/release" || exit 0
    sleep 0.1
done
"#;
