// Local-only unit test. No live session, agent host, or user photos required.
#include "AlbumGrant.h"
#include <QCoreApplication>
#include <QTemporaryDir>
#include <cassert>
#include <cstdio>

int main(int argc,char **argv) {
    QTemporaryDir tmp;
    assert(tmp.isValid());
    qputenv("HOME",tmp.path().toUtf8());
    QCoreApplication app(argc,argv);
    const auto path=tmp.filePath("transparent.png");
    QImage invisible(100,100,QImage::Format_ARGB32);
    invisible.fill(qRgba(251,2,3,0));
    invisible.setText("Author","private metadata");
    assert(invisible.save(path));
    const auto ids=AlbumGrant::versions({path});
    assert(ids.size()==1);
    const std::atomic_bool cancelled(true);
    assert(AlbumGrant::thumbnails({path},ids,&cancelled).isEmpty());
    const auto thumbs=AlbumGrant::thumbnails({path},ids);
    assert(thumbs.size()==1);
    auto bytes=QByteArray::fromBase64(thumbs.front().section(',',1).toLatin1());
    auto decoded=QImage::fromData(bytes,"jpeg");
    assert(!decoded.isNull() && decoded.textKeys().isEmpty());
    auto rgb=decoded.pixelColor(25,25);
    assert(rgb.green()>230 && rgb.blue()>230);
    assert(!bytes.contains("private metadata"));
    auto alias=tmp.filePath("alias.png");
    assert(QFile::link(path,alias));
    assert(AlbumGrant::versions({alias}).isEmpty());
    assert(AlbumGrant::versions({path,path}).isEmpty());
    assert(AlbumGrant::versions({tmp.filePath("../escape.jpg")}).isEmpty());
    const auto select=[](const QString &name){
        int fd=::open(QFile::encodeName(name).constData(),O_PATH|O_NOFOLLOW|O_CLOEXEC);
        assert(fd>=0);
        const auto id=AlbumGrant::version(fd);
        ::close(fd);
        assert(!id.isEmpty());
        return QJsonObject{{"path",name},{"id",id}};
    };
    const auto other=tmp.filePath("other.png");
    assert(invisible.save(other));
    const QJsonArray selected{select(other),select(path)};
    const QStringList paths{other,path};
    QStringList verified;
    assert(AlbumGrant::selectedPaths(selected,&verified)==paths);
    assert(verified==AlbumGrant::versions(paths));
    assert(AlbumGrant::selectedPaths({path},&verified).isEmpty() && verified.isEmpty());
    assert(AlbumGrant::selectedPaths({selected.at(0),selected.at(0)}).isEmpty());
    assert(AlbumGrant::selectedPaths({QJsonObject{{"path",path}}}).isEmpty());
    assert(AlbumGrant::selectedPaths({QJsonObject{{"path",path},{"id",""}}}).isEmpty());

    // Even a byte-identical atomic replacement before a refresh cannot
    // inherit a previous selection. Repeat the read, then explicitly reselect.
    const auto replacement=tmp.filePath("replacement.png");
    assert(QFile::copy(path,replacement));
    assert(::rename(QFile::encodeName(replacement).constData(),QFile::encodeName(path).constData())==0);
    verified=ids;
    assert(AlbumGrant::selectedPaths(selected,&verified).isEmpty() && verified.isEmpty());
    assert(AlbumGrant::selectedPaths(selected,&verified).isEmpty() && verified.isEmpty());
    assert(AlbumGrant::selectedPaths({select(other),select(path)},&verified)==paths);
    assert(verified==AlbumGrant::versions(paths));
    assert(AlbumGrant::thumbnails(paths,verified).size()==2);
    assert(AlbumGrant::thumbnails({path},ids).isEmpty());
    assert(AlbumGrant::versions({path})!=ids);
    puts("PASS opaque preview, stripped metadata, alias, duplicates, stale selection after atomic replacement and explicit reselection");
}
