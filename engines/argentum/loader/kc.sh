#!/bin/bash
# kc.sh OUTDIR HEAP CP plugin? srcdirs...
# LIBS: a folder with the jars the engine needs; KOTLINC: the Kotlin compiler's folder; JAVA_HOME: a JDK 25
set -e
out=$1; heap=$2; cp=$3; shift 3
L=$(ls "$LIBS"/*.jar | tr '\n' ':')
mkdir -p $out
export JAVA_OPTS="-Xmx$heap -Xss16m -XX:+UseParallelGC"
find "$@" -name '*.kt' > $out.files
printf '%s\n' -no-reflect -jvm-target 25 -Xplugin=$KOTLINC/lib/kotlinx-serialization-compiler-plugin.jar -Xno-param-assertions -Xno-call-assertions -Xno-receiver-assertions -nowarn -cp "$L$cp" -d "$out" > $out.args
cat $out.files >> $out.args
$KOTLINC/bin/kotlinc @$out.args
