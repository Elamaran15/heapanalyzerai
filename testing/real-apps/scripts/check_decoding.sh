#!/usr/bin/env bash
# Field-layout and String decoding checks over every real dump (ignored tests in heap-core).
set -uo pipefail
cd "$(dirname "$0")/../../.."
export PATH="$HOME/.cargo/bin:$PATH"
declare -A EXPECT=(
  [petclinic]="Owner017,Sampleton,pet-5-1"
  [petclinic-nocoops]="Owner017,Sampleton,pet-5-1"
  [tomcat]="value-149-xxxx,attr-12,HelloWorldExample"
  [tomcat-live]="value-149-xxxx,attr-12"
  [h2]="customer-4999,c17@example.test"
  [h2-oom]="H2 TCP Server"
)
for d in testing/dumps/real/*.hprof; do
  n=$(basename "$d" .hprof)
  [ -n "${EXPECT[$n]+x}" ] || continue
  echo "== $n"
  HEAPAI_REAL_DUMP="$(pwd -W)/$d" HEAPAI_EXPECT_STRINGS="${EXPECT[$n]}" \
    cargo test -q --release -p heap-core --test real_dumps -- --ignored --nocapture --test-threads 1 2>&1 \
    | grep -E "instances checked|strings decoded|expect |panicked|test result"
done
