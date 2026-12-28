import QtQuick

// Only explicitly picked differences can become a new follow-up.
ListCommit {
    required property var source
    property var selected:[]
    makeDraft: draft
    onReleased:selected=[]
    function eligible(index){
        var rows=source.comparison && source.comparison.rows
        var row=rows && Number.isInteger(index) && index>=0 && rows[index]
        return !!row && row.inLocal===-1 && !!row.copy && desk.wishes.listText(row.copy,90)===row.copy
    }
    function toggle(index){
        if(!available || open || source.phase!=="comparing" || !source.validateRead() || !eligible(index))return
        selected=selected.indexOf(index)<0 ?
            selected.concat([index]).sort(function(a,b){return a-b}) :
            selected.filter(function(n){return n!==index})
    }
    function draft(){
        if(!available || !source.foreground || source.phase!=="comparing" || !source.verifiedReader ||
           !source.comparison || !selected.length || selected.length>150 ||
           !selected.every(function(n,i){return eligible(n) && (!i || selected[i-1]<n)}) ||
           JSON.stringify(source.snapshot())!==source.version)return null
        var name=("跟进 · "+source.comparison.localTitle).slice(0,72).replace(/[\ud800-\udbff]$/,"").trim()
        if(desk.wishes.listText(name,72)!==name)return null
        return {original:source.version,binding:source.selectedApp.binding,app:source.targetId,
                rows:selected,title:name,items:selected.map(function(n){return source.comparison.rows[n].copy})}
    }
    function start(){
        if(open || !selected.length)return
        var data=draft()
        if(!data)return source.fail("清单内容已变化，请重新核对。")
        begin(data)
    }
}
