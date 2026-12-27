#!/bin/bash
# Inside the Debian 13 VM development image. The capture process runs as the desktop user.
set -euo pipefail
cd "$(dirname "$0")"
wayland-scanner client-header wlr-screencopy-unstable-v1.xml frame.h
wayland-scanner private-code wlr-screencopy-unstable-v1.xml frame.c
cc -O2 -fPIC -c frame.c -o frame.o
c++ -std=c++17 -O2 -fPIC display.cpp frame.o -o tandem-display $(pkg-config --cflags --libs Qt5Gui wayland-client)
