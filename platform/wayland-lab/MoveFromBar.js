.pragma library

// After xdg_toplevel.move succeeds, the compositor may consume the button
// release. Cancel Qt 5's local grab so the next click reaches the controls.
function begin(view, bar) {
    if (!bar || !bar.enabled || !view.startSystemMove()) return
    bar.enabled = false
    Qt.callLater(function () { if (bar) bar.enabled = true })
}
