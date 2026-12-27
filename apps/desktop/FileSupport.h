#pragma once
#include <QQuickImageProvider>
#include <QFileSystemWatcher>
#include <QFileDialog>
#include <QImageReader>
#include <QTemporaryDir>
#include <QPainter>
#include <QProcess>
#include <QDateTime>
#include <QUrl>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

// Do not block on FIFOs or follow a link if a directory changes while a thumbnail is queued.
inline bool managedRead(QFile &f,const QString &path,qint64 limit){
    if(!path.startsWith('/'))return false;
    int fd=::open(QFile::encodeName(path).constData(),O_RDONLY|O_NONBLOCK|O_NOFOLLOW|O_CLOEXEC);
    if(fd<0)return false;
    struct stat st;
    if(::fstat(fd,&st)||!S_ISREG(st.st_mode)||st.st_size>limit||
       !f.open(fd,QIODevice::ReadOnly,QFileDevice::AutoCloseHandle)){::close(fd);return false;}
    return true;
}
class NativeThumbnails final: public QQuickImageProvider {
public:
    NativeThumbnails():QQuickImageProvider(QQuickImageProvider::Image,QQmlImageProviderBase::ForceAsynchronousImageLoading){}
    QImage requestImage(const QString &id,QSize *size,const QSize &bounds) override{
        const QString path=QString::fromUtf8(QByteArray::fromHex(id.section('/',-1).toLatin1()));
        QSize cap=bounds.isValid()?bounds.boundedTo(QSize(2000,1400)):QSize(242,192);
        QImage img;
        QFile input;
        if(managedRead(input,path,64LL*1024*1024)){
            QImageReader reader(&input);
            auto format=reader.format().toLower();
            if(format=="jpeg"||format=="png"||format=="webp"||format=="bmp"||format=="gif"){
                QSize s=reader.size();
                if(s.width()>0&&s.height()>0&&qint64(s.width())*s.height()<=40000000){
                    reader.setAutoTransform(true);
                    reader.setScaledSize(s.scaled(cap,Qt::KeepAspectRatio));
                    img=reader.read();
                }
            }
        }
        if(img.isNull()){
            img=QImage(140,110,QImage::Format_ARGB32_Premultiplied);img.fill(Qt::transparent);
            QPainter p(&img);p.setRenderHint(QPainter::Antialiasing);p.setPen(Qt::NoPen);p.setBrush(QColor("#91b4e2"));
            p.drawRoundedRect(6,6,128,98,14,14);p.setBrush(Qt::white);p.drawEllipse(88,20,20,20);
            p.drawPolygon(QPolygon({QPoint(20,87),QPoint(55,44),QPoint(83,73),QPoint(100,57),QPoint(122,87)}));
        }
        if(size)*size=img.size();
        return img;
    }
};
class FileSupport final:public QObject {
    Q_OBJECT
    QFileSystemWatcher watcher;
    QHash<QString,QString> folders;
    QTimer debounce;
    QSet<QString> changed;
    QProcess *reader=nullptr;
    int serial=0;
public:
    FileSupport(){
        debounce.setInterval(185);debounce.setSingleShot(true);
        connect(&watcher,&QFileSystemWatcher::directoryChanged,this,[this](const QString &s){
            changed.insert(s);if(!debounce.isActive())debounce.start();
        });
        connect(&debounce,&QTimer::timeout,this,[this]{
            auto dirs=changed;changed.clear();for(const auto &dir:dirs)emit updated(dir);
        });
    }
    ~FileSupport(){stopRead();}
    Q_INVOKABLE QString token(){return QStringLiteral("file-pane-")+QString::number(++serial);}
    Q_INVOKABLE void watch(QString tag,QString path){
        const QString old=folders.take(tag);
        if(!old.isEmpty()&&old!=path&&!folders.values().contains(old)&&watcher.directories().contains(old))
            watcher.removePath(old);
        if(!path.startsWith('/'))return;
        if(watcher.directories().contains(path)||watcher.addPath(path))folders.insert(tag,path);
    }
    Q_INVOKABLE QString image(const QString &path,double stamp) const{
        return "image://native/"+QString::number(qint64(stamp))+"/"+QString::fromLatin1(path.toUtf8().toHex());
    }
    Q_INVOKABLE QString chooseImage(){
        return QFileDialog::getOpenFileName(nullptr,"选择参考图片",QDir::homePath(),"图片 (*.jpg *.jpeg *.webp *.png *.JPG *.JPEG *.PNG)");
    }
    Q_INVOKABLE QString chooseFolder(QString start){
        return QFileDialog::getExistingDirectory(nullptr,"仅索引所选文件夹",start.startsWith('/')?start:QDir::homePath());
    }
    Q_INVOKABLE void stopRead(){
        if(!reader)return;
        auto p=reader;reader=nullptr;
        p->disconnect(this);
        if(p->state()!=QProcess::NotRunning){p->kill();p->waitForFinished(400);}
        p->deleteLater();
    }
    Q_INVOKABLE void preview(QString path){
        stopRead();
        if(!QFileInfo(path).isFile()||QFileInfo(path).isSymLink()){emit text(path,QString());return;}
        auto suffix=QFileInfo(path).suffix().toLower();
        if(suffix=="pdf"){
            if(QFileInfo(path).size()>67108864||!QFileInfo("/usr/bin/pdftotext").isExecutable()){
                emit text(path,QString());return;
            }
            auto p=reader=new QProcess(this);p->setStandardErrorFile(QProcess::nullDevice());
            auto finish=[this,p,path](){
                if(p!=reader)return;
                auto bytes=p->read(98304);reader=nullptr;
                emit text(path,QString::fromUtf8(bytes));p->deleteLater();
            };
            connect(p,QOverload<int,QProcess::ExitStatus>::of(&QProcess::finished),this,[finish](int,QProcess::ExitStatus){finish();});
            connect(p,&QProcess::errorOccurred,this,[finish](QProcess::ProcessError err){if(err==QProcess::FailedToStart)finish();});
            connect(p,&QProcess::readyReadStandardOutput,this,[p](){if(p->bytesAvailable()>98304)p->kill();});
            QTimer::singleShot(4500,p,[p](){if(p->state()!=QProcess::NotRunning)p->kill();});
            p->start("/usr/bin/pdftotext",{"-l","4","-enc","UTF-8",path,"-"});return;
        }
        QFile file;
        if(!managedRead(file,path,1024LL*1024*1024)){emit text(path,QString());return;}
        auto bytes=file.read(98304);
        emit text(path,bytes.contains('\0')?QString():QString::fromUtf8(bytes));
    }
signals:
    void updated(QString path);
    void text(QString path,QString content);
};
