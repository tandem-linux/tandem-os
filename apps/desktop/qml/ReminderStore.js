.import "ReminderSchedule.js" as Schedule
.import "ReminderIntent.js" as Intent
.import "TaskReceipts.js" as Receipts

function uuid(value) {
    return typeof value === "string" &&
        /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value)
}

function validRecord(record) {
    var linked = record && record.link !== undefined
    return !!record && Object.keys(record).sort().join(",") === (linked ? "date,link,text,time" : "date,text,time") &&
        (!linked || Receipts.validLink(record.link)) &&
        Schedule.validDate(record.date) && Schedule.validTime(record.time) &&
        typeof record.text === "string" && !!record.text && record.text === record.text.trim() &&
        record.text.length <= 140 && !/[\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/.test(record.text)
}

// Apply the same local-time and DST checks as the assistant preview, this
// time at commit. An old preview cannot schedule a reminder in the past.
function future(record) {
    var d = record.date.split("-"), t = record.time.split(":")
    var wall = Date.UTC(+d[0], +d[1]-1, +d[2], +t[0], +t[1])
    return !Intent.result(wall, new Date(), record.text).error
}

// A local edit marker, not an authorization credential. Keep only one copy
// of the reminder body and never retain the marker after deletion.
function digest(task) {
    var values = [task.assistantId, task.assistantRevision, task.date, task.time, task.text]
    // Retain the old representation for unlinked reminders.
    if (task.link) values.push(task.link.taskId, task.link.id, task.link.listId)
    return Qt.md5(JSON.stringify(values))
}

function sameSource(a,b) {
    if (a === undefined || b === undefined) return a === b
    return Receipts.validLink(a) && Receipts.validLink(b) &&
           a.taskId === b.taskId && a.id === b.id && a.listId === b.listId
}

function label(source) {
    var kind = source.id ? (source.listId ? "手记和清单" : "手记") : "清单"
    return "继续" + kind + " · " + source.name
}

function status(task) {
    return task.done || task.notified || task.assistantChanged || task.assistantDigest !== digest(task) ||
           task.date+" "+task.time <= Schedule.minute(new Date()) ? "changed" : "created"
}

function valid(state) {
    if (!state || typeof state !== "object" || Array.isArray(state)) return false
    if (state.note !== undefined && typeof state.note !== "string") return false
    if (state.shown !== undefined && !Array.isArray(state.shown)) return false
    var tasks = state.tasks === undefined ? [] : state.tasks
    var receipts = state.reminderReceipts === undefined ? [] : state.reminderReceipts
    if (!Array.isArray(tasks) || !Array.isArray(receipts) || receipts.length > 64) return false
    var seen = {}
    function unique(id, revision) {
        if (!uuid(id) || !uuid(revision) || seen[id]) return false
        seen[id] = true
        return true
    }
    return tasks.every(function(t) {
        if (!t || !Schedule.validDate(t.date) || typeof t.text !== "string" ||
                typeof t.done !== "boolean" || (t.time !== undefined && !Schedule.validTime(t.time)) ||
                (t.notified !== undefined && typeof t.notified !== "boolean")) return false
        if (t.link !== undefined && (!t.assistantId || !Receipts.validLink(t.link))) return false
        if (t.assistantId === undefined && t.assistantRevision === undefined &&
                t.assistantDigest === undefined && t.assistantChanged === undefined) return true
        return unique(t.assistantId,t.assistantRevision) && !!t.time &&
            typeof t.assistantDigest === "string" && /^[a-f0-9]{32}$/.test(t.assistantDigest) &&
            (t.assistantChanged === undefined || t.assistantChanged === true)
    }) && receipts.every(function(r) {
        return r && Object.keys(r).length === 2 && unique(r.id,r.revision)
    })
}
