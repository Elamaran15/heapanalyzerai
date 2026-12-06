#!/usr/bin/env bash
# End-to-end real-application round: downloads, dumps, evaluation, MCP, robustness, decoding.
#   bash testing/real-apps/scripts/run_all.sh
# Needs Java 21 (java, javac, jcmd, jmap), Python (py), Rust; ~1 GB free RAM per JVM step.
set -euo pipefail
cd "$(dirname "$0")/../../.."
S=testing/real-apps/scripts
export PATH="$HOME/.cargo/bin:$PATH"
# A separate target dir: target/release/heapai.exe may be locked by a running MCP client.
CARGO_TARGET_DIR=target/realtest cargo build --release -p heapai
export HEAPAI_EXE="$(pwd -W 2>/dev/null || pwd)/target/realtest/release/heapai.exe"
bash $S/get_apps.sh
py -I $S/real_dumps.py petclinic petclinic-nocoops tomcat tomcat-live h2 h2-oom vthreads
py -I $S/evaluate.py testing/dumps/real/*.hprof
D="$(pwd -W 2>/dev/null || pwd)/testing/dumps"
printf 'just some notes, not a heap dump\n' > testing/dumps/real/notes-not-a-dump.txt
py -I $S/mcp_client.py "$HEAPAI_EXE" --allow-dir "$D/real" suite "$D/real/h2-oom.hprof" \
  "$D/real/notes-not-a-dump.txt" "$D/xs-healthy.hprof" testing/real-apps/results/mcp-suite.json
for d in tomcat petclinic h2-oom; do
  py -I $S/robustness.py "$HEAPAI_EXE" testing/dumps/real/$d.hprof --out testing/real-apps/results/robustness-$d.json
done
bash $S/check_decoding.sh
