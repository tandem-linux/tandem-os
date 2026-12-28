import QtQuick
import QtQuick.Window

// Only foreground controls can request an external window. The login
// launcher accepts a fixed blank page, a feed row or the weather source.
Item {
    id: links
    visible:false
    readonly property var login:desk.loginDesktop && typeof loginPreferences!=="undefined"?loginPreferences:null
    readonly property bool installed:!!login && login.hasBrowser
    readonly property bool foreground:desk.ready && Window.active && !desk.inWelcome &&
        !desk.requestedPower && !systemServices.locked
    property Item source:null
    // A finder is a FocusScope. Its child may lose focus while the scope stays active.
    readonly property Item focused:Window.activeFocusItem
    onFocusedChanged:cancel()

    function cancel(){
        if(!source)return
        unwatch()
        if(login)login.cancelBrowser()
    }
    function unwatch(){
        if(!source)return
        source.enabledChanged.disconnect(cancel)
        source.visibleChanged.disconnect(cancel)
        source=null
    }
    function watch(item){
        cancel()
        source=item
        source.enabledChanged.connect(cancel)
        source.visibleChanged.connect(cancel)
    }
    function openBrowser(finder){
        if(!installed || !foreground || !finder.visible || !finder.activeFocus ||
           (desk.panel!=="launcher" && desk.panel!=="search"))return
        watch(finder)
        login.openBrowser(finder)
    }
    function visit(button,index){
        if(!foreground || !button.visible || !button.enabled)return
        button.forceActiveFocus()
        if(!button.activeFocus)return
        if(widgetBackend.offline)return desk.toast("离线模式下不能打开网页。")
        var weather=index===undefined
        if(desk.loginDesktop){
            if(!installed)return desk.toast("打开网页需要安装 Firefox ESR。")
            watch(button)
            if(weather)login.openWeather(button)
            else login.openArticle(button,index)
            return
        }
        var row=weather?null:widgetBackend.articles[index]
        var url=weather?"https://open-meteo.com/":row && row.link
        if(!url || !Qt.openUrlExternally(url))desk.toast("无法打开网页，请检查默认浏览器。")
    }

    onForegroundChanged:if(!foreground)cancel()
    Connections {
        target:desk
        function onSpaceIndexChanged(){links.cancel()}
        function onPanelChanged(){links.cancel()}
    }
    Connections {
        target:systemServices
        function onTaskSessionInvalidated(){links.cancel()}
    }
    Connections {
        target:links.login
        function onBrowserOpening(){
            // The Sway switch will move focus away from the approved source.
            links.unwatch()
            if(desk.panel==="launcher" || desk.panel==="search")desk.dismiss()
        }
        function onBrowserUnavailable(){
            links.unwatch()
            if(!systemServices.locked)desk.toast(links.login.browserRunning?
                "Firefox 已打开，按 Ctrl + Alt + Home / End 切换工作区。":"无法打开 Firefox 浏览器，请检查登录会话和浏览器安装。")
        }
    }
}
