# commander-blitz c3a1ffb8 (Python 3.13). ./mas gives the functions their folders; see README.md.
SETTINGS='default'
VENV=$MAS_WORK/$ENGINE/venv

get() {
  clone https://github.com/TylerGauntlett/commander-blitz.git c3a1ffb81a8a3b6d249947fbeb8fd85213b7141d
  [ -x "$VENV/bin/python" ] || python3 -m venv "$VENV"
  "$VENV/bin/pip" install -q --only-binary :all: 'pydantic>=2.5' 'fastapi>=0.110' 'uvicorn>=0.27' 'numpy>=1.26' 'gymnasium>=0.29'
}
build() { :; }   # nothing to build: the loader runs beside the engine
loader() { PYTHONPATH=$HERE/recorder "$VENV/bin/python" "$HERE/loader/scen.py" "$SRC/src" "$@"; }
rules() { parts loader "$RULES" rules; }
plays() { parts loader "$PLAYS" ai 10; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2 t; shift 2
  one() { ONLY=$1 PEN=$OUT/raw loader "$TABLES" games 0 1 "$LIMIT" > "$OUT/raw/$1.txt" 2>&1 && mv "$OUT/raw/$1.jsonl.gz" "$out/"; }
  mkdir -p "$OUT/raw"; each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then loader "$PLAYS" ai 1 0 1 "$1"; else loader "$RULES" rules 0 1 "$1"; fi; }
