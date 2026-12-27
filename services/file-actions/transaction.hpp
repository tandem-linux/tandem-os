#pragma once
// Local integration fixture only. No public constructor accepts arbitrary
// paths or file descriptors. There is no external control port.
#include <array>
#include <cerrno>
#include <chrono>
#include <cstring>
#include <fcntl.h>
#include <functional>
#include <iomanip>
#include <linux/fs.h>
#include <optional>
#include <openssl/crypto.h>
#include <openssl/hmac.h>
#include <poll.h>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>
#include <map>
#include <sys/file.h>
#include <sys/random.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace sample {
using std::string;

struct Error : std::runtime_error {
    using std::runtime_error::runtime_error;
};

class Fd {
    int fd;
public:
    explicit Fd(int value) : fd(value) {}
    Fd(Fd &&other) noexcept : fd(other.fd) {other.fd=-1;}
    Fd(const Fd &) = delete;
    Fd &operator=(const Fd &) = delete;
    ~Fd() { if (fd >= 0) ::close(fd); }
    int get() const { return fd; }
};

inline void sync(int fd) {
    if (::fsync(fd)) throw Error("sync-failed");
}

inline void writeAll(int fd, const string &bytes) {
    size_t pos = 0;
    while (pos < bytes.size()) {
        auto n = ::write(fd, bytes.data() + pos, bytes.size() - pos);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) throw Error("write-failed");
        pos += static_cast<size_t>(n);
    }
    sync(fd);
}

inline string nonce() {
    std::array<unsigned char, 16> bytes{};
    if (::getrandom(bytes.data(), bytes.size(), 0) != ssize_t(bytes.size()))
        throw Error("random-unavailable");
    std::ostringstream out;
    for (auto b : bytes) out << std::hex << std::setw(2) << std::setfill('0') << unsigned(b);
    return out.str();
}

inline string mac(const string &key,const string &data) {
    unsigned char digest[EVP_MAX_MD_SIZE];
    unsigned n=0;
    if (!::HMAC(EVP_sha256(),key.data(),int(key.size()),
                reinterpret_cast<const unsigned char *>(data.data()),data.size(),digest,&n) || n!=32)
        throw Error("journal-auth-unavailable");
    return string(reinterpret_cast<const char *>(digest),n);
}

// The fixture has exactly two objects and a closed vocabulary of basenames.
inline constexpr char source[] = "sample.txt";
inline constexpr char target[] = "revised.txt";
inline constexpr char other[] = "notes.txt";
inline constexpr char draft[] = "proof.txt";
inline constexpr char archive[] = "archived.txt";
inline constexpr char otherContent[] = "Tandem sample notes\n";
inline constexpr char occupied[] = "occupied.txt";
inline constexpr char content[] = "Tandem sample document\n";

class Workspace final {
    char folder[64] = "/tmp/tandem-file-actions.XXXXXX";
    Fd root;
    string key;
    std::function<void(int)> verifyAuthority;
    bool ephemeral=true;
    friend class Kernel;
    friend struct RestartTest;
    void initialize();
    friend struct Fixture;
    int create() {
        if (!::mkdtemp(folder)) throw Error("create-workspace");
        return ::open(folder, O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_RDONLY);
    }
    void seed(const char *name, const string &bytes) {
        Fd f(::openat(root.get(), name, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600));
        if (f.get() < 0) throw Error("seed");
        writeAll(f.get(), bytes);
    }
    void prepare(bool createSamples) {
        struct stat st{};
        if (::fstat(root.get(), &st) || !S_ISDIR(st.st_mode) || st.st_uid != ::geteuid() ||
            (st.st_mode & 07777) != 0700) throw Error("unsafe-workspace");
        if (!createSamples) return;
        try {
            seed(source, content);
            seed(other, otherContent);
            seed(occupied, "Existing document\n");
            sync(root.get());
            initialize();
        } catch (...) { if (ephemeral) cleanup(); throw; }
    }
    Workspace(Fd verifiedRoot,const string &secret,bool createSamples,std::function<void(int)> verify)
        :root(std::move(verifiedRoot)),key(secret),verifyAuthority(std::move(verify)),ephemeral(false) {
        prepare(createSamples);
    }
public:
    Workspace() : root(create()),key(nonce()+nonce()) { prepare(true); }
    ~Workspace() { if (ephemeral) cleanup(); }
private:
    void cleanup() {
        const char *const names[] = {source, target, other, draft, archive, occupied, "held.txt", ".next", ".operation", ".lock"};
        for (auto name : names) ::unlinkat(root.get(), name, 0);
        ::rmdir(folder);
    }
};

