#!/usr/bin/env bash
# Bazel runs this before each build (.bazelrc). //web:commit reads the
# commit. Without a Git checkout the commit is empty.
set -euo pipefail
echo "STABLE_COMMIT $(git rev-parse --short=9 HEAD 2>/dev/null || true)"

# The Zig toolchain's cache, which .bazelrc lets the sandbox use: this
# script is what runs before the actions of every build.
mkdir -p /tmp/zig-cache /var/tmp/zig-cache
