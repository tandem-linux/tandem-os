#include "transaction.hpp"
#include "restart.hpp"
#include <iostream>
#include <sys/wait.h>

namespace sample {
static void check(bool condition, const char *why) {
    if (!condition) throw Error(why);
}
template<typename Fn> static void rejected(const char *reason, Fn f) {
    try { f(); }
    catch (const Error &ex) {
        if (string(ex.what()) == reason) return;
        throw;
    }
    throw Error(string("expected rejection: ") + reason);
}

struct Fixture {
    Workspace area;
    int dir() const { return area.root.get(); }
    bool exists(const char *name) const {
        struct stat s{};
        return ::fstatat(dir(), name, &s, AT_SYMLINK_NOFOLLOW) == 0;
    }
    string read(const char *name) const {
        Fd f(::openat(dir(),name,O_RDONLY|O_NOFOLLOW|O_CLOEXEC));
        char buffer[128];
        auto n = ::read(f.get(),buffer,sizeof(buffer));
        check(n >= 0, "read");
        return string(buffer,n);
    }
    void collision(const char *name) { area.seed(name, "Keep me\n"); }
    void replace(const char *name) {
        check(!::renameat(dir(),name,dir(),"held.txt"), "move original");
        area.seed(name, content); // same bytes under the same path, different object
    }
    void edit(const char *name) {
        Fd f(::openat(dir(),name,O_WRONLY|O_TRUNC|O_NOFOLLOW|O_CLOEXEC));
        writeAll(f.get(),"User edit\n");
    }
};

static void boundaries() {
    Fixture f;
    Kernel k(f.area);
    rejected("session-busy",[&]{ Kernel other(f.area); });
    auto selected = k.select();
    rejected("invalid-name",[&]{ k.preview(selected,"../revised.txt"); });
    rejected("invalid-name",[&]{ k.preview(selected,"/tmp/sample.txt"); });
    rejected("stale-selection",[&]{ k.preview({"other",selected.version},target); });
    rejected("stale-selection",[&]{ k.preview({selected.id,"old"},target); });
    auto conflict = k.preview(selected,occupied);
    check(conflict.conflict,"missing preview conflict");
    rejected("conflict",[&]{ k.approveLocally(conflict.prompt); });
    check(f.read(occupied)=="Existing document\n","occupied changed");
    auto p = k.preview(selected,target);
    rejected("grant-invalid",[&]{ k.execute(""); });
    rejected("approval-invalid",[&]{ k.approveLocally("forged"); });
    auto key = k.approveLocally(p.prompt);
    rejected("approval-invalid",[&]{ k.approveLocally(p.prompt); });
    k.revoke();
    rejected("grant-invalid",[&]{ k.execute(key); });
    rejected("stale-selection",[&]{ k.preview(selected,target); });
    selected = k.select();
    p = k.preview(selected,target);
    key = k.approveLocally(p.prompt);
    k.select();
    rejected("grant-invalid",[&]{ k.execute(key); });
    check(f.read(source)==content && !f.exists(target),"preview side effects");
}

static void durableRequests() {
    Fixture f;
    const string req=nonce(), reverseReq=nonce();
    string operation,oldGrant;
    {
        Kernel k(f.area);
        auto ref=k.select();
        rejected("invalid-request",[&]{ k.preview(ref,target,"invalid"); });
        auto p=k.preview(ref,target,req);
        oldGrant=k.approveLocally(p.prompt);
        k.revoke();
        rejected("grant-invalid",[&]{ k.execute(oldGrant); });
        check(!k.receipt(req,source,target),"approval incorrectly recorded as execution");
    }
    {
        Kernel k(f.area);
        auto p=k.preview(k.select(),target,req);
        rejected("grant-invalid",[&]{ k.execute(oldGrant); });
        operation=p.operation;
        check(k.execute(k.approveLocally(p.prompt))=="applied","fresh grant");
        rejected("duplicate-request",[&]{ k.previewUndo(operation,req); });
        auto back=k.previewUndo(operation,reverseReq);
        check(k.execute(k.approveLocally(back.prompt))=="undone","fresh undo");
    }
    {
        Kernel k(f.area);
        auto ref=k.select();
        rejected("duplicate-request",[&]{ k.preview(ref,target,req); });
        rejected("duplicate-request",[&]{ k.preview(ref,target,reverseReq); });
        rejected("request-mismatch",[&]{ k.receipt(reverseReq,target,source); });
        rejected("request-mismatch",[&]{ k.receipt(reverseReq,target,source,nonce()); });
        auto first=k.receipt(req,source,target);
        auto back=k.receipt(reverseReq,target,source,operation);
        check(first && first->operation==operation && first->result=="applied" &&
              first->current=="undone","late retry should not reapply");
        check(back && back->operation==operation && back->result=="undone" &&
              back->current=="undone","lost undo receipt");
        check(k.history().size()==1 && f.read(source)==content && !f.exists(target),"retry side effects");
    }
}

static void changes() {
    for (int event=0;event<4;++event) {
        Fixture f;
        Kernel k(f.area);
        const auto p = k.preview(k.select(),target);
        const auto grant = k.approveLocally(p.prompt);
        if (event==0) f.collision(target);
        if (event==1) f.replace(source);
        if (event==2) f.edit(source);
        if (event==3) check(!::symlinkat(occupied,f.dir(),target),"symlink");
        rejected(event==0||event==3?"conflict":"changed",[&]{ k.execute(grant); });
        rejected("grant-invalid",[&]{ k.execute(grant); });
        check(f.exists(source)&&f.read(occupied)=="Existing document\n","rejection lost data");
        if (event==0) check(f.read(target)=="Keep me\n","conflict overwritten");
        if (event==2) check(f.read(source)=="User edit\n","edit lost");
    }
}

static void undoChecks() {
    for (int event=0;event<4;++event) {
        Fixture f;
        Kernel k(f.area);
        auto p = k.preview(k.select(),target);
        auto key = k.approveLocally(p.prompt);
        check(k.execute(key)=="applied" && !f.exists(source) && f.read(target)==content,"apply");
        rejected("grant-invalid",[&]{ k.execute(key); });
        check(k.query("other")=="unknown","wrong transaction");
        auto u = k.previewUndo(p.operation);
        rejected("grant-invalid",[&]{ k.execute(key); });
        auto undo = k.approveLocally(u.prompt);
        if (event==0) {
            check(k.execute(undo)=="undone" && f.read(source)==content && !f.exists(target),"undo");
            rejected("undo-unavailable",[&]{ k.previewUndo(p.operation); });
        } else {
            if (event==1) f.collision(source);
            if (event==2) f.edit(target);
            if (event==3) f.replace(target);
            rejected(event==1?"conflict":"changed",[&]{ k.execute(undo); });
            if (event==1) {
                check(f.read(source)=="Keep me\n" && k.previewUndo(p.operation).conflict,"restore conflict");
            } else {
                check(k.query(p.operation)=="changed" && !f.exists(source),"manual result lost");
                if (event==2) check(f.read(target)=="User edit\n","overwrote edit");
            }
        }
        rejected("grant-invalid",[&]{ k.execute(undo); });
    }
}

// The child alone performs the write. Both sides close their copies of the
// session before the next kernel reconstructs state from the private journal.
static void interrupt(Kernel &k, const string &key, Fault point) {
    auto pid=::fork();
    if (pid<0) throw Error("fork");
    if (pid==0) {
        try { k.execute(key,point); } catch (...) { ::_exit(99); }
        ::_exit(98);
    }
    int state=0;
    check(::waitpid(pid,&state,0)==pid && WIFEXITED(state) &&
          WEXITSTATUS(state)==70+int(point),"wrong interruption");
}

static void crashes(bool undo, Fault point, bool externalChange=false) {
    Fixture f;
    string op, key;
    {
        Kernel k(f.area);
        auto p=k.preview(k.select(),target);
        op=p.operation;
        key=k.approveLocally(p.prompt);
        if (undo) {
            check(k.execute(key)=="applied","setup undo");
            key=k.approveLocally(k.previewUndo(op).prompt);
        }
        interrupt(k,key,point);
    }
    if (externalChange) f.edit(undo ? source : target);
    const bool before=point==Fault::AfterIntent;
    const string expected=externalChange?"review":undo?(before?"applied":"undone"):(before?"aborted":"applied");
    for (int i=0;i<2;++i) {
        Kernel recovered(f.area);
        check(recovered.query(op)==expected,"recovery result");
        check(recovered.query(op)==expected,"read must be idempotent");
        rejected("grant-invalid",[&]{ recovered.execute(key); });
        if (externalChange) {
            check(f.read(undo?source:target)=="User edit\n","lost edits during recovery");
            rejected("undo-unavailable",[&]{ recovered.previewUndo(op); });
        } else {
            const bool applied=expected=="applied";
            check(f.read(applied?target:source)==content && !f.exists(applied?source:target),"recovery changed files");
        }
    }
    if (expected=="applied") {
        Kernel recovered(f.area);
        auto u=recovered.previewUndo(op);
        check(recovered.execute(recovered.approveLocally(u.prompt))=="undone","post-restart undo");
    }
}

// The supervisor retains the private workspace, never an active Kernel. Each
// child opens the journal and obtains its own lock before inspecting any data.
template<typename Fn>
static void fresh(Fixture &f, Fn fn, Fault crash=Fault::None) {
    auto pid=::fork();
    if (pid<0) throw Error("fork");
    if (pid==0) {
        try {
            Kernel k(f.area);
            fn(k);
        } catch (const std::exception &e) {
            std::cerr<<"child: "<<e.what()<<'\n';
            ::_exit(99);
        }
        ::_exit(0);
    }
    int status=0;
    const int expected=crash==Fault::None ? 0 : 70+int(crash);
    check(::waitpid(pid,&status,0)==pid && WIFEXITED(status) &&
          WEXITSTATUS(status)==expected,"unexpected child exit");
}

static void apply(Kernel &k,const char *from,const char *to,Fault crash=Fault::None) {
    auto p=k.preview(k.select(from),to);
    check(!p.conflict && p.from==from && p.to==to && !p.undo, "wrong preview");
    auto token=k.approveLocally(p.prompt);
    check(k.execute(token,crash)=="applied","multi-step rename");
}

static void reverse(Kernel &k, Fault crash=Fault::None) {
    auto op=k.nextUndo();
    auto p=k.previewUndo(op);
    check(p.undo && !p.conflict && p.operation==op,"wrong undo preview");
    auto token=k.approveLocally(p.prompt);
    check(k.execute(token,crash)=="undone","multi-step undo");
}

static void multiObjectHistory() {
    Fixture f;
    // Interleave two objects, including reuse of a name vacated by the first.
    fresh(f,[](Kernel &k){ apply(k,source,target); });
    fresh(f,[](Kernel &k){ apply(k,other,source); });
    fresh(f,[](Kernel &k){ apply(k,target,draft); });
    fresh(f,[](Kernel &k){ apply(k,source,target); });
    check(f.read(draft)==content && f.read(target)==otherContent,"wrong object");
    fresh(f,[](Kernel &k){
        auto ids=k.history();
        check(ids.size()==4 && k.nextUndo()==ids.back(),"lost order");
        for (auto &id:ids) check(k.query(id)=="applied","lost committed history");
        rejected("undo-unavailable",[&]{ k.previewUndo(ids.front()); });
        auto token=k.approveLocally(k.previewUndo(ids.back()).prompt);
        k.revoke();
        rejected("grant-invalid",[&]{ k.execute(token); });
        check(k.nextUndo()==ids.back(),"revoke skipped a step");
    });
    string oldGrant;
    {
        Kernel k(f.area);
        oldGrant=k.approveLocally(k.previewUndo(k.nextUndo()).prompt);
    }
    fresh(f,[&](Kernel &k){
        rejected("grant-invalid",[&]{ k.execute(oldGrant); });
        reverse(k);
    });
    check(f.read(source)==otherContent && f.read(draft)==content,"wrong first undo");
    f.collision(target);
    for (int i=0;i<2;++i) fresh(f,[](Kernel &k){
        auto ids=k.history();
        check(k.query(ids.back())=="undone" && k.nextUndo()==ids[2],"wrong conflict cursor");
        auto p=k.previewUndo(ids[2]);
        check(p.conflict,"missing intermediate conflict");
        rejected("conflict",[&]{ k.approveLocally(p.prompt); });
        rejected("undo-unavailable",[&]{ k.previewUndo(ids[1]); });
        rejected("undo-unavailable",[&]{ k.previewUndo(ids[0]); });
    });
    check(f.read(target)=="Keep me\n" && f.read(draft)==content && f.read(source)==otherContent,
          "conflict overwrote an object");
    // A local user moves their own colliding file, then approves each
    // remaining step separately. The service never moves it out of the way.
    check(!::renameat(f.dir(),target,f.dir(),"held.txt"),"fixture conflict resolution");
    for (int i=0;i<3;++i) fresh(f,[](Kernel &k){reverse(k);});
    fresh(f,[](Kernel &k){
        check(k.nextUndo().empty(),"unexpected step");
        for (auto &id:k.history()) check(k.query(id)=="undone","missing historical result");
    });
    check(f.read(source)==content && f.read(other)==otherContent && f.read("held.txt")=="Keep me\n",
          "multi-step restoration");
}

static void interruptedChain(bool undo,Fault point,bool replace=false) {
    Fixture f;
    fresh(f,[](Kernel &k){
        apply(k,source,target);
        apply(k,other,archive);
    });
    if (undo) fresh(f,[](Kernel &k){apply(k,target,draft);});
    fresh(f,[&](Kernel &k){
        if (undo) reverse(k,point);
        else apply(k,target,draft,point);
    },point);
    const bool before=point==Fault::AfterIntent;
    const bool active=before==undo;
    if (replace) f.replace(active ? draft : target);
    for (int n=0;n<2;++n) fresh(f,[&](Kernel &k){
        auto ids=k.history();
        check(ids.size()==3 && k.query(ids[1])=="applied","lost unrelated transaction");
        if (replace) {
            check(k.query(ids[2])=="review" && k.nextUndo().empty(),"replaced object accepted");
            rejected("review-required",[&]{k.select(archive);});
            rejected("undo-unavailable",[&]{k.previewUndo(ids[1]);});
            return;
        }
        const auto state=active ? "applied" : undo ? "undone" : "aborted";
        check(k.query(ids[0])=="applied" && k.query(ids[2])==state,"wrong recovered state");
        check(k.nextUndo()==ids[active?2:1],"incorrect restart cursor");
    });
    check(f.read(archive)==otherContent && f.read(active?draft:target)==content,"wrong content");
    if (replace) {
        check(f.read("held.txt")==content,"lost replaced original");
        return;
    }
    for (int n=0;n<(active?3:2);++n) fresh(f,[](Kernel &k){ reverse(k); });
    check(f.read(source)==content && f.read(other)==otherContent,"recovery rollback failed");
}

static void journalChecks() {
    {
        Fixture f;
        Kernel k(f.area);
        auto p=k.preview(k.select(),target);
        auto grant=k.approveLocally(p.prompt);
        check(!::renameat(f.dir(),".operation",f.dir(),"held.txt") &&
              !::renameat(f.dir(),other,f.dir(),".operation"),"relocate during approval");
        rejected("journal-invalid",[&]{ k.execute(grant); });
        check(f.read(source)==content && !f.exists(target) &&
              f.read(".operation")==otherContent,"overwrote object at journal name");
        rejected("review-required",[&]{ k.select(); });
    }
    Fixture f;
    fresh(f,[](Kernel &k){apply(k,source,target);apply(k,target,draft);});
    f.collision(".next"); // incomplete staging file before atomic publication
    fresh(f,[](Kernel &k){check(k.history().size()==2,"lost durable journal");reverse(k);});
    check(f.read(".next")=="Keep me\n" && f.read(target)==content,"altered unknown staging file");
    f.replace(target);
    fresh(f,[](Kernel &k){
        auto id=k.nextUndo();
        check(k.query(id)=="changed","replacement inherited a version");
        rejected("undo-unavailable",[&]{k.previewUndo(id);});
        rejected("invalid-object",[&]{k.select(target);});
    });
    f.edit(".operation");
    rejected("journal-invalid",[&]{Kernel k(f.area);});
    check(f.read(target)==content && f.read("held.txt")==content,"bad journal caused a write");
}

static void boundedHistory() {
    Fixture f;
    fresh(f,[](Kernel &k){
        for (int i=0;i<64;++i) apply(k,i%2?target:source,i%2?source:target);
        rejected("history-full",[&]{k.preview(k.select(other),archive);});
    });
    fresh(f,[](Kernel &k){
        const auto ids=k.history();
        check(ids.size()==64,"truncated history");
        for (auto it=ids.rbegin();it!=ids.rend();++it) {
            check(k.nextUndo()==*it,"not in reverse order");
            reverse(k);
        }
    });
    fresh(f,[](Kernel &k){
        check(k.nextUndo().empty() && k.history().size()==64,"lost terminal history");
        for (auto &id:k.history()) check(k.query(id)=="undone","missing terminal result");
    });
    check(f.read(source)==content && f.read(other)==otherContent,"lost fixture after full history");
}

static void oneUndoLeft(Fixture &f) {
    fresh(f,[](Kernel &k){
        for (int i=0;i<64;++i) apply(k,i%2?target:source,i%2?source:target);
        for (int i=0;i<63;++i) reverse(k);
    });
}

static void interruptedLastUndo() {
    Fixture f;
    oneUndoLeft(f);
    const auto interrupted=nonce(), retry=nonce();
    string oldGrant, operation;
    {
        Kernel k(f.area);
        operation=k.nextUndo();
        check(k.history().size()==64 && k.history().front()==operation,"wrong remaining undo");
        oldGrant=k.approveLocally(k.previewUndo(operation,interrupted).prompt);
        interrupt(k,oldGrant,Fault::AfterIntent);
    }
    for (int i=0;i<2;++i) fresh(f,[&](Kernel &k){
        auto old=k.receipt(interrupted,target,source,operation);
        check(old && old->result=="aborted" && old->current=="applied","lost aborted receipt");
        check(k.nextUndo()==operation && f.read(target)==content && !f.exists(source),
              "interrupted undo changed the last operation");
        rejected("grant-invalid",[&]{ k.execute(oldGrant); });
        rejected("duplicate-request",[&]{ k.previewUndo(operation,interrupted); });
        rejected("history-full",[&]{ k.preview(k.select(other),archive); });
    });
    fresh(f,[&](Kernel &k){
        auto p=k.previewUndo(operation,retry);
        rejected("grant-invalid",[&]{ k.execute(oldGrant); });
        check(k.execute(k.approveLocally(p.prompt))=="undone","last approved undo failed");
    });
    fresh(f,[&](Kernel &k){
        auto old=k.receipt(interrupted,target,source,operation);
        auto done=k.receipt(retry,target,source,operation);
        check(old && old->result=="aborted" && old->current=="undone","changed old receipt");
        check(done && done->result=="undone" && done->current=="undone","lost new receipt");
        check(k.nextUndo().empty() && k.history().size()==64,"lost history at capacity");
        for (auto &id:k.history()) check(k.query(id)=="undone","missing terminal result");
        rejected("duplicate-request",[&]{ k.preview(k.select(),target,interrupted); });
    });
    check(f.read(source)==content && !f.exists(target) && f.read(other)==otherContent,
          "last interrupted operation not restored");
}

static void boundedUndoRetries(bool exhaust) {
    Fixture f;
    oneUndoLeft(f);
    string operation;
    std::vector<string> requests;
    for (int i=0;i<128;++i) {
        Kernel k(f.area);
        if (i==0) operation=k.nextUndo();
        check(!operation.empty() && k.nextUndo()==operation,"premature retry refusal");
        auto p=k.previewUndo(operation);
        requests.push_back(p.request);
        // The last permitted attempt may die before OR after the rename.
        // In the latter case recovery must still record the successful undo.
        const auto point=(!exhaust && i==127) ? Fault::AfterRename : Fault::AfterIntent;
        interrupt(k,k.approveLocally(p.prompt),point);
    }
    for (int pass=0;pass<2;++pass) fresh(f,[&](Kernel &k){
        check(k.nextUndo().empty() && k.history().size()==64,"incorrect retry boundary");
        for (size_t i=0;i<requests.size();++i) {
            auto old=k.receipt(requests[i],target,source,operation);
            check(old && old->result==(!exhaust && i==127?"undone":"aborted") &&
                  old->current==(exhaust?"applied":"undone"),"missing retry receipt");
        }
        rejected("duplicate-request",[&]{ k.preview(k.select(other),archive,requests.front()); });
        if (exhaust) {
            rejected("undo-retry-limit",[&]{ k.previewUndo(operation); });
            rejected("undo-retry-limit",[&]{ k.preview(k.select(other),archive); });
        } else {
            rejected("undo-unavailable",[&]{ k.previewUndo(operation); });
            rejected("history-full",[&]{ k.preview(k.select(other),archive); });
        }
        struct stat st{};
        check(!::fstatat(f.dir(),".operation",&st,AT_SYMLINK_NOFOLLOW) && st.st_size<=64*1024,
              "journal size limit exceeded");
    });
    check(f.read(exhaust?target:source)==content && !f.exists(exhaust?source:target) &&
          f.read(other)==otherContent && !f.exists(archive),"unexpected recovery move");
}
} // namespace sample

