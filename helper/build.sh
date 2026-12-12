#!/usr/bin/env sh
# Builds build/supermorph-helper.jar. Compiling needs the morphe-desktop jar
# (the patcher API lives inside it): pass it as $1 or MORPHE_DESKTOP_JAR,
# otherwise the latest stable release is downloaded to build/.
set -eu
cd "$(dirname "$0")"
mkdir -p build

desktop="${1:-${MORPHE_DESKTOP_JAR:-}}"
if [ -z "$desktop" ]; then
  url=$(curl -fsSL https://api.github.com/repos/MorpheApp/morphe-desktop/releases/latest \
    | grep -o '"browser_download_url": *"[^"]*-all\.jar"' | head -n1 | sed 's/.*"\(https[^"]*\)"/\1/')
  [ -n "$url" ] || { echo "could not find a morphe-desktop release" >&2; exit 1; }
  desktop=build/morphe-desktop.jar
  [ -f "$desktop" ] || curl -fsSL -o "$desktop" "$url"
fi

# Windows Java needs Windows paths.
if command -v cygpath >/dev/null 2>&1; then desktop=$(cygpath -w "$desktop"); fi

rm -rf build/classes
javac --release 21 -Xlint:all -Werror -cp "$desktop" -d build/classes $(find src -name '*.java')
jar --create --file build/supermorph-helper.jar -C build/classes .
echo "built helper/build/supermorph-helper.jar"
