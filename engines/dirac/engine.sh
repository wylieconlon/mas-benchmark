# dirac, inside gorge 55744c07 (Go 1.25 or newer). ./mas gives the functions their folders; see README.md.
. "$ROOT/engines/gorge/engine.sh"   # the same repository and card files, so `get` is gorge's
SETTINGS='look-ahead written-rules'

build() {
  local gorge=$ROOT/engines/gorge/recorder
  cd "$SRC"; git checkout -q -- .
  mkdir -p cmd/drscen cmd/drrec
  cp "$HERE/loader/main.go" "$HERE/loader/own.go" cmd/drscen/
  cp "$HERE/loader/door_dirac.go" dirac/our_door.go; cp "$HERE/loader/door_adapter.go" dirac/adapter/our_door.go
  # the recorder: gorge plays every move along, and its events are written down
  git apply "$gorge/hooks.patch" "$HERE/recorder/gorge-side.patch"
  cp "$gorge/record_facts.go" engine/rules/; cp "$gorge/facts_unblockable.go" engine/rules/combat/; cp "$gorge/facts.go" cmd/mtgsim/
  cp "$HERE"/recorder/*.go cmd/drrec/
  export GOFLAGS=-mod=mod GOTOOLCHAIN=local GOPROXY=off CGO_ENABLED=0
  go build -o bin/drscen ./cmd/drscen; go build -o bin/drrec ./cmd/drrec
}
loader() { cd "$SRC"; bin/drscen "$@"; }
player() { [ "$1" = look-ahead ] && echo search || echo hbot; }   # dirac's names for its players
# On the rules boards the switches that make dirac copy gorge's own limits are off (DRCFG, six of them); its player runs with its defaults.
rules() { export DRCFG=000000; loader "$RULES" rules; }
plays() { parts loader "$PLAYS" ai "$(player "$1")" 10; }
games() {   # games SETTING OUTDIR TABLE...
  [ "$1" = look-ahead ] || { echo "The recorder plays with the look-ahead player only."; return 1; }
  local setting=$1 out=$2; shift 2; mkdir -p "$OUT/raw"
  one() {
    (cd "$SRC"; GOMAXPROCS=1 GOGC=200 timeout $((LIMIT * 2 + 60)) bin/drrec "$TABLES" "$1" "$(player "$setting")" "$LIMIT" "$OUT/raw") > "$OUT/raw/$1.txt" 2>&1 || true
    python3 -I "$HERE/recorder/dconvert.py" "$setting" "$out" "$OUT/raw/$1.jsonl"
  }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then loader "$PLAYS" ai "$(player "$2")" 1 0 1 "$1"; else export DRCFG=000000; loader "$RULES" rules "$1"; fi; }
