#pragma once

#include <QFileInfo>
#include <QSet>

// Extension classification for the navigator and the local search index.
// Do not read or sniff every item in a large directory just to draw its icon.
inline QString fileKind(const QFileInfo &entry) {
    if (entry.isDir()) return QStringLiteral("folder");
    static const QSet<QString> photos{
        "jpg","jpeg","jpe","jfif","png","apng","gif","webp","bmp","heic","heif","avif",
        "jxl","tif","tiff","ico","svg","svgz","dng","cr2","nef","raw","arw","psd","xcf"
    };
    static const QSet<QString> documents{
        "txt","md","markdown","rst","rtf","doc","docx","odt","ods","odp","pdf","epub",
        "xls","xlsx","csv","tsv","ppt","pptx","html","htm","xml","json","tex",
        "log","qml","js","cpp","h","c","py","go","rs","css","yaml","yml","ini"
    };
    static const QSet<QString> archives{
        "zip","tar","gz","tgz","bz","bz2","tbz","xz","txz","rar","7z","iso","zst",
        "lz","lz4","lzma","cab","deb","rpm","jar","apk"
    };
    static const QSet<QString> audio{
        "mp3","m4a","aiff","aac","wav","wma","flac","ogg","opus","oga","mid","midi"
    };
    static const QSet<QString> video{
        "mp4","m4v","avi","mov","mkv","webm","mpg","mpeg","wmv","flv","3gp","ogv","m2ts"
    };
    const auto suffix=entry.suffix().toLower();
    if (photos.contains(suffix)) return QStringLiteral("photo");
    if (documents.contains(suffix)) return QStringLiteral("doc");
    if (archives.contains(suffix)) return QStringLiteral("archive");
    if (audio.contains(suffix)) return QStringLiteral("audio");
    if (video.contains(suffix)) return QStringLiteral("video");
    return QStringLiteral("other");
}
