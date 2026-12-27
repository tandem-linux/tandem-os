import QtQuick 2.15

// Use the same title, window controls, photo and status bar as the Sway test.
Preview {
    compositorGlass: true
    Component.onCompleted: console.info("NATIVE glass", inset, radius, barHeight)
}
