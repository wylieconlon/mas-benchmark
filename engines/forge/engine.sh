# Forge 3b6f7dec (Java 17 or newer and Maven). ./mas gives the functions their folders; see README.md.
SETTINGS='desktop command-line'
MAVEN="mvn -B -q -s $ROOT/tools/maven-settings.xml -Dmaven.repo.local=$MAS_WORK/$ENGINE/m2"
MODULES="-pl forge-gui-desktop -am -DskipTests -Dcheckstyle.skip"
CLASSES=$MAS_WORK/$ENGINE/classes

get() {
  clone https://github.com/Card-Forge/forge.git 3b6f7dec2a50e1f1c8f51a6e09734ac8ad0b4282
  (cd "$SRC" && $MAVEN $MODULES -DexcludeReactor=true dependency:go-offline
    # its style check is off, and still loads what it would need; the last one is for its Windows program
    $MAVEN $MODULES checkstyle:check@checkstyle-validation
    $MAVEN dependency:get -Dtransitive=false -Dartifact=net.sf.launch4j:launch4j:3.50:jar:workdir-linux64)
}
jar() { ls "$SRC"/forge-gui-desktop/target/*-jar-with-dependencies.jar; }
build() {
  cd "$SRC"; git checkout -q -- .
  git apply "$HERE/recorder/hook.patch"    # it tells the recorder of everything a trigger could notice
  $MAVEN $MODULES -o package
  rm -rf "$CLASSES"; mkdir -p "$CLASSES"
  javac -nowarn -proc:none -d "$CLASSES" -cp "$(jar)" "$HERE"/loader/*.java "$HERE"/recorder/*.java
}
forge() {   # forge MEMORY ARGUMENTS...
  local memory=$1; shift
  (cd "$SRC/forge-gui" && exec java -Xmx"$memory" -XX:+UseSerialGC -XX:ActiveProcessorCount=1 -Djava.awt.headless=true --add-opens java.base/java.lang=ALL-UNNAMED \
    --add-opens java.base/java.util=ALL-UNNAMED --add-opens java.desktop/java.beans=ALL-UNNAMED -cp "$CLASSES:$(jar)" "$@")
}
some() {   # some TRIES PART OF: this program's share of the positions
  local i=0 f files=()
  for f in "$OUT"/positions/*.state; do [ $((i++ % $3)) != "$2" ] || files+=("$f"); done
  forge 2500m $LOOK_AHEAD FgScenario "$DECK" "$1" "${files[@]}"
}
positions() {   # positions BOARDS [ID]: Forge's own position files
  rm -rf "$OUT/positions" "$OUT/boards"; mkdir -p "$OUT/boards"
  python3 -c 'import json, sys
for b in json.load(open(sys.argv[1])):
    if b["id"] in sys.argv[3:] or len(sys.argv) == 3: json.dump(b, open(f"{sys.argv[2]}/{b["id"]}.json", "w"))' "$1" "$OUT/boards" "${@:2}"
  python3 "$HERE/loader/to_forge.py" "$OUT/positions" "$OUT"/boards/*.json
  python3 "$HERE/recorder/mk.py" "$TABLES" "$CARDS" "$OUT/decks" > /dev/null
  local decks=("$OUT"/decks/*.dck); DECK=${decks[0]}    # a match needs decks before the position replaces them
}
player() { if [ "$1" = desktop ]; then LOOK_AHEAD=-Dmc=1; export DESKTOP=1; else LOOK_AHEAD=; unset DESKTOP; fi; }
rules() { positions "$RULES"; player command-line; parts some 1; }
plays() { positions "$PLAYS"; player "$1"; parts some 10; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2 raw=$OUT/raw-$1 t k i=0; player "$1"; shift 2
  python3 "$HERE/recorder/mk.py" "$TABLES" "$CARDS" "$OUT/decks"; rm -rf "$raw"; mkdir -p "$raw"
  [ $# -gt 0 ] || set -- $(cut -f 1 "$OUT/decks/jobs.tsv")
  for t in "$@"; do
    [ ! -f "$out/$t.jsonl.gz" ] || continue
    k=$((i % JOBS)) i=$((i + 1)); grep "^$t	" "$OUT/decks/jobs.tsv" >> "$raw/$k.tsv"
  done
  # One Java program plays many games: it takes about 20 seconds of work to warm up, and a new one for each game would count that every time.
  # It ends with code 7 after a game that ran out of time, and goes on with the next one.
  share() {
    local code=7
    while [ $code = 7 ]; do code=0; PENDIR=$out forge 2700m MasGame "$raw/$1.tsv" "$raw/$1.json" "$LIMIT" 2>> "$raw/$1.err" || code=$?; done
    [ $code = 0 ] || echo "PROBLEM: Forge stopped with code $code, see $raw/$1.err" >&2
  }
  for k in $(seq 0 $((JOBS - 1))); do [ ! -f "$raw/$k.tsv" ] || share "$k" & done; wait
  for t in "$@"; do [ -f "$out/$t.jsonl.gz" ] || echo "PROBLEM $t: no game was written" >&2; done
}
trace() { if [ -n "$2" ]; then positions "$PLAYS" "$1"; player "$2"; else positions "$RULES" "$1"; player command-line; fi; some 1 0 1; }
