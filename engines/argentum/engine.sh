# argentum 9043cd10 (JDK 25). ./mas gives the functions their folders; see README.md.
SETTINGS='default one-step'
VERSION=9043cd1072328d1a6bbb562e8886700567532465
export GRADLE_USER_HOME=$MAS_WORK/$ENGINE/gradle

gradle() { (cd "$SRC" && ./gradlew --no-daemon --console=plain ${GRADLE_INIT:+-I "$GRADLE_INIT"} "$@"); }
get() {   # compiles the engine too, because Gradle fetches what a module needs only when it builds it
  clone https://github.com/wingedsheep/argentum-engine.git $VERSION
  add_loader
  gradle :bench:classpath
}
add_loader() {
  git -C "$SRC" checkout -q -- settings.gradle.kts; echo 'include(":bench")' >> "$SRC/settings.gradle.kts"
  mkdir -p "$SRC/bench/src/main/kotlin"; cp "$HERE/loader/build.gradle.kts" "$SRC/bench/"
  cp "$HERE/loader/Load.kt" "$HERE/recorder/Record.kt" "$SRC/bench/src/main/kotlin/"
}
build() { add_loader; gradle --offline :bench:classpath; }
run() { "${JAVA_HOME:+$JAVA_HOME/bin/}java" -Xmx2500m -Xss16m -XX:+UseSerialGC -cp "$(cat "$SRC/bench/build/classpath.txt")" "$@"; }
quick() { if [ "$1" = one-step ]; then echo 1; fi; }
rules() { parts run bench.LoadKt rules "$RULES"; }
plays() {
  export QUICK; QUICK=$(quick "$1")
  choose() { run bench.LoadKt choices "$PLAYS" "$1" "$2" 10; }
  parts choose
}
games() {   # games SETTING OUTDIR TABLE...
  local setting=$1 out=$2; shift 2; mkdir -p "$OUT/raw"
  export QUICK; QUICK=$(quick "$setting")
  one() {
    local n; n=$(python3 -c 'import json, sys; print([t["table"] for t in json.load(open(sys.argv[1]))["tables"]].index(sys.argv[2]))' "$TABLES" "$1")
    run bench.RecordKt "$TABLES" "$out" "$LIMIT" "$setting" "${VERSION:0:12}" "$n" > "$OUT/raw/$1.txt" 2>&1
  }
  each_table "$out" one "$@"
}
trace() { if [ -n "$2" ]; then QUICK=$(quick "$2") run bench.LoadKt choices "$PLAYS" 0 1 1 "$1"; else run bench.LoadKt rules "$RULES" 0 1 "$1"; fi; }
