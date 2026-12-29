# cantrip 1d1de4fb (Rust 1.97 or newer). ./mas gives the functions their folders; see README.md.
SETTINGS=
export CARGO_HOME=$MAS_WORK/$ENGINE/cargo

get() {
  clone https://github.com/cantrip-rs/cantrip-rs.git 1d1de4fba4be4f013b4ee60ceb6c7ce6462c70e7
  (cd "$SRC" && cargo fetch --locked)
}
build() {
  cd "$SRC"; git checkout -q -- .
  # A position is put on the table between two frames of the engine's own loop.
  cp "$HERE/loader/kitboard.rs" crates/cantrip-rules/src/
  sed -i 's/^pub mod tree;/&\npub mod kitboard;/' crates/cantrip-rules/src/lib.rs
  sed -i '0,/^            let mark = self.state.mark();/s//            if kitboard::due(self) {\n                kitboard::place(self);\n                continue;\n            }\n&/' crates/cantrip-rules/src/lib.rs
  sed -i 's/^pub use cantrip_rules::tree;/pub use cantrip_rules::{kitboard, tree};/' crates/cantrip-engine/src/lib.rs
  mkdir -p crates/cantrip-ai/src/bin; cp "$HERE/loader/kit.rs" crates/cantrip-ai/src/bin/
  cargo build --offline --release -p cantrip-ai --bin kit --config profile.release.opt-level=1 --config profile.release.debug=false --config profile.release.codegen-units=128
}
rules() { "$SRC/target/release/kit" "$RULES"; }
trace() { "$SRC/target/release/kit" "$RULES" "$1"; }
