# mtg-ecosystem 95f77a6c (rustup installs the Rust it asks for; Node 22.18 or newer). ./mas gives the functions their folders; see README.md.
SETTINGS='default'
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo MTG_INPUT_STORE=$MAS_WORK/$ENGINE/inputs
KIT=$MAS_WORK/$ENGINE/kitcards.tsv XCARDS=$MAS_WORK/$ENGINE/xcards.txt BULK=$MAS_WORK/$ENGINE/bulk CATALOG=$MAS_WORK/$ENGINE/catalog.json
rust() { sed -n 's/^channel = "\(.*\)"/\1/p' "$SRC/rust-toolchain.toml"; }

# Its reader starts from the files named in its inputs.lock.json: two card files and the rules.
get() {
  clone https://github.com/joCaldwell/mtg-ecosystem.git 95f77a6cfd9dfe8648391311d181ed9aa2497d61
  rustup toolchain install "$(rust)" --profile minimal --no-self-update
  (cd "$SRC" && RUSTUP_TOOLCHAIN=$(rust) cargo fetch --locked && npm ci --workspaces=false --ignore-scripts --no-audit --no-fund)
  python3 -I "$HERE/loader/inputs.py" get "$SRC/inputs.lock.json" "$MAS_WORK/$ENGINE/downloads"
}
build() {
  cd "$SRC"; git checkout -q -- .
  git apply "$HERE/loader/changes.diff"
  local kit=packages/game-engine/crates/kit; mkdir -p $kit/src
  cp "$HERE/loader/Cargo.toml" $kit/; cp "$HERE/loader/main.rs" "$HERE/recorder/rec.rs" $kit/src/
  export RUSTUP_TOOLCHAIN=$(rust)
  cargo build --offline --profile kitfast -p mtg-kit -p mtg-sim
  read_cards
}
read_cards() {
  local down=$MAS_WORK/$ENGINE/downloads f
  rm -rf "$BULK" "$MTG_INPUT_STORE"; mkdir -p generated/archive-cuts
  python3 -I "$HERE/loader/inputs.py" unpack inputs.lock.json "$down"
  for f in "$down"/ready/*; do python3 -B scripts/inputs.py import "$f"; done
  node scripts/build-paper-evidence.ts --locked "$down/paper.json"
  python3 -B scripts/inputs.py import "$down/paper.json" --name "$(python3 -I "$HERE/loader/inputs.py" paper inputs.lock.json)"
  rm -r "$down/ready"
  rm -f generated/ast.jsonl; node --max-old-space-size=8192 scripts/archive-parser.ts --output "$SRC/generated/ast.jsonl"
  target/engine/kitfast/mtg-sim catalog build-ir generated/ast.jsonl --out "$BULK"
}
cards() {
  [ "$KIT" -nt "$CARDS" ] && [ "$CATALOG" -nt "$BULK/manifest.json" ] && return
  python3 "$ROOT/tools/kitcards.py" "$CARDS" "$KIT" "$XCARDS"
  cut -f2 "$KIT" | sort -u > "$CATALOG.ids"
  "$SRC/target/engine/kitfast/mtg-kit" subset "$BULK/catalog.json" "$CATALOG.ids" "$CATALOG.part"
  python3 -I "$HERE/loader/put-source-text-back.py" "$CATALOG.part" "$BULK/provenance.json" "$CATALOG"
}
loader() { "$SRC/target/engine/kitfast/mtg-kit" "$KIT" "$CATALOG" "$@"; }
rules() { cards; parts loader "$RULES" rules; }
plays() { cards; parts loader "$PLAYS" ai 10; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2; shift 2; cards; mkdir -p "$OUT/raw"
  python3 -I "$HERE/loader/index-to-status.py" "$BULK/index.json" > "$OUT/raw/status.tsv"
  python3 -I "$HERE/loader/mkdecks.py" "$OUT/raw/status.tsv" "$TABLES" "$CARDS" "$OUT/raw/decks"
  local sha; sha=$(sha256sum "$BULK/manifest.json" | cut -d' ' -f1)
  one() {
    "$SRC/target/engine/kitfast/mtg-kit" record "$KIT" "$BULK" "$OUT/raw/decks/$1.json" "$XCARDS" "$((10#${1#*-}))" "$LIMIT" "$OUT/raw/$1.lines" "$sha" \
      > "$OUT/raw/$1.res" 2> "$OUT/raw/$1.err"
    python3 -I "$HERE/recorder/wrap.py" "$1" "$out/$1.jsonl.gz" "$OUT/raw" "$TABLES" "$OUT/raw/decks"
  }
  each_table "$out" one "$@"
}
trace() { cards; if [ -n "$2" ]; then loader "$PLAYS" ai 1 0 1 "$1"; else loader "$RULES" rules 0 1 "$1"; fi; }
