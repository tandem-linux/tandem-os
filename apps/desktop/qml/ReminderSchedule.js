// Keep a local calendar date and wall time. UTC conversion would move the
// reminder when the user changes time zones. A repeated hour fires only once.
function two(n) { return (n < 10 ? "0" : "") + n }
function minute(now) {
    return now.getFullYear()+"-"+two(now.getMonth()+1)+"-"+two(now.getDate())+" "+
           two(now.getHours())+":"+two(now.getMinutes())
}
function suggested(day, now) {
    if (day !== minute(now).slice(0,10)) return "09:00"
    var n = Math.min(1439, now.getHours()*60 + now.getMinutes() + 5)
    return two(Math.floor(n/60))+":"+two(n%60)
}
function validTime(time) {
    return typeof time === "string" && /^(?:[01][0-9]|2[0-3]):[0-5][0-9]$/.test(time)
}
function validDate(day) {
    if (typeof day !== "string" || !/^[1-9][0-9]{3}-[0-9]{2}-[0-9]{2}$/.test(day)) return false
    var parts = day.split("-")
    var d = new Date(Date.UTC(+parts[0], +parts[1]-1, +parts[2]))
    return d.getUTCFullYear() === +parts[0] && d.getUTCMonth()+1 === +parts[1] && d.getUTCDate() === +parts[2]
}
function pending(task) {
    return task.done === false && validTime(task.time) && validDate(task.date) &&
           typeof task.text === "string" && !!task.text.trim() && task.text.length <= 140
}
function collect(tasks, stamp) {
    var due = [], next = tasks
    tasks.forEach(function(t, index) {
        if (t.notified || !pending(t) || t.date+" "+t.time > stamp) return
        if (!due.length) next = tasks.slice()
        next[index] = Object.assign({}, t, {notified:true})
        due.push(t)
    })
    return {tasks:next, due:due}
}
