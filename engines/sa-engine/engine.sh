# SA-engine 420728f2 (Rust 1.97 or newer). ./mas gives the functions their folders; see README.md.
SETTINGS=
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo

get() {
  clone https://github.com/smallchao/SA-engine.git 420728f225418a04d36f5698add832b3eeccd939
  (cd "$SRC" && cargo fetch --locked)
}
build() {
  cd "$SRC"; git checkout -q -- .
  cp "$HERE/loader/trial.rs" crates/mtg-engine/examples/
  cargo build --offline --release -p mtg-engine --example trial
}
loader() { "$SRC/target/release/examples/trial" rules "$RULES" "$SRC/cards/cardsfolder" "$@"; }
rules() { loader; }
trace() { loader "$1"; }
