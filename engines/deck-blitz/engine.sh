# Deck Blitz 861bac25 (Node 22, and about 14 GB of memory to build). ./mas gives the functions their folders; see README.md.
SETTINGS='one-second tenth written-rules'
export npm_config_cache=$MAS_WORK/$ENGINE/npm

get() {
  clone https://github.com/shaggy806/deckblitz.git 861bac25c2ec13da0c89702cb5eb9f1754deae3f
  (cd "$SRC" && npm ci --ignore-scripts --no-audit --no-fund)
}
build() {
  cd "$SRC"; rm -rf engine/dist
  NODE_OPTIONS=--max-old-space-size=14000 npm run build -w engine
}
loader() { node --max-old-space-size=2500 "$HERE/loader/scen.mjs" "$SRC/engine" "$@"; }
player() {   # its thinking time in milliseconds for each setting, or its simple player
  case $1 in one-second) export BUDGET=1000 ;; tenth) export BUDGET=100 ;; written-rules) export BOT=v1 ;; esac
}
rules() { parts loader "$RULES" rules; }
plays() { player "$1"; CLOCK=work parts loader "$PLAYS" ai 10; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2; player "$1"; shift 2; mkdir -p "$OUT/raw"
  # It counts work instead of time, so a table gives the same game on any machine.
  one() { ONLY=$1 PEN=$out CLOCK=work loader "$TABLES" games 0 1 "$LIMIT" > "$OUT/raw/$1.txt" 2>&1; }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then player "$2"; loader "$PLAYS" ai 1 0 1 "$1"; else loader "$RULES" rules 0 1 "$1"; fi; }
