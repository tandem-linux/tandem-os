#pragma once

#include <QString>
#include <QStringList>
#include <QRect>
#include <cmath>

// Use word rows only. Never insert Tesseract's TSV header, coordinates,
// confidence data or synthetic page/block entries into the text index.
struct ScreenText {
    struct Word {QString text; QRect box; double score;};
    QList<Word> words;
    QString body;
    int letters=0;
    double confidence=0;
    static ScreenText parse(const QString &tsv) {
        ScreenText out;
        for(const auto &line:tsv.split('\n',Qt::SkipEmptyParts)){
            if(!line.startsWith("5\t"))continue;
            const auto fields=line.split('\t');
            if(fields.size()!=12)continue;
            bool ok=false;
            const double score=fields[10].toDouble(&ok);
            const auto word=fields[11].trimmed();
            if(!ok||!std::isfinite(score)||score<0||score>100||word.isEmpty())continue;
            if(out.body.size()+1+word.size()>16384)break;
            if(!out.body.isEmpty()){
                const QChar last=out.body.back(),next=word.front();
                // Tesseract often emits individual Han characters as words.
                const bool join=(last.script()==QChar::Script_Han && next.script()==QChar::Script_Han)
                    ||next.isPunct()||last.isPunct();
                if(!join)out.body+=' ';
            }
            out.body+=word;
            int pos[4]={};
            bool valid=true;
            for(int i=0;i<4;++i){
                pos[i]=fields[6+i].toInt(&ok);
                valid=valid&&ok&&pos[i]>=0&&pos[i]<=65535;
            }
            QRect box=valid?QRect(pos[0],pos[1],pos[2],pos[3]):QRect();
            out.words.append(Word{word,box,score});
            for(QChar c:word)if(c.isLetterOrNumber()){
                out.confidence+=score;
                ++out.letters;
            }
        }
        if(out.letters)out.confidence/=out.letters;
        else out.body.clear();
        return out;
    }
    bool retryAsBlock() const {return letters>=4 && confidence<85.;}
    bool prefer(const ScreenText &block) const {
        // A short high-confidence fragment must not replace a full screen.
        return block.letters*2>=letters && block.confidence>=confidence+3.;
    }
    bool weakEnd() const {
        return letters>=4 && words.size()>=2 && words.last().score<55 &&
            body.back().script()==QChar::Script_Han;
    }
    // Layout analysis can discard a short wrapped line. Preserve the better
    // block transcription and accept only a spatially adjacent continuation
    // after the same Han suffix. Never concatenate whole OCR passes.
    QString continuation(const ScreenText &other) const {
        if(words.isEmpty()||letters<4||other.words.size()<2)return {};
        const auto &last=words.last();
        const int h=last.box.height();
        if(h<=0||h>16384||!last.box.isValid())return {};
        const auto han=[](const QString &s){
            for(QChar c:s)if(c.script()!=QChar::Script_Han)return false;
            return true;
        };
        const bool weak=weakEnd();
        const auto anchor=body.right(weak?3:2);
        if(!han(anchor)||(!weak&&last.score<85))return {};
        // Tesseract can split lines into blocks or merge distinct columns.
        // Use the contiguous run ending at the anchor, not the page margin.
        auto adjacent=[h](const QRect &a,const QRect &b){
            return a.isValid()&&b.isValid()&&b.x()>=a.x()&&b.x()-a.right()<=h+1&&
                qAbs(a.center().y()-b.center().y())<=h/2;
        };
        int left=words.size()-1;
        while(left>0&&adjacent(words[left-1].box,words[left].box))--left;
        if(words[left].box.x()>=last.box.x())return {};
        // Only inspect the final line and its predecessor. A low-confidence
        // terminal glyph needs a longer shared suffix and closing punctuation.
        QString tail;
        bool closed=false;
        int start=other.words.size()-1;
        if(other.words[start].text.size()==1&&QStringLiteral("。！？").contains(other.words[start].text)){
            closed=other.words[start].score>=70;
            if(!closed)return {};
            tail=other.words[start--].text;
        }
        if(weak&&!closed)return {};
        for(int i=start;i>0;--i){
            const auto &w=other.words[i];
            const int dy=w.box.center().y()-last.box.center().y();
            if(!w.box.isValid()||dy<h*0.7||dy>h*2.6||w.box.height()<h/2||
               w.box.height()>h*2||w.score<(weak?70:85)||!han(w.text))return {};
            if(i+1<other.words.size()&&!adjacent(w.box,other.words[i+1].box))return {};
            tail.prepend(w.text);
            if(tail.size()>9)return {};
            const auto &prev=other.words[i-1];
            if(!prev.box.intersects(last.box))continue;
            if(qAbs(w.box.x()-words[left].box.x())>h||prev.score<(weak?65:85))return {};
            QString found;
            for(int j=i-1;j>=0&&found.size()<anchor.size();--j){
                if(j<i-1&&!adjacent(other.words[j].box,other.words[j+1].box))return {};
                found.prepend(other.words[j].text);
            }
            if(found.endsWith(anchor)&&body.size()+tail.size()<=16384)return tail;
            break;
        }
        return {};
    }
};
