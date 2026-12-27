// Receipts are projections of the two application stores. No third copy of
// paths, OCR, draft text or permission is persisted to reconstruct a task.
function collect(library, wishes, widgets) {
    if(!library || !library.ready || !library.savedPayload || !wishes || !wishes.savedPayload)return []
    var generation=wishes.schemaRevision, all=Object.create(null)
    library.entries.forEach(function(note){
        if(!note.taskId || note.type!=="note" || library.hidden(note))return
        all[note.taskId]={taskId:note.taskId,id:note.id,listId:"",output:"note",
            name:note.name,modified:!library.taskUndoable(note.id),
            pendingList:!!note.taskWantsList,created:note.taskCreated || note.modified}
    })
    Object.keys(wishes.records).forEach(function(id){
        var list=wishes.records[id]
        if(!list.taskId || list.id!==id)return
        var entry=all[list.taskId]
        if(entry)entry.pendingList=false
        if(list.taskStatus==="undone")return
        if(!entry){
            entry={taskId:list.taskId,id:"",name:list.title,pendingList:false,
                   created:list.taskCreated || list.modified,modified:false}
            all[list.taskId]=entry
        }
        entry.listId=id
        entry.output=entry.id?"both":"list"
        entry.modified=entry.modified || list.taskStatus!=="created" || widgets.isPinned(id)
    })
    return Object.keys(all).map(function(key){return all[key]}).sort(function(a,b){
        return b.created-a.created || a.taskId.localeCompare(b.taskId)
    }).slice(0,20)
}

