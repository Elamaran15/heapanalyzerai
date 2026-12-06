#!/usr/bin/env bash
# Rebuilds the neutral LeakLab fixtures and regenerates the XS/S synthetic dumps,
# jcmd histograms and *.expected.json files under testing/dumps/.
#   bash testing/real-apps/scripts/rebuild_fixtures.sh [SPEC ...]
set -euo pipefail
T="$(cd "$(dirname "$0")/../.." && pwd)"
J="$T/fixtures/java"
rm -rf "$J/classes"
mkdir -p "$J/classes"
javac --release 21 -d "$J/classes" $(find "$J/src/main/java" -name '*.java')
specs=("$@")
[ ${#specs[@]} -eq 0 ] && specs=(xs-mixed xs-mixed-nocoops xs-healthy xs-download-oom s-mixed s-download-oom gzip:xs-mixed)
for s in "${specs[@]}"; do
  rm -f "$T/dumps/${s#gzip:}.hprof.objidx.sqlite3"
  py -I "$T/harness/make_dumps.py" "$s"
done
