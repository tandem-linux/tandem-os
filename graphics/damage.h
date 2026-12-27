#pragma once

#include <QImage>
#include <QRect>
#include <QVector>
#include <algorithm>
#include <cstring>

// Some compositors report a whole output even for a blinking text cursor.
// Compare the two 32-bit screencopy formats before incurring JPEG and pipe I/O.
class FrameDamage {
    QImage previous;

public:
    QVector<QRect> update(const QImage &image, const QRect &reported, bool reset = false) {
        Q_ASSERT(image.depth() == 32);
        if (reset || previous.size() != image.size() || previous.format() != image.format()) {
            // Wayland rewrites the same buffer on the next capture.
            previous = image.copy();
            return {image.rect()};
        }
        const QRect scan = reported.isEmpty() ? image.rect() : reported.intersected(image.rect());
        if (scan.isEmpty()) return {};

        // Keep the JPEG sampling grid stable across partial redraws.
        constexpr int block = 16;
        const int start = scan.left() / block * block;
        const int end = std::min(image.width(), (scan.right() / block + 1) * block);
        // Bound both the number of encoders and work per scanline. A cursor
        // and the clock should not require encoding the wallpaper between them.
        QVector<QRect> patches;
        QRect bounds;
        bool compact=true;
        auto include = [&](int from, int to, int y) {
            int x=from/block*block, top=y/block*block;
            const QRect row(x,top,std::min(image.width(),((to+block-1)/block)*block)-x,
                            std::min(block,image.height()-top));
            bounds|=row;
            if (!compact) return;
            for (auto &part:patches) {
                if (part.adjusted(-32,-32,32,32).intersects(row)) {
                    part|=row;
                    return;
                }
            }
            if (patches.size()<4) patches.append(row);
            else compact=false;
        };
        for (int y = scan.top(); y <= scan.bottom(); ++y) {
            auto now = image.constScanLine(y);
            auto old = previous.scanLine(y);
            auto same = [&](int from, int to) {
                return std::memcmp(old + 4*from, now + 4*from, 4*(to-from)) == 0;
            };
            if (same(start, end)) continue;
            int a = start, b = end;
            while (a + block < b && same(a, a + block)) a += block;
            while (b - block > a && same(b - block, b)) b -= block;
            // Two distant small changes can occur on exactly the same row.
            // Only split if the entire gap is known to be unchanged.
            if (compact && b-a>=256 && same(a+64,b-64)) {
                int left=a+64,right=b-64;
                while (left>a+block && same(left-block,left)) left-=block;
                while (right<b-block && same(right,right+block)) right+=block;
                include(a,left,y);
                include(right,b,y);
            } else include(a,b,y);
            std::memcpy(old + 4*a, now + 4*a, 4*(b-a));
        }
        if (patches.isEmpty()) return {};
        if (!compact) return {bounds};
        if (patches.size()==1) return patches;
        // Keep nearby or dense damage in one JPEG. Do not emit overlapping
        // patches if growing regions have since touched.
        int pixels=0;
        for (int i=0;i<patches.size();++i) {
            pixels+=patches[i].width()*patches[i].height();
            for (int j=0;j<i;++j)
                if (patches[i].intersects(patches[j])) return {bounds};
        }
        if (pixels+4096*(patches.size()-1) >= bounds.width()*bounds.height()*2/3)
            return {bounds};
        return patches;
    }
};
