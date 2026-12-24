#!/usr/bin/env bash
# Installs the real Yoga, and clones its sources for its own tests.
set -euo pipefail
cd "$(dirname "$0")"
pnpm install
[ -d .upstream/yoga ] || git clone -q --depth 1 --branch v3.2.1 https://github.com/facebook/yoga.git .upstream/yoga
