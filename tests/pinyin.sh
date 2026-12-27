#!/bin/bash
# Source only after booting a fresh development overlay. The isolated guest
# clipboard contains synthetic test data and is never shared with the host.
set -euo pipefail
declare -F ctl >/dev/null
out=$(cat "$state/path")
exec > >(tee "$out/pinyin-test.log") 2>&1
ctl check
ctl info
ctl exec pgrep -ax fcitx5
ctl exec env QT_QPA_PLATFORM=wayland tandem-gl-probe
ctl exec test -x /usr/bin/wl-paste
ctl key ctrl k
sleep .9
[[ $(ctl exec fcitx5-remote -n) == keyboard-us ]]
ctl key ctrl spc
sleep .7
[[ $(ctl exec fcitx5-remote -n) == pinyin ]]
for key in w e n j i a n; do ctl key "$key"; sleep .2; done
sleep .6
mv -- "$(ctl capture)" "$out/pinyin-candidates.png"
ctl key spc
sleep .8
mv -- "$(ctl capture)" "$out/pinyin-committed.png"
ctl key ctrl spc
sleep .7
[[ $(ctl exec fcitx5-remote -n) == keyboard-us ]]
ctl key ctrl a
sleep .3
ctl key ctrl c
sleep .4
[[ $(ctl exec timeout 5 wl-paste -n) == 文件 ]]
echo 'PASS Fcitx5: keyboard-us → pinyin → wenjian → 文件 → keyboard-us'
