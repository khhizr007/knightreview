#!/usr/bin/env bash
# Fetches what the phone app's built-in engine is made from: the Stockfish 18 source and its two
# networks, each checked against the hash below. The review server's Docker image uses the same
# release (Dockerfile, STOCKFISH_VERSION=sf_18), so phone and server reviews agree move for move.
#
#   tools/stockfish/fetch.sh            # into backend/vendor/stockfish
#   tools/stockfish/fetch.sh DIR        # into DIR
#
# Layout:
#   DIR/Stockfish/     the source at tag sf_18 (backend/crates/embedded-stockfish compiles it)
#   DIR/assets/stockfish/nn-*.nnue      the networks, as the Android app ships them (uncompressed
#                                       assets: frontend/android/app/build.gradle adds DIR/assets)
#
# Run it again at any time: files that are already there and match are kept.
set -euo pipefail

COMMIT=cb3d4ee9b47d0c5aae855b12379378ea1439675c   # tag sf_18
NETS=(
  "nn-c288c895ea92.nnue c288c895ea924429ea9092e3f36b2b3c1f00f2a3a4c759ff7e57e79e3b43e4a7"
  "nn-37f18f62d772.nnue 37f18f62d772f3107e1d6aaca3898c130c3c86f2ab63e6555fbbca20635a899d"
)

here="$(cd "$(dirname "$0")" && pwd)"
dest="${1:-$here/../../backend/vendor/stockfish}"
mkdir -p "$dest/assets/stockfish"
dest="$(cd "$dest" && pwd)"

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

# The source, at the exact commit of the release.
src="$dest/Stockfish"
if [ "$(git -C "$src" rev-parse HEAD 2>/dev/null || true)" != "$COMMIT" ]; then
  rm -rf "$src"
  git init -q "$src"
  git -C "$src" fetch -q --depth 1 https://github.com/official-stockfish/Stockfish.git "$COMMIT"
  git -C "$src" -c advice.detachedHead=false checkout -q FETCH_HEAD
fi
test "$(git -C "$src" rev-parse HEAD)" = "$COMMIT"
echo "source: Stockfish sf_18 ($COMMIT) in $src"

# The networks. The official test server first, then the networks repository's copy.
for entry in "${NETS[@]}"; do
  name="${entry%% *}"
  want="${entry##* }"
  file="$dest/assets/stockfish/$name"
  if [ -f "$file" ] && [ "$(sha256 "$file")" = "$want" ]; then
    echo "network: $name (kept)"
    continue
  fi
  for url in "https://tests.stockfishchess.org/api/nn/$name" \
             "https://github.com/official-stockfish/networks/raw/master/$name"; do
    if curl -fsSL --retry 3 -o "$file.part" "$url" && [ "$(sha256 "$file.part")" = "$want" ]; then
      mv "$file.part" "$file"
      break
    fi
    rm -f "$file.part"
  done
  if [ ! -f "$file" ] || [ "$(sha256 "$file")" != "$want" ]; then
    echo "error: could not download $name with SHA-256 $want" >&2
    exit 1
  fi
  echo "network: $name"
done
