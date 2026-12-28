import QtQuick
import QtTest
import "../qml"

Item {
    id:desk
    width:400;height:300
    property bool loginDesktop:true
    property bool ready:true
    property bool inWelcome:false
    property string requestedPower:""
    property string panel:""
    property int spaceIndex:0
    property string message:""
    function toast(text){message=text}
    function dismiss(){desk.forceActiveFocus();panel=""}
    QtObject {
        id:systemServices
        property bool locked:false
        signal taskSessionInvalidated()
    }
    QtObject {
        id:widgetBackend
        property bool offline:false
    }
    QtObject {
        id:loginPreferences
        property bool hasBrowser:true
        property bool browserRunning:false
        property string request:""
        property int stops:0
        signal browserOpening()
        signal browserUnavailable()
        function openBrowser(source){request=source===finder?"blank":"unexpected"}
        function openArticle(source,index){request=source===button && source.activeFocus?"row "+index:"unexpected"}
        function openWeather(source){request=source===button && source.activeFocus?"weather":"unexpected"}
        function cancelBrowser(){stops++}
    }
    Item {id:button}
    FocusScope {id:finder}
    BrowserLinks {id:links}
    TestCase {
        name:"BrowserLinks"
        when:windowShown
        function init(){
            links.cancel()
            desk.loginDesktop=true;desk.inWelcome=false;desk.dismiss()
            button.visible=true;systemServices.locked=false;widgetBackend.offline=false
            loginPreferences.hasBrowser=true;loginPreferences.request="";loginPreferences.stops=0
            loginPreferences.browserRunning=false
            desk.message=""
            tryCompare(links,"foreground",true)
        }
        function test_launcher(){
            desk.panel="launcher"
            links.openBrowser(finder)
            compare(loginPreferences.request,"")
            finder.forceActiveFocus()
            links.openBrowser(finder)
            compare(loginPreferences.request,"blank")
            compare(desk.panel,"launcher")
            loginPreferences.browserOpening()
            compare(desk.panel,"")
            compare(loginPreferences.stops,0)
        }
        function test_takeover(){
            links.visit(button,2)
            compare(loginPreferences.request,"row 2")
            desk.forceActiveFocus()
            compare(loginPreferences.stops,1)
            links.visit(button)
            compare(loginPreferences.request,"weather")
            desk.spaceIndex++
            compare(loginPreferences.stops,2)
            links.visit(button,0)
            button.visible=false
            compare(loginPreferences.stops,3)
            button.visible=true
            links.visit(button)
            systemServices.locked=true
            compare(loginPreferences.stops,4)
            links.visit(button,4)
            compare(loginPreferences.request,"weather")
        }
        function test_running(){
            loginPreferences.browserRunning=true
            loginPreferences.browserUnavailable()
            verify(desk.message.includes("Home / End"))
            desk.message=""
            systemServices.locked=true
            loginPreferences.browserUnavailable()
            compare(desk.message,"")
        }
        function test_unavailable(){
            loginPreferences.hasBrowser=false
            links.visit(button,1)
            verify(desk.message.indexOf("Firefox")>=0)
            compare(loginPreferences.request,"")
            loginPreferences.hasBrowser=true
            desk.inWelcome=true
            links.visit(button)
            compare(loginPreferences.request,"")
            desk.inWelcome=false
            widgetBackend.offline=true
            links.visit(button)
            verify(desk.message.indexOf("离线")>=0)
            compare(loginPreferences.request,"")
            desk.loginDesktop=false
            verify(!links.installed)
            desk.panel="search";finder.forceActiveFocus()
            links.openBrowser(finder)
            compare(loginPreferences.request,"")
        }
    }
}
