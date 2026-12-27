.pragma library
.import "Context.js" as Context

// In-process, single-session design experiment. Not a service or an IPC ACL.
// The host binds the handlers and the synthetic grants. The caller can only
// discover(), call(), and read the projected context. No eval, no QML payload.
function create(desk, catalog, host) {
    var routes = Object.create(null), serial = 0
    var selection = null, preview = null, receipt = null
    var lastEpoch = host.authEpoch
    var implementations = {
        "files.getSelection": function(a, c) {
            if (c.summary.selection.kind !== "photo") return fail("UNSUPPORTED_SELECTION")
            preview = null
            selection = {ctx:c, ref:ref("selection")}
            return {selectionRef:selection.ref, count:c.paths.length}
        },
        "desktop.previewPhotoCard": function(a, c) {
            if (!selection || selection.ref !== a.selectionRef) return fail("INVALID_REF")
            if (!Context.sameLocalSelection(selection.ctx,c)) return stale()
            if (desk.widgets.isPinned("photos") || desk.lookup("card:photos")) return fail("CARD_EXISTS")
            preview = {ctx:c, ref:ref("preview"), approved:false}
            return {previewRef:preview.ref, count:c.paths.length}
        },
        "desktop.pinPhotoCard": function(a,c) {
            if (!preview || preview.ref !== a.previewRef) return fail("INVALID_REF")
            if (!Context.sameLocalSelection(preview.ctx,c)) return stale()
            if (!preview.approved) return fail("CONFIRMATION_REQUIRED")
            preview = null
            selection = null
            var w = desk.widgets
            if (w.isPinned("photos") || desk.lookup("card:photos")) return fail("CARD_EXISTS")
            var sources = c.paths.map(host.localImage)
            w.reviewPhotos = sources
            if (!desk.pinCard("photos")) { w.reviewPhotos=[]; return fail("PIN_FAILED") }
            receipt={ref:ref("undo"), revision:w.reviewRevision}
            return {undoRef:receipt.ref}
        },
        "desktop.undoPin": function(a,c) {
            if (!receipt || receipt.ref !== a.undoRef) return fail("INVALID_REF")
            var w = desk.widgets
            if (!w.isPinned("photos") || receipt.revision !== w.reviewRevision) return fail("CARD_CHANGED")
            receipt = null
            w.unpin("photos")
            w.reviewPhotos=[]
            return {undone:true}
        }
    }
    function fail(code) { return {error:code} }
    function stale() { preview=null;selection=null;return fail("STALE_CONTEXT") }
    function ref(type) { return "fixture-"+type+"-"+(++serial) } // Test identifiers only
    function allowed(scope) { return Array.isArray(host.scopes) && host.scopes.indexOf(scope)>=0 }
    function context() {
        // A lock, loss of focus of the login session or change of grants
        // invalidates pending work, even when no call occurred during the event.
        if (lastEpoch !== host.authEpoch) {
            preview=null;selection=null;receipt=null
            lastEpoch=host.authEpoch
        }
        if (typeof lastEpoch !== "number") return null
        var c=Context.capture(desk,allowed("selection.metadata"),host.active,host.locked)
        if (!c) { preview=null;selection=null;receipt=null }
        return c
    }
    catalog.providers.forEach(function(p){
        p.functions.forEach(function(f){
            var id=p.appId+"."+f.id
            if (routes[id] || !Object.prototype.hasOwnProperty.call(implementations,id) || f.version!==1)
                throw Error("Invalid test registration")
            routes[id]=f
        })
    })
    function discover() {
        var c=context()
        if (!c) return []
        return Object.keys(routes).filter(function(id){
            var f=routes[id]
            if (!allowed(f.scope)) return false
            if (id==="files.getSelection") return c.summary.selection.kind==="photo"
            if (id==="desktop.previewPhotoCard") return selection!==null
            if (id==="desktop.pinPhotoCard") return preview!==null
            return receipt!==null
        })
    }
    function call(id, a) {
        var route=routes[id], c=context()
        if (!route || !c || !allowed(route.scope)) return fail("UNAVAILABLE")
        // This fixture's only allowed inputs are empty objects or one string reference.
        var keys=Object.keys(route.inputSchema.properties)
        if (!a || typeof a!=="object" || Array.isArray(a) || Object.keys(a).length!==keys.length ||
            !keys.every(function(k){return Object.prototype.hasOwnProperty.call(a,k) && typeof a[k]==="string" && a[k].length>0}))
            return fail("INVALID_INPUT")
        return implementations[id](a,c)
    }
    return {
        client:{discover:discover,call:call,focus:function(){var c=context();return c?c.summary:null}},
        // Trusted test harness only. There is no approve method on the client.
        decide:function(token,allow){
            var c=context()
            if (!c || !preview || token!==preview.ref || !allowed("card.pin")) return false
            if (!Context.sameLocalSelection(preview.ctx,c)) {stale();return false}
            if (!allow) {preview=null;return false}
            preview.approved=true
            return true
        }
    }
}
