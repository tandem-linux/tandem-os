// Both modes create a genuine Wayland toplevel. The standard mode leaves the
// decoration negotiation to Qt, the other embeds the desktop's own WindowBar.
#include <QGuiApplication>
#include <QQmlContext>
#include <QQuickItem>
#include <QQuickStyle>
#include <QQuickView>
#include <QScreen>
#include <QDebug>
#include <QSocketNotifier>
#include <QVariantAnimation>
#include <charconv>
#include <cstddef>
#include <fcntl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
#include "../../apps/desktop/NativeTask.h"

#ifdef TANDEM_TITLE_BLUR
#include "TitleBlur.h"
#endif

namespace {
// Validate the inherited socketpair before Qt can open its Wayland connection.
// Never connect to a path, read this channel or infer other clients' focus.
int inheritedFocusFd()
{
    const auto value = qgetenv("TANDEM_LAB_FOCUS_FD");
    const char *end = value.constData() + value.size();
    int fd = -1;
    const auto parsed = std::from_chars(value.constData(), end, fd);
    if (parsed.ec != std::errc{} || parsed.ptr != end || fd < 3)
        return -1;

    int type = 0;
    socklen_t size = sizeof(type);
    if (getsockopt(fd, SOL_SOCKET, SO_TYPE, &type, &size) != 0 ||
        size != sizeof(type) || type != SOCK_STREAM)
        return -1;
    sockaddr_un address{};
    size = sizeof(address);
    if (getpeername(fd, reinterpret_cast<sockaddr *>(&address), &size) != 0 ||
        address.sun_family != AF_UNIX || size != offsetof(sockaddr_un, sun_path))
        return -1;
    ucred peer{};
    size = sizeof(peer);
    if (getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &peer, &size) != 0 ||
        size != sizeof(peer) || peer.uid != geteuid() || peer.pid <= 0 ||
        fcntl(fd, F_SETFD, FD_CLOEXEC) != 0)
        return -1;
    return fd;
}
}

int main(int argc, char *argv[])
{
    if (argc != 3 || !qEnvironmentVariableIsSet("TANDEM_PRIVATE_LAB"))
        return 2;
    const bool own = QByteArray(argv[1]) == "own";
    int focusFd = -1;
    if (own && qEnvironmentVariableIsSet("TANDEM_LAB_FOCUS_FD")) {
        focusFd = inheritedFocusFd();
        if (focusFd < 0)
            return 2;
        qunsetenv("TANDEM_LAB_FOCUS_FD");
    }
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
        QQuickStyle::setStyle("Basic");
    QGuiApplication app(argc, argv);
    if (!QGuiApplication::platformName().startsWith("wayland"))
        return 2;
    NativeTask task(NativeTask::Role::Viewer);
    if (qEnvironmentVariableIsSet("TANDEM_NATIVE_TASK_FD") && (!own || !task.attach())) return 2;
    // Only this read-only preview can be discarded on a missing hidden-state
    // confirmation. Never apply this policy to normal desktop applications.
    QTimer hiddenDeadline;
    hiddenDeadline.setSingleShot(true);
    QObject::connect(&task, &NativeTask::changed, &app, [&] {
        if (task.minimized()) hiddenDeadline.start(4400);
        else hiddenDeadline.stop();
    });
    QObject::connect(&hiddenDeadline, &QTimer::timeout, &app, [&] {
        if (task.minimized()) {
            qWarning("PREVIEW hidden adapter timeout");
            app.quit();
        }
    });

    qInfo("LAB Qt %s", qVersion());
    const bool glass = qgetenv("TANDEM_LAB_GLASS") == "1";
    app.setDesktopFileName(own ? "org.tandem.LabOwn" : glass ? "org.tandem.LabScene" : "org.tandem.LabQt");
    if (glass && own)
        QQuickWindow::setDefaultAlphaBuffer(true);
    QQuickView view;
    if (glass) {
        view.setColor(Qt::transparent);
        view.rootContext()->setContextProperty("night", qgetenv("TANDEM_LAB_THEME") == "dark");
    }
    if (own || glass)
        view.setFlags(Qt::Window | Qt::FramelessWindowHint);
    view.setTitle(own ? "Tandem" : "Qt");
    view.setResizeMode(QQuickView::SizeRootObjectToView);
    view.rootContext()->setContextProperty("ownDecoration", own);
    view.rootContext()->setContextProperty("nativeView", &view);
    view.rootContext()->setContextProperty("nativeTask", &task);
    const auto slot = qgetenv("TANDEM_LAB_SLOT");
    if (!slot.isEmpty() && slot != "1" && slot != "2") return 2;
    view.rootContext()->setContextProperty("previewSlot", slot.toInt());
    view.rootContext()->setContextProperty("initialScreenSize", view.screen()->size());
    view.setSource(QUrl::fromLocalFile(QString::fromLocal8Bit(argv[2])));
    if (view.status() != QQuickView::Ready)
        return 3;

    // Only the disposable glass test gets a private pipe. Two fixed local
    // poses are sufficient, without sending any control to the compositor.
    if (glass && qgetenv("TANDEM_LAB_DYNAMIC") == "1") {
        struct stat st{};
        if (fstat(STDIN_FILENO, &st) != 0 || !S_ISFIFO(st.st_mode))
            return 2;
        auto *animation = new QVariantAnimation(&view);
        animation->setDuration(1200);
        animation->setEasingCurve(QEasingCurve::InOutCubic);
        QObject::connect(animation, &QVariantAnimation::valueChanged, &view, [&](const QVariant &v) {
            const double t = v.toDouble();
            if (own)
                view.resize(880 + qRound(104*t), 572 + qRound(56*t));
            else
                view.rootObject()->setProperty("progress", t);
        });
        QObject::connect(animation, &QVariantAnimation::finished, &view, []{qInfo("LAB settled");});
        auto *pipe = new QSocketNotifier(STDIN_FILENO, QSocketNotifier::Read, &view);
        QObject::connect(pipe, &QSocketNotifier::activated, &view, [animation] {
            char target;
            if (read(STDIN_FILENO, &target, 1) != 1 || (target != '0' && target != '1')
                    || animation->state() != QAbstractAnimation::Stopped)
                return QCoreApplication::exit(4);
            animation->setStartValue(target == '0' ? 1.0 : 0.0);
            animation->setEndValue(target == '1' ? 1.0 : 0.0);
            animation->start();
        });
    }

    QObject::connect(&view, &QWindow::activeChanged, [&] {
        const bool active = view.isActive();
        if (focusFd >= 0) {
            const char event = active ? 'A' : 'L';
            if (send(focusFd, &event, 1, MSG_DONTWAIT | MSG_NOSIGNAL) != 1) {
                // A lost transition invalidates the entire channel.
                shutdown(focusFd, SHUT_RDWR);
                close(focusFd);
                focusFd = -1;
            }
        }
        qInfo("LAB focus %d", int(active));
    });
    QObject::connect(&view, &QQuickWindow::frameSwapped, &view, [&] {
        qInfo("LAB frame %dx%d scale %.2f bar %d", view.width(), view.height(),
              view.devicePixelRatio(), view.rootObject()->property("barHeight").toInt());
    });
    view.show();
#ifdef TANDEM_TITLE_BLUR
    TitleBlur blur(view);
    if (qgetenv("TANDEM_LAB_TITLE_BLUR")=="1" && (!own || !glass || !blur.start())) {
        qWarning("LAB title blur initialization failed");
        return 6;
    }
#endif
    return app.exec();
}
