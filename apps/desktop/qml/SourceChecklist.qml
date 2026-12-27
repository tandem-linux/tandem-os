import QtQuick 2.15
import QtQuick.Controls 2.15
import "WishEngine.js" as Engine

// Render only the local projection. This surface has no gateway, window record,
// file access or model actions. Its bindings belong to the current note.
ListView {
    id: list
    property string noteId: ""
    readonly property var note: noteId ? desk.library.get(noteId) : null
    readonly property string surfaceId: "review-"+noteId
    readonly property var surface: {
        if(!note || !Array.isArray(note.sources) || note.sources.length>150)return null
        var frames=Engine.sourceChecklist(surfaceId,note.sources,note.sourceChecks||[])
        var schema=frames[0].surfaceUpdate, data=frames[1].dataModelUpdate, begin=frames[2].beginRendering
        if(schema.surfaceId!==surfaceId || data.surfaceId!==surfaceId || begin.surfaceId!==surfaceId)return null
        var components={}, values={}, done=0
        schema.components.forEach(function(c){components[c.id]=desk.wishes.normalize(c)})
        var rows=components[begin.root].component.Column.children.explicitList
        data.contents.forEach(function(entry){
            values[data.path+entry.key]=entry.valueBoolean
            if(entry.valueBoolean)done++
        })
        return {components:components,rows:rows,values:values,done:done}
    }
    readonly property int completed: surface?surface.done:0
    function lookup(id,key){
        return surface && id===surfaceId ? surface.components[key] : null
    }
    function bound(id,spec){return spec && id===surfaceId ? spec.literalString : ""}
    function value(id,path,fallback){
        return surface && id===surfaceId && typeof surface.values[path]==="boolean" ? surface.values[path] : fallback
    }
    function setValue(id,path,v){
        if(!visible || !surface || id!==surfaceId || !/^\/source_[0-9]+$/.test(path))return
        var index=surface.rows.indexOf(path.slice(1))
        if(index>=0 && !desk.library.checkSource(noteId,index,v))desk.toast("核对进度保存失败")
    }
    clip:true;spacing:7;boundsBehavior:Flickable.StopAtBounds
    ScrollBar.vertical:ScrollBar{}
    model:visible && surface ? surface.rows.length : 0
    onNoteIdChanged:positionViewAtBeginning()
    delegate:WishCell {
        width:list.width-10
        height:implicitHeight
        store:list
        appId:list.surfaceId
        componentKey:list.surface?list.surface.rows[index]||"":""
        kind:"CheckBox"
        embedded:true
    }
}
