# Aetherhub cccaad3b (Rust 1.98 or newer). ./mas gives the functions their folders; see README.md.
SETTINGS='hard easy'
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo

get() {
  clone https://github.com/DorkSoul/Aetherhub.git cccaad3b5c89dd7019e050afa987352268d07a18
  (cd "$SRC/engine" && cargo fetch --locked)
}
build() {
  local bin=crates/mtg-ai/src/bin core
  cd "$SRC/engine"; git checkout -q -- .
  core=$(dirname "$(git ls-files 'crates/*/src/sba.rs' | head -1)")
  mkdir -p $bin; cp "$HERE/loader/kit.rs" $bin/; cp "$HERE/recorder/rec.rs" "$core/"
  python3 "$HERE/recorder/hooks.py" "$core"
  cargo build --offline --profile fast -p mtg-ai --bin kit
}
loader() { cd "$SRC"; engine/target/fast/kit "$@"; }
level() { [ "$1" = easy ] && echo Easy || echo Hard; }   # Aetherhub's names for its levels
rules() { loader "$RULES" rules; }
plays() { export KIT_LEVEL; KIT_LEVEL=$(level "$1"); parts loader "$PLAYS" ai 10; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2; export KIT_LEVEL KIT_REC=$OUT/raw; KIT_LEVEL=$(level "$1"); shift 2; mkdir -p "$OUT/raw"
  one() { (loader "$TABLES" games 0 1 "$LIMIT" "$1") > "$OUT/raw/$1.txt" 2>&1; gzip -9nc "$OUT/raw/$1.jsonl" > "$out/$1.jsonl.gz"; }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then KIT_LEVEL=$(level "$2") loader "$PLAYS" ai 1 0 1 "$1"; else loader "$RULES" rules "$1"; fi; }
