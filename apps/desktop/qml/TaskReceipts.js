// Receipts are projections of the two application stores. No third copy of
// paths, OCR, draft text or permission is persisted to reconstruct a task.
function collect(library, wishes, widgets) {
    if(!library || !library.ready || !library.savedPayload || !wishes || !wishes.savedPayload)return []
    var generation=wishes.schemaRevision, all=Object.create(null)
    library.entries.forEach(function(note){
        if(!note.taskId || note.type!=="note" || library.hidden(note))return
        var entry={taskId:note.taskId,id:note.id,listId:"",output:"note",
            name:note.name,modified:!library.taskUndoable(note.id),
            pendingList:!!note.taskWantsList,created:note.taskCreated || note.modified}
        if(note.taskWantsList===true && note.taskInboxRequested===true && !entry.modified)
            entry.inboxRequested=true
        all[note.taskId]=entry
    })
    Object.keys(wishes.records).forEach(function(id){
        var list=wishes.records[id]
        if(!list.taskId || list.id!==id)return
        var entry=all[list.taskId]
        // Once a list exists its own decision supersedes the partial note,
        // including a declined reminder or an already undone list.
        if(entry){
            entry.pendingList=false
            delete entry.inboxRequested
        }
        if(list.taskStatus==="undone")return
        if(!entry){
            entry={taskId:list.taskId,id:"",name:list.title,pendingList:false,
                   created:list.taskCreated || list.modified,modified:false}
            all[list.taskId]=entry
        }
        entry.listId=id
        // Completing an interrupted pair is itself a save. Later edits
        // and status checks must not promote an unrelated older receipt.
        if(list.taskCreated>entry.created)entry.created=list.taskCreated
        entry.output=entry.id?"both":"list"
        var changed=list.taskStatus!=="created" || widgets.isPinned(id)
        entry.modified=entry.modified || changed
        if(!changed && list.taskInboxRequested===true)entry.inboxRequested=true
    })
    return Object.keys(all).map(function(key){return all[key]}).sort(function(a,b){
        return b.created-a.created || a.taskId.localeCompare(b.taskId)
    }).slice(0,20)
}

