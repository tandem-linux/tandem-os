// Local only. Model files must be trusted, user-provisioned assets.
// Single-threaded ONNX Runtime inference, no server, no database, no output logs.
#include <onnxruntime_cxx_api.h>
#include <QByteArray>
#include <QCoreApplication>
#include <QFile>
#include <QHash>
#include <QJsonDocument>
#include <QJsonArray>
#include <QJsonObject>
#include <QStringList>
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <memory>
#include <string>
#include <stdexcept>
#include <vector>
#include <sys/resource.h>
#include <sys/prctl.h>
#include <unistd.h>

namespace {
using Values = std::vector<Ort::Value>;
using Names = std::vector<std::string>;
using Ids = std::vector<int64_t>;
using Vals = std::vector<float>;

struct Invalid { const char *message; };
void check(bool valid, const char *message) {
    if (!valid) throw Invalid{message};
}

// BasicTokenizer + greedy longest-match WordPiece for BERT vocab.txt.
class WordPiece {
    QHash<QString,int> ids;
    int cls,sep,unk,pad;
    static bool han(char32_t c) {
        return (c>=0x3400 && c<=0x4dbf) || (c>=0x4e00 && c<=0x9fff) ||
               (c>=0xf900 && c<=0xfaff) || (c>=0x20000 && c<=0x2ceaf) ||
               (c>=0x2f800 && c<=0x2fa1f);
    }
    static QStringList split(const QString &sentence) {
        QStringList parts;
        QString current;
        auto flush=[&](){if(!current.isEmpty()){parts.push_back(current);current.clear();}};
        const auto chars=sentence.toLower().normalized(QString::NormalizationForm_D).toUcs4();
        for(const char32_t c:chars) {
            auto ct=QChar::category(c);
            if(QChar::isSpace(c)) {flush();continue;}
            if(c==0 || c==0xfffd || ct==QChar::Mark_NonSpacing ||
               ct==QChar::Other_Control || ct==QChar::Other_Format) continue;
            bool punctuation=(c>=33 && c<=47) || (c>=58 && c<=64) ||
                (c>=91 && c<=96) || (c>=123 && c<=126) || QChar::isPunct(c);
            const QString one=QString::fromUcs4(&c,1);
            if(han(c)||punctuation) {flush();parts.push_back(one);}
            else current+=one;
        }
        flush();
        return parts;
    }
public:
    explicit WordPiece(const QString &file) {
        QFile f(file);
        check(f.open(QIODevice::ReadOnly) && f.size()<=16*1024*1024,"无法读取模型词表");
        int line=0;
        while(!f.atEnd()) {
            auto bytes=f.readLine(8192);
            check(++line<=500000 && bytes.size()<8191,"模型词表过长");
            ids.insert(QString::fromUtf8(bytes).trimmed(),line-1);
        }
        cls=ids.value("[CLS]",-1);sep=ids.value("[SEP]",-1);
        unk=ids.value("[UNK]",-1);pad=ids.value("[PAD]",-1);
        check(cls>=0 && sep>=0 && unk>=0 && pad>=0,"词表不符合中文 BERT 格式");
    }
    Ids make(const QString &text,int limit,Ids &mask,bool fixed) const {
        Ids tokens{cls};
        for(const auto &word:split(text)){
            if(int(tokens.size())>=limit-1) break;
            if(word.size()>100){tokens.push_back(unk);continue;}
            const size_t start=tokens.size();
            for(int offset=0;offset<word.size();) {
                int end=word.size(),id=-1;
                for(;end>offset;--end) {
                    auto sub=word.mid(offset,end-offset);
                    if(offset)sub.prepend("##");
                    id=ids.value(sub,-1);
                    if(id>=0)break;
                }
                if(id<0){tokens.resize(start);tokens.push_back(unk);break;}
                tokens.push_back(id);
                offset=end;
            }
        }
        if(int(tokens.size())>=limit)tokens.resize(limit-1);
        tokens.push_back(sep);
        mask.assign(tokens.size(),1);
        if(fixed){tokens.resize(limit,pad);mask.resize(limit,0);}
        return tokens;
    }
};

class Encoder {
    Ort::Session session{nullptr};
    Ort::MemoryInfo memory=Ort::MemoryInfo::CreateCpu(OrtDeviceAllocator, OrtMemTypeDefault);
    Names names;
    std::string output;
    std::vector<ONNXTensorElementDataType> inputs;
    int length=0;
    bool doc;
    static QByteArray bytes(const Vals &v) {
        return QByteArray(reinterpret_cast<const char*>(v.data()),int(v.size()*sizeof(float)));
    }
    static Vals normalized(const float *data, int count) {
        double norm=0;
        for(int i=0;i<count;++i) norm+=double(data[i])*data[i];
        check(std::isfinite(norm)&&norm>1e-18,"模型返回无效向量");
        norm=std::sqrt(norm);
        Vals output(count);
        for(int i=0;i<count;++i)output[i]=float(data[i]/norm);
        return output;
    }
    Vals run(Values &values) {
        std::vector<const char*> ins;
        for(auto &s:names)ins.push_back(s.c_str());
        const char *out=output.c_str();
        auto result=session.Run(Ort::RunOptions{nullptr},ins.data(),values.data(),values.size(),&out,1);
        auto desc=result.front().GetTensorTypeAndShapeInfo();
        auto dims=desc.GetShape();
        // A BGE export may emit the whole [batch,sequence,width] tensor.
        // The first width floats represent CLS, never average across padding.
        check((dims.size()==2 || (doc && dims.size()==3)) && dims.front()==1 &&
              dims.back()>0 && dims.back()<=4096 && (dims.size()!=3 || dims[1]>0) &&
              desc.GetElementType()==ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT,
              "模型输出需要 FP32 句向量或图文投影向量");
        return normalized(result.front().GetTensorData<float>(),int(dims.back()));
    }
public:
    Encoder(Ort::Env &env,const QString &file,bool document,bool visual):doc(document) {
        Ort::SessionOptions opt;
        opt.SetIntraOpNumThreads(1).SetInterOpNumThreads(1);
        opt.SetExecutionMode(ExecutionMode::ORT_SEQUENTIAL);
        opt.SetGraphOptimizationLevel(GraphOptimizationLevel::ORT_ENABLE_BASIC);
        opt.SetLogSeverityLevel(4);
        opt.AddConfigEntry("session.intra_op.allow_spinning","0");
        opt.AddConfigEntry("session.inter_op.allow_spinning","0");
        opt.DisableCpuMemArena();
        session=Ort::Session(env,QFile::encodeName(file).constData(),opt);
        Ort::AllocatorWithDefaultOptions allocator;
        const size_t n=session.GetInputCount();
        check(n>0 && n<=4,"不支持的模型输入数量");
        bool hasIds=false;
        for(size_t i=0;i<n;++i) {
            std::string name=session.GetInputNameAllocated(i,allocator).get();
            auto info=session.GetInputTypeInfo(i);
            auto desc=info.GetTensorTypeAndShapeInfo();
            auto shape=desc.GetShape();
            const auto type=desc.GetElementType();
            if(visual) {
                check(n==1 && shape.size()==4 && type==ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT,
                    "图片模型需要 NCHW 浮点输入");
                const Ids compatible{1,3,224,224};
                for(int j=0;j<4;++j)check(shape[j]<0 || shape[j]==compatible[j],"图片模型尺寸不兼容");
            } else {
                check(name=="input_ids" || name=="attention_mask" || name=="token_type_ids" ||
                      name=="position_ids","文本模型参数不兼容");
                if(name=="input_ids")hasIds=true;
                check(shape.size()==2 && (shape[0]<0||shape[0]==1) &&
                    (type==ONNX_TENSOR_ELEMENT_DATA_TYPE_INT32||type==ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64),
                    "文本模型需要整数输入");
                if(shape[1]>=0) {
                    check(shape[1]>=3 && shape[1]<=512 && (!length || length==shape[1]),
                          "文本模型长度不兼容");
                    length=int(shape[1]);
                }
            }
            inputs.push_back(type); names.push_back(name);
        }
        check(visual||hasIds,"文本模型缺少 input_ids");
        Names preferred;
        if(doc)preferred={"sentence_embedding","sentence_embeddings","last_hidden_state"};
        else if(visual)preferred={"image_embeds","image_features"};
        else preferred={"text_embeds","text_features"};
        Names outputs;
        for(size_t i=0;i<session.GetOutputCount();++i)
            outputs.emplace_back(session.GetOutputNameAllocated(i,allocator).get());
        if(outputs.size()==1)output=outputs.front();
        for(auto &preferredName:preferred) {
            if(std::find(outputs.begin(),outputs.end(),preferredName)!=outputs.end()) {
                output=preferredName;break;
            }
        }
        check(!output.empty(),"无法判断模型的输出向量");
    }
private:
    Vals encode(Ids &tokens, Ids &mask) {
        Ids position(tokens.size()),segment(tokens.size(),0);
        for(size_t i=0;i<position.size();++i)position[i]=int64_t(i);
        std::array<int64_t,2> dims{1,int64_t(tokens.size())};
        Values args;
        std::vector<std::vector<int32_t>> narrowed(names.size());
        for(size_t i=0;i<names.size();++i) {
            auto &name=names[i];
            auto &v=(name=="input_ids"?tokens:name=="attention_mask"?mask:name=="position_ids"?position:segment);
            if(inputs[i]==ONNX_TENSOR_ELEMENT_DATA_TYPE_INT32) {
                auto &small=narrowed[i];
                small.assign(v.begin(),v.end());
                args.push_back(Ort::Value::CreateTensor<int32_t>(memory,small.data(),small.size(),dims.data(),2));
            } else args.push_back(Ort::Value::CreateTensor<int64_t>(memory,v.data(),v.size(),dims.data(),2));
        }
        return run(args);
    }
public:
    QByteArray sentence(WordPiece &vocab,const QString &text) {
        Ids mask;
        auto tokens=vocab.make(text,length?length:(doc?512:52),mask,length!=0);
        return bytes(encode(tokens,mask));
    }
    QJsonArray chunks(WordPiece &vocab,const QString &text) {
        if(length) return {QString::fromLatin1(sentence(vocab,text).toBase64())};
        Ids mask;
        auto tokens=vocab.make(text,2050,mask,false);
        if(tokens.size()<=512) return {QString::fromLatin1(bytes(encode(tokens,mask)).toBase64())};
        // Balance at most 2,048 WordPieces over two to five windows. Keep
        // 32 tokens either side of a boundary so short facts can straddle it.
        const size_t count=tokens.size()-2, windows=std::min<size_t>(5,(count+383)/384);
        QJsonArray parts;
        size_t dimensions=0;
        for(size_t w=0; w<windows; ++w) {
            const auto first=tokens.begin()+1+count*w/windows-(w?32:0);
            const auto last=tokens.begin()+1+count*(w+1)/windows+(w+1<windows?32:0);
            Ids chunk{tokens.front()};
            chunk.insert(chunk.end(),first,last);
            chunk.push_back(tokens.back());
            mask.assign(chunk.size(),1);
            auto vec=encode(chunk,mask);
            if(!dimensions) dimensions=vec.size();
            check(dimensions==vec.size(),"模型分段向量维度不一致");
            const QByteArray b64=bytes(vec).toBase64();
            // Leave room for the JSON envelope within indexd's 32 KiB line.
            check(size_t(b64.size())*windows+64<=32768,"模型分段向量超过响应上限");
            parts.append(QString::fromLatin1(b64));
        }
        return parts;
    }
    QByteArray picture(const QByteArray &rgb) {
        constexpr int pixels=224*224;
        check(rgb.size()==3*pixels,"图片尺寸无效");
        constexpr float mean[]={.48145466f,.4578275f,.40821073f};
        constexpr float deviation[]={.26862954f,.26130258f,.27577711f};
        Vals data(3*pixels);
        for(int i=0;i<pixels;++i)for(int c=0;c<3;++c)
            data[c*pixels+i]=(static_cast<unsigned char>(rgb[i*3+c])/255.f-mean[c])/deviation[c];
        const std::array<int64_t,4> shape{1,3,224,224};
        Values args;
        args.push_back(Ort::Value::CreateTensor<float>(memory,data.data(),data.size(),shape.data(),4));
        return bytes(run(args));
    }
};

class Models {
    Ort::Env env{ORT_LOGGING_LEVEL_FATAL,"tandem"};
    std::unique_ptr<Encoder> bge,words,vision;
    std::unique_ptr<WordPiece> textVocab,clipVocab;
    QString root;
public:
    explicit Models(const QString &path):root(path){}
    QJsonObject process(const QJsonObject &input) {
        const auto single=[](const QByteArray &v) {
            return QJsonObject{{"vector",QString::fromLatin1(v.toBase64())}};
        };
        auto op=input["operation"].toString(),s=input["value"].toString();
        check(!s.isEmpty(),"输入为空");
        if(op=="text" || op=="query" || op=="textChunks") {
            if(!textVocab)textVocab.reset(new WordPiece(root+"/text/vocab.txt"));
            if(!bge)bge.reset(new Encoder(env,root+"/text/model.onnx",true,false));
            if(op=="textChunks")return {{"vectors",bge->chunks(*textVocab,s.left(2048))}};
            s.truncate(4096);
            if(op=="query")s.prepend(QStringLiteral("为这个句子生成表示以用于检索相关文章："));
            return single(bge->sentence(*textVocab,s));
        }
        if(op=="imageQuery"){
            if(!clipVocab)clipVocab.reset(new WordPiece(root+"/image/vocab.txt"));
            if(!words)words.reset(new Encoder(env,root+"/image/text.onnx",false,false));
            // The index strips the result type. Describe the visual subject
            // to CLIP only, keeping literal search and OCR queries unchanged.
            s=s.left(512).trimmed();
            if(!s.startsWith(QStringLiteral("一张")))s.prepend(QStringLiteral("一张"));
            if(!s.endsWith(QStringLiteral("照片")))s.append(QStringLiteral("的照片"));
            return single(words->sentence(*clipVocab,s));
        }
        if(op=="image"){
            if(!vision)vision.reset(new Encoder(env,root+"/image/vision.onnx",false,true));
            return single(vision->picture(QByteArray::fromBase64(s.toLatin1())));
        }
        throw Invalid{"未知的模型操作"};
    }
};
}
int main(int argc,char** argv) {
    if(argc!=2)return 2;
    const rlimit noCores{0,0};
    setrlimit(RLIMIT_CORE,&noCores);
    prctl(PR_SET_NO_NEW_PRIVS,1,0,0,0);
    setpriority(PRIO_PROCESS,0,12);
    QCoreApplication app(argc,argv);
    QFile input;
    if(!input.open(stdin,QIODevice::ReadOnly|QIODevice::Unbuffered))return 3;
    Models models(app.arguments()[1]);
    for(;;) {
        const QByteArray line=input.readLine(262144);
        if(line.isEmpty())break;
        if(!line.endsWith('\n'))return 4;
        QJsonObject out;
        try{
            auto item=QJsonDocument::fromJson(line).object();
            out=models.process(item);
        } catch(const Invalid &err) {
            out["error"]=QString::fromUtf8(err.message);
        } catch(...) {
            // Never include model paths, extracted text, or ORT traces in responses.
            out["error"]=QStringLiteral("模型加载或推理失败，请核对 ONNX 文件");
        }
        auto result=QJsonDocument(out).toJson(QJsonDocument::Compact)+'\n';
        if(std::fwrite(result.constData(),1,size_t(result.size()),stdout)!=size_t(result.size()) ||
           std::fflush(stdout)!=0)break;
    }
    return 0;
}
