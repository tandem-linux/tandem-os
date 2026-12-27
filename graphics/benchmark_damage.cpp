// Optional, offline. From graphics/ with Qt 5 Gui and the JPEG plugin:
// c++ -std=c++17 -O2 -fPIC benchmark_damage.cpp $(pkg-config --cflags --libs Qt5Gui) -o /tmp/bench-damage
// /tmp/bench-damage
#include "damage.h"
#include <QBuffer>
#include <QCoreApplication>
#include <QImageWriter>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <random>

namespace {

QImage texture() {
    QImage image(1440, 900, QImage::Format_RGB32);
    std::mt19937 random(20261227);
    for (int y = 0; y < image.height(); ++y) {
        auto *row = reinterpret_cast<QRgb *>(image.scanLine(y));
        for (int x = 0; x < image.width(); ++x) {
            const int grain = int(random() % 13) - 6;
            const int stripe = ((x + y) / 96 % 2) * 12;
            row[x] = qRgb(38 + x/12 + grain, 68 + y/10 + grain, 164 + stripe + grain);
        }
    }
    return image;
}

struct Sample {
    int pixels = 0;
    int jpeg = 0;
    int wire = 0;
};

Sample measure(const QImage &image, const QVector<QRect> &patches) {
    Sample total;
    for (const auto &part : patches) {
        // Match Capture::encode in display.cpp, including one header per JPEG.
        QByteArray bytes;
        QBuffer out(&bytes);
        out.open(QIODevice::WriteOnly);
        QImageWriter encoder(&out, "jpeg");
        encoder.setQuality(90);
        if (!encoder.write(part == image.rect() ? image : image.copy(part)))
            qFatal("JPEG encoding failed: %s", qPrintable(encoder.errorString()));
        total.pixels += part.width() * part.height();
        total.jpeg += bytes.size();
        total.wire += bytes.size() + 5 * sizeof(std::uint32_t);
    }
    return total;
}

void compare(const QImage &base, const char *name, const QVector<QRect> &edits, int expected) {
    FrameDamage damage;
    damage.update(base, base.rect(), true);
    QImage changed = base.copy();
    QRect bounds;
    // Every edited pixel changes and all edges lie on the original 16 px
    // grid, so the old single bounding box is exact without running its code.
    for (const auto &area : edits) {
        if (!base.rect().contains(area) || area.x()%16 || area.y()%16 ||
                area.width()%16 || area.height()%16)
            qFatal("%s: invalid fixture", name);
        bounds |= area;
        for (int y = area.top(); y <= area.bottom(); ++y) {
            auto *row = reinterpret_cast<QRgb *>(changed.scanLine(y));
            for (int x = area.left(); x <= area.right(); ++x) row[x] ^= 0x00ffffffu;
        }
    }
    const auto patches = damage.update(changed, changed.rect());
    if (patches.size() != expected) qFatal("%s: got %d patches, expected %d", name, int(patches.size()), expected);
    // Validate coverage before lossy encoding. Do not credit dropped pixels.
    QImage restored = base.copy();
    for (const auto &part : patches) {
        if (part.isEmpty() || !base.rect().contains(part)) qFatal("%s: invalid patch", name);
        for (int y = part.top(); y <= part.bottom(); ++y)
            std::memcpy(restored.scanLine(y) + 4*part.x(), changed.constScanLine(y) + 4*part.x(),
                        4*part.width());
    }
    if (restored != changed) qFatal("%s: missing changes", name);
    const auto old = measure(changed, {bounds});
    const auto now = measure(changed, patches);
    std::printf("%-13s %5d %9d %9d %9d %9d %9d %9d %7.2f%%\n", name, int(patches.size()),
                old.pixels, now.pixels, old.jpeg, now.jpeg, old.wire, now.wire,
                100.0 * (old.wire - now.wire) / old.wire);
}

} // namespace

int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    const auto base = texture();
    std::printf("Qt %s, 1440x900 RGB32, JPEG Q90, bytes exclude initial frame\n", qVersion());
    std::puts("case          parts    old_px    new_px  old_jpeg  new_jpeg  old_wire  new_wire   saved");
    compare(base, "distant", {{32,32,32,32}, {1376,832,32,32}}, 2);
    compare(base, "same-row", {{32,432,32,32}, {1376,432,32,32}}, 2);
    compare(base, "nearby", {{448,320,32,32}, {496,320,32,32}}, 1);
    compare(base, "dense", {{160,160,1120,256}, {160,480,1120,256}}, 1);
    compare(base, "five-regions", {{32,32,32,32}, {368,224,32,32}, {704,432,32,32},
                                  {1040,640,32,32}, {1376,832,32,32}}, 1);
}
