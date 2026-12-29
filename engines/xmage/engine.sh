# XMage 3be7f624 (Java 17 or newer and Maven). ./mas gives the functions their folders; see README.md.
# Give every program a free core and 3 GB: its search stops after 6 seconds of processor time, and a busy machine gets less done in them.
SETTINGS='skill-2'
MAVEN="mvn -B -q -s $ROOT/tools/maven-settings.xml -Dmaven.repo.local=$MAS_WORK/$ENGINE/m2"
MODULES="-pl :mage-sets,:mage-player-ai-mad,:mage-game-commanderfreeforall -am -Dmaven.test.skip=true"
CLASSES=$MAS_WORK/$ENGINE/classes LIB=$MAS_WORK/$ENGINE/lib HOMES=$MAS_WORK/$ENGINE/homes

get() {
  clone https://github.com/magefree/mage.git 3be7f624c3b3154d96cc4ba8433f24c8c4cf835e
  (cd "$SRC" && $MAVEN $MODULES -DexcludeReactor=true dependency:go-offline dependency:resolve-plugins
    # two things its build asks for that Maven doesn't list
    $MAVEN dependency:get -Dtransitive=false -Dartifact="$(sed -n 's/.*<protocArtifact>\(.*\)<.*/\1/p' Mage/pom.xml):exe:linux-x86_64"
    $MAVEN dependency:get -Dartifact="me.fabriciorby:maven-surefire-junit5-tree-reporter:$(grep -A1 '<artifactId>maven-surefire-junit5-tree-reporter<' pom.xml | sed -n 's/.*<version>\(.*\)<.*/\1/p')")
}
build() {
  cd "$SRC"; git checkout -q -- .
  rm -rf "$LIB" "$CLASSES" "$HOMES"; mkdir -p "$LIB" "$CLASSES" "$HOMES"
  $MAVEN $MODULES -o package dependency:copy-dependencies -DincludeScope=runtime -DoutputDirectory="$LIB"
  find . -path '*/target/mage-*.jar' -not -name '*-sources.jar' -exec cp {} "$LIB" \;
  printf '%s\n' 'log4j.rootLogger=ERROR, A' 'log4j.appender.A=org.apache.log4j.ConsoleAppender' 'log4j.appender.A.layout=org.apache.log4j.PatternLayout' \
    'log4j.appender.A.layout.ConversionPattern=%-5p %c %m%n' > "$CLASSES/log4j.properties"
  javac -nowarn -proc:none -d "$CLASSES" -cp "$LIB/*" "$HERE"/loader/*.java "$HERE"/recorder/*.java
  xmage "$HOMES/first" XmPods scan    # writes its card database, about two minutes
}
# xmage FOLDER ARGUMENTS...: runs it in FOLDER, where its card database is. Two programs can't share one.
xmage() {
  local home=$1; shift; mkdir -p "$home/db"
  [ -f "$home/db/cards.h2.mv.db" ] || [ "$home" = "$HOMES/first" ] || cp "$HOMES/first/db/cards.h2.mv.db" "$home/db/"
  (cd "$home" && exec java -XX:+UseSerialGC -Xmx3000m -cp "$CLASSES:$LIB/*" $TRACE "$@")
}
# It ends with code 3 after a crash or a decision that never ends, which is written down by then. A new program goes on with the rest.
again() { local n; for n in $(seq 200); do local code=0; xmage "$@" || code=$?; [ $code = 3 ] || return 0; done; }
some() { again "$HOMES/$4" XmBoards "$1" "$2.$4" "$3" 300 "$4/$5" 2 > /dev/null; }
boards() {   # boards FILE TRIES
  rm -f "$OUT"/boards.txt.*
  parts some "$1" "$OUT/boards.txt" "$2"
  cat "$OUT"/boards.txt.*
}
rules() { boards "$RULES" 1; }
plays() { boards "$PLAYS" 10; }
games() {   # games SETTING OUTDIR TABLE...
  local out=$2; shift 2; mkdir -p "$OUT/raw"
  one() {
    local home; home=$(mktemp -d "$HOMES/$1.XXXX")
    again "$home" XmRec "$TABLES" "$out" 2 "$LIMIT" 0/1 1000 "$1" > "$OUT/raw/$1.txt" 2>&1
    rm -r "$home"
  }
  each_table "$out" one "$@"
}
trace() { rm -f "$OUT/trace.txt"; TRACE=-Dtrace=1 again "$HOMES/first" XmBoards "$([ -n "$2" ] && echo "$PLAYS" || echo "$RULES")" "$OUT/trace.txt" 1 300 0/1 2 "$1"; cat "$OUT/trace.txt"; }