struct Reference { string id, version; };
struct Preview {
    string operation, prompt, from, to;
    bool undo, conflict;
    string request;
};
struct Receipt { string operation, result, current; };

// Exit points used only by the crash-recovery fixture.
enum class Fault {
    None, AfterIntent, AfterRename, AfterCommit,
    HoldIntentStage, HoldIntent, HoldRename, HoldResultStage
};

// Fixed test barriers for an external supervisor. A closed pipe, timeout or
// unexpected token always terminates the test child without resuming a write.
inline void barrier(Fault fault, Fault here) {
    if (fault!=here) return;
    struct stat in{},out{};
    struct pollfd pipe{STDIN_FILENO,POLLIN,0};
    char token;
    if (::fstat(STDIN_FILENO,&in) || !S_ISFIFO(in.st_mode) ||
        ::fstat(STDOUT_FILENO,&out) || !S_ISFIFO(out.st_mode) ||
        ::write(STDOUT_FILENO,"ready\n",6)!=6 || ::poll(&pipe,1,60000)!=1 ||
        ::read(STDIN_FILENO,&token,1)!=1 || token!='c') ::_exit(74);
}

class Kernel final {
    using Clock = std::chrono::steady_clock;
    struct Stamp {
        string identity, change;
        bool same(const Stamp &other) const {
            return !identity.empty() && identity == other.identity && change == other.change;
        }
    };
    struct Object {
        string name;
        Stamp live;
    };
    // Events are immutable after the intent is resolved. Undo appends a
    // reverse event referring to its original operation, preserving history.
    struct Event {
        string operation, request;
        unsigned object;
        string from, to;
        bool undo;
        string phase, change;
    };
    struct Proposal {
        Preview view;
        unsigned object;
        Stamp expected;
        string grant;
        Clock::time_point expiry;
    };
    // One physical journal, two budgets. A failed reverse still needs its
    // immutable request receipt, but it did not consume a successful undo.
    static constexpr size_t historyLimit = 128;
    static constexpr size_t abortedUndoLimit = 128;
    static constexpr size_t entryLimit = historyLimit + abortedUndoLimit;
    static constexpr size_t maxJournal = 64*1024;
    const Workspace &workspace;
    int dir;
    Fd lock;
    const string key;
    string published;
    std::array<Stamp, 2> initial;
    std::array<Object, 2> objects;
    std::vector<Event> events;
    std::vector<size_t> stack;
    size_t abortedUndos=0;
    std::map<string, size_t> byId, byRequest;
    std::map<string, string> outcomes;
    Reference selected;
    unsigned choice=0;
    std::optional<Proposal> pending;
    bool blocked=false;

