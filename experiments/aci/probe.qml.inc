    // These events belong to the fixture, not to a real OS identity provider.
    QtObject {
        id:reviewSubject
        property double authEpoch:0
        property var scopes:["selection.metadata","card.preview","card.pin","card.undo-own"]
        property bool active:true
        property bool locked:false
        onActiveChanged:authEpoch++
        onLockedChanged:authEpoch++
        onScopesChanged:authEpoch++
        function localImage(path){return fileSupport.image(path,1)}
    }
    Timer {
        id: reviewTest
        property int phase: 0
        property var api
        property var pin
        property var output: ({})
        property var calls: []
        property var discovery: []
        interval: 100; running:true; repeat:true
        function expect(value,msg) {
            if (!value) { stop();bridge.exitDesktop();throw Error("Failed: "+msg) }
        }
        function run(id,args){
            discovery.push(api.discover())
            var value=api.call(id,args)
            expect(!value.error,id+" "+value.error)
            calls.push({id:id,input:args,result:value})
            return value
        }
        function retryApproval(broker,change,restore) {
            var pick=api.call("files.getSelection",{})
            var plan=api.call("desktop.previewPhotoCard",{selectionRef:pick.selectionRef})
            expect(!!plan.previewRef && broker.decide(plan.previewRef,true),"authorize fixture")
            change()
            var result=api.call("desktop.pinPhotoCard",{previewRef:plan.previewRef})
            if(restore)restore()
            var didPin=desk.widgets.isPinned("photos")
            if (didPin) api.call("desktop.undoPin",{undoRef:result.undoRef})
            expect(!desk.widgets.isPinned("photos"),"reset card")
            return didPin?"UNEXPECTED_PIN":result.error
        }
        onTriggered: {
            if (!desk.ready) return
            if (!phase) {desk.showApp("files","local");phase=1;return}
            var f=desk.lookup("files")
            if (!f || !f.content || !f.content.view || !f.content.allow) return
            var v=f.content.view
            if (v.loading || v.shown.length!==3) return
            var rows=v.shown
            if (phase===1) {
                var catalog = MANIFEST_JSON
                var host=reviewSubject
                var broker=Dispatch.create(desk,catalog,host)
                api=broker.client
                v.choose(rows[0].path,0)
                v.choose(rows[1].path,Qt.ControlModifier)
                var first=Review.capture(desk,true,true,false)
                if (!first) return
                output.focus=api.focus()
                output.offered=api.discover()
                var readonly=Dispatch.create(desk,catalog,{scopes:["selection.metadata"],active:true,locked:false,authEpoch:1}).client
                output.notGranted=readonly.call("desktop.pinPhotoCard",{previewRef:"foo"}).error
                output.unknown=api.call("shell.run",{}).error
                output.noGrant=Review.capture(desk,false,true,false)
                output.locked=Review.capture(desk,true,true,true)
                output.lockUnknown=Review.capture(desk,true,true,undefined)
                output.inactive=Review.capture(desk,true,false,false)
                var sel=api.call("files.getSelection",{})
                var old=api.call("desktop.previewPhotoCard",{selectionRef:sel.selectionRef})
                output.required=api.call("desktop.pinPhotoCard",{previewRef:old.previewRef}).error
                output.injected=api.call("desktop.pinPhotoCard",{previewRef:old.previewRef,approved:true}).error
                broker.decide(old.previewRef,false)
                output.denied=api.call("desktop.pinPhotoCard",{previewRef:old.previewRef}).error
                old=api.call("desktop.previewPhotoCard",{selectionRef:sel.selectionRef})
                expect(broker.decide(old.previewRef,true),"test host approval")
                v.choose(rows[0].path,0)
                v.choose(rows[2].path,Qt.ControlModifier)
                output.reselected=api.focus()
                output.stale=api.call("desktop.pinPhotoCard",{previewRef:old.previewRef}).error
                expect(!desk.widgets.isPinned("photos"),"no accidental writes")
                var full=host.scopes.slice()
                var cases={}
                cases.sameSelectionRestored=retryApproval(broker,function(){
                    v.choose(rows[1].path,0)
                    v.choose(rows[0].path,0);v.choose(rows[2].path,Qt.ControlModifier)
                })
                cases.viewRefreshed=retryApproval(broker,function(){v.rows=v.rows.slice()})
                cases.sessionLockedThenUnlocked=retryApproval(broker,function(){
                    host.locked=true;host.locked=false
                })
                cases.sessionDeactivatedThenRestored=retryApproval(broker,function(){
                    host.active=false;host.active=true
                })
                cases.grantRevoked=retryApproval(broker,function(){
                    host.scopes=["selection.metadata"]
                },function(){host.scopes=full.slice()})
                cases.grantRevokedAndRestored=retryApproval(broker,function(){
                    host.scopes=["selection.metadata"];host.scopes=full.slice()
                })
                output.regressions=cases
                var pick=run("files.getSelection",{})
                var preview=run("desktop.previewPhotoCard",{selectionRef:pick.selectionRef})
                expect(broker.decide(preview.previewRef,true),"test approval")
                pin=run("desktop.pinPhotoCard",{previewRef:preview.previewRef})
                output.replayed=api.call("desktop.pinPhotoCard",{previewRef:preview.previewRef}).error
                phase=2;interval=400
                return
            }
            var w=desk.widgets
            output.pinned=w.isPinned("photos")
            output.photoCount=w.photoList.length
            expect(w.photoList.length===2 && w.photoList[0]===fileSupport.image(rows[0].path,1) &&
                   w.photoList[1]===fileSupport.image(rows[2].path,1),"only reselected photos")
            run("desktop.undoPin",{undoRef:pin.undoRef})
            output.afterUndo=w.isPinned("photos")
            output.undoReplayed=api.call("desktop.undoPin",{undoRef:pin.undoRef}).error
            output.calls=calls
            output.discovery=discovery
            desk.showApp("notes")
            output.otherApp=api.focus()
            console.log("TANDEM_REVIEW",JSON.stringify(output))
            stop()
            bridge.exitDesktop()
        }
    }
