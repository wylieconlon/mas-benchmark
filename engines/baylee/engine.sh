# baylee 3c93ac40 (Rust 1.101, the package libsecret-1-dev). ./mas gives the functions their folders; see README.md.
SETTINGS='look-ahead written-rules'
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo
SECONDS_A_TRY=600   # a try that takes longer is stopped

get() {
  clone https://github.com/AceVik/baylee.git 3c93ac40bfb6710f2f21cd2996f0a02dfaf6cdfd
  (cd "$SRC" && cargo fetch --locked)
}
build() {
  cd "$SRC"; git checkout -q -- .
  patch -s -p1 < "$HERE/loader/doors.patch"
  mkdir -p crates/bl-scen/src
  cp "$HERE/loader/Cargo.toml" crates/bl-scen/; cp "$HERE/loader/main.rs" "$HERE/recorder/rec.rs" crates/bl-scen/src/
  # without link-time optimisation it builds in minutes; its real speed is a little better than what we measured
  export BAYLEE_BUILD_STAMP=none CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_PANIC=unwind
  cargo build --offline --release -p bl-scen
}
loader() { cd "$SRC"; target/release/bl-scen "$CARDS" "$@"; }
rules() { loader rules "$RULES"; }
part_of() { loader "$1" "$PLAYS" 10 "$2" "$3" "$SECONDS_A_TRY"; }
plays() { parts part_of "$([ "$1" = look-ahead ] && echo ai || echo quick)"; }
games() {   # games SETTING OUTDIR TABLE...
  local mode=quickgames out=$2; [ "$1" = look-ahead ] && mode=games; shift 2; mkdir -p "$OUT/raw"
  one() { (loader $mode "$TABLES" 0 1 "$LIMIT" "$1" "$out") > "$OUT/raw/$1.txt" 2>&1; [ ! -f "$out/$1.jsonl" ] || gzip -9nf "$out/$1.jsonl"; }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then loader "$([ "$2" = look-ahead ] && echo ai || echo quick)" "$PLAYS" 1 0 1 "$SECONDS_A_TRY" "$1"; else loader rules "$RULES" "$1"; fi; }
