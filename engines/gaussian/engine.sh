# gaussian 169db1a2 (rustup installs the Rust it asks for). ./mas gives the functions their folders; see README.md.
SETTINGS='look-ahead written-rules'
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo GX_ORACLE_DIR=$MAS_WORK/$ENGINE/card-release RUST_MIN_STACK=67108864
KIT=$MAS_WORK/$ENGINE/kitcards.tsv XCARDS=$MAS_WORK/$ENGINE/xcards.txt
HISTORY=$MAS_WORK/$ENGINE/schema-history
named() { sed -n "s/^pub const $1: [^=]* = \"\{0,1\}\([^\";]*\)\"\{0,1\};.*/\1/p" "$SRC/crates/gx-front/src/ogram.rs"; }
pin() { sed -n "/^\[oracle_grammar\]/,/^\[/{s/^$1 = \"\(.*\)\"/\1/p}" "$SRC/tools/spike/pins.toml"; }
rust() { sed -n 's/^channel = "\(.*\)"/\1/p' "$SRC/rust-toolchain.toml"; }

get() {
  clone https://github.com/mtg-by-numbers/gaussian.git 169db1a2c8b27360dc87c082cf607339841d31fd
  rustup toolchain install "$(rust)" --profile minimal --no-self-update
  (cd "$SRC" && RUSTUP_TOOLCHAIN=$(rust) cargo fetch --locked)
  # Its card data is a release of its own, named in its code. This downloads what its tools/cards/fetch.sh would.
  local home tag file version
  home=$(pin url); tag=$(named TAG); rm -rf "$GX_ORACLE_DIR"; mkdir -p "$GX_ORACLE_DIR" "$HISTORY"
  for file in SHA256SUMS manifest.json faces.jsonl.gz oracle-source.jsonl.gz; do
    curl -fsSL --retry 3 -o "$GX_ORACLE_DIR/$file" "$home/releases/download/$tag/$file"
  done
  for version in $(seq 180 "$(named SCHEMA_VERSION)"); do
    [ -f "$HISTORY/$version.json" ] || echo "$home" | sed "s#github.com#raw.githubusercontent.com#; s#\$#/$(pin sha)/crates/oracle-ir/schema/history/$version.json#"
  done | (cd "$HISTORY" && xargs -r -P 6 -n 1 curl -fsSLO --retry 3)
}
build() {
  cd "$SRC"; git checkout -q -- .
  git apply "$HERE/loader/changes.diff" "$HERE/recorder/engine-changes.diff"
  cp "$HERE/loader/kit.rs" crates/gx-scenario/bin/; cp "$HERE/loader/raw.rs" crates/gx-scenario/src/run/engine/
  cp "$HERE/recorder/kitplay.rs" "$HERE/recorder/kitrec.rs" crates/gx-bench/examples/
  cp "$HERE/recorder/rec.rs" crates/gx-bench/examples/kitrec_rec.rs
  python3 -I tools/cards/schema.py --dir "$HISTORY" --target "$(named SCHEMA_VERSION)" --out "$GX_ORACLE_DIR/$(named SCHEMA_FILE)" --sha256 "$(named SCHEMA_SHA256)"
  (cd "$GX_ORACLE_DIR" && grep -E ' (manifest\.json|faces\.jsonl\.gz|oracle-source\.jsonl\.gz)$' SHA256SUMS | sha256sum -c --quiet)
  mkdir -p .cards; ln -sfn "$GX_ORACLE_DIR" .cards/oracle-grammar
  export RUSTUP_TOOLCHAIN=$(rust)
  cargo build --offline --profile fast -p gx-scenario --bin gx-kit
  cargo build --offline --profile fast -p gx-bench --example kitplay --example kitrec
}
cards() { [ "$KIT" -nt "$CARDS" ] || python3 "$ROOT/tools/kitcards.py" "$CARDS" "$KIT" "$XCARDS"; }
loader() { (cd "$SRC" && target/fast/gx-kit "$KIT" "$@"); }
player() { if [ "$1" = look-ahead ]; then export SEARCH=100; else unset SEARCH; fi; }   # the tries of a decision
rules() { cards; parts loader "$RULES" rules; }
plays() { cards; player "$1"; parts loader "$PLAYS" ai 10; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2; player "$1"; shift 2; cards; mkdir -p "$OUT/played" "$OUT/replayed"
  # kitplay plays the game and saves every answer, kitrec plays the answers again and writes down what happens.
  one() {
    (cd "$SRC/target/fast/examples"
     ./kitplay "$KIT" "$TABLES" hbot 0 1 "$LIMIT" "$OUT/played" "$1" > "$OUT/played/$1.res" 2> "$OUT/played/$1.err"
     ./kitrec "$KIT" "$TABLES" hbot 0 1 "$LIMIT" "$OUT/played" "$1" "$OUT/replayed" "$XCARDS" > "$OUT/replayed/$1.res" 2> "$OUT/replayed/$1.err")
    python3 -I "$HERE/recorder/wrap.py" "$1" "$out/$1.jsonl.gz" "$OUT/played" "$OUT/replayed" "$TABLES"
  }
  each_table "$out" one "$@"
}
trace() { cards; if [ -n "$2" ]; then player "$2"; loader "$PLAYS" ai 1 0 1 "$1"; else loader "$RULES" rules 0 1 "$1"; fi; }
