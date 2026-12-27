import QtQuick 2.15
import QtTest 1.2
import "../qml"
import "../qml/ReminderSchedule.js" as Schedule
import "../qml/ReminderStore.js" as Store

// Real calendar, scheduler and timer. Simulate session state and settings
// locally; no account, desktop notification service or network is used.
Rectangle {
    id:desk
    width:500;height:600;color:paper
    property bool dark:false
    property color paper:dark?"#1b212d":"#fcfdfe"
    property color ink:dark?"#eff5ff":"#172638"
    property color muted:dark?"#bbcbe1":"#536579"
    property color accent:dark?"#668cc3":"#4b76a8"
    property color line:"#25445975"
    property color hover:"#17345276"
    property var wallMap:null
    property var overlayMap:null
    property int barH:38
    property int dockH:78
    property bool ready:true
    property bool inWelcome:false
    property string requestedPower:""
    property bool softwareMode:true
    property bool reduceMotion:true
    property bool offlineMode:true
    property var wishes:({documents:[]})
    property var library:({revision:0,children:function(){return []}})
    property var notifications:[]
    property var widgets:instance.item
    function lookup(id){return null}
    function alert(id,title,text){
        notifications=notifications.concat([{id:id,title:title,text:text,stored:bridge.data}])
    }
    property QtObject systemServices:QtObject { property bool locked:false }
    property QtObject bridge:QtObject {
        property string data:'{"shown":[]}'
        property bool writable:true
        property string race:""
        property int commits:0
        function read(k,def){return k==="widgets"?data:def}
        function commitWidgets(expected,next){
            ++commits
            if(race){data=race;race=""}
            return expected===data && write("widgets",next)
        }
        function write(k,v){
            if(k!=="widgets" || !writable)return false
            data=v
            return true
        }
    }
    property QtObject fileIndex:QtObject {
        property string grantId:""
        property string root:""
        property bool online:false
        property string status:"offline"
        signal refreshed()
        signal results(string tag,var entries,string err)
    }
    property QtObject widgetBackend:QtObject {
        property var photos:[]
        property var home:({configured:false})
        property bool offline:true
        property string folder:""
        function loadPhotos(path){}
        function monitor(value){}
    }
    Loader {
        id:instance;anchors.fill:parent
        sourceComponent:Component { Widgets {} }
    }
    Loader {
        id:form;x:24;y:20;width:374;active:!!desk.widgets
        sourceComponent:Component { WidgetsPlanner { widgets:desk.widgets } }
    }

    TestCase {
        name:"CalendarReminders"
        when:windowShown
        function restart(){
            instance.active=false
            instance.active=true
            tryCompare(instance,"status",Loader.Ready)
            tryCompare(form,"status",Loader.Ready)
        }
        function init(){
            desk.dark=false
            desk.ready=true
            desk.inWelcome=false
            desk.requestedPower=""
            systemServices.locked=false
            desk.notifications=[]
            bridge.writable=true
            bridge.commits=0
            bridge.race=""
            bridge.data='{"shown":[]}'
            restart()
            form.item.chosen=new Date(2098,9,25,12)
        }
        function control(name){
            var item=findChild(form.item,"widgetReminder"+name)
            verify(!!item,name)
            return item
        }
        function enter(hour,minute){
            var clock=control("Time")
            clock.forceActiveFocus()
            clock.selectAll()
            var text=hour+minute
            for(var i=0;i<4;i++)keyClick(Qt.Key_0+Number(text[i]))
            compare(clock.text,hour+":"+minute)
        }
        function row(time){
            return {date:"2098-10-25",time:time,text:"报销 <原件>",done:false}
        }
        readonly property string op:"00000000-0000-4000-8000-000000000001"
        readonly property string second:"00000000-0000-4000-8000-000000000002"
        readonly property string rev:"00000000-0000-4000-a000-000000000003"
        function record(){return {date:"2098-10-25",time:"10:00",text:"报销 <原件>"}}
        function test_assistant_identity_and_restart(){
            bridge.data=JSON.stringify({shown:[],other:{flag:true},note:"原速记",tasks:[row("10:00")]})
            restart()
            compare(desk.widgets.reminderStatus(op,rev),"missing")
            compare(desk.widgets.latestReminder(),null)
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            compare(desk.widgets.createReminder(op,rev,Object.assign(record(),{text:"换正文"})),"stale")
            compare(desk.widgets.createReminder(op,second,record()),"stale")
            compare(desk.widgets.undoReminder(op,second),"stale")
            compare(bridge.commits,1)
            compare(JSON.parse(bridge.data).note,"原速记")
            var latest=desk.widgets.latestReminder()
            compare(latest.status,"created")
            compare(latest.revision,rev)
            latest.text="副本"
            compare(desk.widgets.latestReminder().text,record().text)
            compare(desk.widgets.createReminder(second,rev,record()),"created")
            restart()
            compare(desk.widgets.latestReminder().id,second)
            compare(desk.widgets.undoReminder(second,rev),"undone")
            compare(desk.widgets.latestReminder().id,op)
            desk.widgets.note="更新速记"
            verify(desk.widgets.persist())
            compare(bridge.commits,3)
            restart()
            compare(desk.widgets.undoReminder(second,rev),"undone")
            compare(desk.widgets.createReminder(second,rev,record()),"undone")
            compare(desk.widgets.undoReminder(op,rev),"undone")
            compare(bridge.commits,4)
            var state=JSON.parse(bridge.data)
            verify(state.other.flag)
            compare(state.note,"更新速记")
            compare(state.tasks.length,1)
            compare(JSON.stringify(state.tasks[0]),JSON.stringify(row("10:00")))
            compare(desk.widgets.latestReminder(),null)
            compare(state.reminderReceipts.length,2)
            compare(Object.keys(state.reminderReceipts[0]).sort().join(","),"id,revision")
        }
        function test_assistant_manual_takeover_and_delete(){
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            wait(30)
            mouseClick(control("Done-0"))
            verify(desk.widgets.tasks[0].done)
            wait(30)
            mouseClick(control("Done-0"))
            verify(!desk.widgets.tasks[0].done)
            restart()
            form.item.chosen=new Date(2098,9,25,12)
            compare(desk.widgets.reminderStatus(op,rev),"changed")
            compare(desk.widgets.undoReminder(op,rev),"changed")
            compare(desk.widgets.latestReminder().status,"changed")
            wait(30)
            mouseClick(control("Delete-0"))
            restart()
            compare(desk.widgets.reminderStatus(op,rev),"undone")
            compare(desk.widgets.createReminder(op,rev,record()),"undone")
            verify(bridge.data.indexOf(record().text)<0)
            compare(desk.widgets.latestReminder(),null)
        }
        function test_assistant_protect_edits_and_delivery(){
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            var state=JSON.parse(bridge.data)
            state.tasks[0].text="日历修改"
            bridge.data=JSON.stringify(state)
            compare(desk.widgets.undoReminder(op,rev),"stale")
            verify(!desk.widgets.persist())
            restart()
            compare(desk.widgets.undoReminder(op,rev),"changed")
            compare(desk.widgets.latestReminder().text,"日历修改")
            compare(desk.widgets.createReminder(second,rev,record()),"created")
            desk.widgets.checkReminders(new Date(2098,9,25,10,0))
            compare(desk.notifications.length,2)
            restart()
            compare(desk.widgets.undoReminder(second,rev),"changed")
            desk.widgets.checkReminders(new Date(2098,9,25,10,1))
            compare(desk.notifications.length,2)
        }
        function test_assistant_due_before_delivery(){
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            var state=JSON.parse(bridge.data)
            var task=state.tasks[0]
            task.date="2001-01-01"
            task.assistantDigest=Store.digest(task)
            bridge.data=JSON.stringify(state)
            restart()
            compare(desk.widgets.undoReminder(op,rev),"changed")
            verify(!desk.widgets.tasks[0].notified)
            desk.widgets.checkReminders(new Date())
            compare(desk.notifications.length,1)
        }
        function test_bounded_receipts(){
            var receipts=[]
            for(var i=0;i<64;++i)receipts.push({id:"11111111-0000-4000-8000-"+(100000000000+i),revision:rev})
            bridge.data=JSON.stringify({shown:[],reminderReceipts:receipts})
            restart()
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            compare(desk.widgets.undoReminder(op,rev),"undone")
            var kept=JSON.parse(bridge.data).reminderReceipts
            compare(kept.length,64)
            compare(kept[0].id,receipts[1].id)
            compare(kept[63].id,op)
            verify(bridge.data.indexOf(record().text)<0)
        }
        function test_assistant_lock_and_conflict(){
            var wrong=op.replace("-4000-","-5000-")
            compare(desk.widgets.createReminder(wrong,rev,record()),"stale")
            compare(desk.widgets.createReminder(op,rev.toUpperCase(),record()),"stale")
            var now=Schedule.minute(new Date())
            compare(desk.widgets.createReminder(op,rev,{date:"2098-10-25",text:"无时间"}),"stale")
            var invalid=[{time:"26:00"}, {date:"2098-02-29"}, {date:now.slice(0,10),time:now.slice(-5)},
                         {text:"正文\n换行"}, {text:" "}, {done:false}]
            invalid.forEach(function(fields){
                compare(desk.widgets.createReminder(op,rev,Object.assign(record(),fields)),"stale")
            })
            compare(bridge.commits,0)
            bridge.data=""
            restart()
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            systemServices.locked=true
            compare(desk.widgets.reminderStatus(op,rev),"stale")
            compare(desk.widgets.latestReminder(),null)
            verify(!desk.widgets.openReminder(op,rev))
            compare(desk.widgets.createReminder(second,rev,record()),"stale")
            compare(desk.widgets.undoReminder(op,rev),"stale")
            verify(!desk.widgets.saveTasks([]))
            systemServices.locked=false
            bridge.writable=false
            compare(desk.widgets.undoReminder(op,rev),"stale")
            compare(desk.widgets.reminderStatus(op,rev),"created")
            bridge.writable=true
            var concurrent=JSON.parse(bridge.data)
            concurrent.tasks.push(row("12:00"))
            bridge.race=JSON.stringify(concurrent)
            compare(desk.widgets.undoReminder(op,rev),"stale")
            compare(desk.widgets.tasks.length,1)
            verify(!desk.widgets.persist())
            desk.widgets.checkReminders(new Date(2098,9,25,13,0))
            compare(desk.notifications.length,0)
            compare(bridge.data,JSON.stringify(concurrent))
            restart()
            compare(desk.widgets.tasks.length,2)
        }
        function test_assistant_corrupt_storage(){
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            var task=JSON.parse(bridge.data).tasks[0]
            var broken=['{', 'null','[]','{"note":{}}','{"tasks":{}}','{"tasks":[null]}',
                        JSON.stringify({shown:[],tasks:[task,task]}),
                        JSON.stringify({shown:[],tasks:[task],reminderReceipts:[{id:op,revision:rev}]})]
            broken.forEach(function(raw){
                bridge.data=raw
                restart()
                compare(desk.widgets.reminderStatus(op,rev),"stale")
                compare(desk.widgets.createReminder(second,rev,record()),"stale")
                verify(!desk.widgets.persist())
                verify(!desk.widgets.saveTasks([]))
                compare(bridge.data,raw)
            })
        }
        function test_assistant_open_exact_row(){
            var duplicates=[]
            for(var i=0;i<9;++i)duplicates.push(row("10:00"))
            verify(desk.widgets.saveTasks(duplicates))
            compare(desk.widgets.createReminder(op,rev,record()),"created")
            restart()
            verify(!desk.widgets.openReminder(op,second))
            verify(desk.widgets.openReminder(op,rev))
            tryCompare(desk.widgets,"modalOpen",true)
            compare(desk.widgets.section,"calendar")
            var sheet=findChild(desk.widgets,"widgetsSheet")
            verify(!!sheet)
            tryVerify(function(){
                var row=findChild(sheet.contentItem,"widgetReminderTarget")
                if(!row || !row.visible || row.parent.entry.sourceIndex!==9)return false
                var p=row.mapToItem(sheet.contentItem,0,0)
                var list=row.parent.ListView.view
                var y=row.mapToItem(list,0,0).y
                return y>=0 && y+row.height<=list.height && p.y>=0 && p.y+row.height<=sheet.contentItem.height
            })
            desk.widgets.dismiss()
        }
        function test_local_wall_clock(){
            compare(Schedule.minute(new Date(2098,0,8,0,3)),"2098-01-08 00:03")
            compare(Schedule.suggested("2098-10-25",new Date(2098,9,25,23,58)),"23:59")
            verify(Schedule.validTime("00:00"))
            verify(!Schedule.validTime("24:00"))
            verify(!Schedule.validTime("01:60"))
            verify(Schedule.validDate("2028-02-29"))
            verify(!Schedule.validDate("2027-02-29"))
            var legacy={date:"2098-10-25",text:"原有提醒",done:false}
            var tasks=[legacy,row("24:00"),row("01:05"),row("01:05"),row("01:06")]
            var first=Schedule.collect(tasks,"2098-10-25 01:05")
            compare(first.due.length,2)
            verify(!tasks[2].notified)
            compare(JSON.stringify(first.tasks[0]),JSON.stringify(legacy))
            compare(Schedule.collect(first.tasks,"2098-10-25 01:00").due.length,0)
            compare(Schedule.collect(first.tasks,"2098-10-25 01:05").due.length,0)
            compare(Schedule.collect(first.tasks,"2098-10-26 00:00").due.length,1)
        }
        function test_date_only_and_time_input_data(){
            return [{tag:"light",dark:false},{tag:"dark",dark:true}]
        }
        function test_date_only_and_time_input(data){
            desk.dark=data.dark
            var field=findChild(form.item,"widgetAddReminder")
            field.text="普通提醒"
            mouseClick(control("Toggle"))
            verify(control("Time").activeFocus)
            mouseClick(control("Toggle"))
            mouseClick(control("Add"))
            compare(desk.widgets.tasks.length,1)
            verify(!("time" in desk.widgets.tasks[0]))
            field.text="提醒正文"
            mouseClick(control("Toggle"))
            enter("24","16")
            mouseClick(control("Add"))
            compare(desk.widgets.tasks.length,1)
            verify(!!form.item.message)
            enter("07","35")
            keyClick(Qt.Key_Return)
            compare(JSON.parse(bridge.data).tasks[1].time,"07:35")
            compare(field.text,"")
            verify(!form.item.timed)
            desk.widgets.checkReminders(new Date(2098,9,25,7,34,59))
            compare(desk.notifications.length,0)
            desk.widgets.checkReminders(new Date(2098,9,25,7,35))
            compare(desk.notifications.length,1)
            compare(desk.notifications[0].id,"card:calendar")
            compare(desk.notifications[0].text,"提醒正文")
            verify(JSON.parse(desk.notifications[0].stored).tasks[1].notified)
            desk.widgets.checkReminders(new Date(2098,9,25,7,36))
            compare(desk.notifications.length,1)
        }
        function test_done_delete_and_failed_save(){
            desk.widgets.saveTasks([row("10:00"),row("10:00"),row("10:00")])
            wait(30)
            mouseClick(control("Done-0"))
            wait(30)
            mouseClick(control("Delete-1"))
            var saved=JSON.parse(bridge.data).tasks
            compare(saved.length,2)
            verify(saved[0].done && !saved[1].done)
            compare(saved[0].time,"10:00")
            bridge.writable=false
            desk.widgets.checkReminders(new Date(2098,9,25,10,0))
            compare(desk.notifications.length,0)
            verify(!desk.widgets.tasks[1].notified)
            bridge.writable=true
            desk.widgets.checkReminders(new Date(2098,9,25,10,1))
            compare(desk.notifications.length,1)
            verify(!desk.widgets.tasks[0].notified)
        }
        function test_login_lock_and_restart(){
            desk.inWelcome=true
            bridge.data=JSON.stringify({shown:[],tasks:[{date:"2001-01-01",time:"11:00",text:"旧提醒",done:false}]})
            restart()
            desk.widgets.checkReminders(new Date())
            compare(desk.notifications.length,0)
            desk.inWelcome=false
            desk.widgets.calendar()
            tryCompare(desk.widgets,"modalOpen",true)
            systemServices.locked=true
            tryCompare(desk.widgets,"modalOpen",false)
            desk.widgets.checkReminders(new Date())
            compare(desk.notifications.length,0)
            verify(!desk.widgets.tasks[0].notified)
            systemServices.locked=false
            tryVerify(function(){return desk.notifications.length===1},2500)
            compare(desk.notifications[0].text,"旧提醒")
            restart()
            verify(desk.widgets.tasks[0].notified)
            desk.widgets.checkReminders(new Date())
            compare(desk.notifications.length,1)
        }
    }
}
