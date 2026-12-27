// Receipts are projections of the two application stores. No third copy of
// paths, OCR, draft text or permission is persisted to reconstruct a task.
function collect(library, wishes, widgets, targets) {
    if(!library || !library.ready || !library.savedPayload || !wishes || !wishes.savedPayload)return []
    targets=targets || wishes.checklistTargets
    var generation=wishes.schemaRevision, all=Object.create(null), partial=Object.create(null)
    function remind(entry,doc) {
        if(doc.taskInboxRequested!==true)return
        if(doc.taskChecklistTarget!==undefined){
            var target=targets && targets.copy(doc.taskChecklistTarget)
            if(!target)return // A broken binding must never become an Inbox reminder.
            entry.checklistTarget=target
        }
        entry.inboxRequested=true
    }
    library.entries.forEach(function(note){
        if(!note.taskId || note.type!=="note" || library.hidden(note))return
        var entry={taskId:note.taskId,id:note.id,listId:"",output:"note",
            name:note.name,modified:!library.taskUndoable(note.id),
            pendingList:!!note.taskWantsList,created:note.taskCreated || note.modified}
        if(note.taskWantsList===true && !entry.modified)remind(entry,note)
        if(note.taskChecklistTarget!==undefined && !entry.checklistTarget)entry.pendingList=false
        if(!entry.modified || note.taskChecklistTarget!==undefined)partial[note.taskId]=note
        all[note.taskId]=entry
    })
    Object.keys(wishes.records).forEach(function(id){
        var list=wishes.records[id]
        if(!list.taskId || list.id!==id)return
        var entry=all[list.taskId],note=partial[list.taskId],matches=true
        // Once a list exists its own decision supersedes the partial note,
        // including a declined reminder or an already undone list. A named
        // destination must agree across both untouched halves of a pair.
        if(entry){
            if(note && (note.taskChecklistTarget!==undefined || list.taskChecklistTarget!==undefined))
                matches=!!entry.checklistTarget && targets.equal(entry.checklistTarget,list.taskChecklistTarget)
            entry.pendingList=false
            delete entry.inboxRequested
            delete entry.checklistTarget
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
        if(!changed && matches)remind(entry,list)
    })
    return Object.keys(all).map(function(key){return all[key]}).sort(function(a,b){
        return b.created-a.created || a.taskId.localeCompare(b.taskId)
    }).slice(0,20)
}

