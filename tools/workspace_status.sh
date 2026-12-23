#!/usr/bin/env bash
# Bazel runs this before each build (.bazelrc). //web:commit reads the
# commit. Without a Git checkout the commit is empty.
set -euo pipefail
echo "STABLE_COMMIT $(git rev-parse --short=9 HEAD 2>/dev/null || true)"
