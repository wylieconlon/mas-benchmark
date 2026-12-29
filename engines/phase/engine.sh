# phase d027dd9f (rustup installs the Rust it asks for; about 12 GB of memory and half an hour to build). ./mas gives the functions their folders; see README.md.
SETTINGS='medium easy'
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo
DATA=$MAS_WORK/$ENGINE/data
rust() { sed -n 's/^channel = "\(.*\)"/\1/p' "$SRC/rust-toolchain.toml"; }

get() {
  clone https://github.com/phase-rs/phase.git d027dd9f14f91e5045fd84a8ae7d29cb985094cb
  rustup toolchain install "$(rust)" --profile minimal --no-self-update
  rustup component add --toolchain "$(rust)" rustc-codegen-cranelift-preview
  (cd "$SRC" && RUSTUP_TOOLCHAIN=$(rust) cargo fetch --locked)
  mkdir -p "$DATA/mtgjson"; local f
  for f in AtomicCards Meta CardTypes SetList; do    # what it reads its cards from
    curl -fsSL --retry 5 --retry-all-errors "https://mtgjson.com/api/v5/$f.json.gz" | gzip -dc > "$DATA/mtgjson/$f.json"
  done
}
build() {
  cd "$SRC"; git checkout -q -- .
  git apply "$HERE/recorder/record.patch"
  mkdir -p crates/phase-ai/src/recorder; cp "$HERE/recorder/penalty.rs" crates/phase-ai/src/recorder/
  cp "$HERE/loader/scenario.rs" crates/phase-ai/src/bin/
  export RUSTUP_TOOLCHAIN=$(rust) CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1   # two at once need over 15 GB
  cargo build --offline --locked --profile server-release -p phase-ai --bin scenario --bin ai-commander
  # The card file has to come from the same version as the program.
  cargo build --offline --locked --profile tool --features cli --bin oracle-gen
  mkdir -p "$DATA/out"; target/tool/oracle-gen "$DATA" --names-out "$DATA/out/card-names.json" --sidecar-dir "$DATA/out" > "$DATA/out/card-data.json"
}
split() { rm -rf "$2"; mkdir -p "$2"; python3 -c 'import json, sys; [json.dump(b, open(f"{sys.argv[2]}/{b["id"]}.json", "w")) for b in json.load(open(sys.argv[1]))]' "$1" "$2"; }
player() { [ "$1" = medium ] && echo Medium || echo Easy; }
loader() { "$SRC/target/server-release/scenario" "$DATA/out" "$@"; }
some() {   # some DIR DIFFICULTY TRIES PART OF: one program for each board, so a crash costs only that one
  local i=0 f
  for f in "$1"/*.json; do
    [ $((i++ % $5)) = "$4" ] || continue
    loader "$2" "$3" "$f" || printf 'ERROR\t%s\tthe program stopped\n' "$(basename "$f" .json)"
  done
}
rules() { split "$RULES" "$OUT/boards"; parts some "$OUT/boards" Medium 1; }
plays() { split "$PLAYS" "$OUT/boards"; parts some "$OUT/boards" "$(player "$1")" 10; }
games() {   # games SETTING OUTDIR TABLE...
  local level out=$2; level=$(player "$1"); shift 2; mkdir -p "$OUT/raw-$level"
  one() { python3 "$HERE/recorder/play.py" "$SRC/target/server-release/ai-commander" "$DATA/out" "$TABLES" "$1" "$level" "$LIMIT" "$OUT/raw-$level" "$out"; }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then split "$PLAYS" "$OUT/boards"; else split "$RULES" "$OUT/boards"; fi; TRACE=1 loader "$(player "${2:-medium}")" 1 "$OUT/boards/$1.json"; }