    static bool allowed(const string &s) {
        return s == source || s == other || s == target || s == draft || s == archive;
    }
    bool missing(const string &name) const {
        struct stat st{};
        return ::fstatat(dir, name.c_str(), &st, AT_SYMLINK_NOFOLLOW) < 0 && errno == ENOENT;
    }
    // Use a pinned, non-following descriptor and compare the complete bounded
    // fixture bytes. A wrong inode cannot inherit an earlier selection.
    Stamp inspect(const string &name, unsigned object) const {
        const string expected = object ? otherContent : content;
        Fd file(::openat(dir, name.c_str(), O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC));
        struct statx st{};
        if (file.get() < 0 || ::statx(file.get(), "", AT_EMPTY_PATH, STATX_BASIC_STATS | STATX_BTIME, &st)
            || !(st.stx_mask & STATX_BTIME) || !S_ISREG(st.stx_mode) || st.stx_nlink != 1
            || st.stx_uid != ::geteuid() || (st.stx_mode & 07777) != 0600 || st.stx_size != expected.size())
            return {};
        char data[64];
        if (::pread(file.get(), data, sizeof(data), 0) != ssize_t(expected.size())
            || std::memcmp(data, expected.data(), expected.size())) return {};
        std::ostringstream identity, change;
        identity << st.stx_dev_major << ':' << st.stx_dev_minor << ':' << st.stx_ino << ':'
                 << st.stx_btime.tv_sec << ':' << st.stx_btime.tv_nsec << ':'
                 << st.stx_mtime.tv_sec << ':' << st.stx_mtime.tv_nsec;
        // The rename itself changes ctime. Rebind this field only when
        // resolving an intent and the expected inode is at its destination.
        change << st.stx_ctime.tv_sec << ':' << st.stx_ctime.tv_nsec;
        return {identity.str(), change.str()};
    }

    // Holding an fd is insufficient once the directory has been detached
    // or the lock basename no longer refers to the inode we locked.
    void checkLease() const {
        struct stat root{},held{},entry{};
        if (::fstat(dir,&root) || !S_ISDIR(root.st_mode) || root.st_uid!=::geteuid() ||
            (root.st_mode & 07777)!=0700) throw Error("unsafe-workspace");
        if (workspace.verifyAuthority) workspace.verifyAuthority(dir);
        if (::fstat(lock.get(),&held) || !S_ISREG(held.st_mode) || held.st_nlink!=1 ||
            held.st_uid!=::geteuid() || (held.st_mode&07777)!=0600 ||
            ::fstatat(dir,".lock",&entry,AT_SYMLINK_NOFOLLOW) ||
            held.st_dev!=entry.st_dev || held.st_ino!=entry.st_ino) throw Error("invalid-lock");
    }

    string readJournal(const char *name=".operation") const {
        Fd f(::openat(dir, name, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC));
        struct stat st{};
        valid(f.get()>=0 && !::fstat(f.get(), &st) && S_ISREG(st.st_mode) && st.st_nlink==1
            && st.st_uid==::geteuid() && (st.st_mode & 07777)==0600 && st.st_size>32
            && st.st_size<=ssize_t(maxJournal));
        string bytes(size_t(st.st_size),'\0');
        valid(::read(f.get(),bytes.data(),bytes.size())==st.st_size);
        return bytes;
    }

    void persist(Fault fault=Fault::None) {
        // Fail closed after any incomplete write. Only reopening the workspace
        // may determine which durable state won.
        blocked=true;
        valid(events.size()<=entryLimit);
        checkLease();
        std::ostringstream out;
        out << "v3 " << events.size() << '\n';
        for (const auto &s:initial) out << s.identity << ' ' << s.change << '\n';
        for (const auto &e:events)
            out << e.operation << ' ' << e.request << ' ' << e.object << ' ' << e.from << ' ' << e.to << ' '
                << unsigned(e.undo) << ' ' << e.phase << ' ' << e.change << '\n';
        out << "end\n";
        const auto body=out.str();
        const auto bytes=mac(key,body)+body;
        if (bytes.size()>maxJournal) throw Error("journal-too-large");
        // Never unlink a presumed stale file. It could be a manually moved
        // document. Abandoned stages die with the temporary test workspace.
        if (!published.empty()) valid(readJournal()==published);
        const string stage=".next."+nonce();
        Fd f(::openat(dir, stage.c_str(), O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600));
        if (f.get() < 0) throw Error("journal-create");
        writeAll(f.get(), bytes);
        barrier(fault, !events.empty() && events.back().phase=="intent" ?
                      Fault::HoldIntentStage : Fault::HoldResultStage);
        // Replace only the previously verified journal. The first publication
        // and both data directions must always use RENAME_NOREPLACE.
        struct stat openFile{},entry{};
        valid(!::fstat(f.get(),&openFile) && !::fstatat(dir,stage.c_str(),&entry,AT_SYMLINK_NOFOLLOW)
              && openFile.st_dev==entry.st_dev && openFile.st_ino==entry.st_ino && entry.st_nlink==1);
        valid(readJournal(stage.c_str())==bytes);
        if (!published.empty()) valid(readJournal()==published);
        checkLease();
        if (::syscall(SYS_renameat2,dir,stage.c_str(),dir,".operation",
                      published.empty()?RENAME_NOREPLACE:0)) throw Error("journal-commit");
        sync(dir);
        published=bytes;
        blocked=false;
    }

