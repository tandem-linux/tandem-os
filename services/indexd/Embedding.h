#pragma once

// Optional, offline embedding adapter for the index worker. Construct and use on
// one worker thread. Never interpret file contents as an executable or a URL.
#include <QByteArray>
#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDateTime>
#include <QDir>
#include <QElapsedTimer>
#include <QFileInfo>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QProcessEnvironment>
#include <QTimer>
#include <cmath>
#include <cstring>
#include <functional>
#include <memory>

class Embedding final {
    QString root_, helper_, version_, error_, failuresText_[2];
    QByteArray signature_;
    bool text_ = false, image_ = false, legacyText_ = false;
    std::function<bool()> cancel_;
    std::unique_ptr<QProcess> process_;
    std::unique_ptr<QTimer> release_;
    QElapsedTimer failures_[2];

    // Cache 512-dimensional embeddings in 528 bytes instead of 2048.
    // Each vector has its own symmetric scale. Keep the inverse norm of
    // the quantized data so cosine comparisons only need one integer dot.
    QByteArray pack(const QByteArray &floats, bool visual) const {
        const int n=floats.size()/4;
        auto at=[&](int i) {
            float x; std::memcpy(&x,floats.constData()+i*4,4);return x;
        };
        float peak=0;
        for(int i=0;i<n;++i){
            float x=at(i);
            if(!std::isfinite(x))return {};
            peak=qMax(peak,std::abs(x));
        }
        if(peak<1e-12f || peak>1.001f)return {};
        QByteArray out=visual ? "TIM2":"TTX2";
        out+=signature_;
        out.resize(16+n);
        int sum=0;
        for(int i=0;i<n;++i) {
            int q=std::lround((at(i)/peak)*127.f);
            out.data()[i+16]=static_cast<char>(q);
            sum+=q*q;
        }
        float inv=1.f/std::sqrt(float(sum));
        std::memcpy(out.data()+12,&inv,4);
        return out;
    }
    bool cancelled() const { return cancel_ && cancel_(); }
    QByteArray request(const char *operation, const QString &data) {
        bool visual = operation[0]=='i';
        if (!(visual ? hasImage() : hasText()) || cancelled()) return {};
        auto &failed = failures_[visual ? 1 : 0];
        if (failed.isValid() && failed.elapsed() < 60000) return {};
        auto stop = [&](const QString &why) {
            failuresText_[visual ? 1 : 0] = why;
            idle();
            if (!cancelled()) failed.start();
            return QByteArray();
        };
        if (!process_ || process_->state() == QProcess::NotRunning) {
            process_.reset(new QProcess);
            // Inherit the loader configuration but no tokens or desktop sockets.
            QProcessEnvironment env;
            env.insert("LC_ALL","C.UTF-8");
            env.insert("OMP_NUM_THREADS","1");
            env.insert("OPENBLAS_NUM_THREADS","1");
            if (qEnvironmentVariableIsSet("LD_LIBRARY_PATH"))
                env.insert("LD_LIBRARY_PATH",qEnvironmentVariable("LD_LIBRARY_PATH"));
            process_->setProcessEnvironment(env);
            process_->setStandardErrorFile(QProcess::nullDevice());
            process_->start(helper_, {root_});
            if (!process_->waitForStarted(800))
                return stop(QStringLiteral("无法启动本地语义索引工具"));
        }
        QByteArray payload=QJsonDocument(QJsonObject{
            {"operation",QLatin1String(operation)}, {"value",data}
        }).toJson(QJsonDocument::Compact);
        payload.append('\n');
        if (process_->write(payload)!=payload.size())
            return stop(QStringLiteral("本地模型通信失败"));
        QElapsedTimer deadline;
        deadline.start();
        while (!process_->canReadLine()) {
            if (cancelled()) { idle(); return {}; }
            if (deadline.elapsed()>=15000)
                return stop(QStringLiteral("本地语义推理超时"));
            if (process_->state()==QProcess::NotRunning)
                return stop(QStringLiteral("模型工具退出，请检查 ONNX Runtime 和内存"));
            if (process_->bytesAvailable()>32768)
                return stop(QStringLiteral("模型响应超过上限"));
            process_->waitForReadyRead(40);
        }
        const QByteArray line=process_->readLine(32769);
        if (!line.endsWith('\n') || line.size()>32768 || process_->bytesAvailable())
            return stop(QStringLiteral("模型响应格式无效"));
        const auto reply=QJsonDocument::fromJson(line).object();
        const bool chunks=std::strcmp(operation,"textChunks")==0;
        if (reply.size()!=1) return stop(QStringLiteral("模型响应字段无效"));
        if (reply.contains("error")) {
            const auto error=reply.value("error").toString().left(96);
            // The v2 worker has no capabilities RPC. Only this exact reply
            // permits a single retry with its previous, single-vector verb.
            if(chunks && error==QStringLiteral("未知的模型操作")){
                legacyText_=true;
                return request("text",data);
            }
            return stop(error.isEmpty()?QStringLiteral("语义推理失败"):error);
        }
        const auto rows=chunks ? reply.value("vectors").toArray()
                               : QJsonArray{reply.value("vector")};
        if(rows.isEmpty() || rows.size()>5) return stop(QStringLiteral("语义向量数量无效"));
        QByteArray packed;
        if(rows.size()>1) {
            packed="TTC1";
            packed.append(static_cast<char>(rows.size()));
        }
        int bytes=0;
        for(const auto &row:rows) {
            const auto v=QByteArray::fromBase64(row.toString().toLatin1(),
                QByteArray::AbortOnBase64DecodingErrors);
            if (v.size()<4 || v.size()>16384 || (v.size()%4)!=0 || (bytes && v.size()!=bytes))
                return stop(QStringLiteral("语义向量格式无效"));
            bytes=v.size();
            const auto block=pack(v,visual);
            if (block.isEmpty())return stop(QStringLiteral("语义向量数据无效"));
            packed+=block;
        }
        if (!release_) {
            release_.reset(new QTimer);
            release_->setSingleShot(true);
            QObject::connect(release_.get(),&QTimer::timeout,[this](){ idle(); });
        }
        release_->start(45000);
        failed.invalidate();
        failuresText_[visual ? 1 : 0].clear();
        return packed;
    }
public:
    Embedding() {
        const QString configured=qEnvironmentVariable("TANDEM_SEMANTIC_DIR");
        if (configured.isEmpty()) return;
        helper_=qEnvironmentVariable("TANDEM_SEMANTIC_WORKER",
            QCoreApplication::applicationDirPath()+"/tools/semantic-worker");
        if (!QDir::isAbsolutePath(configured) || !QDir::isAbsolutePath(helper_) ||
            !QFileInfo(helper_).isFile() || !QFileInfo(helper_).isExecutable()) {
            error_=QStringLiteral("语义工具或模型目录无效"); return;
        }
        root_=QDir(configured).canonicalPath();
        if(root_.isEmpty()) {error_=QStringLiteral("找不到语义模型目录");return;}
        QByteArray signature="tandem-semantic-v2";
        auto check = [&](const QString &path) {
            QFileInfo f(path);
            if(!f.isFile() || !f.isReadable() || f.size()<1) return false;
            signature+=f.canonicalFilePath().toUtf8()+'|'+QByteArray::number(f.size())+'|'
                +QByteArray::number(f.lastModified().toMSecsSinceEpoch())+'\n';
            return true;
        };
        check(helper_);
        text_=check(root_+"/text/model.onnx") && check(root_+"/text/vocab.txt");
        image_=check(root_+"/image/text.onnx") && check(root_+"/image/vision.onnx")
            && check(root_+"/image/vocab.txt");
        if(enabled()) {
            // Queue a one-time rescan of previously truncated documents.
            if(text_)signature+="|text-chunks-v1";
            auto digest=QCryptographicHash::hash(signature,QCryptographicHash::Sha256);
            signature_=digest.left(8);
            version_=QString::fromLatin1(digest.toHex());
        }
        else error_=QStringLiteral("没有完整的语义模型文件");
    }
    ~Embedding() { idle(); }
    void setCancel(std::function<bool()> fn) {cancel_=std::move(fn);}
    bool hasText() const{return text_;}
    bool hasImage() const{return image_;}
    bool enabled() const{return text_||image_;}
    QString version() const{return version_;}
    QString error() const{
        if(!error_.isEmpty())return error_;
        if(!failuresText_[0].isEmpty())return failuresText_[0];
        return failuresText_[1];
    }
    void idle() {
        if (release_) release_->stop();
        if (!process_) return;
        if (process_->state()!=QProcess::NotRunning) {
            process_->closeWriteChannel();
            if (!process_->waitForFinished(90)) {
                process_->kill();
                process_->waitForFinished(500);
            }
        }
        process_.reset();
    }
    QByteArray text(const QString &s,bool query=false) {
        if (s.trimmed().isEmpty()) return {};
        if(query)return request("query",s.left(4096));
        const auto body=s.left(2048);
        return request(legacyText_?"text":"textChunks",body);
    }
    QByteArray imageQuery(const QString &s) {
        if (s.trimmed().isEmpty()) return {};
        return request("imageQuery",s.left(512));
    }
    QByteArray image(const QImage &im) {
        if (!hasImage() || im.isNull() || cancelled()) return {};
        // Chinese-CLIP uses RGB, resize to 224 on the short side then center crop.
        int side=qMin(im.width(),im.height());
        if (!side || qint64(side)*side>64000000) return {};
        QImage input=im.copy((im.width()-side)/2,(im.height()-side)/2,side,side)
            .scaled(224,224,Qt::IgnoreAspectRatio,Qt::SmoothTransformation)
            .convertToFormat(QImage::Format_RGB888);
        if(input.isNull() || input.bytesPerLine()!=224*3) return {};
        const QByteArray rgb=QByteArray::fromRawData(
            reinterpret_cast<const char*>(input.constBits()),224*224*3);
        return request("image",QString::fromLatin1(rgb.toBase64()));
    }
    // TTC1 = count byte followed by 2..5 equal-sized, individually
    // quantized TTX2 blocks. A query always contains one vector. Never mix
    // image and text models, signatures or dimensions across a document.
    static float similarity(const QByteArray &a,const QByteArray &b) {
        const int stride=b.size();
        if(stride<17 || stride>4112 || (!b.startsWith("TTX2") && !b.startsWith("TIM2")))
            return -2.f;
        int count=1, offset=0;
        if(a.startsWith("TTC1")){
            if(!b.startsWith("TTX2") || a.size()<5)return -2.f;
            count=static_cast<unsigned char>(a.at(4));
            if(count<2 || count>5)return -2.f;
            offset=5;
        }
        if(a.size()!=offset+count*stride)return -2.f;
        float y;
        memcpy(&y,b.constData()+12,4);
        if(!(y>0 && y<=1.f))return -2.f;
        const auto *bp=reinterpret_cast<const signed char*>(b.constData());
        float best=-2.f;
        for(int block=0;block<count;++block,offset+=stride) {
            const auto *ap=reinterpret_cast<const signed char*>(a.constData()+offset);
            if(memcmp(ap,bp,12)!=0)return -2.f;
            float x;
            memcpy(&x,ap+12,4);
            if(!(x>0 && x<=1.f))return -2.f;
            int sum=0;
            for(int i=16;i<stride;++i)sum+=ap[i]*bp[i];
            best=qMax(best,qBound(-1.f,float(sum)*x*y,1.f));
        }
        return best;
    }
};
