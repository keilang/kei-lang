#!/bin/sh
# Kept for compatibility: see bench/bench.py.
cd "$(dirname "$0")/.." && exec python3 bench/bench.py --refs "$@"
