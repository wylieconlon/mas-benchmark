# Commander Clash f8eb839d (Node 22). ./mas gives the functions their folders; see README.md.
SETTINGS='default'

get() {
  clone https://github.com/zenith505/commander_clash.git f8eb839dd120d652a1ae1a930613151601759ce7
  (cd "$SRC" && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error)
  gzip -dc "$MAS_WORK/no-tokens.jsonl.gz" > "$SRC/all-cards.jsonl"
}
build() {
  cd "$SRC"; cp "$HERE/loader/kit.ts" tools/
  tsx tools/build-cards.ts "$SRC/all-cards.jsonl" --cards-only   # its own card file, made from Scryfall's
}
tsx() { (cd "$SRC"; node node_modules/tsx/dist/cli.mjs "$@"); }
loader() { tsx tools/kit.ts "$@"; }
rules() { loader "$RULES" rules; }
plays() { parts loader "$PLAYS" ai 10; }
games() { echo "Its recorder quotes the engine's code, which has no license, so it isn't in this repository."; return 1; }
trace() { if [ -n "$2" ]; then loader "$PLAYS" ai 1 0 1 "$1"; else loader "$RULES" rules "$1"; fi; }
