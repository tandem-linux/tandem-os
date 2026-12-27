#!/bin/sh
set -eu
cd "$(dirname "$0")"
exec ./apps/desktop/run.sh "$@"