    static void valid(bool condition) {
        if (!condition) throw Error("journal-invalid");
    }
    static bool token(const string &s) {
        return s.size()==32 && s.find_first_not_of("0123456789abcdef")==string::npos;
    }

    // Charge a forward operation for its own entry and for the reverse it
    // might need. A committed reverse uses that reservation and pops the
    // stack. An aborted reverse preserves the reservation for a fresh grant.
    size_t reservedHistory() const {
        return events.size()-abortedUndos+stack.size();
    }
    string undoHead() const {
        return blocked || stack.empty() ? string{} : events[stack.back()].operation;
    }

    // Replay metadata, never syscalls. A successful reverse event changes
    // ctime too, so every object carries its most recently observed version.
    void rebuild() {
        stack.clear(); byId.clear(); byRequest.clear(); outcomes.clear();
        abortedUndos=0;
        objects = {{{source,initial[0]}, {other,initial[1]}}};
        blocked=false;
        for (size_t i=0;i<events.size();++i) {
            const Event &e=events[i];
            valid(abortedUndos<abortedUndoLimit);
            valid(e.object<objects.size() && allowed(e.from) && allowed(e.to) && e.from!=e.to);
            valid(token(e.operation) && token(e.request) && byRequest.emplace(e.request,i).second);
            auto &obj=objects[e.object];
            valid(obj.name==e.from && objects[1-e.object].name!=e.to);
            if (e.undo) {
                valid(!stack.empty());
                const auto &forward=events[stack.back()];
                valid(forward.operation==e.operation && forward.object==e.object &&
                      forward.from==e.to && forward.to==e.from);
            } else {
                valid(byId.emplace(e.operation,i).second);
            }
            if (e.phase=="done") {
                valid(!e.change.empty() && e.change.find_first_not_of("0123456789:")==string::npos);
                obj.name=e.to;
                obj.live.change=e.change;
                if (e.undo) stack.pop_back();
                else stack.push_back(i);
                outcomes[e.operation]=e.undo?"undone":"applied";
            } else {
                valid(e.change=="-");
                if (e.phase=="aborted") {
                    if (e.undo) ++abortedUndos;
                    else outcomes[e.operation]="aborted";
                } else {
                    valid(i+1==events.size() && (e.phase=="intent" || e.phase=="review"));
                    outcomes[e.operation]=e.phase;
                    blocked=true;
                }
            }
        }
        // A pending intent has an entry but has not yet changed the stack.
        // Check room for either outcome before recovery writes anything.
        if (blocked) {
            valid((events.back().undo ? reservedHistory()-1 : reservedHistory()+1)<=historyLimit);
        } else valid(reservedHistory()<=historyLimit);
    }

