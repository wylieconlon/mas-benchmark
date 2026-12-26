# HexDek 96ab163b (Go 1.25 or newer, Python 3). ./mas gives the functions their folders; see README.md.
SETTINGS='default'

get() {
  clone https://github.com/hexdek-labs/HexDek.git 96ab163b613d837d0400d8256e813ee6dea06ba8
  (cd "$SRC" && GOPATH=$MAS_WORK/$ENGINE/go go mod download)
  gzip -dc "$MAS_WORK/no-tokens.jsonl.gz" | python3 -c 'import json, sys; json.dump([json.loads(l) for l in sys.stdin], sys.stdout)' > "$SRC/data/rules/oracle-cards.json"
}
build() {
  cd "$SRC"; git checkout -q -- .
  git apply "$HERE/loader/setup.patch"
  cp "$HERE/loader/scenario.go" "$HERE/loader/scenario_check.go" internal/tournament/
  mkdir -p cmd/hexdek-boards; cp "$HERE/loader/main.go" cmd/hexdek-boards/
  python3 "$HERE/recorder/patch.py" "$SRC"
  export GOPATH=$MAS_WORK/$ENGINE/go GOTOOLCHAIN=local GOPROXY=off CGO_ENABLED=0
  for c in hexdek-boards hexdek-record hexdek-freya; do go build -o "bin/$c" "./cmd/$c"; done
  python3 scripts/export_ast_dataset.py > /dev/null   # HexDek's own reader turns the printed texts into its card data
}
loader() { cd "$SRC"; bin/hexdek-boards "$@"; }
rules() { loader "$RULES" 1; }
plays() { loader "$PLAYS" 10; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2; shift 2; mkdir -p "$OUT/raw"
  [ -d "$OUT/decks" ] || { python3 "$HERE/recorder/decks.py" "$TABLES" "$OUT/decks"
    (cd "$SRC" && bin/hexdek-freya --all-decks "$OUT/decks" > /dev/null 2>&1); }   # HexDek's own plan for every deck
  one() { (cd "$SRC" && bin/hexdek-record "$TABLES" "$OUT/decks" "$out" "$LIMIT" "$1") > "$OUT/raw/$1.txt" 2>&1; }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then loader "$PLAYS" 1 "$1"; else loader "$RULES" 1 "$1"; fi; }
