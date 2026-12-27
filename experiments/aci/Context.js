.pragma library

// Review-only projection. The production session, identity, references and
// revision counter must be owned by the trusted native broker.
function capture(desk, allowed, sessionActive, locked) {
    if (allowed !== true || sessionActive !== true || locked !== false ||
        desk.inWelcome || desk.requestedPower || desk.panel)
        return null
    var f = desk.active
    if (!f || f.appId !== "files" || f.minimized || f.closing || !f.visible)
        return null
    var m = f.content
    if (!m || !m.allow || m.overlay || !m.view || m.view.loading || m.view.error)
        return null
    var v = m.view
    if (typeof v.reviewSelectionRevision !== "number") return null
    var paths = v.selected.slice()
    var kind = paths.length ? "" : "none"
    // A short preview only. Do not walk a directory or read file contents here.
    if (paths.length > 64)
        kind = "unknown"
    else if (paths.length) {
        var selected = Object.create(null), seen = 0
        for (var i = 0; i < paths.length; i++) selected[paths[i]] = true
        for (var j = 0; j < v.shown.length && seen < paths.length; j++) {
            var row = v.shown[j]
            if (selected[row.path] !== true) continue
            if (row.link) return null
            var k = ["photo","folder","doc","audio","video","archive"].indexOf(row.kind) >= 0 ? row.kind : "other"
            kind = kind && kind !== k ? "mixed" : k
            seen++
        }
        if (seen !== paths.length) return null
    }
    // Only 'summary' can be serialized. The local fields are used only in
    // this in-process test to detect a same-count replacement.
    return {
        owner:f, viewOwner:v, revision:v.reviewSelectionRevision, tab: m.tab, side: v.side, place: v.place, paths: paths,
        summary: {app:"files", view:v.recent?"recent":v.hits?"search":"folder",
                  selection:{count:paths.length, kind:kind}}
    }
}
function sameLocalSelection(a,b) {
    if (!a || !b || a.owner !== b.owner || a.viewOwner !== b.viewOwner ||
        a.revision !== b.revision || a.tab !== b.tab || a.side !== b.side ||
        a.place !== b.place || a.paths.length !== b.paths.length) return false
    for (var i=0; i<a.paths.length; i++) if (a.paths[i] !== b.paths[i]) return false
    return true
}