int main(int argc,char **argv) {
    ::umask(0077);
    using namespace sample;
    try {
        if ((argc==3 || argc==4) && std::strcmp(argv[1],"--cold-test")==0) {
            const std::map<string,Fault> faults{{"intent",Fault::AfterIntent},
                                               {"rename",Fault::AfterRename},
                                               {"commit",Fault::AfterCommit},
                                               {"hold-stage",Fault::HoldIntentStage},
                                               {"hold-intent",Fault::HoldIntent},
                                               {"hold-rename",Fault::HoldRename},
                                               {"hold-result",Fault::HoldResultStage}};
            if (argc==4 && !faults.count(argv[3])) return 64;
            return RestartTest::run(argv[2],argc==4?faults.at(argv[3]):Fault::None);
        }
        if (argc!=2 || std::strcmp(argv[1],"--self-test")!=0) return 64;
        boundaries();
        std::cout<<"PASS object/version checks, local approval, revocation and exclusive writer\n";
        durableRequests();
        std::cout<<"PASS durable request identity, revoked grant and late delivery after undo\n";
        changes();
        std::cout<<"PASS conflict preview, collision, replaced inode, edited source and symlink\n";
        undoChecks();
        std::cout<<"PASS single-use apply and undo, original-name conflict, preserving manual changes\n";
        for (bool undo : {false,true}) {
            for (auto point : {Fault::AfterIntent,Fault::AfterRename,Fault::AfterCommit}) crashes(undo,point);
            crashes(undo,Fault::AfterRename,true);
        }
        std::cout<<"PASS eight interrupted apply/undo cases with repeated restart queries, no automatic retries\n";
        multiObjectHistory();
        std::cout<<"PASS four interleaved steps across processes, reused names, stop/resume, single-use approvals\n";
        for (bool undo : {false,true}) {
            for (auto point : {Fault::AfterIntent,Fault::AfterRename,Fault::AfterCommit})
                interruptedChain(undo,point);
            interruptedChain(undo,Fault::AfterRename,true);
        }
        std::cout<<"PASS eight interrupted multi-step histories, repeated fresh processes, safe reverse order\n";
        journalChecks();
        std::cout<<"PASS two consecutive renames, stale staging, replaced object, corrupt journal refusal\n";
        boundedHistory();
        std::cout<<"PASS 64 consecutive renames, capacity refusal, all 64 restored in reverse order\n";
        interruptedLastUndo();
        std::cout<<"PASS 64 forward, 63 undo, last intent interrupted, old receipt preserved, fresh approval restores both originals\n";
        boundedUndoRetries(false);
        boundedUndoRetries(true);
        std::cout<<"PASS 127 aborted undo receipts then recovery after rename, 128 aborts stop new writes, no eviction, journal <=64 KiB\n";
    } catch (const std::exception &e) {
        std::cerr<<"FAIL "<<e.what()<<'\n';
        return 1;
    }
}
