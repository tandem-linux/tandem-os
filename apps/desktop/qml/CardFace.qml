import QtQuick 2.15
import "WidgetData.js" as Data

Item {
    id:face
    property string kind:""
    property bool hovered:false
    readonly property var store:desk.widgets
    readonly property var meters:widgetBackend.system
    readonly property bool metric:["cpu","gpu","memory","storage","battery"].indexOf(kind)>=0
    readonly property real value: kind==="battery"?systemServices.batteryPercent:kind==="storage"?(meters.disk>=0?meters.disk:-1):meters[kind]>=0?meters[kind]:-1
    readonly property string info:{
        switch(kind){
        case "cpu":return value<0?"正在采样…":"处理器使用率"
        case "gpu":return value<0?"驱动未提供利用率":meters.device
        case "memory":return value<0?"无法读取 /proc/meminfo":meters.memoryAvailable.toFixed(1)+" / "+meters.memoryTotal.toFixed(1)+" GiB 可用"
        case "storage":return value<0?"无法读取卷信息":meters.available.toFixed(1)+" GiB 可用"
        case "battery":return systemServices.batteryStatus
        case "focus":return store.focusEnd?"专注中":store.pausedTime?"已暂停":"准备开始"
        case "media":return systemServices.mediaAvailable?systemServices.mediaArtist||systemServices.mediaPlayer:"打开支持 MPRIS 的播放器"
        case "photos":return face.store.albumStatus||(widgetBackend.folder?"未找到可用照片":"从本机选择相册")
        case "recent":return face.store.recentStatus
        case "news":return widgetBackend.feedStatus
        case "clipboard":return widgetBackend.recording?"已记住 "+widgetBackend.history.length+" 条文本 · 仅本次":"点击查看隐私设置"
        case "activity":return "暂无正在进行的活动"
        case "home":return widgetBackend.home.status
        case "wish":return "用一句话创建窗口或改造应用"
        case "world":return "点按选择显示城市"
        case "shortcuts":return "点按选择常用动作"
        default:return ""
        }
    }
    Loader {
        anchors.fill:parent
        sourceComponent:face.store.generated(face.kind)?custom:
            face.kind==="weather"?weather:face.kind==="calendar"?calendar:face.kind==="clock"?clock:
            face.kind==="photos"&&face.store.photoList.length?photo:
            face.kind==="note"?notes:face.kind===""?null:general
    }
    Component {
        id:custom
        Loader {
            source:"WishWidget.qml"
            onLoaded:item.docId=Qt.binding(function(){return face.kind})
        }
    }
    Component {
        id:weather
        Loader {
            sourceComponent:face.store.hasWeather?actual:missing
            Component {id:actual;WeatherScene {weather:face.store.weather;hovered:face.hovered}}
            Component {
                id:missing
                Rectangle {
                    radius:25
                    gradient:Gradient {
                        GradientStop {position:0;color:desk.dark?"#21344e":"#5089bf"}
                        GradientStop {position:1;color:desk.dark?"#415674":"#85b5d9"}
                    }
                    Rectangle {width:74;height:74;x:166;y:31;radius:37;color:"#16f2f8ff"}
                    Rectangle {width:104;height:104;x:151;y:16;radius:52;color:"#0df2f8ff"}
                    Rectangle {width:43;height:43;x:182;y:46;radius:22;color:"#42ffffff"}
                    Canvas {
                    anchors.fill:parent
                    property bool dark:desk.dark
                    onDarkChanged:requestPaint()
                    onPaint:{
                        var ctx=getContext("2d")
                        ctx.clearRect(0,0,width,height)
                        ctx.beginPath();ctx.roundedRect(0,0,width,height,25,25);ctx.clip()
                        ctx.fillStyle=dark?"#304566":"#6296bc"
                        ctx.beginPath();ctx.moveTo(0,116);ctx.bezierCurveTo(71,133,122,90,181,105)
                        ctx.bezierCurveTo(222,112,256,89,280,92);ctx.lineTo(280,150);ctx.lineTo(0,150);ctx.fill()
                        ctx.fillStyle=dark?"#243b5e":"#4e7ea7"
                        ctx.beginPath();ctx.moveTo(0,141);ctx.bezierCurveTo(96,90,147,159,280,99)
                        ctx.lineTo(280,150);ctx.lineTo(0,150);ctx.fill()
                    }
                }
                CardText {x:21;y:16;color:"white";font.pixelSize:18;text:face.store.weather.city}
                    CardText {x:20;y:37;color:"white";font.pixelSize:44;text:"—°"}
                    CardText {x:21;y:107;color:"white";font.pixelSize:15;text:face.store.noWeather}
                }
            }
        }
    }
    Component {
        id:calendar
        Item {
            Item {
                width:133;height:133;anchors.verticalCenter:parent.verticalCenter
                CardText {
                    x:14;y:11;color:desk.dark?"#ffac94":"#c64c37";font.pixelSize:13;font.weight:Font.DemiBold
                    text:Data.months[face.store.today.getMonth()]
                }
                CalendarGrid {
                    x:14;y:29;width:105;height:91
                    today:face.store.today;selected:face.store.today;reminders:face.store.tasks
                }
            }
            Column {
                visible:parent.width>200;x:150;anchors.verticalCenter:parent.verticalCenter;spacing:4
                CardText {text:face.store.today.getDate();font.pixelSize:38}
                CardText {width:106;wrapMode:Text.Wrap;maximumLineCount:2;text:face.store.nextReminder||"暂无提醒";color:desk.muted;font.pixelSize:12}
            }
        }
    }
    Component {
        id:clock
        Item {
            ClockFace {width:133;height:133;anchors.verticalCenter:parent.verticalCenter;zone:face.store.zone;now:face.store.now}
            Column {
                visible:parent.width>200;x:148;anchors.verticalCenter:parent.verticalCenter
                property var t:Data.zoneTime(face.store.now,face.store.zone)
                CardText {text:Data.zones[face.store.zone];color:desk.muted}
                CardText {text:Data.two(parent.t[0])+":"+Data.two(parent.t[1]);font.pixelSize:30}
            }
        }
    }
    Component {
        id:notes
        Rectangle {
            radius:25
            gradient:Gradient {GradientStop{position:0;color:"#4affcf51"} GradientStop{position:1;color:"#33fff2b8"}}
            CardText {x:19;y:15;text:"速记";font.pixelSize:15;font.weight:Font.DemiBold}
            CardText {x:19;y:42;width:234;maximumLineCount:4;wrapMode:Text.Wrap;text:face.store.note||"轻点开始书写"}
        }
    }
    Component {
        id:photo
        Item {
            Image {
                objectName:"widget-photo-image"
                width:242;height:125;anchors.centerIn:parent
                fillMode:Image.PreserveAspectFit;autoTransform:true;asynchronous:true;sourceSize.width:500;sourceSize.height:300
                source:face.store.photoList[face.store.photo]||""
            }
            WidgetsButton {visible:face.hovered&&face.store.photoList.length>1;x:226;y:102;width:30;height:30;radius:15;primary:true;text:"›";size:21;onClicked:face.store.nextPhoto(1)}
        }
    }
    Component {
        id:general
        Item {
            CardText {
                x:19;y:15;width:230;font.weight:Font.DemiBold;font.pixelSize:15
                text:face.kind==="tasks"?"今日提醒 · "+face.store.outstanding.length:face.store.label(face.kind)
            }
            CardGauge {
                x:182;y:70;width:80;height:48;kind:face.kind;opacity:.48
                visible:(face.kind==="tasks"&&!face.store.outstanding.length)||(face.kind==="news"&&!widgetBackend.articles.length)||
                        (face.kind==="activity"&&!desk.activities.length)||(face.kind==="recent"&&!face.store.recent.length)||
                        (face.kind==="home"&&!widgetBackend.home.configured)||face.kind==="photos"
            }
            Loader {
                x:19;y:44;width:240;height:90
                sourceComponent:face.metric?meter:face.kind==="focus"?focusTimer:
                    face.kind==="media"?music:face.kind==="world"?zones:
                    face.kind==="shortcuts"?actions:face.kind==="home"?home:
                    ["recent","news","activity","tasks"].indexOf(face.kind)>=0?list:basic
            }
        }
    }
    Component {
        id:meter
        Item {
            CardGauge {
                x:161;y:-5;width:80;height:48;kind:face.kind;value:face.value
                samples:face.meters[face.kind+"Samples"]||[]
            }
            CardText {y:-7;font.pixelSize:34;text:face.value>=0?face.value+"%":"—"}
            CardText {y:40;width:parent.width;color:desk.muted;text:face.info;font.pixelSize:13}
            CardProgress {y:72;width:parent.width;value:face.value/100}
        }
    }
    Component {
        id:focusTimer
        Item {
            CardText {y:-7;font.pixelSize:34;text:face.store.countdown}
            WidgetsButton {objectName:"focusToggle";y:4;anchors.right:parent.right;width:68;primary:true;text:face.store.focusEnd?"暂停":face.store.pausedTime?"继续":"开始";onClicked:face.store.toggleFocus()}
            CardText {y:40;width:parent.width;color:desk.muted;text:face.info;font.pixelSize:13}
            CardProgress {y:72;width:parent.width;value:face.store.focusActivity?face.store.focusActivity.progress:0}
        }
    }
    Component {
        id:music
        Item {
            Image {
                id:cover
                visible:!!systemServices.mediaArtUrl
                width:visible?45:0;height:45;fillMode:Image.PreserveAspectCrop;sourceSize.width:120;sourceSize.height:120;asynchronous:true
                source:systemServices.mediaArtUrl
            }
            Column {
                x:cover.width?55:0;width:parent.width-x
                CardText {width:parent.width;text:systemServices.mediaAvailable?systemServices.mediaTitle||systemServices.mediaPlayer:"未检测到播放器";font.pixelSize:15}
                CardText {width:parent.width;text:face.info;color:desk.muted;font.pixelSize:12}
            }
            MediaKeys {y:53;anchors.horizontalCenter:parent.horizontalCenter}
        }
    }
    Component {
        id:zones
        Row {
            spacing:8
            Repeater {
                model:face.store.world
                Column {
                    width:74;spacing:4;topPadding:10
                    property var t:Data.zoneTime(face.store.now,modelData)
                    CardText {color:desk.muted;font.pixelSize:13;text:Data.zones[modelData]}
                    CardText {font.pixelSize:22;text:Data.two(parent.t[0])+":"+Data.two(parent.t[1])}
                }
            }
            CardText {visible:!face.store.world.length;text:face.info;color:desk.muted}
        }
    }
    Component {
        id:actions
        Row {
            topPadding:11;spacing:6
            Repeater {
                model:face.store.actions
                WidgetsButton {width:76;height:60;radius:15;size:13;text:modelData;onClicked:face.store.run(modelData)}
            }
            CardText {visible:!face.store.actions.length;text:face.info;color:desk.muted}
        }
    }
    Component {
        id:home
        Column {
            spacing:6
            CardText {width:parent.width;font.pixelSize:20;text:widgetBackend.home.title||widgetBackend.home.entity||"Home Assistant"}
            CardText {width:parent.width;color:desk.muted;text:widgetBackend.home.state||face.info}
        }
    }
    Component {
        id:list
        Column {
            spacing:7
            readonly property var entries:face.kind==="tasks"?face.store.outstanding:face.kind==="recent"?face.store.recent:face.kind==="news"?widgetBackend.articles:desk.activities
            Repeater {
                model:parent.entries.slice(0,3)
                Row {
                    spacing:9
                    Rectangle {anchors.verticalCenter:parent.verticalCenter;width:8;height:8;radius:4;color:face.kind==="tasks"?"transparent":desk.accent;border.color:desk.accent;border.width:1.5}
                    CardText {objectName:face.kind==="recent"?"widget-recent-"+index:"";width:221;text:modelData.name||modelData.title||modelData.text||""}
                }
            }
            CardText {objectName:face.kind==="recent"?"widget-recent-status":"";visible:!parent.entries.length;width:parent.width;text:face.kind==="tasks"?"今天暂无提醒":face.info;color:desk.muted}
        }
    }
    Component {
        id:basic
        Column {
            topPadding:3;spacing:14
            CardText {objectName:face.kind==="photos"?"widget-photo-status":"";width:parent.width;color:desk.muted;text:face.info}
            WidgetsButton {
                primary:face.kind==="wish"
                text:face.kind==="wish"?"打开许愿画室":face.kind==="photos"?"选取文件夹":widgetBackend.recording?"管理记录":"隐私设置"
                onClicked:if(face.kind==="photos")widgetBackend.choosePhotos();else if(face.kind==="wish")face.store.run("新建许愿");else face.store.open(face.kind)
            }
        }
    }
}
