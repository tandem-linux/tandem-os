// Render deterministic, local-only text cards for Tesseract tests. The file
// names are neutral and the image metadata contains no query or caption.
#include <QGuiApplication>
#include <QImage>
#include <QPainter>
#include <QDir>
#include <QStringConverter>
#include <QTextStream>
#include <QFontInfo>
int main(int argc,char **argv){
    QGuiApplication app(argc,argv);
    if (argc!=2) return 2;
    QDir dir(QString::fromLocal8Bit(argv[1]));
    if(!dir.exists())return 3;
    QTextStream in(stdin);
    in.setEncoding(QStringConverter::Utf8);
    int n=0;
    while(!in.atEnd()){
        auto line=in.readLine();
        if(line.isNull())break;
        if(line.isEmpty())return 4;
        QImage image(1320,620,QImage::Format_RGB32);
        const QColor accents[]{"#296bb5","#6d60ba","#b66e39","#147396"};
        const auto c=accents[n%4];
        image.fill(QColor("#eef2f7"));
        QPainter p(&image);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(Qt::NoPen);
        p.setBrush(QColor("#e3eaf2"));
        p.drawRoundedRect(52,54,1216,524,40,40);
        p.setBrush(Qt::white);
        p.drawRoundedRect(52,46,1216,524,40,40);
        p.setBrush(c.lighter(182));
        p.drawRoundedRect(124,106,82,82,24,24);
        p.setPen(QPen(c,8,Qt::SolidLine,Qt::RoundCap));
        for(int i=0;i<3;++i)p.drawLine(146,132+i*15,183-(i==2?13:0),132+i*15);
        p.setPen(Qt::NoPen);
        p.setBrush(QColor("#ccd5e4"));
        for(int i=0;i<3;++i)p.drawEllipse(QPoint(1130+i*24,147),6,6);
        QFont font("Noto Sans CJK SC");font.setPixelSize(50);
        p.setFont(font);p.setPen(QColor("#15283d"));
        QRect text(124,228,1072,276);
        auto flags=Qt::TextWrapAnywhere | Qt::AlignLeft | Qt::AlignVCenter;
        if(p.boundingRect(text,flags,line).height()>text.height())return 5;
        p.drawText(text,flags,line);
        p.end();
        const auto path=dir.filePath(QString("%1.png").arg(++n,2,10,QLatin1Char('0')));
        if(QFile::exists(path)||!image.save(path,"PNG"))return 6;
    }
    return n?0:7;
}
