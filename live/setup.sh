#!/bin/sh
# Invoked only by tandem-live-setup.service in the diskless Live environment.
set -eu
export LC_ALL=C
test "$(id -u)" = 0
test "$(tty)" = /dev/tty1
test "$(findmnt -nr -M / -o FSTYPE)" = overlay
test "$(findmnt -nr -M /run/live/overlay -o FSTYPE)" = tmpfs
test "$(findmnt -nr -M /run/live/medium -o FSTYPE)" = iso9660
findmnt -nr -M /run/live/medium -O ro >/dev/null
test "$(wc -l </proc/swaps)" -eq 1
grep -qw nopersistence /proc/cmdline
printf '\033[2J\033[H'
cat <<'EOF'

   TANDEM LIVE

   Set a temporary password for tandem. Enter it twice.
   Use this password to log in and unlock the desktop.
   Nothing is echoed while typing. Use the US keyboard layout.

   Files and password disappear after shutdown.

EOF
# PAM handles both prompts directly on the active VT. No fallback account,
# password file, serial port, shell argument or log captures user input.
until passwd tandem; do
    printf '\nPlease try again.\n'
    sleep 1
done
printf '\033[2J\033[H'
