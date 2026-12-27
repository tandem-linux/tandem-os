import QtQuick 2.15

// Two real previews. Only the private compositor placement tag and dimensions
// are overridden. The normal previewSlot mapping selects the two photos.
NativeGlass {
    readonly property bool smallOutput: initialScreenSize.width === 1024 && initialScreenSize.height === 540
    width: smallOutput ? (previewSlot === 2 ? 644 : 620) : (previewSlot === 2 ? 908 : 826)
    height: smallOutput ? (previewSlot === 2 ? 388 : 374) : (previewSlot === 2 ? 580 : 452)
    Component.onCompleted: {
        nativeView.title = previewSlot === 2 ? "TandemLower" : "TandemUpper"
        console.info("OVERLAP photo", photo)
    }
}