    void recover(Fault fault) {
        published=readJournal();
        const string body=published.substr(32);
        valid(::CRYPTO_memcmp(published.data(),mac(key,body).data(),32)==0);
        std::istringstream in(body);
        string format, end;
        size_t count;
        valid(bool(in >> format >> count) && format=="v3" && count<=entryLimit);
        for (auto &s:initial) {
            valid(bool(in >> s.identity >> s.change) &&
                  s.identity.find_first_not_of("0123456789:")==string::npos &&
                  s.change.find_first_not_of("0123456789:")==string::npos);
        }
        valid(initial[0].identity!=initial[1].identity);
        events.resize(count);
        for (auto &e:events) {
            unsigned reverse;
            valid(bool(in >> e.operation >> e.request >> e.object >> e.from >> e.to >> reverse >> e.phase >> e.change)
                  && reverse<=1);
            e.undo=bool(reverse);
        }
        valid(bool(in >> end) && end=="end" && !(in >> format));
        rebuild();
        if (!events.empty() && events.back().phase=="intent") resolve(fault);
    }

    void resolve(Fault fault=Fault::None) {
        blocked=true;
        auto &e=events.back();
        auto &before=objects[e.object].live;
        auto moved=inspect(e.to,e.object);
        if (missing(e.from) && moved.identity==before.identity) {
            sync(dir);
            e.phase="done";
            e.change=moved.change;
        } else if (missing(e.to) && before.same(inspect(e.from,e.object))) {
            e.phase="aborted";
        } else {
            e.phase="review";
        }
        persist(fault);
        rebuild();
    }

    // Only the live writer can know that rename was skipped or failed with
    // EEXIST. Cold recovery still quarantines an ambiguous two-name state.
    void abortUnmoved() {
        events.back().phase="aborted";
        persist();
        rebuild();
    }

