import QtQuick

// The reader supplies a snapshot, never permission to modify either app.
// A separate manager sees two random IDs and status codes only.
Item {
    id: control
    visible:false
    required property var makeDraft
    property bool receiving:true
    signal released()
    property var channel:typeof followupSession!=="undefined"?followupSession:null
    readonly property bool available:!!channel && channel.available
    property string phase:"idle"
    readonly property bool open:phase!=="idle"
    property string task:""
    property string revision:""
    property string listId:""
    property string title:""
    property var items:[]
    property string preview:""
    property bool permitted:false
    property string error:""

    function reset(){
        if(open && channel)channel.stop()
        phase="idle";permitted=false;items=[];title="";preview="";error=""
        task="";revision="";listId=""
        released()
    }
    function current(){
        return receiving && !!preview && !!task && !!revision && JSON.stringify(makeDraft())===preview &&
            title===JSON.parse(preview).title && JSON.stringify(items)===JSON.stringify(JSON.parse(preview).items)
    }
    function begin(data){
        if(open || !receiving || !available || !data)return
        title=data.title;items=data.items;preview=JSON.stringify(data)
        task=channel.newId();revision=channel.newId()
        phase="checking"
        channel.request("preview_followup",task,revision)
    }
    function confirm(){
        if(phase!=="ready")return
        if(!current() || desk.wishes.taskList(task) || desk.wishes.busy)return fail()
        phase="saving";permitted=true
        channel.request("create_followup",task,revision)
    }
    function fail(){
        if(!open)return
        permitted=false;phase="error"
        error=listId?"已写入清单，但未能核实结果。请在任务中心查看，请勿重复保存。":
                     "未能保存清单，请返回重新核对。"
        channel.stop()
    }
    function dispatch(name,op){
        var checking=phase==="checking" && op==="preview_followup"
        var saving=phase==="saving" && op==="create_followup"
        if(!(checking || saving) || !current())return channel.answer("stale",0)
        var store=desk.wishes, record=store.taskList(task)
        if(name==="lists.get_status"){
            if(!record)return channel.answer(listId?"stale":"missing",0)
            return channel.answer(listId && record.id===listId && record.status==="created"?"created":"stale",0)
        }
        if(name!=="lists.create" || !saving || !permitted || listId || record || store.busy)
            return channel.answer("denied",0)
        permitted=false
        var data=JSON.parse(preview)
        listId=store.createTaskList(task,title,items,data.inbox===true,data.checklistTarget || null)
        channel.answer(listId?"created":"failed",0)
    }
    function finish(op,status,count){
        if(!open)return
        if(count!==0 || !current())return fail()
        if(phase==="checking" && op==="preview_followup" && status==="ok" && !desk.wishes.taskList(task)){
            phase="ready"
            return
        }
        var record=desk.wishes.taskList(task)
        if(phase!=="saving" || op!=="create_followup" || status!=="created" ||
           !listId || !record || record.id!==listId || record.status!=="created")return fail()
        var link={taskId:task,id:"",listId:listId}
        reset()
        desk.openTasks("",[])
        if(desk.panel==="taskCenter" && !desk.tasks.resumeLinkedReceipt(link))
            desk.toast("请在任务中心查看刚保存的清单")
    }
    Connections {
        target:control.receiving?control.channel:null
        function onAction(name,op){control.dispatch(name,op)}
        function onFinished(op,status,count){control.finish(op,status,count)}
        function onLost(){control.fail()}
    }
}
