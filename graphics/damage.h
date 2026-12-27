#pragma once

#include <QImage>
#include <QRect>
#include <algorithm>
#include <cstring>

// Some compositors report a whole output even for a blinking text cursor.
// Compare the two 32-bit screencopy formats before incurring JPEG and pipe I/O.
class FrameDamage {
    QImage previous;

public:
    QRect update(const QImage &image, const QRect &reported, bool reset = false) {
        Q_ASSERT(image.depth() == 32);
        if (reset || previous.size() != image.size() || previous.format() != image.format()) {
            // Wayland rewrites the same buffer on the next capture.
            previous = image.copy();
            return image.rect();
        }
        const QRect scan = reported.isEmpty() ? image.rect() : reported.intersected(image.rect());
        if (scan.isEmpty()) return {};

        // Keep the JPEG sampling grid stable across partial redraws.
        constexpr int block = 16;
        const int start = scan.left() / block * block;
        const int end = std::min(image.width(), (scan.right() / block + 1) * block);
        int left = end, right = start, top = -1, bottom = 0;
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
            std::memcpy(old + 4*a, now + 4*a, 4*(b-a));
            left = std::min(left, a);
            right = std::max(right, b);
            if (top < 0) top = y;
            bottom = y;
        }
        if (top < 0) return {};
        top = top / block * block;
        bottom = std::min(image.height(), (bottom / block + 1) * block);
        right = std::min(image.width(), ((right + block - 1) / block) * block);
        return QRect(left, top, right-left, bottom-top);
    }
};
