# RustyForge 2ffd09a6 (Rust 1.97 or newer). ./mas gives the functions their folders; see README.md.
SETTINGS='look-ahead one-step'
FORGE=https://github.com/Card-Forge/forge.git   # RustyForge reads its cards from Forge's card files (GPL-3.0)
FORGE_REF=ccca3910
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo
RES=$MAS_WORK/$ENGINE/forge/forge-gui/res

get() {
  clone https://github.com/rgthigpen/rustyforge.git 2ffd09a6cd3f75211fa2011b594abd66090413d7
  (cd "$SRC" && cargo fetch --locked)
  [ -d "$RES" ] && return
  git clone -q --filter=blob:none --no-checkout --sparse "$FORGE" "$MAS_WORK/$ENGINE/forge"
  git -C "$MAS_WORK/$ENGINE/forge" sparse-checkout set forge-gui/res
  git -C "$MAS_WORK/$ENGINE/forge" checkout -q $FORGE_REF
}
build() {
  cd "$SRC"; git checkout -q -- .
  rm -f crates/rf-engine/src/facts.rs; git apply "$HERE/recorder/record.patch"
  mkdir -p crates/rf-scen/src; cp "$HERE/loader/Cargo.toml" crates/rf-scen/; cp "$HERE/loader/main.rs" crates/rf-scen/src/
  sed -i 's#^members = \[#&"crates/rf-scen", #' Cargo.toml
  cargo build --offline --release -p rf-scen
}
loader() { "$SRC/target/release/rf-scen" "$RES" "$@"; }
player() { [ "$1" = look-ahead ] && echo ai || echo quick; }   # RustyForge's names for its settings
rules() { loader "$RULES" rules; }
plays() { parts loader "$PLAYS" "$(player "$1")" 10; }
games() {   # games SETTING OUTDIR TABLE...
  local setting=$1 out=$2; shift 2; mkdir -p "$OUT/raw"
  one() {
    loader "$TABLES" games "$(player "$setting")" 0 1 "$LIMIT" "$OUT/raw" "$1" > "$OUT/raw/$1.txt" 2>&1
    python3 -I "$HERE/recorder/convert.py" rustyforge "$setting" 2ffd09a "$out" "$OUT/raw/$1.jsonl"
  }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then loader "$PLAYS" "$(player "$2")" 1 0 1 "$1"; else loader "$RULES" rules "$1"; fi; }
