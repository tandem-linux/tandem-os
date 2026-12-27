import QtQuick 2.15
import QtTest 1.2
import "../qml"
import "../qml/ReminderSchedule.js" as Schedule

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
        function read(k,def){return k==="widgets"?data:def}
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
