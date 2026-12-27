// Offline pixel round-trip tests. No display server or Qt event loop required.
#include <QImage>
#include <QRect>

#include "damage.h"

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <random>
#include <vector>

namespace {

// Mimic the compositor writing through an external mapping, even while the
// same const QImage wrapper is reused. Calling QImage::setPixel would detach.
struct Surface {
    const int pitch;
    std::vector<quint32> pixels;
    QImage image;

    Surface(int w, int h, int padding, QImage::Format format)
        : pitch(w + padding), pixels(pitch * h, 0xff283751u),
          image(reinterpret_cast<const uchar *>(pixels.data()), w, h, pitch * 4, format) {}

    QRect toggle(int x, int y, quint32 mask = 1) {
        pixels.at(y * pitch + x) ^= mask;
        return QRect(x, y, 1, 1);
    }
};

bool samePixels(const QImage &a, const QImage &b) {
    // Padding is private to the mapping and must not be sent as image data.
    if (a.size() != b.size() || a.format() != b.format()) return false;
    for (int y = 0; y < a.height(); ++y)
        if (std::memcmp(a.constScanLine(y), b.constScanLine(y), a.width() * 4) != 0)
            return false;
    return true;
}

int frames = 0;

struct Receiver {
    FrameDamage damage;
    QImage screen;

    int step(const char *name, const QImage &image, const QRect &reported,
              bool reset = false, bool expectLocal = false) {
        ++frames;
        const bool full = reset || screen.isNull() || screen.size() != image.size()
                          || screen.format() != image.format();
        const bool unchanged = !full && samePixels(screen, image);
        const auto rects = damage.update(image, reported, reset);
        QRect patch;
        for (const auto &part:rects) patch|=part;
        auto fail = [&](const char *why) {
            std::fprintf(stderr,
                "Frame %d (%s), %dx%d format=%d stride=%d, report=(%d,%d %dx%d), "
                "patch=(%d,%d %dx%d): %s\n",
                frames, name, image.width(), image.height(), int(image.format()),
                image.bytesPerLine(), reported.x(), reported.y(), reported.width(),
                reported.height(), patch.x(), patch.y(), patch.width(), patch.height(), why);
            std::exit(EXIT_FAILURE);
        };
        if (image.isNull()) fail("invalid fixture");
        if (rects.size()>4) fail("too many patches");
        if (full && (patch != image.rect() || rects.size()!=1)) fail("expected a complete frame");
        if (unchanged && !patch.isEmpty()) fail("unchanged pixels produced a patch");
        if (!unchanged && patch.isEmpty()) fail("missing pixel update");
        if (expectLocal && patch == image.rect()) fail("one pixel caused a full refresh");
        if (full) screen = QImage(image.size(), image.format());
        for (const auto &part:rects) {
            if (part.isEmpty() || !image.rect().contains(part)) fail("patch outside image");
            if (part.x()%16 || part.y()%16 || (part.width()%16 && part.right()!=image.width()-1)
                || (part.height()%16 && part.bottom()!=image.height()-1)) fail("JPEG sampling grid");
            for (int y = part.top(); y <= part.bottom(); ++y)
                std::memcpy(screen.scanLine(y) + 4 * part.left(),
                            image.constScanLine(y) + 4 * part.left(), 4 * part.width());
        }
        if (!samePixels(screen, image)) fail("receiver differs from the source");
        return rects.size();
    }
};

void exercise(QImage::Format format) {
    Receiver rx;
    constexpr int w = 1025, h = 577;
    Surface s(w, h, 7, format);
    const QRect all = s.image.rect();
    const QRect tiny(9, 13, 1, 1);
    rx.step("initial tiny report", s.image, tiny);
    rx.step("unchanged full report", s.image, all);
    rx.step("unchanged unknown report", s.image, {});
    rx.step("explicit reset", s.image, tiny, true);
    rx.step("after reset", s.image, all);
    for (int y = 0; y < h; ++y)
        for (int x = w; x < s.pitch; ++x) s.pixels[y * s.pitch + x] ^= 0x00ffffff;
    rx.step("only padding changed", s.image, all);

    for (const QPoint p : {QPoint(0, 0), QPoint(w - 1, 0), QPoint(0, h - 1),
                           QPoint(w - 1, h - 1), QPoint(512, 288), QPoint(63, 32)}) {
        const QRect one = s.toggle(p.x(), p.y());
        rx.step("single pixel under full report", s.image, all, false, true);
        rx.step("repeated exact report", s.image, one);
        s.toggle(p.x(), p.y());
        rx.step("revert with unknown report", s.image, {});
        rx.step("reverted pixels stable", s.image, all);
    }
    s.toggle(1, 1, 0x100);
    s.toggle(w - 2, h - 2, 0x10000);
    if (rx.step("distant changes", s.image, QRect(1, 1, w - 2, h - 2))!=2) std::abort();
    s.toggle(2,43);
    s.toggle(w-3,43);
    if (rx.step("distant changes on one line",s.image,all)!=2) std::abort();
    for(int k=0;k<5;++k)s.toggle(10,k*100);
    if (rx.step("fragmented fallback",s.image,all)!=1) std::abort();
    rx.step("new change inside previous patch", s.image, s.toggle(64, 64));
    rx.step("after partial reports", s.image, all);
    s.toggle(w - 1, h - 1);
    rx.step("report extends past image", s.image, QRect(w - 2, h - 2, 16, 16));

    Surface other(w, h, 0, format);
    for (int y = 0; y < h; ++y)
        std::memcpy(other.pixels.data() + y * other.pitch, s.image.constScanLine(y), w * 4);
    rx.step("same pixels, new stride", other.image, all);
    other.toggle(767, 500, 0x800000);
    rx.step("tight stride update", other.image, all, false, true);
    rx.step("old mapping reused", s.image, {});
    const auto alternate = format == QImage::Format_RGB32 ? QImage::Format_RGBX8888
                                                          : QImage::Format_RGB32;
    QImage switched(s.image.constBits(), w, h, s.pitch * 4, alternate);
    rx.step("format only", switched, tiny);
    rx.step("same new format", switched, all);
    rx.step("format restored", s.image, {});

    // Deterministic batches, including changes straddling common tile edges.
    std::mt19937 random(42);
    for (const QSize size : {QSize(1, 1), QSize(1, 65), QSize(33, 65), QSize(33, 1),
                             QSize(64, 64), QSize(259, 131)}) {
        Surface small(size.width(), size.height(), 5, format);
        rx.step("resize", small.image, QRect(0, 0, 1, 1));
        for (int frame = 0; frame < 48; ++frame) {
            QRect box;
            for (int j = 0; j < frame % 9; ++j) {
                const int x = int(random() % size.width());
                const int y = int(random() % size.height());
                box |= small.toggle(x, y, 1u << (random() % 24));
            }
            const QRect report = frame % 3 == 0 ? QRect() : frame % 3 == 1 ? box : small.image.rect();
            rx.step("batch", small.image, report, frame == 24);
            rx.step("stable after batch", small.image, small.image.rect());
        }
    }
}

} // namespace

int main() {
    exercise(QImage::Format_RGB32);
    exercise(QImage::Format_RGBX8888);
    std::printf("PASS: %d frame round trips (RGB32 and RGBX8888)\n", frames);
    return 0;
}
