# majik 42e7887e (.NET 10). ./mas gives the functions their folders; see README.md.
SETTINGS=
export NUGET_PACKAGES=$MAS_WORK/$ENGINE/nuget DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 DOTNET_gcServer=0 MSBUILDDISABLENODEREUSE=1
LOADER=$MAS_WORK/$ENGINE/loader    # STRICT=1: the game as shipped, without the cards that its project hasn't proved

get() {
  clone https://github.com/Majik-Gaming/majik.git 42e7887e36a2b8b861b0bc41f5492732a9c1e820
  mkdir -p "$LOADER"; cp "$HERE"/loader/* "$LOADER/"
  dotnet restore "$SRC/Majik.Bot/Majik.Bot.csproj"; dotnet restore "$LOADER/majload.csproj"
}
build() {
  cp "$HERE"/loader/* "$LOADER/"
  (cd "$SRC" && dotnet build --no-restore -c Release Majik.Bot/Majik.Bot.csproj)
  dotnet build --no-restore -c Release "$LOADER/majload.csproj" -p:MajikFolder="$SRC"
}
loader() { STRICT=1 dotnet "$LOADER/bin/Release/net10.0/Majik.Core.Api.Tests.dll" "$@"; }
rules() { loader rules "$RULES" 0 1; }
trace() { loader rules "$RULES" 0 1 "$1"; }