    Preview propose(unsigned index, const string &dest, const string &undoId,const string &request) {
        if (blocked) throw Error("review-required");
        if (!token(request)) throw Error("invalid-request");
        if (byRequest.count(request)) throw Error("duplicate-request");
        // Never discard a receipt to make space. Once the separate failure
        // budget is spent, stop before accepting any further authorization.
        if (abortedUndos>=abortedUndoLimit) throw Error("undo-retry-limit");
        if (undoId.empty() && reservedHistory()+2>historyLimit) throw Error("history-full");
        const auto &obj=objects[index];
        Preview view{undoId.empty()?nonce():undoId, nonce(), obj.name, dest, !undoId.empty(),
                     dest==occupied || objects[1-index].name==dest || !missing(dest),request};
        pending=Proposal{view,index,obj.live,{},Clock::now()+std::chrono::seconds(30)};
        return view;
    }
    friend class Workspace;
    Kernel(Workspace &area, bool create, Fault fault=Fault::None) : workspace(area),
            dir(area.root.get()), lock(::openat(
            dir, ".lock", O_RDWR | (create ? O_CREAT | O_EXCL : 0) | O_NOFOLLOW | O_CLOEXEC, 0600)),
            key(area.key) {
        checkLease();
        if (::flock(lock.get(), LOCK_EX | LOCK_NB)) throw Error("session-busy");
        checkLease();
        if (!create) { recover(fault); return; }
        initial={inspect(source,0),inspect(other,1)};
        if (!missing(".operation") || initial[0].identity.empty() || initial[1].identity.empty())
            throw Error("invalid-fixtures");
        persist();
    }

public:
    explicit Kernel(Workspace &area, Fault fault=Fault::None) : Kernel(area,false,fault) {}
    void revoke() { pending.reset(); selected={}; }
    Reference select(const string &name=source) {
        revoke();
        if (blocked) throw Error("review-required");
        choice=name==objects[0].name?0:1;
        const auto &obj=objects[choice];
        if (obj.name!=name || !obj.live.same(inspect(obj.name,choice))) throw Error("invalid-object");
        selected={nonce(),nonce()};
        return selected;
    }
    Preview preview(const Reference &ref, const string &destination,const string &request=nonce()) {
        pending.reset();
        const auto &obj=objects[choice];
        if ((!allowed(destination) && destination!=occupied) || destination==obj.name)
            throw Error("invalid-name");
        if (selected.id.empty() || ref.id!=selected.id || ref.version!=selected.version ||
            !obj.live.same(inspect(obj.name,choice))) throw Error("stale-selection");
        return propose(choice,destination,{},request);
    }
    string nextUndo() const {
        return abortedUndos>=abortedUndoLimit ? string{} : undoHead();
    }
    std::vector<string> history() const {
        std::vector<string> ids;
        for (const auto &event:events)
            if (!event.undo) ids.push_back(event.operation);
        return ids;
    }
    Preview previewUndo(const string &operation,const string &request=nonce()) {
        revoke();
        if (operation.empty() || operation!=undoHead() || query(operation)!="applied")
            throw Error("undo-unavailable");
        const auto &step=events[stack.back()];
        return propose(step.object,step.from,operation,request);
    }
    // Simulates a trusted local approval. This method is never exported to MCP.
    string approveLocally(const string &prompt) {
        if (!pending || pending->view.prompt != prompt || !pending->grant.empty() ||
            Clock::now() >= pending->expiry) throw Error("approval-invalid");
        if (pending->view.conflict) throw Error("conflict");
        pending->grant = nonce();
        return pending->grant;
    }
    string execute(const string &grant, Fault fault=Fault::None) {
        if (!pending || grant.empty() || pending->grant!=grant) throw Error("grant-invalid");
        const auto proposal=*pending;
        revoke();
        const auto &v=proposal.view;
        if (Clock::now()>=proposal.expiry) throw Error("grant-expired");
        if (!proposal.expected.same(inspect(v.from,proposal.object))) throw Error("changed");
        if (!missing(v.to)) throw Error("conflict");
        events.push_back({v.operation,v.request,proposal.object,v.from,v.to,v.undo,"intent","-"});
        persist(fault);
        if (fault==Fault::AfterIntent) ::_exit(71);
        barrier(fault,Fault::HoldIntent);
        blocked=true;
        valid(readJournal()==published);
        checkLease();
        if (!proposal.expected.same(inspect(v.from,proposal.object))) {
            events.back().phase="review";
            persist();
            rebuild();
            throw Error("changed");
        }
        if (Clock::now()>=proposal.expiry) {
            abortUnmoved();
            throw Error("grant-expired");
        }
        if (::syscall(SYS_renameat2,dir,v.from.c_str(),dir,v.to.c_str(),RENAME_NOREPLACE)) {
            int why=errno;
            if (why==EEXIST && proposal.expected.same(inspect(v.from,proposal.object))) abortUnmoved();
            else resolve();
            throw Error(why==EEXIST?"conflict":"rename-failed");
        }
        if (fault==Fault::AfterRename) ::_exit(72);
        barrier(fault,Fault::HoldRename);
        resolve(fault);
        if (fault==Fault::AfterCommit) ::_exit(73);
        return query(v.operation);
    }
    string query(const string &operation) const {
        auto match=outcomes.find(operation);
        if (match==outcomes.end()) return "unknown";
        const auto index=events.at(byId.at(operation)).object;
        const auto &obj=objects[index];
        if ((match->second=="applied" || match->second=="undone") &&
            !obj.live.same(inspect(obj.name,index))) return "changed";
        return match->second;
    }
    // The immutable request result is distinct from the operation's current
    // state. A late forward retry must not reapply a change already undone.
    std::optional<Receipt> receipt(const string &request,const string &from,
                                   const string &to,const string &undoId={}) const {
        if (!token(request)) throw Error("invalid-request");
        auto it=byRequest.find(request);
        if (it==byRequest.end()) return {};
        const auto &e=events.at(it->second);
        if (from!=e.from || to!=e.to || (e.undo?e.operation:string{})!=undoId)
            throw Error("request-mismatch");
        return Receipt{e.operation,e.phase=="done"?(e.undo?"undone":"applied"):e.phase,query(e.operation)};
    }
};

inline void Workspace::initialize() { Kernel first(*this,true); }

} // namespace sample
