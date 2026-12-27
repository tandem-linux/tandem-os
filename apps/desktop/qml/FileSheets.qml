import QtQuick 2.15
import QtQuick.Controls 2.15
FocusScope{
    id:sheet
    property var host
    readonly property string key:host.overlay
    readonly property bool quick:key==="quick"
    readonly property bool settings:key==="index"
    readonly property bool devices:key==="devices"
    readonly property bool volume:key==="mount"||key==="unmount"
    readonly property bool volumeReady:volume&&host.sameVolume()
    readonly property bool info:key==="info"
    readonly property bool properties:key==="properties"
    readonly property bool history:key==="history"
    property bool saveVisits:true
    property bool clearMarks:false
    readonly property bool input:["new-folder","rename","connect","location"].indexOf(key)!==-1
    readonly property bool guestOption:(key==="connect"||key==="location")&&/^smb:\/\/[^\/@]+\/[^\/]/i.test(nameInput.text)
    readonly property var entry:host.view.item
    property var detail:({})
    property string content:""
    property int mode:0
    property bool pendingOcr:false
    property string indexPath:""
    property string choiceRoot:""
    property string choiceGrantId:""
    property string choiceKey:""
    property string choiceRevision:""
    property bool explicitSelection:false
    readonly property bool indexOnline:fileIndex.online
    onIndexOnlineChanged:if(settings)loadIndex(false)
    readonly property bool scopeChanged:choiceRoot!==fileIndex.root||choiceGrantId!==fileIndex.grantId||
        ((explicitSelection||confirmClear||pendingOcr!==fileIndex.ocr)&&choiceRevision!==fileIndex.revision)
    readonly property bool needsFolder:!indexPath||scopeChanged||(!explicitSelection&&(!fileIndex.grantId||indexPath!==fileIndex.root))
    readonly property bool canApply:fileIndex.online&&!ticket&&(confirmClear?!!fileIndex.root&&!scopeChanged:!needsFolder)
    readonly property string applyLabel:ticket?"提交中…":confirmClear?"确认清除":needsFolder?"请选择目录":
        explicitSelection?(indexPath===fileIndex.root?"重新授权":"建立索引"):pendingOcr!==fileIndex.ocr?"保存设置":"查看结果"
    property int ticket:0
    property bool clearing:false
    property bool confirmClear:false
    Connections {
        target:fileIndex
        function onApplied(id,ok){
            if(id!==sheet.ticket)return
            sheet.ticket=0
            if(!sheet.settings)return
            if(!ok){sheet.message=fileIndex.status;return}
            if(sheet.clearing){
                sheet.chooseIndex("",false);sheet.pendingOcr=false;return
            }
            host.view.go("@recent");sheet.shut()
        }
    }
    property string message:""
    property var pending:[]
    visible:!!key;enabled:visible
    function read(){
        content="";fileSupport.stopRead()
        if(!entry)return
        detail=fileOps.info(entry.path)
        mode=detail.mode||0
        if(quick&&!host.view.trash&&detail.path&&!detail.link)host.historyStore.remember(detail.path)
        if(quick&&entry.kind==="doc"&&!entry.link)fileSupport.preview(entry.path)
    }
    Connections{target:fileSupport;function onText(path,content){if(sheet.quick&&sheet.entry&&path===sheet.entry.path)sheet.content=content}}
    function step(n){host.view.step(n);read()}
    // Keep the selection tied to the state the user saw. A later clear or
    // directory replacement must never turn an OCR toggle into a new grant.
    function chooseIndex(path,explicitChoice){
        choiceRoot=fileIndex.root;choiceGrantId=fileIndex.grantId
        choiceRevision=fileIndex.revision
        choiceKey=explicitChoice&&path?fileIndex.directoryKey(path):""
        indexPath=path;explicitSelection=explicitChoice
        message="";confirmClear=false
    }
    function loadIndex(suggestCurrent){
        // A reconnect can bring a different scope, including a completed
        // update whose acknowledgement was lost. Never replay a draft.
        ticket=0;clearing=false
        pendingOcr=indexOnline && fileIndex.ocr
        var suggest=indexOnline && suggestCurrent && !fileIndex.root && host.view.place.startsWith("/")
        chooseIndex(suggest?host.view.place:indexOnline?fileIndex.root:"",suggest)
    }
    function open(k){
        message="";ticket=0;confirmClear=false;host.overlay=k;pending=host.view.selected.slice()
        if(history){saveVisits=host.historyStore.recording;clearMarks=false}
        if(k==="index")loadIndex(true)
        if(quick||info)read()
        nameInput.text=k==="rename"&&entry?entry.name:k==="location"?(host.networkAddress(host.view.place)||host.view.place):k==="new-folder"?"未命名文件夹":""
        if(input){nameInput.forceActiveFocus();nameInput.selectAll()}else sheet.forceActiveFocus()
    }
    function showProperties(snapshot){
        detail=snapshot
        open("properties")
        pending=[]
        closeProperties.forceActiveFocus()
    }
    function shut(){
        if(quick)fileSupport.stopRead()
        host.overlay="";content="";detail={};host.view.forceActiveFocus()
    }
    function accept(guest){
        var k=key,value=nameInput.text
        if(input&&!value.trim()){message="请填写内容";return}
        if((k==="new-folder"||k==="rename")&&(value.indexOf("/")>=0||value==="."||value==="..")){message="名称无效";return}
        if(k==="location"&&/^(smb|sftp):\/\//i.test(value))k="connect"
        if(k==="location"&&value!=="~"&&!value.startsWith("~/")&&!value.startsWith("/")){message="请输入本机目录或共享地址";return}
        if(k==="connect"&&!/^(smb|sftp):\/\//i.test(value)){message="请输入 smb:// 或 sftp:// 地址";return}
        if(k==="new-folder")fileOps.mkdir(host.view.place,value)
        else if(k==="rename"){host.renameFrom=pending[0];fileOps.rename(pending[0],value)}
        else if(history){
            host.historyStore.setRecording(saveVisits)
            if(confirmClear)host.historyStore.clear(clearMarks)
        }
        else if(k==="location")host.view.go(value)
        else if(k==="delete")fileOps.trash(pending)
        else if(k==="restore")fileOps.restore(pending)
        else if(k==="info"&&pending.length&&mode!==detail.mode)fileOps.chmod(pending[0],mode)
        else if(k==="transfer")fileOps.transfer(host.transferPaths,host.destination,host.moveFiles)
        else if(volume){
            if(fileOps.busy||!host.sameVolume())return
            if(k==="mount"){host.mountOpen=true;fileOps.mount(host.mountAction,host.mountIdentity)}
            else fileOps.unmount(host.mountAction,host.mountIdentity)
        }
        else if(k==="connect"){host.mountOpen=true;fileOps.connectShare(value,guest===true)}
        else if(k==="index"){
            if(!canApply)return
            if(confirmClear||explicitSelection||pendingOcr!==fileIndex.ocr){
                message="";clearing=confirmClear
                if(!clearing&&explicitSelection&&(!choiceKey||choiceKey!==fileIndex.directoryKey(indexPath))){
                    message="所选目录不可用或已变化，请重新选择";return
                }
                ticket=fileIndex.submitSettings(clearing?"":indexPath,clearing?false:pendingOcr,!clearing&&explicitSelection,choiceKey)
                if(!ticket)message=fileIndex.status
                return
            }
            if(fileIndex.root)host.view.go("@recent")
        }
        shut()
    }
    Keys.onPressed:{
        if(event.key===Qt.Key_Escape||quick&&event.key===Qt.Key_Space)shut()
        else if(quick&&(event.key===Qt.Key_Right||event.key===Qt.Key_Left))step(event.key===Qt.Key_Left?-1:1)
        else return
        event.accepted=true
    }
    MouseArea{anchors.fill:parent;acceptedButtons:Qt.AllButtons;onClicked:sheet.shut();onWheel:wheel.accepted=true}
    Rectangle{anchors.fill:parent;color:desk.dark?"#60050912":"#420f1d36"}
    Rectangle{
        id:box;anchors.centerIn:parent;width:Math.min(sheet.width-24,sheet.quick?765:sheet.settings||sheet.info||sheet.properties?470:415)
        height:Math.min(sheet.height-14,sheet.quick?510:sheet.history?340:sheet.settings?363:sheet.info?362:sheet.properties?314:sheet.devices?Math.min(400,150+host.volumes.length*44):sheet.input?209:203)
        radius:19;color:desk.paper;border.color:desk.line
        scale:sheet.quick?1:1
        Connections{target:sheet;function onVisibleChanged(){if(sheet.visible&&!reduceMotion)arrive.restart()}}
        NumberAnimation{id:arrive;target:box;property:"scale";from:sheet.quick?.79:.945;to:1;duration:210;easing.type:Easing.OutCubic}
        MouseArea{anchors.fill:parent;acceptedButtons:Qt.AllButtons}
        Caption{x:20;y:11;height:32;strong:true;px:16;width:Math.max(45,parent.width-(sheet.quick?179:78));elide:Text.ElideMiddle
            objectName:"fm-sheet-title"
            text:sheet.quick&&sheet.entry?sheet.entry.name:({"history":"管理使用记录","new-folder":"新建文件夹","rename":"重命名","location":"前往文件夹","delete":"移入系统废纸篓？","restore":"还原到原位置？","info":"信息与权限","properties":"文件属性 · 只读","index":"搜索与索引","connect":"连接服务器","transfer":host.moveFiles?"移动项目？":"复制项目？","devices":"存储设备","mount":"挂载并打开设备？","unmount":"卸载设备？"})[sheet.key]||""}
        Row{anchors.right:parent.right;anchors.rightMargin:11;y:10;spacing:4
            FileButton{iconName:"back";visible:sheet.quick;tip:"上一项";onClicked:sheet.step(-1)}
            FileButton{iconName:"next";visible:sheet.quick;tip:"下一项";onClicked:sheet.step(1)}
            FileButton{objectName:"fm-dismiss";iconName:"close";tip:"关闭";onClicked:sheet.shut()}
        }
        Item{
            id:hero;visible:sheet.quick;anchors.fill:parent;anchors.margins:15;anchors.topMargin:50;anchors.bottomMargin:58;clip:true
            property bool photo:!!sheet.entry&&sheet.entry.kind==="photo"&&!sheet.entry.link
            Image{visible:hero.photo;anchors.fill:parent;source:visible&&sheet.entry?fileSupport.image(sheet.entry.path,sheet.entry.modified):"";asynchronous:true;fillMode:Image.PreserveAspectFit;sourceSize:Qt.size(1500,970)}
            Flickable{
                visible:!!sheet.content;anchors.fill:parent;clip:true;contentHeight:document.height;contentWidth:width
                onVisibleChanged:contentY=0
                ScrollBar.vertical:ScrollBar{}
                TextEdit{ id:document;objectName:"fm-preview-text";width:parent.width-16;readOnly:true;selectByMouse:true;wrapMode:Text.Wrap;textFormat:TextEdit.PlainText;text:sheet.content;color:desk.ink;font.pixelSize:15 }
            }
            Column{anchors.centerIn:parent;visible:!hero.photo&&!sheet.content;width:parent.width;spacing:10
                FilePicture{entry:sheet.entry;anchors.horizontalCenter:parent.horizontalCenter;width:119;height:102}
                Caption{text:(sheet.detail.mime||"")+"  ·  "+host.sizeText(sheet.detail.size);width:parent.width;horizontalAlignment:Text.AlignHCenter}
            }
        }
        Flickable{
            id:scroll;visible:!sheet.quick;clip:true;x:21;y:54;width:parent.width-42;height:Math.max(28,parent.height-110);contentHeight:dataColumn.height;contentWidth:width
            boundsBehavior:Flickable.StopAtBounds;ScrollBar.vertical:ScrollBar{}
            Connections{target:sheet;function onKeyChanged(){scroll.contentY=0}}
            Column{
                id:dataColumn;width:scroll.width-3;spacing:10
                Caption{
                    objectName:sheet.volume?"fm-volume-info":""
                    visible:!sheet.info&&!sheet.properties&&!sheet.settings&&!sheet.history&&(!sheet.devices||!host.volumes.length);width:parent.width;wrapMode:Text.Wrap;elide:Text.ElideNone;px:13;color:desk.muted
                    text:sheet.key==="connect"?"使用系统已有凭据或认证代理。请勿在地址中填写密码。":
                        sheet.key==="location"?"输入本机目录、~/、sftp:// 或 smb:// 地址。请勿填写密码。":
                        sheet.key==="new-folder"?"创建于 "+(host.networkAddress(host.view.place)||host.view.place):sheet.key==="rename"?host.networkAddress(sheet.pending[0])||sheet.pending[0]||"":
                        sheet.key==="transfer"?host.transferPaths.length+" 项  →  "+(host.networkAddress(host.destination)||host.destination)+"\n同名项目将跳过或报告冲突。":
                        sheet.devices?"当前没有可用设备。":
                        sheet.volume?host.mountLabel+"\n"+(!sheet.volumeReady?"设备已变化或无法确认身份。请刷新后重新选择。":
                            sheet.key==="mount"?"挂载后，可在「文件」中浏览设备内容。":"请先保存并关闭设备上的文件，等待卸载完成。"):
                        sheet.key==="restore"?(sheet.pending.length===1&&sheet.entry?sheet.entry.original||"":sheet.pending.length+" 个项目")+"\n不会覆盖已有文件。":
                        sheet.key==="delete"?(sheet.pending.length===1&&sheet.entry?sheet.entry.name:sheet.pending.length+" 个项目")+"\n可从废纸篓还原。":""
                }
                Repeater{
                    model:sheet.devices?host.volumes:[]
                    Item{
                        width:dataColumn.width;height:34
                        FileButton{
                            objectName:"fm-device-"+modelData.id;iconName:"drive";leading:true
                            width:parent.width-(action.visible?66:0);text:modelData.label+(modelData.device.readOnly?"（只读）":"")
                            onClicked:host.chooseVolume(modelData,false)
                        }
                        FileButton{
                            id:action;objectName:"fm-device-action-"+modelData.id
                            anchors.right:parent.right;width:60;prominent:true;quiet:true
                            visible:modelData.device.removable||!!modelData.device.uri;enabled:!fileOps.busy
                            text:modelData.device.mounted?"卸载":"挂载"
                            onClicked:host.chooseVolume(modelData,modelData.device.mounted)
                        }
                    }
                }
                TextField{
                    id:nameInput;objectName:"fm-input";visible:sheet.input;width:parent.width;height:36;selectByMouse:true;font.pixelSize:14;color:desk.ink;placeholderTextColor:desk.muted
                    maximumLength:4096;placeholderText:sheet.key==="connect"?"sftp://user@host 或 smb://host/share":""
                    background:Rectangle{color:desk.hover;radius:10;border.color:desk.accent}
                    onAccepted:sheet.accept();Keys.onEscapePressed:sheet.shut()
                }
                Column{
                    visible:sheet.history;width:parent.width;spacing:10
                    Caption{width:parent.width;px:13;color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone
                        text:"在本机保留最近 100 个打开或预览过的项目，记录路径和使用时间。范围限个人目录，跳过隐藏路径、链接、挂载卷及部分敏感文件。"}
                    FileButton{objectName:"fm-record";text:sheet.saveVisits?"✓  记录最近使用":"记录最近使用";on:sheet.saveVisits;quiet:true;onClicked:sheet.saveVisits=!sheet.saveVisits}
                    Row{spacing:6
                        FileButton{objectName:"fm-erase";text:sheet.confirmClear?"取消清除":"清除记录…";quiet:true;onClicked:sheet.confirmClear=!sheet.confirmClear}
                        FileButton{objectName:"fm-erase-marks";visible:sheet.confirmClear;text:sheet.clearMarks?"✓  包括星标和标签":"包括星标和标签";on:sheet.clearMarks;quiet:true;onClicked:sheet.clearMarks=!sheet.clearMarks}
                    }
                    Caption{width:parent.width;px:12;color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone
                        text:sheet.confirmClear?(sheet.clearMarks?"将清除使用记录、星标和标签。":"将清除使用记录，保留星标和标签。")+"原文件不变。":"关闭记录后保留已有历史，星标和标签仍可使用。"}
                }
                Column{
                    visible:sheet.settings;enabled:!sheet.ticket;width:parent.width;spacing:10
                    Caption{
                        objectName:"fm-index-status";width:parent.width;px:13;strong:true
                        text:(fileIndex.remote?"本机后台服务":"桌面内置索引")+"  ·  "+fileIndex.status
                    }
                    Caption{
                        visible:!sheet.indexOnline;width:parent.width;px:13;color:desk.muted
                        text:fileIndex.remote?"恢复连接后会重新读取设置。未提交的更改需要重新选择。":"索引暂不可用，仍可浏览本机文件。"
                        wrapMode:Text.Wrap;elide:Text.ElideNone
                    }
                    Caption{visible:sheet.indexOnline;width:parent.width;px:13;elide:Text.ElideMiddle;text:sheet.indexPath||"尚未选择目录";color:desk.muted}
                    Row{visible:sheet.indexOnline;spacing:5
                        FileButton{objectName:"fm-use-folder";text:"使用当前目录";enabled:host.view.place.startsWith("/");quiet:true;onClicked:sheet.chooseIndex(host.view.place,true)}
                        FileButton{objectName:"fm-browse";text:"另选…";quiet:true;onClicked:{var p=fileSupport.chooseFolder(sheet.indexPath);if(p)sheet.chooseIndex(p,true)}}
                        FileButton{objectName:"fm-pause";text:fileIndex.paused?"继续":"暂停";quiet:true;enabled:fileIndex.online&&!!fileIndex.grantId;onClicked:fileIndex.setPaused(!fileIndex.paused)}
                        FileButton{objectName:"fm-rescan";text:"刷新";quiet:true;enabled:fileIndex.online&&!!fileIndex.grantId&&!fileIndex.paused;onClicked:fileIndex.refresh()}
                    }
                    Caption{visible:sheet.indexOnline;width:parent.width;px:12;text:sheet.scopeChanged?
                        "目录授权已变化，请重新选择目录，或关闭后重新打开设置。":
                        sheet.needsFolder&&fileIndex.root?
                        "请选择当前目录或另选文件夹，再点「重新授权」。":
                        sheet.pendingOcr?
                        "仅在本机识别所选目录中的图片文字。配置文本模型后，还能按意思找截图。关闭并保存会清除识别结果。":
                        "保存所选目录内的路径和可搜索内容。更换范围会重建本机索引，点文件和隐私目录会跳过。";color:desk.muted;wrapMode:Text.Wrap;elide:Text.ElideNone}
                    Row{visible:sheet.indexOnline;spacing:5
                        FileButton{objectName:"fm-ocr";text:sheet.pendingOcr?"图片文字已选":fileIndex.ocrAvailable?"开启图片文字":"未安装 OCR";on:sheet.pendingOcr;quiet:true;enabled:fileIndex.ocrAvailable;onClicked:sheet.pendingOcr=!sheet.pendingOcr}
                        FileButton{objectName:"fm-forget";text:sheet.confirmClear?"取消清除":"清除索引…";enabled:!!fileIndex.root&&!sheet.scopeChanged;onClicked:{
                            if(!sheet.confirmClear)sheet.choiceRevision=fileIndex.revision
                            sheet.confirmClear=!sheet.confirmClear
                        }}
                    }
                    Caption{visible:sheet.indexOnline;width:parent.width;px:12;color:desk.muted;text:sheet.confirmClear?"将删除索引并停止监听，原文件保留。":fileIndex.modelStatus+(fileIndex.lowBattery?"  ·  低电量暂停":"");wrapMode:Text.Wrap;elide:Text.ElideNone}
                }
                Column{
                    visible:sheet.properties;width:parent.width;spacing:10
                    Caption{width:parent.width;strong:true;px:16;wrapMode:Text.WrapAnywhere;elide:Text.ElideNone
                            text:sheet.detail.name||""}
                    Caption{width:parent.width;px:13;color:desk.muted;wrapMode:Text.WrapAnywhere;elide:Text.ElideNone
                            text:sheet.detail.path||""}
                    Caption{width:parent.width;text:sheet.detail.folder?"文件夹":"普通文件  ·  "+host.sizeText(sheet.detail.size)}
                    Caption{width:parent.width;text:"修改时间  "+(sheet.detail.modified||"")}
                    Caption{width:parent.width;text:"权限  "+(sheet.detail.permissions||"")}
                    Caption{width:parent.width;color:desk.muted;px:13
                            text:sheet.properties?"UID "+sheet.detail.uid+"  ·  GID "+sheet.detail.gid:""}
                }
                Column{
                    visible:sheet.info;width:parent.width;spacing:9
                    Caption{width:parent.width;strong:true;text:sheet.detail.name||""}
                    Caption{width:parent.width;elide:Text.ElideMiddle;text:sheet.detail.path||"";color:desk.muted}
                    Caption{width:parent.width;text:(sheet.detail.mime||"")+"  ·  "+host.sizeText(sheet.detail.size)+"  ·  "+(sheet.detail.owner||"")+" / "+(sheet.detail.group||"");px:13}
                    Caption{width:parent.width;strong:true;text:sheet.detail.link?"符号链接 · "+sheet.detail.target:"权限  "+("00"+sheet.mode.toString(8)).slice(-3)}
                    Repeater{model:3;delegate:Row{
                        id:who;property int groupNum:index;spacing:6;visible:!sheet.detail.link
                        Caption{text:["所有者","用户组","其他人"][index];height:30;width:72}
                        Repeater{model:3;delegate:FileButton{
                            property int mask:1<<(8-who.groupNum*3-index);objectName:"fm-perm-"+mask;text:["读","写","执行"][index];width:Math.max(48,(scroll.width-105)/3);height:29;quiet:true;solid:(sheet.mode&mask)!==0
                            enabled:!host.view.trash;onClicked:sheet.mode=sheet.mode^mask
                        }}
                    }}
                }
                Caption{visible:!!sheet.message;width:parent.width;text:sheet.message;color:desk.dark?"#ffc3bd":"#a0352e";px:12}
            }
        }
        FileButton{
            objectName:"fm-guest";visible:sheet.guestOption;enabled:!fileOps.busy
            x:14;anchors.verticalCenter:buttons.verticalCenter;quiet:true;prominent:true
            text:buttons.x<160?"访客连接":"以访客身份连接"
            tip:"仅用于允许访客访问的 SMB 共享"
            onClicked:sheet.accept(true)
        }
        Row{
            id:buttons;anchors.right:parent.right;anchors.rightMargin:14;anchors.bottom:parent.bottom;anchors.bottomMargin:13;spacing:7
            FileButton{visible:sheet.quick&&!host.view.trash&&!!sheet.entry&&sheet.entry.kind==="photo"&&box.width>=387;text:"查找相似";onClicked:{sheet.shut();host.command("similar")}}
            FileButton{visible:sheet.quick&&!host.view.trash;objectName:"fm-origin";text:"所在文件夹";onClicked:{sheet.shut();host.command("reveal")}}
            FileButton{id:closeProperties;visible:!sheet.quick;objectName:"fm-cancel";text:sheet.properties||sheet.devices||sheet.settings&&!sheet.indexOnline?"关闭":"取消";onClicked:sheet.shut()}
            FileButton{objectName:"fm-accept";solid:true;visible:!sheet.properties&&!sheet.devices&&(!sheet.settings||sheet.indexOnline);enabled:sheet.volume?sheet.volumeReady&&!fileOps.busy:!sheet.settings||sheet.canApply
                text:sheet.history?sheet.confirmClear?"确认清除":"完成":sheet.quick?host.view.trash?"完成":sheet.entry&&sheet.entry.kind==="folder"?"打开文件夹":"默认应用打开":sheet.settings?sheet.applyLabel:
                    sheet.info?sheet.mode===sheet.detail.mode?"完成":"应用权限":({"mount":"挂载","unmount":"卸载","delete":"移入废纸篓","new-folder":"创建","location":"前往","connect":"连接","restore":"还原","transfer":host.moveFiles?"移动":"复制"})[sheet.key]||"确定"
                onClicked:{
                    if(sheet.quick){
                        var r=sheet.entry;sheet.shut()
                        if(r&&!host.view.trash){if(r.kind==="folder")host.view.go(r.path);else fileOps.open(r.path)}
                    }else sheet.accept()
                }
            }
        }
    }
}
