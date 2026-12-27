#include "Embedding.h"
#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QThreadPool>
#include <cassert>
#include <cstdio>

namespace {
int fdCount(){
    return QDir("/proc/self/fd").entryList(QDir::AllEntries|QDir::NoDotAndDotDot).size();
}
float component(const QByteArray &v,int n){
    return static_cast<signed char>(v[16+n]);
}
void testProtocol() {
    const auto worker=qgetenv("TANDEM_SEMANTIC_WORKER");
    QTemporaryDir dir;
    assert(dir.isValid());
    QFile fixture(dir.filePath("protocol.py"));
    assert(fixture.open(QFile::WriteOnly|QFile::NewOnly));
    fixture.write(R"PY(#!/usr/bin/python3 -I
import base64, json, struct, sys
def encode(*v):
    return base64.b64encode(struct.pack('<%df'%len(v),*v)).decode()
x=encode(1,0)
y=encode(0,1)
replies={'two':{'vectors':[x,y]}, 'legacy':{'error':'未知的模型操作'},
         'failed':{'error':'推理失败'}, 'extra':{'vectors':[x],'vector':y},
         'long':{'vectors':[x]*6}, 'empty':{'vectors':[]},
         'nan':{'vectors':[x,encode(float('nan'),1)]}, 'mixed':{'vectors':[x,encode(1)]},
         'invalid':{'vectors':[x+'!']},'oversize':{'vectors':['x'*32768]}}
for line in sys.stdin:
    req=json.loads(line)
    reply=replies[req['value']] if req['operation']=='textChunks' else {'vector':y}
    print(json.dumps(reply),flush=True)
)PY");
    fixture.close();
    assert(fixture.setPermissions(QFile::ReadOwner|QFile::ExeOwner));
    qputenv("TANDEM_SEMANTIC_WORKER",fixture.fileName().toUtf8());
    {
        Embedding current;
        auto chunks=current.text("two");
        assert(chunks.size()==5+2*18 && chunks.startsWith("TTC1"));
        assert(Embedding::similarity(chunks,current.text("q",true))>.9999f);
        Embedding legacy;
        auto v=legacy.text("legacy");
        assert(v.size()==18 && legacy.text("two")==v);
    }
    for(auto key:{"failed","extra","long","empty","nan","mixed","invalid","oversize"}){
        Embedding bad;
        assert(bad.text(key).isEmpty() && !bad.error().isEmpty());
    }
    qputenv("TANDEM_SEMANTIC_WORKER",worker);
    std::puts("PASS two-block protocol, explicit legacy retry and rejection of 8 malformed or failed replies");
}
}
int main(int argc,char** argv){
    QCoreApplication app(argc,argv);
    QByteArray root=qgetenv("TANDEM_SEMANTIC_DIR");
    qunsetenv("TANDEM_SEMANTIC_DIR");
    {Embedding off;assert(!off.enabled());assert(off.text("海岸").isEmpty());}
    qputenv("TANDEM_SEMANTIC_DIR",root);
    testProtocol();
    Embedding emb;
    assert(emb.enabled() && emb.hasText() && emb.hasImage());
    const QString version=emb.version();
    assert(version.size()==64);
    auto plain=emb.text("海岸 SEASIDE");
    if(plain.isEmpty())std::fprintf(stderr,"%s\n",qPrintable(emb.error()));
    assert(plain.size()==16+8);
    for(int i=0;i<8;i++){
        const int expected[]={2,4,5,6,7,3,0,0};
        assert(std::abs(component(plain,i)/component(plain,0)*2-expected[i])<.15f);
    }
    auto q=emb.text("海岸",true);
    assert(std::abs(component(q,1)/component(q,0)-4.f)<.15f);
    assert(Embedding::similarity(q,q)>.9999f);
    // A match in the last block must beat all earlier, less relevant blocks.
    // A malformed block anywhere must invalidate the entire cached document.
    QByteArray many("TTC1");
    many.append(char(5)).append(plain.repeated(4)).append(q);
    assert(Embedding::similarity(many,q)>.9999f);
    assert(Embedding::similarity(plain,q)<Embedding::similarity(many,q));
    assert(Embedding::similarity(many.left(many.size()-1),q)==-2.f);
    assert(Embedding::similarity(many+"x",q)==-2.f);
    assert(Embedding::similarity(many.left(4),q)==-2.f);
    assert(Embedding::similarity(many,many)==-2.f);
    auto invalid=many;
    invalid[5+plain.size()+4]=char(invalid.at(5+plain.size()+4)^1);
    assert(Embedding::similarity(invalid,q)==-2.f);
    invalid=many;
    memset(invalid.data()+5+12,0,4);
    assert(Embedding::similarity(invalid,q)==-2.f);
    for(int n:{0,1,6,255}){
        invalid=QByteArray("TTC1").append(char(n)).append(plain.repeated(n));
        assert(Embedding::similarity(invalid,q)==-2.f);
    }
    std::puts("PASS max cosine across 5 blocks, rejecting wrong signatures, lengths, counts and scales");
    QImage im(320,270,QImage::Format_RGB888);
    im.fill(qRgb(255,0,0));
    auto red=emb.image(im);
    auto caption=emb.imageQuery("海");
    assert(caption.size()==16+3 && red.size()==caption.size());
    assert(component(red,0)>0 && component(red,1)<0 && component(red,2)<0);
    assert(Embedding::similarity(red,red)>.9999f);
    assert(std::abs(Embedding::similarity(red,caption))<=1.f);
    auto wrong=caption;wrong[1]='T';
    assert(Embedding::similarity(red,wrong)==-2.f);
    auto stale=caption;stale[6]=char(stale[6]^1);
    assert(Embedding::similarity(red,stale)==-2.f);
    assert(Embedding::similarity(red,q)==-2.f);
    assert(Embedding::similarity(QByteArray("TTC1").append(char(2))+red+red,red)==-2.f);
    assert(Embedding::similarity(red,{})==-2.f);
    emb.idle();
    // Drop Qt image-scaling threads before counting. Their eventfds expire
    // independently after 30s and are not worker pipes.
    assert(QThreadPool::globalInstance()->waitForDone(5000));
    const int baseline=fdCount();
    for(int i=0;i<24;++i){
        assert(emb.text("海岸 SEASIDE")==plain);
        assert(emb.image(im)==red);
        emb.idle();
    }
    assert(QThreadPool::globalInstance()->waitForDone(5000));
    assert(fdCount()==baseline);
    int polls=0;
    emb.setCancel([&](){ return ++polls>1; });
    assert(emb.text("海岸").isEmpty());
    emb.setCancel({});
    assert(emb.text("海岸 SEASIDE")==plain);
    emb.idle();
    assert(fdCount()==baseline);
    if(qEnvironmentVariableIsSet("TANDEM_TEST_IDLE")){
        assert(emb.text("海岸 SEASIDE")==plain);
        assert(fdCount()>baseline);
        QTimer::singleShot(49000,Qt::PreciseTimer,&app,&QCoreApplication::quit);
        app.exec();
        assert(fdCount()==baseline);
        std::puts("PASS idle worker released and descriptors closed after 45s");
    }
    // An incompatible graph gets a separate directory and does not touch the input.
    QTemporaryDir scratch;
    assert(scratch.isValid() && QDir(scratch.path()).mkdir("text"));
    qputenv("TANDEM_SEMANTIC_DIR",scratch.path().toUtf8());
    assert(QFile::copy(QString::fromUtf8(root)+"/text/vocab.txt",scratch.path()+"/text/vocab.txt"));
    QFile fixture(scratch.path()+"/text/model.onnx");
    assert(fixture.open(QFile::WriteOnly|QFile::NewOnly));
    fixture.write("invalid");
    fixture.close();
    Embedding broken;
    assert(broken.version()!=version);
    assert(broken.text("海岸").isEmpty() && !broken.error().isEmpty());
    assert(broken.text("海岸").isEmpty());
    assert(fdCount()==baseline);
    std::printf("PASS tiny ONNX fixtures on real CPU runtime, WordPiece, RGB, INT8, vector spaces, failure, cancellation, 24 reopens, FD %d -> %d\n",baseline,fdCount());
    std::puts("No learned weights used. Relevance and inference performance are not measured.");
}
