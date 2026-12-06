#!/bin/sh
cd "$(dirname "$0")" || exit 1
if [ -x ./bin/game-linux-x86_64 ]; then
  exec ./bin/game-linux-x86_64 "$@"
fi
echo "bin/game-linux-x86_64 not found - building from source..."
exec cargo run --release -- "$@"
