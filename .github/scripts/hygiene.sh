#!/usr/bin/env bash
# Fails if tracked files include heap dumps (may hold personal data), the private local
# folders (CLAUDE.md hard rules), or anything over 5 MB.
set -euo pipefail

blocked=$(git ls-files | grep -iE '\.(hprof|hprof\.gz|phd)$|^testing/dumps/|^tools/|^testing/(fixes|work)/' || true)
big=$(git ls-files -z | xargs -0 -r stat -c '%s %n' | awk '$1 > 5 * 1024 * 1024 { print $2 }')

if [ -n "$blocked" ]; then echo "::error::Blocked paths are tracked:"; echo "$blocked"; fi
if [ -n "$big" ]; then echo "::error::Files over 5 MB are tracked:"; echo "$big"; fi
[ -z "$blocked$big" ] && echo "hygiene ok"
