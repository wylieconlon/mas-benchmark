# Kitchen Table 954b1058 (Node 22). ./mas gives the functions their folders; see README.md.
SETTINGS='default'
export SRC
THINK=1500   # milliseconds a decision, its own setting

get() {
  clone https://github.com/TomasGranda/kitchen-table-mtg.git 954b105854d7869d604d2abe59edfda299ebb0f3
  cp "$MAS_WORK/no-tokens.jsonl.gz" "$SRC/data/oracle-cards.jsonl.gz"   # a token could take a card's name
}
build() {   # the recorder needs to hear the engine's damage events
  cd "$SRC"; git checkout -q -- game/engine.js; git apply "$HERE/recorder/events.patch"
}
some() { node "$HERE/loader/kit.mjs" "$PLAYS" ai 10 "$1" "$2" $THINK; }
rules() { node "$HERE/loader/kit.mjs" "$RULES" rules; }
plays() { parts some; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2; shift 2
  one() { node "$HERE/recorder/record.mjs" "$TABLES" "$out" "$LIMIT" $THINK "$1"; rm -f "$out/$1.jsonl"; }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then node "$HERE/loader/kit.mjs" "$PLAYS" ai 1 0 1 $THINK "$1"; else node "$HERE/loader/kit.mjs" "$RULES" rules "$1"; fi; }
