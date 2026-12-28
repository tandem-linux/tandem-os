#pragma once

#include <QProcess>
#include <signal.h>
#include <sys/prctl.h>
#include <unistd.h>

// Bind the local Python host to the desktop, before exec and before it can
// read a buffered prompt. bwrap's --die-with-parent covers the next hop.
class InferenceProcess final : public QProcess {
public:
    explicit InferenceProcess(QObject *parent=nullptr) : QProcess(parent) {
        const pid_t desktopPid = ::getpid();
        setChildProcessModifier([desktopPid] {
            // A death between fork and prctl does not generate a signal. Check
            // the original PID after arming, without allocating in the child.
            if (::prctl(PR_SET_PDEATHSIG, SIGKILL, 0L, 0L, 0L) != 0 ||
                    ::getppid() != desktopPid)
                ::_exit(126);
        });
    }
};
