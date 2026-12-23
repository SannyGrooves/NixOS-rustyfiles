#!/usr/bin/env bash
# The tests of the interface on Linux, without those that only Windows can pass (test-linux-skip.txt).
# Run it in `nix develop`. More arguments go to the tests, for example a part of a name.
set -euo pipefail
cd "$(dirname "$0")/.."
skip=()
while read -r name; do
  case $name in '' | '#'*) ;; *) skip+=(--skip "$name") ;; esac
done < tools/test-linux-skip.txt
exec cargo test --locked -p rf-app --lib -- "${skip[@]}" "$@"
