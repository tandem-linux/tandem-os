import QtQuick
import QtQuick.Controls
import QtQuick.Effects
import QtQuick.Window

// TandemOS Liquid Glass SDDM Greeter
// Synchronizes with all 6 curated TandemOS desktop themes via `theme.conf.user`.
Rectangle {
    id: screen
    width: Screen.width
    height: Screen.height
    color: activeTheme.bgFallback

    property date now: new Date()
    property bool busy: false
    property string warning: ""
    property string pending: ""
    property bool editingUser: false

    readonly property bool reportedCaps: !!keyboard.capsLock
    property bool capsReported: false
    property bool checkCase: false
    onReportedCapsChanged: {
        capsReported = true
        checkCase = false
    }
    Keys.onPressed: function(event) {
        if (event.key === Qt.Key_CapsLock && !event.isAutoRepeat && !screen.capsReported) {
            screen.checkCase = !screen.checkCase
        }
    }

    readonly property var themeOrder: [
        "daylight_porcelain",
        "frost_silver",
        "warm_alabaster",
        "blossom_mist",
        "celadon_jade",
        "obsidian_prism"
    ]

    readonly property var themes: ({
        "daylight_porcelain": {
            id: "daylight_porcelain",
            name: "晴空瓷白",
            dark: false,
            wallpaper: "wallpapers/daylight_porcelain.jpg",
            bgFallback: "#EAF1FA",
            ink: "#0F172A",
            inkSub: "#334155",
            inkMuted: "#5B6B82",
            glassFill: "#72EDF4FC",
            glassTopGlaze: "#4CFFFFFF",
            glassHover: "#A8FFFFFF",
            glassRim: "#EBFFFFFF",
            glassBorder: "#220F172A",
            fieldFill: "#B8FFFFFF",
            fieldBorder: "#280F172A",
            accent: "#2563EB",
            accentText: "#FFFFFF",
            accentSoft: "#222563EB",
            avatarTop: "#EAF3FF",
            avatarBottom: "#CFE2FF",
            danger: "#DC2626",
            veilTop: "#14FFFFFF",
            veilBottom: "#18DCE6F4"
        },
        "frost_silver": {
            id: "frost_silver",
            name: "雾岚银白",
            dark: false,
            wallpaper: "wallpapers/frost_silver.jpg",
            bgFallback: "#EEF1F6",
            ink: "#16181D",
            inkSub: "#454B57",
            inkMuted: "#68707E",
            glassFill: "#72EEF2F7",
            glassTopGlaze: "#50FFFFFF",
            glassHover: "#A8FFFFFF",
            glassRim: "#EBFFFFFF",
            glassBorder: "#2216181D",
            fieldFill: "#B8FFFFFF",
            fieldBorder: "#2816181D",
            accent: "#334155",
            accentText: "#FFFFFF",
            accentSoft: "#20334155",
            avatarTop: "#F1F4F8",
            avatarBottom: "#D6DEE9",
            danger: "#DC2626",
            veilTop: "#14FFFFFF",
            veilBottom: "#18E2E7EE"
        },
        "warm_alabaster": {
            id: "warm_alabaster",
            name: "暖雾羊脂",
            dark: false,
            wallpaper: "wallpapers/warm_alabaster.jpg",
            bgFallback: "#F8F2E7",
            ink: "#221C16",
            inkSub: "#52463B",
            inkMuted: "#75675A",
            glassFill: "#72FBF4E8",
            glassTopGlaze: "#50FFFDF8",
            glassHover: "#A8FFFDF8",
            glassRim: "#EBFFFDF8",
            glassBorder: "#22221C16",
            fieldFill: "#B8FFFDF8",
            fieldBorder: "#28221C16",
            accent: "#B86524",
            accentText: "#FFFFFF",
            accentSoft: "#22B86524",
            avatarTop: "#FDF5E8",
            avatarBottom: "#F0DAC0",
            danger: "#C9342B",
            veilTop: "#12FFFDF8",
            veilBottom: "#18EFE4D2"
        },
        "blossom_mist": {
            id: "blossom_mist",
            name: "樱雾霞光",
            dark: false,
            wallpaper: "wallpapers/blossom_mist.jpg",
            bgFallback: "#FAF0F5",
            ink: "#22161E",
            inkSub: "#543E4E",
            inkMuted: "#765F6F",
            glassFill: "#72FBF0F6",
            glassTopGlaze: "#50FFFBFD",
            glassHover: "#A8FFFBFD",
            glassRim: "#EBFFFBFD",
            glassBorder: "#2222161E",
            fieldFill: "#B8FFFBFD",
            fieldBorder: "#2822161E",
            accent: "#C44988",
            accentText: "#FFFFFF",
            accentSoft: "#22C44988",
            avatarTop: "#FDF0F6",
            avatarBottom: "#F4D0E2",
            danger: "#D93848",
            veilTop: "#12FFFBFD",
            veilBottom: "#18F0DCE7"
        },
        "celadon_jade": {
            id: "celadon_jade",
            name: "青瓷玉露",
            dark: false,
            wallpaper: "wallpapers/celadon_jade.jpg",
            bgFallback: "#ECF7F2",
            ink: "#13201C",
            inkSub: "#39524A",
            inkMuted: "#5A756C",
            glassFill: "#72EAF8F2",
            glassTopGlaze: "#50F8FFFC",
            glassHover: "#A8F8FFFC",
            glassRim: "#EBF8FFFC",
            glassBorder: "#2213201C",
            fieldFill: "#B8F8FFFC",
            fieldBorder: "#2813201C",
            accent: "#158668",
            accentText: "#FFFFFF",
            accentSoft: "#22158668",
            avatarTop: "#ECFAF4",
            avatarBottom: "#C5E8DA",
            danger: "#D93838",
            veilTop: "#12F8FFFC",
            veilBottom: "#18D8ECE4"
        },
        "obsidian_prism": {
            id: "obsidian_prism",
            name: "深海棱镜",
            dark: true,
            wallpaper: "wallpapers/obsidian_prism.jpg",
            bgFallback: "#0B1224",
            ink: "#F5F8FF",
            inkSub: "#C6D1E6",
            inkMuted: "#8F9DB8",
            glassFill: "#70131E36",
            glassTopGlaze: "#1EFFFFFF",
            glassHover: "#9A1D2D4D",
            glassRim: "#42FFFFFF",
            glassBorder: "#32FFFFFF",
            fieldFill: "#780B1326",
            fieldBorder: "#38FFFFFF",
            accent: "#6EA8FF",
            accentText: "#0A1429",
            accentSoft: "#346EA8FF",
            avatarTop: "#1E3056",
            avatarBottom: "#111C35",
            danger: "#FF8585",
            veilTop: "#28050B18",
            veilBottom: "#44040914"
        }
    })

    function resolveInitialTheme() {
        var raw = (config.Theme || "daylight_porcelain").toString().trim().toLowerCase()
        if (themes[raw]) return raw
        if (raw === "dark") return "obsidian_prism"
        if (raw === "light") return "daylight_porcelain"
        var h = now.getHours()
        return (h < 7 || h >= 19) ? "obsidian_prism" : "daylight_porcelain"
    }

    property string currentThemeId: resolveInitialTheme()
    readonly property var activeTheme: themes[currentThemeId] || themes["daylight_porcelain"]

    readonly property bool available: !busy && !pending
    readonly property real unit: Math.min(width / 420, height / 520, 1.25, Math.max(0.84, height / 940))
    readonly property bool narrow: width < 580

    function cycleTheme() {
        var idx = themeOrder.indexOf(currentThemeId)
        currentThemeId = themeOrder[(idx + 1) % themeOrder.length]
        focusInput()
    }

    function focusInput() {
        if (account.text.trim() && !editingUser) secret.forceActiveFocus()
        else account.forceActiveFocus()
    }

    function login() {
        if (!available) return
        if (!account.text.trim()) {
            editingUser = true
            account.forceActiveFocus()
            return
        }
        if (desktops.currentIndex < 0 || desktops.currentIndex >= desktops.count) {
            warning = "未找到可用会话"
            return
        }
        warning = ""
        busy = true
        sddm.login(account.text.trim(), secret.text, desktops.currentIndex)
        secret.clear()
    }

    function power(action) {
        if (busy) return
        secret.clear()
        if (!pending) {
            pending = action
            return
        }
        var approved = pending
        pending = ""
        focusInput()
        if (action !== "确认" + approved) return
        if (approved === "睡眠" && config.PowerMode !== "session-only" && sddm.canSuspend) sddm.suspend()
        else if (approved === "重新启动" && sddm.canReboot) sddm.reboot()
        else if (approved === "关机" && sddm.canPowerOff) sddm.powerOff()
    }

    function userInitial() {
        var t = account.text.trim()
        return t.length > 0 ? t.charAt(0).toUpperCase() : "T"
    }

    Timer {
        interval: 1000
        running: true
        repeat: true
        onTriggered: screen.now = new Date()
    }

    Shortcut {
        sequence: "Esc"
        enabled: !!screen.pending || screen.editingUser
        onActivated: {
            if (screen.pending) screen.power("取消")
            else {
                screen.editingUser = false
                screen.focusInput()
            }
        }
    }

    Connections {
        target: sddm
        function onLoginFailed() {
            screen.busy = false
            secret.clear()
            screen.warning = "密码不正确，请重试"
            screen.focusInput()
        }
        function onLoginSucceeded() {
            secret.clear()
        }
    }

    // Full-bleed studio Liquid Glass wallpaper for active theme
    Item {
        id: wallpaperLayer
        anchors.fill: parent
        Image {
            anchors.fill: parent
            fillMode: Image.PreserveAspectCrop
            smooth: true
            source: activeTheme.wallpaper
        }
        // Ultra-gentle atmospheric balance (zero heavy dark curtain on light themes)
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0.0; color: activeTheme.veilTop }
                GradientStop { position: 0.45; color: "transparent" }
                GradientStop { position: 1.0; color: activeTheme.veilBottom }
            }
        }
    }

    // Reusable real-time GPU frosted Liquid Glass surface using MultiEffect
    component GlassSurface: Item {
        id: gs
        property real radius: 18
        property color fillColor: activeTheme.glassFill
        property color borderColor: activeTheme.glassBorder
        property color rimColor: activeTheme.glassRim
        property int borderWidth: 1
        property real blurAmount: 0.72

        // Live screen-space coordinates for exact backdrop region sampling
        readonly property point scenePos: mapToItem(wallpaperLayer, 0, 0)

        Rectangle {
            id: clipMask
            anchors.fill: parent
            radius: gs.radius
            visible: false
            layer.enabled: true
        }

        ShaderEffectSource {
            id: backdropCrop
            anchors.fill: parent
            sourceItem: wallpaperLayer
            sourceRect: Qt.rect(gs.scenePos.x, gs.scenePos.y, gs.width, gs.height)
            live: true
            hideSource: false
            visible: false
        }

        MultiEffect {
            anchors.fill: parent
            source: backdropCrop
            blurEnabled: true
            blur: gs.blurAmount
            blurMax: 48
            saturation: activeTheme.dark ? 0.38 : 0.26
            maskEnabled: true
            maskSource: clipMask
            maskThresholdMin: 0.5
            maskSpreadAtMin: 1.0
        }

        // Translucent theme-adjacent glaze + top crystal sheen
        Rectangle {
            anchors.fill: parent
            radius: gs.radius
            color: gs.fillColor
            border.width: gs.borderWidth
            border.color: gs.borderColor

            Rectangle {
                anchors.fill: parent
                anchors.margins: 1
                radius: Math.max(0, gs.radius - 1)
                color: "transparent"
                border.width: 1
                border.color: gs.rimColor
                opacity: activeTheme.dark ? 0.42 : 0.82
            }

            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                height: Math.min(parent.height * 0.52, 42)
                radius: gs.radius
                gradient: Gradient {
                    GradientStop { position: 0.0; color: activeTheme.glassTopGlaze }
                    GradientStop { position: 1.0; color: "transparent" }
                }
            }
        }
    }

    component GlassPill: Button {
        id: pillBtn
        height: 34
        width: implicitContentWidth + 28
        opacity: enabled ? 1.0 : 0.48
        hoverEnabled: true

        background: GlassSurface {
            radius: pillBtn.height / 2
            fillColor: pillBtn.hovered || pillBtn.visualFocus ? activeTheme.glassHover : activeTheme.glassFill
            borderColor: pillBtn.visualFocus ? activeTheme.accent : activeTheme.glassBorder
            borderWidth: pillBtn.visualFocus ? 2 : 1
            blurAmount: 0.62
        }

        contentItem: Text {
            text: pillBtn.text
            textFormat: Text.PlainText
            color: activeTheme.ink
            font.family: "Inter"
            font.pixelSize: 13
            font.weight: Font.Medium
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
        }
    }

    // Subtle top-left TandemOS brand signature
    Row {
        anchors.left: parent.left
        anchors.leftMargin: 22
        anchors.top: parent.top
        anchors.topMargin: 18
        spacing: 8
        opacity: 0.78

        Canvas {
            width: 18
            height: 16
            anchors.verticalCenter: parent.verticalCenter
            onPaint: {
                var c = getContext("2d")
                c.clearRect(0, 0, width, height)
                c.strokeStyle = activeTheme.ink
                c.lineWidth = 2.0
                c.lineCap = "round"
                for (var i = 0; i < 3; i++) {
                    var x0 = 3 + i * 4.5
                    c.beginPath()
                    c.moveTo(x0 + 2.5, 2.5)
                    c.lineTo(x0 - 0.8, 13.5)
                    c.stroke()
                }
            }
            Connections {
                target: screen
                function onCurrentThemeIdChanged() { parent.requestPaint() }
            }
        }

        Text {
            text: "TandemOS"
            font.family: "Inter"
            font.pixelSize: 14
            font.weight: Font.DemiBold
            color: activeTheme.ink
            anchors.verticalCenter: parent.verticalCenter
        }
    }

    // Top-right theme switcher glass pill (cycles all 6 TandemOS themes)
    Button {
        id: themeBtn
        anchors.right: parent.right
        anchors.rightMargin: 20
        anchors.top: parent.top
        anchors.topMargin: 14
        height: 34
        width: themeRow.implicitWidth + 28
        padding: 0
        enabled: screen.available
        hoverEnabled: true
        onClicked: screen.cycleTheme()

        background: GlassSurface {
            radius: 17
            fillColor: themeBtn.hovered || themeBtn.visualFocus ? activeTheme.glassHover : activeTheme.glassFill
            borderColor: themeBtn.visualFocus ? activeTheme.accent : activeTheme.glassBorder
            blurAmount: 0.62
        }

        contentItem: Item {
            anchors.fill: parent
            Row {
                id: themeRow
                anchors.centerIn: parent
                spacing: 7
                Rectangle {
                    width: 8
                    height: 8
                    radius: 4
                    color: activeTheme.accent
                    anchors.verticalCenter: parent.verticalCenter
                }
                Text {
                    text: activeTheme.name
                    textFormat: Text.PlainText
                    font.family: "Inter"
                    font.pixelSize: 13
                    font.weight: Font.Medium
                    color: activeTheme.ink
                    anchors.verticalCenter: parent.verticalCenter
                }
            }
        }
    }

    // Editorial upper-center Clock & Date (Inter Display Light)
    Column {
        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.max(58, parent.height * 0.095)
        spacing: 2
        scale: screen.unit
        transformOrigin: Item.Top

        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            text: Qt.formatDate(screen.now, "M 月 d 日") + "  ·  星期" + "日一二三四五六"[screen.now.getDay()]
            font.family: "Inter"
            font.pixelSize: 18
            font.weight: Font.Medium
            color: activeTheme.inkSub
            style: activeTheme.dark ? Text.Raised : Text.Normal
            styleColor: "#40040914"
        }

        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            text: Qt.formatTime(screen.now, "hh:mm")
            font.family: "Inter Display"
            font.pixelSize: 112
            font.weight: Font.Light
            font.letterSpacing: -3.5
            color: activeTheme.ink
            style: activeTheme.dark ? Text.Raised : Text.Normal
            styleColor: "#48040914"
        }
    }

    // Hidden user list helper for resolving single-user default name
    ComboBox {
        id: users
        visible: false
        model: userModel
        textRole: "name"
    }

    // Lower-center floating Liquid Glass Auth Card
    Item {
        id: authAnchor
        width: 332
        height: 256
        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.min(parent.height - height - 76, Math.max(parent.height * 0.56, parent.height * 0.62 - height * 0.1))
        scale: screen.unit
        transformOrigin: Item.Center

        // Unclipped soft ambient drop shadow beneath the glass card
        Item {
            id: cardShadowPad
            anchors.fill: parent
            anchors.margins: -36
            visible: false
            layer.enabled: true
            Rectangle {
                x: 36
                y: 46
                width: authAnchor.width
                height: authAnchor.height
                radius: 28
                color: activeTheme.dark ? "#70000000" : "#1C0F172A"
            }
        }
        MultiEffect {
            anchors.fill: cardShadowPad
            source: cardShadowPad
            blurEnabled: true
            blur: 0.85
            blurMax: 44
        }

        GlassSurface {
            anchors.fill: parent
            radius: 28
            blurAmount: 0.84
        }

        Column {
            anchors.fill: parent
            anchors.topMargin: 24
            anchors.bottomMargin: 20
            anchors.leftMargin: 24
            anchors.rightMargin: 24
            spacing: 12

            // Sculpted Liquid Glass Monogram Avatar
            Item {
                width: 66
                height: 66
                anchors.horizontalCenter: parent.horizontalCenter

                Rectangle {
                    anchors.fill: parent
                    radius: 33
                    gradient: Gradient {
                        GradientStop { position: 0.0; color: activeTheme.avatarTop }
                        GradientStop { position: 1.0; color: activeTheme.avatarBottom }
                    }
                    border.width: 2
                    border.color: activeTheme.glassRim

                    // Inner accent sheen ring
                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: 3
                        radius: 30
                        color: "transparent"
                        border.width: 1
                        border.color: activeTheme.accentSoft
                    }

                    Text {
                        anchors.centerIn: parent
                        text: screen.userInitial()
                        font.family: "Inter Display"
                        font.pixelSize: 28
                        font.weight: Font.DemiBold
                        color: activeTheme.dark ? activeTheme.ink : activeTheme.accent
                    }
                }
            }

            // Account display / editable field
            TextField {
                id: account
                objectName: "account"
                width: parent.width
                height: 36
                enabled: screen.available
                maximumLength: 128
                selectByMouse: true
                placeholderText: "输入用户名"
                placeholderTextColor: activeTheme.inkMuted
                color: activeTheme.ink
                horizontalAlignment: (activeFocus || screen.editingUser) ? TextInput.AlignLeft : TextInput.AlignHCenter
                leftPadding: (activeFocus || screen.editingUser) ? 16 : 6
                rightPadding: 10
                font.family: "Inter"
                font.pixelSize: (activeFocus || screen.editingUser) ? 15 : 19
                font.weight: Font.DemiBold
                Accessible.name: "用户名"

                background: Rectangle {
                    radius: 18
                    visible: account.activeFocus || screen.editingUser || !account.text
                    color: activeTheme.fieldFill
                    border.width: account.activeFocus ? 2 : 1
                    border.color: account.activeFocus ? activeTheme.accent : activeTheme.fieldBorder
                }

                onTextEdited: {
                    secret.clear()
                    screen.warning = ""
                }
                onAccepted: {
                    if (text.trim()) {
                        screen.editingUser = false
                        secret.forceActiveFocus()
                    }
                }
                KeyNavigation.tab: secret
            }

            // Frosted Pill Password Input
            Rectangle {
                width: parent.width
                height: 44
                radius: 22
                color: activeTheme.fieldFill
                border.width: (secret.activeFocus || !!screen.warning) ? 2 : 1
                border.color: screen.warning ? activeTheme.danger : (secret.activeFocus ? activeTheme.accent : activeTheme.fieldBorder)

                // Minimalist vector padlock
                Canvas {
                    x: 15
                    y: 11
                    width: 22
                    height: 22
                    onPaint: {
                        var c = getContext("2d")
                        c.clearRect(0, 0, width, height)
                        c.strokeStyle = activeTheme.inkSub
                        c.lineWidth = 1.6
                        c.lineJoin = "round"
                        c.lineCap = "round"
                        c.beginPath()
                        c.arc(11, 8, 3.8, Math.PI, 2 * Math.PI)
                        c.lineTo(14.8, 10.5)
                        c.moveTo(7.2, 8)
                        c.lineTo(7.2, 10.5)
                        c.roundedRect(5.2, 10.5, 11.6, 8.6, 2.2, 2.2)
                        c.stroke()
                    }
                    Connections {
                        target: screen
                        function onCurrentThemeIdChanged() { parent.requestPaint() }
                    }
                }

                TextField {
                    id: secret
                    objectName: "password"
                    x: 42
                    width: parent.width - 86
                    height: 44
                    enabled: screen.available
                    echoMode: TextInput.Password
                    passwordMaskDelay: 0
                    inputMethodHints: Qt.ImhHiddenText | Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
                    padding: 4
                    color: activeTheme.ink
                    placeholderTextColor: activeTheme.inkMuted
                    font.family: "Inter"
                    font.pixelSize: 15
                    placeholderText: screen.busy ? "正在登录…" : "输入密码"
                    background: null
                    Accessible.name: "密码"
                    onTextEdited: screen.warning = ""
                    onAccepted: screen.login()
                    KeyNavigation.tab: desktops
                }

                Button {
                    id: submitBtn
                    x: parent.width - 40
                    y: 4
                    width: 36
                    height: 36
                    enabled: screen.available
                    hoverEnabled: true
                    Accessible.name: "登录"
                    onClicked: screen.login()

                    readonly property bool ready: secret.text.length > 0

                    background: Rectangle {
                        radius: 18
                        color: submitBtn.ready
                            ? activeTheme.accent
                            : (submitBtn.hovered || submitBtn.visualFocus ? activeTheme.accentSoft : "transparent")
                    }
                    contentItem: Text {
                        text: "→"
                        font.family: "Inter"
                        font.pixelSize: 17
                        font.weight: Font.DemiBold
                        color: submitBtn.ready ? activeTheme.accentText : activeTheme.inkSub
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                }
            }

            // Status / CapsLock / Error hint
            Text {
                width: parent.width
                height: 20
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                font.family: "Inter"
                font.pixelSize: 13
                font.weight: Font.Medium
                color: screen.warning ? activeTheme.danger : activeTheme.inkMuted
                text: screen.pending || screen.busy
                    ? ""
                    : screen.warning || (screen.reportedCaps
                        ? "大写锁定已开启"
                        : screen.checkCase
                            ? "请注意大小写"
                            : account.activeFocus
                                ? "输入用户名，按回车继续"
                                : "按回车键解锁")
            }
        }
    }

    // Bottom-left: Session badge / selector + Switch Account
    Row {
        x: 20
        y: parent.height - height - 16
        spacing: 8
        visible: !screen.pending

        ComboBox {
            id: desktops
            objectName: "sessions"
            width: Math.max(122, Math.min(screen.narrow ? 140 : 196, sessionMetrics.width + 44))
            height: 34
            model: sessionModel
            textRole: "name"
            enabled: screen.available && count > 1
            currentIndex: count > 0 && sessionModel.lastIndex >= 0 && sessionModel.lastIndex < count
                ? sessionModel.lastIndex : (count ? 0 : -1)
            Accessible.name: "桌面会话"

            TextMetrics {
                id: sessionMetrics
                font.family: "Inter"
                font.pixelSize: 13
                font.weight: Font.Medium
                text: desktops.displayText || "TandemOS"
            }

            background: GlassSurface {
                radius: 17
                fillColor: desktops.hovered || desktops.visualFocus ? activeTheme.glassHover : activeTheme.glassFill
                borderColor: desktops.visualFocus ? activeTheme.accent : activeTheme.glassBorder
                blurAmount: 0.62
            }

            indicator: Text {
                visible: desktops.count > 1
                x: parent.width - 22
                anchors.verticalCenter: parent.verticalCenter
                text: "⌄"
                color: activeTheme.inkSub
                font.pixelSize: 14
            }

            contentItem: Text {
                leftPadding: 14
                rightPadding: desktops.count > 1 ? 26 : 14
                verticalAlignment: Text.AlignVCenter
                horizontalAlignment: desktops.count > 1 ? Text.AlignLeft : Text.AlignHCenter
                text: desktops.displayText || "TandemOS"
                textFormat: Text.PlainText
                color: activeTheme.ink
                elide: Text.ElideRight
                font.family: "Inter"
                font.pixelSize: 13
                font.weight: Font.Medium
            }

            onActivated: screen.focusInput()
            KeyNavigation.tab: account
        }

        GlassPill {
            visible: !screen.narrow
            enabled: screen.available
            text: "切换账户"
            onClicked: {
                secret.clear()
                account.clear()
                screen.warning = ""
                screen.editingUser = true
                account.forceActiveFocus()
            }
        }
    }

    // Bottom-right: Power controls (with confirmation bar)
    Row {
        anchors.right: parent.right
        anchors.rightMargin: screen.pending ? (parent.width - width) / 2 : 20
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 16
        spacing: 8

        Repeater {
            model: screen.pending
                ? ["取消", "确认" + screen.pending]
                : (config.PowerMode === "session-only" ? ["重新启动", "关机"] : ["睡眠", "重新启动", "关机"])

            GlassPill {
                text: modelData
                enabled: !screen.busy && (!!screen.pending ||
                    (text === "睡眠" ? sddm.canSuspend : text === "重新启动" ? sddm.canReboot : sddm.canPowerOff))
                onClicked: screen.power(text)
            }
        }
    }

    Component.onCompleted: {
        account.text = userModel.lastUser || (users.count === 1 ? users.textAt(0) : "")
        focusInput()
    }
}
