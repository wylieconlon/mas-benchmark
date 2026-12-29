# Spellbook Table 08f8827f (Node 22). ./mas gives the functions their folders; see README.md.
SETTINGS='look-ahead written-rules'
export SRC CARDS

get() { clone https://github.com/Donvenneas/spellbook-table.git 08f8827ff77f1ca634da85844df51b05045b2043; }
build() { :; }   # nothing to build: the loader imports the engine's own files
rules() { node "$HERE/loader/kit.mjs" "$RULES" rules; }
player() { [ "$1" = written-rules ] && echo strong || echo expert; }
some() { node "$HERE/loader/kit.mjs" "$PLAYS" ai 10 "$2" "$3" "$1"; }   # LEVEL PART OF
plays() { parts some "$(player "$1")"; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2; shift 2
  one() { node "$HERE/recorder/play.mjs" "$TABLES" "$CARDS" "$out" "$LIMIT" "$1"; }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then node "$HERE/loader/kit.mjs" "$PLAYS" ai 1 0 1 "$(player "$2")" "$1"; else node "$HERE/loader/kit.mjs" "$RULES" rules "$1"; fi; }
