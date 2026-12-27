import QtQuick 2.15
import QtQuick.Controls 2.15
import "WidgetData.js" as Data

Loader {
    id:panel
    property string kind:""
    readonly property var store:desk.widgets
    readonly property var home:widgetBackend.home
    readonly property var meters:widgetBackend.system
    sourceComponent:{
        switch(kind){
        case "calendar":case "tasks":return planner
        case "weather":return weather
        case "note":return notes
        case "clock":case "world":return zones
        case "photos":return gallery
        case "battery":case "cpu":case "gpu":case "memory":case "storage":return metrics
        case "media":return playback
        case "focus":return timer
        case "shortcuts":return shortcuts
        case "recent":return recent
        case "activity":return activity
        case "clipboard":return clipboard
        case "home":return house
        case "news":return news
        case "wish":return wish
        default:return null
        }
    }
    Component {id:planner;WidgetsPlanner {widgets:panel.store;full:panel.kind==="calendar"}}
    Component {
        id:weather
        Column {
            spacing:12
            Component.onCompleted:{panel.store.weatherViews++;if(!panel.store.hasWeather&&!panel.store.weather.busy)panel.store.weather.update(false)}
            Component.onDestruction:if(panel.store)panel.store.weatherViews--
            Row {
                spacing:10
                WidgetsButton {objectName:"widgetCity";text:panel.store.weather.city+"   ⌄";width:110;onClicked:cities.visible=!cities.visible}
                WidgetsButton {text:panel.store.weather.busy?"获取中":"刷新";enabled:!panel.store.weather.busy&&!widgetBackend.offline;onClicked:panel.store.weather.update(true)}
            }
            ListView {
                id:cities;visible:false;width:parent.width;height:240;clip:true;model:Data.cities;boundsBehavior:Flickable.StopAtBounds
                ScrollBar.vertical:ScrollBar{}
                delegate:WidgetsButton {
                    text:modelData;width:ListView.view.width;height:38;size:15;flat:true;alignment:Text.AlignLeft
                    selected:panel.store.weather.city===modelData
                    onClicked:{
                        panel.store.weather.city=modelData
                        panel.store.persist();panel.store.weather.update(false);cities.visible=false
                    }
                }
            }
            Loader {
                width:parent.width;active:panel.store.hasWeather
                sourceComponent:Component {WeatherDetail {weather:panel.store.weather}}
            }
            CardText {width:parent.width;visible:!panel.store.hasWeather;color:desk.muted;text:panel.store.weatherSummary}
        }
    }
    Component {
        id:notes
        Rectangle {
            implicitHeight:222;radius:12;color:desk.paper;border.color:desk.line
            Flickable {
                anchors.fill:parent;anchors.margins:7;clip:true
                TextArea.flickable:TextArea {
                    id:notepad;objectName:"widgetNote"
                    wrapMode:TextEdit.Wrap;color:desk.ink;font.pixelSize:15
                    selectByMouse:true;textFormat:TextEdit.PlainText
                    placeholderText:"随手记下灵感…";placeholderTextColor:desk.muted
                    text:panel.store.note
                    onTextChanged:if(text!==panel.store.note){panel.store.note=text;panel.store.persist()}
                }
                ScrollBar.vertical:ScrollBar{}
            }
        }
    }
    Component {
        id:zones
        Column {
            spacing:3
            CardText {visible:panel.kind==="world";width:parent.width;color:desk.muted;text:"最多显示三个城市，按选择顺序排列。"}
            Repeater {
                model:Data.zones
                WidgetsButton {
                    text:modelData;width:parent.width;height:42;flat:true;size:15;alignment:Text.AlignLeft
                    selected:panel.kind==="clock"?index===panel.store.zone:panel.store.world.indexOf(index)>=0
                    objectName:"zone-"+index
                    onClicked:{
                        if(panel.kind==="world")panel.store.toggleChoice("world",index)
                        else {panel.store.zone=index;panel.store.persist()}
                    }
                    CardText {
                        anchors.right:parent.right;anchors.rightMargin:12;anchors.verticalCenter:parent.verticalCenter;color:desk.muted
                        property var parts:Data.zoneTime(panel.store.now,index)
                        text:(parent.selected?"✓    ":"")+Data.two(parts[0])+":"+Data.two(parts[1])
                    }
                }
            }
        }
    }
    Component {
        id:gallery
        Column {
            spacing:12
            CardText {width:parent.width;color:desk.muted;text:panel.store.albumQuery?"索引相册 · "+panel.store.albumQuery:widgetBackend.folder||"选择本机照片文件夹，图片仅在这台设备上读取。";wrapMode:Text.Wrap}
            Image {
                width:parent.width;height:228;visible:panel.store.photoList.length>0;asynchronous:true;autoTransform:true
                source:panel.store.photoList[panel.store.photo]||"";sourceSize.width:900;sourceSize.height:540;fillMode:Image.PreserveAspectFit
            }
            CardText {objectName:"panel-photo-status";visible:!!(widgetBackend.folder||panel.store.albumQuery)&&!panel.store.photoList.length;text:panel.store.albumStatus||"未找到可读取的 JPG、PNG 或 WebP 照片。";width:parent.width;wrapMode:Text.Wrap}
            Row {
                spacing:10;visible:panel.store.photoList.length>0
                WidgetsButton {text:"‹";size:20;width:35;onClicked:panel.store.nextPhoto(-1)}
                CardText {anchors.verticalCenter:parent.verticalCenter;text:(panel.store.photo+1)+" / "+panel.store.photoList.length}
                WidgetsButton {objectName:"nextPhoto";text:"›";size:20;width:35;onClicked:panel.store.nextPhoto(1)}
                WidgetsButton {text:panel.store.slides?"暂停轮播":"自动轮播";onClicked:{panel.store.slides=!panel.store.slides;panel.store.persist()}}
            }
            Row {
                spacing:10
                WidgetsButton {objectName:"choosePhotos";text:"选择文件夹";primary:true;onClicked:widgetBackend.choosePhotos()}
                WidgetsButton {text:"重新读取";visible:panel.store.albumQuery?panel.store.indexOnline:!!widgetBackend.folder;onClicked:if(panel.store.albumQuery)panel.store.loadAlbum();else widgetBackend.loadPhotos(widgetBackend.folder)}
                WidgetsButton {text:"移除";visible:!!widgetBackend.folder||!!panel.store.albumQuery;onClicked:{panel.store.useAlbum("");widgetBackend.loadPhotos("")}}
            }
        }
    }
    Component {
        id:metrics
        Column {
            spacing:12
            Component.onCompleted:panel.store.sensorViews++
            Component.onDestruction:if(panel.store)panel.store.sensorViews--
            Repeater {
                model:["cpu","gpu","memory","storage","battery"]
                Rectangle {
                    // Keep the close button stationary when the second sample
                    // arrives or the GPU driver goes offline during a click.
                    readonly property bool plotsHistory:["cpu","gpu","memory"].indexOf(modelData)>=0
                    width:parent.width;height:plotsHistory?121:85;radius:15
                    color:modelData===panel.kind?desk.hover:"transparent"
                    property real reading:modelData==="battery"?systemServices.batteryPercent:Number(panel.meters[modelData==="storage"?"disk":modelData])
                    CardText {x:13;y:8;font.weight:Font.DemiBold;text:panel.store.label(modelData)}
                    CardText {anchors.right:parent.right;anchors.rightMargin:14;y:8;text:parent.reading>=0?parent.reading+"%":"—"}
                    CardGauge {
                        id:trend;x:13;y:77;width:parent.width-26;height:33;kind:modelData
                        graphOnly:true;samples:panel.meters[modelData+"Samples"]||[]
                        visible:samples.length>=2
                        objectName:"history-"+modelData
                    }
                    CardText {
                        x:13;y:80;visible:parent.plotsHistory&&!trend.visible
                        font.pixelSize:12;color:desk.muted
                        text:modelData==="gpu"&&parent.reading<0?"暂无曲线":"等待有效采样…"
                    }
                    CardProgress {x:13;y:36;width:parent.width-26;value:parent.reading>=0?parent.reading/100:0}
                    CardText {
                        x:13;y:51;width:parent.width-26;color:desk.muted;font.pixelSize:13
                        text:{
                            var m=panel.meters
                            switch(modelData){
                            case "battery":return systemServices.batteryStatus
                            case "cpu":return m.cpu>=0?"全核使用率 · 每 1.8 秒采样":"正在读取 /proc/stat"
                            case "memory":return m.memory>=0?"可用 "+m.memoryAvailable.toFixed(1)+" / "+m.memoryTotal.toFixed(1)+" GiB  ·  /proc/meminfo":"无法读取 /proc/meminfo"
                            case "gpu":return m.gpu>=0?m.device:(m.device||"系统")+" 未提供 GPU 利用率"
                            default:return m.disk>=0?m.volume+" · 可用 "+m.available.toFixed(1)+" / "+m.capacity.toFixed(1)+" GiB":"无法读取主目录所在卷"
                            }
                        }
                    }
                }
            }
            WidgetsButton {text:"刷新设备状态";onClicked:{systemServices.refresh();widgetBackend.sample()}}
        }
    }
    Component {
        id:playback
        Column {
            spacing:12
            Image {
                anchors.horizontalCenter:parent.horizontalCenter;visible:!!systemServices.mediaArtUrl
                source:systemServices.mediaArtUrl;width:160;height:160;sourceSize.width:320;sourceSize.height:320;fillMode:Image.PreserveAspectFit
            }
            CardText {text:systemServices.mediaAvailable?systemServices.mediaTitle||"未提供曲目名称":"未检测到播放器";width:parent.width;font.pixelSize:18;font.weight:Font.DemiBold}
            CardText {text:systemServices.mediaAvailable?[systemServices.mediaArtist,systemServices.mediaAlbum,systemServices.mediaPlayer].filter(function(s){return s}).join("  ·  "):"打开支持 MPRIS 的播放器后，就能在这里控制播放。";width:parent.width;color:desk.muted;wrapMode:Text.Wrap}
            MediaKeys {anchors.horizontalCenter:parent.horizontalCenter}
            WidgetsButton {text:"刷新播放器";flat:true;onClicked:systemServices.refresh()}
        }
    }
    Component {
        id:timer
        Column {
            spacing:16
            CardText {font.pixelSize:51;anchors.horizontalCenter:parent.horizontalCenter;text:panel.store.countdown}
            CardProgress {width:parent.width;value:panel.store.focusActivity?panel.store.focusActivity.progress:0}
            Row {
                spacing:6;anchors.horizontalCenter:parent.horizontalCenter
                Repeater {
                    model:[5,15,25,45,60]
                    WidgetsButton {
                        text:modelData+" 分";width:56;size:13
                        selected:panel.store.focusMinutes===modelData
                        enabled:!panel.store.focusEnd&&!panel.store.pausedTime;opacity:enabled?1:.6
                        onClicked:panel.store.setFocus(modelData)
                    }
                }
            }
            Row {
                spacing:12;anchors.horizontalCenter:parent.horizontalCenter
                WidgetsButton {objectName:"focusStart";primary:true;text:panel.store.focusEnd?"暂停":panel.store.pausedTime?"继续":"开始专注";width:115;onClicked:panel.store.toggleFocus()}
                WidgetsButton {objectName:"focusReset";text:"重置";onClicked:panel.store.setFocus(panel.store.focusMinutes)}
            }
        }
    }
    Component {
        id:shortcuts
        Column {
            spacing:5
            CardText {text:"选择最多三个桌面动作。";color:desk.muted}
            Repeater {
                model:panel.store.choices
                Row {
                    width:parent.width;spacing:5
                    WidgetsButton {
                        objectName:"shortcut-"+index
                        selected:panel.store.actions.indexOf(modelData)>=0
                        alignment:Text.AlignLeft;text:(selected?"✓   ":"     ")+modelData;width:parent.width-71
                        onClicked:panel.store.toggleChoice("actions",modelData)
                    }
                    WidgetsButton {text:"运行";width:66;flat:true;onClicked:panel.store.run(modelData)}
                }
            }
        }
    }
    Component {
        id:recent
        Column {
            spacing:6
            CardText {objectName:"panel-recent-status";visible:!panel.store.recent.length;width:parent.width;color:desk.muted;text:panel.store.recentStatus}
            Repeater {
                model:panel.store.recent
                WidgetsButton {
                    width:parent.width;alignment:Text.AlignLeft;text:modelData.name;flat:true;objectName:"recent-"+index
                    onClicked:panel.store.openRecent(modelData)
                }
            }
            WidgetsButton {text:"查看全部";onClicked:{var host=desk;panel.store.dismiss();host.showApp("files","recent")}}
        }
    }
    Component {
        id:activity
        Column {
            spacing:8
            CardText {visible:!desk.activities.length;color:desk.muted;text:"暂无正在进行的活动"}
            Repeater {
                model:desk.activities
                WidgetsButton {
                    width:parent.width;height:76;radius:14;objectName:"activity-"+index;accessibleName:modelData.title
                    CardText {x:13;y:8;width:parent.width-26;text:modelData.title;font.weight:Font.DemiBold}
                    CardText {x:13;y:32;width:parent.width-26;text:modelData.text;color:desk.muted}
                    CardProgress {x:13;y:59;width:parent.width-26;visible:modelData.progress>=0;value:modelData.progress}
                    onClicked:{var host=desk,item=modelData;panel.store.dismiss();host.followActivity(item)}
                }
            }
        }
    }
    Component {
        id:clipboard
        Column {
            spacing:11
            CardText {
                width:parent.width;wrapMode:Text.Wrap;color:desk.muted
                text:"仅在主动开启后记录新复制的短文本。最近 8 条仅保存在内存，关闭记录或退出即清空。已过滤部分敏感标记，仍请在复制隐私内容前关闭记录。"
            }
            Row {
                spacing:8
                WidgetsButton {objectName:"clipboardEnable";text:widgetBackend.recording?"关闭并清空":"本次开启记录";primary:!widgetBackend.recording;onClicked:widgetBackend.record(!widgetBackend.recording)}
                WidgetsButton {visible:widgetBackend.recording;text:"清空历史";onClicked:widgetBackend.eraseHistory()}
            }
            CardText {visible:widgetBackend.recording;text:"已记录 "+widgetBackend.history.length+" 条";color:desk.muted}
            WidgetsButton {id:reveal;visible:widgetBackend.recording&&widgetBackend.history.length>0;text:selected?"隐藏文本":"查看文本";onClicked:selected=!selected;onVisibleChanged:if(!visible)selected=false}
            Repeater {
                model:reveal.selected?widgetBackend.history:[]
                WidgetsButton {width:parent.width;alignment:Text.AlignLeft;text:modelData;onClicked:{var host=desk;widgetBackend.copyHistory(index);host.toast("已复制到剪贴板")}}
            }
        }
    }
    Component {
        id:house
        Column {
            spacing:11
            CardText {text:panel.home.title||"Home Assistant";width:parent.width;font.pixelSize:18}
            CardText {width:parent.width;wrapMode:Text.Wrap;color:desk.muted;text:(panel.home.state?panel.home.state+"  ·  ":"")+panel.home.status}
            Row {
                visible:panel.home.configured;spacing:7;enabled:!panel.home.busy
                WidgetsButton {objectName:"homeToggle";visible:panel.home.switchable;primary:true;text:panel.home.state==="on"?"关闭设备":"开启设备";onClicked:widgetBackend.toggleHome()}
                WidgetsButton {text:"刷新";onClicked:widgetBackend.refreshHome()}
                WidgetsButton {text:"断开";onClicked:widgetBackend.disconnectHome()}
            }
            CardText {width:parent.width;wrapMode:Text.Wrap;color:desk.muted;text:"连接自己的 Home Assistant 服务。令牌只在本次会话内使用，不写入设置。仅灯和开关允许控制。"}
            CardField {id:address;objectName:"homeURL";placeholderText:"HTTPS 服务根地址";text:panel.home.url}
            CardField {id:entity;objectName:"homeEntity";placeholderText:"实体 ID，例如 light.office";text:panel.home.entity}
            CardField {id:secret;objectName:"homeToken";placeholderText:"长期访问令牌";echoMode:TextInput.Password;maximumLength:4096;inputMethodHints:Qt.ImhSensitiveData|Qt.ImhNoPredictiveText|Qt.ImhHiddenText}
            WidgetsButton {
                objectName:"homeConnect";text:"连接服务";enabled:!panel.home.busy&&!!secret.text;opacity:enabled?1:.5
                onClicked:{widgetBackend.configureHome(address.text,entity.text,secret.text);secret.clear()}
            }
        }
    }
    Component {
        id:news
        Column {
            spacing:10
            CardText {text:"输入公开的 HTTPS 订阅源，地址会保存在本机。";color:desk.muted;width:parent.width;wrapMode:Text.Wrap}
            CardField {id:feed;objectName:"rssURL";text:panel.store.feed;placeholderText:"RSS 或 Atom 订阅地址"}
            Row {
                spacing:8
                WidgetsButton {
                    readonly property bool sameSource: !!panel.store.feed && panel.store.feed===feed.text.trim()
                    objectName:"rssRefresh";text:sameSource?(widgetBackend.loading?"获取中":"刷新"):"订阅";primary:true
                    enabled:!sameSource||!widgetBackend.loading
                    onClicked:{
                        var address=feed.text.trim()
                        if(!widgetBackend.publicFeed(address)){desk.toast("请使用不含凭据的 HTTPS 公开订阅地址");return}
                        panel.store.feed=address;widgetBackend.subscribe(address);panel.store.persist()
                    }
                }
                WidgetsButton {text:"取消订阅";visible:!!panel.store.feed;onClicked:{feed.clear();panel.store.feed="";widgetBackend.subscribe("");panel.store.persist()}}
            }
            CardText {width:parent.width;wrapMode:Text.Wrap;text:widgetBackend.feedStatus;color:desk.muted}
            Repeater {
                model:widgetBackend.articles
                WidgetsButton {
                    id:article;objectName:"rss-article-"+index
                    width:parent.width;alignment:Text.AlignLeft;text:modelData.title;flat:true;enabled:!!modelData.link
                    onClicked:desk.browserLinks.visit(article,index)
                }
            }
        }
    }
    Component {
        id:wish
        Column {
            spacing:12
            CardText {width:parent.width;wrapMode:Text.Wrap;color:desk.muted;text:"描述想做的事情，在许愿画室中创建，再将结果固定到桌面。"}
            CardField {id:prompt;objectName:"widgetWish";placeholderText:"描述你想要的窗口…"}
            WidgetsButton {
                objectName:"openWish";text:"在画室中继续";primary:true
                onClicked:{var text=prompt.text,wishes=desk.wishes;panel.store.run("新建许愿");wishes.draft=text}
            }
            Repeater {
                model:desk.wishes.documents
                WidgetsButton {
                    width:parent.width;text:modelData.title;alignment:Text.AlignLeft
                    onClicked:{var host=desk,id=modelData.id;panel.store.dismiss();host.popCard(id)}
                }
            }
        }
    }
}
