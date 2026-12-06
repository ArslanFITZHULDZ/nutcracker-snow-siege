#!/usr/bin/env bash
# Build the web version into dist/web and print its exact size.
#   ./build_web.sh            build
#   ./build_web.sh serve      build, then serve on http://localhost:8080
set -euo pipefail
cd "$(dirname "$0")"

# prefer the rustup toolchain (it has the wasm32 target) over a distro rustc
if [ -d "$HOME/.cargo/bin" ]; then export PATH="$HOME/.cargo/bin:$PATH"; fi

LIMIT=$((100000000))
OUT=dist/web

rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true
cargo build --release --target wasm32-unknown-unknown --bin game

rm -rf "$OUT"
mkdir -p "$OUT"
cp target/wasm32-unknown-unknown/release/game.wasm "$OUT/game.wasm"
if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
    "$OUT/game.wasm" -o "$OUT/game.opt.wasm" && mv "$OUT/game.opt.wasm" "$OUT/game.wasm"
fi
cp web/index.html web/snow_siege.js web/mq_js_bundle.js web/favicon.png web/icon-192.png "$OUT/"

# runtime assets only: packed atlases, environment layers, audio, fonts (+ their
# licences). No source frames, previews or editor metadata.
mkdir -p "$OUT/assets"
(cd assets && find . -type f \
    ! -name 'registry.json' ! -name 'layers.json' ! -iname '*preview*' \
    -print0 | while IFS= read -r -d '' f; do
      mkdir -p "../$OUT/assets/$(dirname "$f")"
      cp "$f" "../$OUT/assets/$f"
    done)

BYTES=$(find "$OUT" -type f -printf '%s\n' | awk '{s+=$1} END {print s}')
FILES=$(find "$OUT" -type f | wc -l)
printf 'Web build: %s\n' "$OUT"
MIB=$(awk -v b="$BYTES" 'BEGIN { printf "%.2f", b / 1048576 }')
MB=$(awk -v b="$BYTES" 'BEGIN { printf "%.2f", b / 1000000 }')
echo "Files: $FILES"
echo "Size: $BYTES bytes ($MIB MiB / $MB MB)"
if [ "$BYTES" -gt "$LIMIT" ]; then
  echo "ERROR: build exceeds 100 MB" >&2
  exit 1
fi

if [ "${1:-}" = "serve" ]; then
  echo "Serving on http://localhost:8080 (Ctrl+C to stop)"
  cd "$OUT" && python3 -m http.server 8080
fi
