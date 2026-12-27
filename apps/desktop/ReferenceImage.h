#pragma once

#include <QString>
#include <sys/stat.h>

// For an explicitly selected reference only. Unlike an album grant this
// cannot be handed to an agent. Read metadata from the same open object.
namespace ReferenceImage {
inline constexpr qint64 limit=32*1024*1024;
inline QString version(const struct stat &st){
    if(!S_ISREG(st.st_mode)||st.st_size<=0||st.st_size>limit)return {};
    const auto ns=[](timespec t){return qint64(t.tv_sec)*1000000000LL+t.tv_nsec;};
    return QStringLiteral("%1:%2:%3:%4:%5").arg(st.st_dev).arg(st.st_ino).arg(st.st_size)
            .arg(ns(st.st_mtim)).arg(ns(st.st_ctim));
}
inline QString version(int fd){
    struct stat st{};
    return fd<0||::fstat(fd,&st)?QString():version(st);
}
}
