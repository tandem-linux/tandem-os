#pragma once

#include <QBuffer>
#include <QDir>
#include <QFile>
#include <QImageReader>
#include <QJsonArray>
#include <QJsonObject>
#include <QPainter>
#include <QSize>
#include <QStringList>
#include <atomic>
#include <fcntl.h>
#include <linux/openat2.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

// Local photo capability. Names come only from the active native file view.
// No reopen by pathname after verification, no persistent paths or thumbnails.
namespace AlbumGrant {
inline QString version(int fd) {
    struct stat st{};
    if (::fstat(fd, &st) || !S_ISREG(st.st_mode) || st.st_uid != ::geteuid()
        || st.st_nlink != 1 || st.st_size <= 0 || st.st_size > 8*1024*1024) return {};
    return QString("%1:%2:%3:%4:%5").arg(st.st_dev).arg(st.st_ino).arg(st.st_size)
        .arg(st.st_ctim.tv_sec).arg(st.st_ctim.tv_nsec);
}
inline QString version(const QFile &file) { return version(file.handle()); }

inline bool openSelected(QFile &file, const QString &path) {
    const auto home = QDir::homePath();
    if (home == "/" || !path.startsWith(home+"/") || path.contains("/.") || path.contains(QChar::Null) ||
        QDir::cleanPath(path) != path) return false;
    const auto ext = path.section('.', -1).toLower();
    if (ext != "png" && ext != "jpeg" && ext != "jpg") return false;
    const int base = ::open(QFile::encodeName(home).constData(), O_PATH|O_NOFOLLOW|O_DIRECTORY|O_CLOEXEC);
    if (base < 0) return false;
    struct open_how how{};
    how.flags = O_RDONLY|O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC|O_NOCTTY;
    how.resolve = RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS|RESOLVE_NO_XDEV;
    const auto relative = QFile::encodeName(path.mid(home.size()+1));
    int fd = int(::syscall(SYS_openat2, base, relative.constData(), &how, sizeof how));
    ::close(base);
    if (fd < 0) return false;
    if (file.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) return true;
    ::close(fd);
    return false;
}

// Every member must still be the same object. On failure release the whole set.
inline QStringList versions(const QStringList &paths) {
    if (paths.isEmpty() || paths.size() > 4) return {};
    QStringList ids;
    for (const auto &path: paths) {
        QFile f;
        if (!openSelected(f,path)) return {};
        const auto id = version(f);
        if (id.isEmpty() || ids.contains(id)) return {};
        ids << id;
    }
    return ids;
}

// The QML selection is a snapshot taken on a user gesture. Never replace
// the supplied IDs with whatever happens to occupy those paths on a reread.
inline QStringList selectedPaths(const QJsonArray &items, QStringList *ids=nullptr) {
    if (ids) ids->clear();
    if (items.isEmpty() || items.size()>4) return {};
    QStringList paths, expected;
    for (const auto &item:items) {
        const auto entry=item.toObject();
        const auto path=entry.value("path").toString();
        const auto id=entry.value("id").toString();
        if (entry.size()!=2 || path.isEmpty() || id.isEmpty()) return {};
        paths << path;
        expected << id;
    }
    if (versions(paths)!=expected) return {};
    if (ids) *ids=expected;
    return paths;
}

inline QStringList thumbnails(const QStringList &paths, const QStringList &expected,
                              const std::atomic_bool *cancelled=nullptr) {
    if (paths.size() != expected.size() || paths.size() > 4) return {};
    QStringList result;
    for (int i=0; i<paths.size(); ++i) {
        if (cancelled && cancelled->load()) return {};
        QFile f;
        if (!openSelected(f,paths[i]) || version(f) != expected[i]) return {};
        const auto format = paths[i].endsWith(".png",Qt::CaseInsensitive) ? "png" : "jpeg";
        QImageReader image(&f, format);
        image.setAutoDetectImageFormat(false);
        image.setAutoTransform(true);
        const auto size = image.size();
        if (size.isEmpty() || qint64(size.width()) * size.height() > 16000000 ||
            size.width() > 10000 || size.height() > 10000) return {};
        if (size.width()>600 || size.height()>600)
            image.setScaledSize(size.scaled(600,600,Qt::KeepAspectRatio));
        auto tile = image.read();
        if (tile.isNull() || version(f) != expected[i] || (cancelled && cancelled->load())) return {};
        QByteArray data;
        QBuffer out(&data);
        out.open(QIODevice::WriteOnly);
        // Composite to an opaque surface before JPEG encoding. Copying the
        // RGB channels of a transparent PNG could reveal invisible content.
        QImage clean(tile.size(),QImage::Format_RGB32);
        if (clean.isNull()) return {};
        clean.fill(QColor(241,244,248));
        QPainter painter(&clean);
        if (!painter.isActive()) return {};
        painter.drawImage(clean.rect(),tile);
        painter.end();
        if (!clean.save(&out,"JPEG",88)) return {};
        result << QStringLiteral("data:image/jpeg;base64,")+QString::fromLatin1(data.toBase64());
    }
    return result;
}
}
