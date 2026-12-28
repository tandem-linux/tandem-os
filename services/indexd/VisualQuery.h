#pragma once

// Rule-based filters over indexd's existing 8x8 RGB thumbnail. No inference or
// file access. Only consume a query if every clause is a visual constraint.
#include <QByteArray>
#include <QColor>
#include <QRegularExpression>
#include <QString>
#include <QVector>
#include <array>

class VisualQuery {
    enum Area { Whole, Top, Bottom, Left, Right, Center, Edge };
    enum Tone { Black, White, Gray, Red, Orange, Yellow, Green, Cyan, Blue,
                Purple, Pink, Dark, Light, Warm, Cool, Monochrome };
    struct Clause { Area area; Tone tone; };
    QVector<Clause> clauses;

    static QString colors() { return QStringLiteral("黑白灰红橙黄绿青蓝紫粉"); }
    static Tone shade(const QColor &c) {
        if (c.value() < 40) return Black;
        if (c.saturation() < 35) return c.value() > 215 ? White : Gray;
        const int h = c.hue();
        return h < 15 || h > 345 ? Red : h < 43 ? Orange : h < 70 ? Yellow :
               h < 160 ? Green : h < 190 ? Cyan : h < 255 ? Blue : h < 310 ? Purple : Pink;
    }
    static bool contains(Area area, int x, int y) {
        switch (area) {
        case Top: return y < 4;
        case Bottom: return y >= 4;
        case Left: return x < 4;
        case Right: return x >= 4;
        case Center: return x >= 2 && x < 6 && y >= 2 && y < 6;
        case Edge: return x == 0 || y == 0 || x == 7 || y == 7;
        case Whole: return true;
        }
        return false;
    }
    static bool matches(Tone want, Tone actual, const QColor &c) {
        const int luma = (54*c.red() + 183*c.green() + 19*c.blue()) / 256;
        switch (want) {
        case Dark: return luma < 85;
        case Light: return luma > 170;
        case Warm: return actual == Red || actual == Orange || actual == Yellow || actual == Pink;
        case Cool: return actual == Blue || actual == Cyan || actual == Purple || actual == Green;
        case Monochrome: return actual == Black || actual == Gray || actual == White;
        default: return actual == want;
        }
    }
    static QColor pixel(const QByteArray &sig, int i) {
        return QColor(uchar(sig[i*3]), uchar(sig[i*3+1]), uchar(sig[i*3+2]));
    }
public:
    static QString majorColors(const QByteArray &sig) {
        if (sig.size() != 256) return {};
        std::array<int, Pink+1> bins{};
        for (int i=0; i<64; ++i) ++bins[shade(pixel(sig,i))];
        QString result;
        for (int i=0; i<=Pink; ++i)
            if (bins[i] >= 11) result += colors().at(i);
        return result;
    }
    bool empty() const { return clauses.isEmpty(); }
    static VisualQuery parse(QString text, bool explicitImage) {
        // Leave ordinary terms (including document titles) to filename/FTS search.
        if (!explicitImage && !text.contains("色") && !text.contains("底")) return {};
        static const QRegularExpression separator(QStringLiteral("[的\\s、，,和且]+"));
        static const QRegularExpression part(QStringLiteral(
            "([上下左右](?:半部分|半边|半部|边|侧|方|面|半)?|中心|中间|背景|边缘|四周)?"
            "(黑白|灰度|明亮|昏暗|[黑白灰红橙黄绿青蓝紫粉深浅亮暗冷暖]色?调?)"
            "(底色|底|背景|居中)?"));
        text.remove(separator);
        VisualQuery result;
        for (int pos=0; pos<text.size();) {
            auto m = part.match(text, pos, QRegularExpression::NormalMatch,
                                QRegularExpression::AnchorAtOffsetMatchOption);
            if (!m.hasMatch() || result.clauses.size() >= 4) return {};
            pos = m.capturedEnd();
            auto where = m.captured(1), tone = m.captured(2);
            if (!m.captured(3).isEmpty()) {
                if (!where.isEmpty()) return {};
                where = m.captured(3);
            }
            Area area = Whole;
            if (!where.isEmpty()) {
                if (where.startsWith("上")) area = Top;
                else if (where.startsWith("下")) area = Bottom;
                else if (where.startsWith("左")) area = Left;
                else if (where.startsWith("右")) area = Right;
                else if (where.startsWith("中") || where == "居中") area = Center;
                else area = Edge;
            }
            Tone value;
            if (tone == "黑白" || tone == "灰度") value = Monochrome;
            else if (tone.startsWith("暖")) value = Warm;
            else if (tone.startsWith("冷")) value = Cool;
            else if (tone.startsWith("深") || tone.startsWith("暗") || tone == "昏暗") value = Dark;
            else if (tone.startsWith("浅") || tone.startsWith("亮") || tone == "明亮") value = Light;
            else value = Tone(colors().indexOf(tone.at(0)));
            result.clauses.append(Clause{area, value});
        }
        // Preserve indexd's existing loose hue filter for single colors.
        if (result.clauses.size()==1 && result.clauses[0].area==Whole && result.clauses[0].tone<=Pink)
            return {};
        return result;
    }
    double score(const QByteArray &sig) const {
        if (sig.size()!=256 || empty()) return -1;
        std::array<int,4> totals{}, hits{};
        for (int i=0; i<64; ++i) {
            const auto c = pixel(sig,i);
            const auto actual = shade(c);
            for (int j=0; j<clauses.size(); ++j) {
                const Clause &clause = clauses.at(j);
                if (!contains(clause.area,i%8,i/8)) continue;
                ++totals[j];
                if (matches(clause.tone,actual,c)) ++hits[j];
            }
        }
        double sum=0;
        for (int j=0; j<clauses.size(); ++j) {
            const auto &clause = clauses.at(j);
            const double coverage = double(hits[j]) / totals[j];
            // A split palette can have a slight majority after downsampling.
            // Reserve global warm/cool tags for a clearly dominant palette.
            const double threshold = clause.area == Whole && clause.tone <= Pink ? 11./64 :
                                     clause.tone == Monochrome ? .875 :
                                     clause.area == Whole && (clause.tone == Warm || clause.tone == Cool)
                                         ? .75 : .6;
            if (coverage < threshold) return -1;
            sum += coverage;
        }
        return sum / clauses.size();
    }
};
