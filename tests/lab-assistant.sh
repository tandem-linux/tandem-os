#!/bin/bash
# Called only inside the isolated overlay created by tests/lab.sh.
declare -F ctl >/dev/null
prompt='找出差旅报销截图，整理成手记和核对清单'
enter_prompt() {
    ctl key ctrl shift k
    sleep 1
    mv -- "$(ctl capture)" "$out/assistant-open.png"
    if [[ $mode == assistant || $mode == inbox ]]; then
        # Activate the built-in two-output example, not a scripted text injection.
        ctl click 511 282
    else
        ctl exec bash -ec 'printf %s "$1" | wl-copy >/dev/null 2>&1' -- "$prompt"
        ctl key ctrl v
    fi
    sleep .7
    # Check the actual field using the throwaway guest's own clipboard.
    ctl exec bash -ec 'printf sentinel | wl-copy >/dev/null 2>&1'
    ctl key ctrl a
    sleep .3
    ctl key ctrl c
    sleep .4
    [[ $(ctl exec timeout 5 wl-paste -n) == "$prompt" ]] ||
        { echo "Assistant field did not contain the expected text." >&2; return 1; }
    ctl key end
    sleep .3
    mv -- "$(ctl capture)" "$out/assistant-prompt.png"
}

assistant_search() {
    enter_prompt
    click 934 190 1
    capture assistant-review
    # The UI must remain at the read approval without creating either output.
    # Check the actual visible folder instead of assuming the Analyze button
    # selected the right task. The crop uses this lab's fixed 1440x900 mode.
    sleep 2
    ctl exec bash -ec '
        set -o pipefail
        scope=$(grim -g "435,370 190x33" -s 3 - | tesseract stdin stdout -l eng --psm 7)
        printf "Visible request folder: %s\n" "$scope"
        [[ $scope == *Pictures* ]]
        if [[ -f .config/tandem/desktop.ini ]]; then
            ! grep -q -E "taskId|taskReceipt|taskStatus" .config/tandem/desktop.ini || exit 1
        fi
        sha256sum Pictures/*' | tee "$out/awaiting-approval.txt"
    tail -n 3 "$out/awaiting-approval.txt" | diff -u "$out/samples-before.sha256" -
    echo 'PASS Ctrl+Shift+K → example → Analyze → awaiting confirmation. No outputs created.'
}
