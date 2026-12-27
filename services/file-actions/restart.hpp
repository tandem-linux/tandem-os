#pragma once
// Test-only cold-start adapter. Every program invocation derives a single
// fixed fixture relative to its own private build tree. No external path,
// inherited directory FD, ambient model configuration or RPC is accepted.
#include "transaction.hpp"
#include <iostream>

namespace sample {
struct RestartTest {
    static void require(bool ok) {
        if (!ok) throw Error("unrecognized-workspace");
    }

    static Fd trustedBuild() {
        char link[256];
        const auto n=::readlink("/proc/self/exe",link,sizeof(link));
        require(n>0 && n<ssize_t(sizeof(link)));
        const string exe(link,size_t(n));
        const string prefix="/tmp/tandem-file-build.";
        const auto slash=exe.rfind('/');
        require(exe.compare(0,prefix.size(),prefix)==0 && slash==prefix.size()+8 &&
                exe.find('/',prefix.size())==slash && exe.substr(slash)=="/test");
        Fd base(::open(exe.substr(0,slash).c_str(),O_RDONLY|O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC));
        struct stat st{},actual{},self{};
        require(!::fstat(base.get(),&st) && st.st_uid==::geteuid() && (st.st_mode&07777)==0700);
        require(!::stat("/proc/self/exe",&self) &&
                !::fstatat(base.get(),"test",&actual,AT_SYMLINK_NOFOLLOW) &&
                actual.st_dev==self.st_dev && actual.st_ino==self.st_ino && actual.st_uid==::geteuid() &&
                S_ISREG(actual.st_mode) && actual.st_nlink==1 && !(actual.st_mode&0022));
        return base;
    }

    static string directoryId(int dir) {
        struct statx st{};
        require(::statx(dir,"",AT_EMPTY_PATH,STATX_BASIC_STATS|STATX_BTIME,&st)==0 &&
                (st.stx_mask&STATX_BTIME) && S_ISDIR(st.stx_mode) && st.stx_uid==::geteuid() &&
                (st.stx_mode&07777)==0700);
        std::ostringstream out;
        out << st.stx_dev_major << ':' << st.stx_dev_minor << ':' << st.stx_ino << ':'
            << st.stx_btime.tv_sec << ':' << st.stx_btime.tv_nsec;
        return out.str();
    }

    // The authority is outside the data directory. A copied journal or
    // replacement directory cannot supply its own root identity.
    static string secret(int base,int dir,bool create) {
        const string binding=directoryId(base)+"/"+directoryId(dir)+" ";
        if (create) {
            Fd anchor(::openat(base,"authority",O_WRONLY|O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC,0600));
            require(anchor.get()>=0);
            const string key=nonce()+nonce();
            writeAll(anchor.get(),binding+key);
            sync(base);
            return key;
        }
        Fd anchor(::openat(base,"authority",O_RDONLY|O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC));
        struct stat st{};
        require(!::fstat(anchor.get(),&st) && S_ISREG(st.st_mode) && st.st_uid==::geteuid() &&
                (st.st_mode&07777)==0600 && st.st_nlink==1 && st.st_size==ssize_t(binding.size()+64));
        string bytes(size_t(st.st_size),'\0');
        require(::read(anchor.get(),bytes.data(),bytes.size())==st.st_size &&
                bytes.compare(0,binding.size(),binding)==0);
        const auto key=bytes.substr(binding.size());
        require(key.find_first_not_of("0123456789abcdef")==string::npos);
        return key;
    }

    struct Step {
        unsigned request, undoOf;
        string from, to;
    };
    static string id(unsigned request) {
        std::ostringstream out;
        out << std::setfill('0') << std::setw(32) << request;
        return out.str();
    }

    static int run(const string &command,Fault fault) {
        // Only these fixed test gestures may issue a simulated local approval.
        static const std::map<string,Step> steps{
            {"first",  {1,0,source,target}},
            {"second", {2,0,other,archive}},
            {"third",  {3,0,target,draft}},
            {"back3",  {4,3,draft,target}},
            {"back2",  {5,2,archive,other}},
            {"back1",  {6,1,target,source}},
            {"retry3", {7,3,draft,target}},
            {"again",  {8,0,source,target}},
        };
        if (!steps.count(command) && command!="init" && command!="status" && command!="mismatch") return 64;
        const bool create=command=="init";
        auto base=trustedBuild();
        if (create) require(::mkdirat(base.get(),"fixture",0700)==0);
        Fd dir(::openat(base.get(),"fixture",O_DIRECTORY|O_NOFOLLOW|O_RDONLY|O_CLOEXEC));
        require(dir.get()>=0);
        auto key=secret(base.get(),dir.get(),create);
        Workspace area(std::move(dir),key,create,[&base,&key](int active) {
            auto current=trustedBuild();
            require(directoryId(current.get())==directoryId(base.get()));
            Fd live(::openat(current.get(),"fixture",O_DIRECTORY|O_NOFOLLOW|O_RDONLY|O_CLOEXEC));
            require(live.get()>=0 && directoryId(live.get())==directoryId(active));
            require(secret(current.get(),live.get(),false)==key);
        });
        Kernel k(area,fault);
        if (create || command=="status") {
            std::cout<<"history";
            for (const auto &operation:k.history()) std::cout<<' '<<k.query(operation);
            std::cout<<'\n';
            return 0;
        }
        if (command=="mismatch") {
            k.receipt(id(1),source,draft);
            throw Error("expected-request-mismatch");
        }
        const Step &step=steps.at(command);
        string undoId;
        if (step.undoOf) {
            auto forward=k.receipt(id(step.undoOf),step.to,step.from);
            if (!forward) throw Error("missing-step");
            undoId=forward->operation;
        }
        const string request=id(step.request);
        auto old=k.receipt(request,step.from,step.to,undoId);
        if (old) {
            std::cout<<"duplicate "<<old->result<<' '<<old->current<<'\n';
            return 0;
        }
        auto p=step.undoOf ? k.previewUndo(undoId,request) : k.preview(k.select(step.from),step.to,request);
        require(p.from==step.from && p.to==step.to);
        auto result=k.execute(k.approveLocally(p.prompt),fault);
        std::cout<<"new "<<result<<'\n';
        return 0;
    }
};
} // namespace sample
