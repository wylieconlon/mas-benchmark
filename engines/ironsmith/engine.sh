# ironsmith 272a931c (Rust 1.97 or newer). ./mas gives the functions their folders; see README.md.
SETTINGS='look-ahead written-rules'
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo
MINE=$MAS_WORK/$ENGINE/cards.json

get() {
  clone https://github.com/Chiplis/ironsmith.git 272a931ca1b67398516c80c4ec01fb7b309d0841
  (cd "$SRC" && cargo fetch --locked)
}
build() {
  cd "$SRC"; git checkout -q HEAD -- crates Cargo.toml Cargo.lock; rm -f crates/ironsmith-engine/src/facts.rs
  git apply "$HERE/recorder/engine.patch"; cp "$HERE/recorder/facts.rs" crates/ironsmith-engine/src/
  mkdir -p crates/ironsmith-scen/src; cp "$HERE/loader/Cargo.toml" crates/ironsmith-scen/
  cp "$HERE/loader/main.rs" "$HERE/recorder/player.rs" "$HERE/recorder/rec.rs" crates/ironsmith-scen/src/
  sed -i 's#^members = \[#&"crates/ironsmith-scen", #' Cargo.toml
  CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 cargo build --offline --release -p ironsmith-scen   # more at once needs over 15 GB
}
# For some cards Scryfall's entry is an online printing, and ironsmith leaves those out.
cards() {
  [ "$MINE" -nt "$CARDS" ] || python3 -I -c 'import re, sys; sys.stdout.write(re.sub(r"\"digital\": ?true", "\"digital\": false", sys.stdin.read()))' < "$CARDS" > "$MINE"
}
loader() { "$SRC/target/release/ironsmith-scen" "$MINE" "$@"; }
player() { [ "$1" = look-ahead ] && echo search || echo ai; }   # ironsmith's names for its settings
rules() { cards; loader "$RULES" rules; }
plays() { cards; parts loader "$PLAYS" "$(player "$1")" 10; }
games() {   # games SETTING OUTDIR TABLE...
  local setting=$1 out=$2; shift 2; mkdir -p "$OUT/raw-$setting"; cards
  one() {
    local at; at=$(python3 -c 'import json, sys; print([t["table"] for t in json.load(open(sys.argv[1]))["tables"]].index(sys.argv[2]))' "$TABLES" "$1")
    loader "$TABLES" record "$(player "$setting")" "$at" "$LIMIT" "$OUT/raw-$setting" > "$OUT/raw-$setting/$1.txt" 2>&1
    python3 -I "$HERE/recorder/iconvert.py" "$setting" "$out" "$OUT/raw-$setting/$1.jsonl"
  }
  each_table "$out" one "$@"
}
trace() { cards; if [ -n "$2" ]; then loader "$PLAYS" "$(player "$2")" 1 0 1 "$1"; else loader "$RULES" rules "$1"; fi; }
