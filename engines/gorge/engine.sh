# gorge 55744c07 (Go 1.25 or newer). ./mas gives the functions their folders; see README.md.
SETTINGS='default forge-style'
FORGE=https://github.com/adams-shaun/forge.git   # the card files gorge pins, Forge's with some corrections (GPL-3.0)
FORGE_REF=5bc5851a54a0fbbbf7f1a38b48d8ff9b7714ddb2

get() {
  clone https://github.com/adams-shaun/gorge.git 55744c07cfde11d526eac3d54f039563e3349bae
  [ -d "$SRC/.cards/cardsfolder" ] && return
  local tmp=$SRC/.cards/forge res=forge-gui/res
  rm -rf "$tmp"; git init -q "$tmp"
  git -C "$tmp" sparse-checkout set $res/cardsfolder $res/tokenscripts
  git -C "$tmp" fetch -q --depth 1 --filter=blob:none "$FORGE" $FORGE_REF
  git -C "$tmp" -c remote.origin.url=$FORGE -c remote.origin.promisor=true checkout -q FETCH_HEAD
  mv "$tmp/$res/cardsfolder" "$tmp/$res/tokenscripts" "$SRC/.cards/"; rm -rf "$tmp"
}
build() {
  cd "$SRC"; git checkout -q -- .
  git apply "$HERE/loader/setup.patch" "$HERE/recorder/hooks.patch"
  mkdir -p cmd/masload
  cp "$HERE/loader/loader.go" cmd/masload/main.go; cp "$HERE/loader/choice.go" engine/rules/mas_choice.go
  cp "$HERE/recorder/record_facts.go" engine/rules/; cp "$HERE/recorder/facts_unblockable.go" engine/rules/combat/
  cp "$HERE/recorder/facts.go" cmd/mtgsim/
  export GOFLAGS=-mod=mod GOTOOLCHAIN=local GOPROXY=off CGO_ENABLED=0
  go build -o bin/masload ./cmd/masload; go build -o bin/mtgsim ./cmd/mtgsim
}
boards() {   # boards FILE ARGUMENTS...: seat 0 has to be the active player
  cd "$SRC"; python3 -I "$HERE/loader/turn_seats.py" in "$1" "$OUT/turned-$$.json"
  bin/masload "$OUT/turned-$$.json" "${@:2}" | python3 -I "$HERE/loader/turn_seats.py" out "$1"
  rm "$OUT/turned-$$.json"
}
player() { [ "$1" = default ] && echo bot || echo forge-heuristic; }   # gorge's names for its players
rules() { boards "$RULES" rules; }
plays() { local player; player=$(player "$1"); turned_plays() { cd "$SRC"; bin/masload "$OUT/turned.json" ai "$player" 10 "$2" "$3"; }
  python3 -I "$HERE/loader/turn_seats.py" in "$PLAYS" "$OUT/turned.json"
  parts turned_plays "$1" | python3 -I "$HERE/loader/turn_seats.py" out "$PLAYS"; rm "$OUT/turned.json"; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2 raw=$OUT/raw; shift 2; mkdir -p "$raw"
  python3 -I "$HERE/recorder/decks.py" "$TABLES" "$OUT/decks"
  cd "$SRC"
  one() {
    FACTS=$raw/$1.jsonl FACTS_TABLE=$1 FACTS_CPU=$LIMIT FACTS_COMMANDERS=$(cat "$OUT/decks/$1.commanders") GOMAXPROCS=1 GOGC=200 \
      bin/mtgsim -schedule "$OUT/decks/$1.tsv" -deckdir "$OUT/decks" > "$raw/$1.out" 2>&1 || true
    python3 -I "$HERE/recorder/convert.py" 'default player' "$out" "$raw/$1.jsonl"
  }
  each_table "$out" one "$@"
}
trace() {   # trace BOARD [SETTING]
  if [ -n "$2" ]; then boards "$PLAYS" ai "$(player "$2")" 1 0 1 "$1"; else boards "$RULES" rules "$1"; fi
}
