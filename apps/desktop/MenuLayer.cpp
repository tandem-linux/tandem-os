#include "MenuLayer.h"
#include "NativeTask.h"
#include <QDeadlineTimer>
#include <QGuiApplication>
#include <QPainter>
#include <QScreen>
#include <QSocketNotifier>
#include <QWindow>
#include <QTimer>
#include <wayland-client.h>
#include "layer-client.h"
#include <linux/input-event-codes.h>
#include <sys/mman.h>
#include <unistd.h>
#include <cerrno>
#include <cstring>
#include <cmath>
#include "blur-client.h"
#include <type_traits>

// This client owns a separate Wayland connection. Never read Qt's event queue,
// request keyboard focus, or send input to a window on behalf of the menu.
struct MenuLayer::Private {
    MenuLayer *q;
    QWindow *owner;
    wl_display *display = nullptr;
    wl_registry *registry = nullptr;
    wl_compositor *compositor = nullptr;
    wl_shm *shm = nullptr;
    wl_seat *seat = nullptr;
    wl_pointer *pointer = nullptr;
    zwlr_layer_shell_v1 *shell = nullptr;
    wl_surface *surface = nullptr;
    zwlr_layer_surface_v1 *layer = nullptr;
    QSocketNotifier *reader = nullptr, *writer = nullptr;
    ext_background_effect_manager_v1 *effects = nullptr;
    ext_background_effect_surface_v1 *effect = nullptr;
    uint32_t globals[5] = {};
    bool blurSupported = false;
    struct Row {
        QString text, hint;
        QRect rect;
        bool divider, disabled;
    };
    QVector<Row> rows;
    QSize size;
    static constexpr int pad = 7, inset = 6, radius = 17;
    int selected = -1, hover = -1, pressed = -1;
    QRect viewport;
    QPoint pointerAt;
    int scroll = 0, maxScroll = 0;
    double remainder = 0;
    bool pointing = false;
    QTimer activation, focusTimer;
    NativeTask *first, *second;
    NativeTask *observer = nullptr;
    // Displaying a menu and activating an entry require different replies.
    // NativeTask serializes the tickets even across dismiss/reopen.
    static constexpr int focusTimeout = 650;
    QDeadlineTimer deadline;
    quint64 pendingFocus = 0, pendingChoice = 0;
    int requestedRow = -1;
    bool verified = false;
    bool failed = false;
    bool ready = false, inside = false, configured = false, dark = false;

    Private(MenuLayer *menu, QWindow *window, NativeTask &a, NativeTask &b):
        q(menu), owner(window), first(&a), second(&b) {
        focusTimer.setSingleShot(true);
        focusTimer.setTimerType(Qt::PreciseTimer);
        connect(&focusTimer,&QTimer::timeout,q,[this]{
            if (!surface || !observer) return;
            if (pendingFocus || pendingChoice) return cancel();
            deadline.setRemainingTime(focusTimeout,Qt::PreciseTimer);
            pendingFocus = observer->checkDesktopFocus();
            if (!pendingFocus) return cancel();
            focusTimer.start(focusTimeout);
        });
        for (auto *channel : {first,second}) {
            connect(channel,&NativeTask::focusResult,q,[this,channel](quint64 ticket,bool current){
                if (observer!=channel || (ticket!=pendingFocus && ticket!=pendingChoice)) return;
                // The GUI can be stalled. A reply may be dispatched before
                // the timeout event even though the deadline already passed.
                if (!current || deadline.hasExpired()) return cancel();
                if (ticket==pendingFocus) {
                    pendingFocus = 0;
                    verified = true;
                    if (!pendingChoice) focusTimer.start(150);
                    return;
                }
                const int row = requestedRow;
                if (pendingFocus || !eligible(row)) return cancel();
                pendingChoice = 0;
                requestedRow = -1;
                focusTimer.stop();
                verified = false;
                qInfo("LAB menu-commit");
                // The direct QML handler closes the layer before dispatch.
                emit q->chosen(row);
            });
            connect(channel,&NativeTask::channelLost,q,[this]{cancel();});
        }
    }
    ~Private() { teardown(); }
    void teardown() {
        if (!display) return;
        if (reader) reader->setEnabled(false);
        if (writer) writer->setEnabled(false);
        unmap();
        if (effects) ext_background_effect_manager_v1_destroy(effects);
        if (pointer) wl_pointer_destroy(pointer);
        if (seat) wl_seat_destroy(seat);
        // layer-shell v1 predates the protocol destructor.
        if (shell) wl_proxy_destroy(reinterpret_cast<wl_proxy *>(shell));
        if (shm) wl_shm_destroy(shm);
        if (compositor) wl_compositor_destroy(compositor);
        if (registry) wl_registry_destroy(registry);
        wl_display_disconnect(display);
        display = nullptr;
    }
    void unmap() {
        activation.stop();
        focusTimer.stop();
        observer = nullptr;
        verified = false;
        pendingChoice = pendingFocus = 0;
        requestedRow = -1;
        if (effect) ext_background_effect_surface_v1_destroy(effect);
        effect = nullptr;
        if (layer) zwlr_layer_surface_v1_destroy(layer);
        if (surface) wl_surface_destroy(surface);
        surface = nullptr;
        layer = nullptr;
        configured = inside = false;
        selected = hover = pressed = -1;
        viewport = {};
        scroll = maxScroll = 0;
        remainder = 0;
        rows.clear();
    }
    void cancel() {
        if (!surface) return;
        q->dismiss();
        emit q->cancelled();
    }
    void fail() {
        if (failed) return;
        failed = true;
        ready = false;
        // Leave the dispatch stack before dropping the private connection.
        // This also removes the surface if the display can no longer flush.
        QTimer::singleShot(0,q,[this]{teardown();});
        if (reader) reader->setEnabled(false);
        if (writer) writer->setEnabled(false);
        cancel();
    }
    void flush() {
        if (!ready) return;
        const int sent = wl_display_flush(display);
        if (sent < 0 && errno != EAGAIN) fail();
        else writer->setEnabled(sent < 0);
    }
    bool eligible(int index) const {
        return surface && ready && configured && verified && owner->isActive() &&
               index==selected && index>=0 && index<rows.size() && !rows[index].disabled &&
               viewport.contains(rows[index].rect.translated(0,-scroll));
    }
    void request(int index) {
        if (pendingChoice || !eligible(index) || !observer) return;
        pressed = -1;
        // A poll issued before the release/Return may still be outstanding.
        // It can veto this decision but cannot approve it or extend its wait.
        if (!pendingFocus) {
            deadline.setRemainingTime(focusTimeout,Qt::PreciseTimer);
            focusTimer.start(focusTimeout);
        } else if (deadline.hasExpired()) return cancel();
        requestedRow = index;
        pendingChoice = observer->checkDesktopFocus();
        if (!pendingChoice) return cancel();
        qInfo("LAB menu-request");
    }
    int hit() const {
        if (!inside || !viewport.contains(pointerAt)) return -1;
        const QPoint at = pointerAt + QPoint(0,scroll);
        for (int i = 0; i < rows.size(); ++i)
            if (!rows[i].disabled && rows[i].rect.contains(at) &&
                viewport.contains(rows[i].rect.translated(0,-scroll))) return i;
        return -1;
    }
    void updateHover() {
        const int row = hit();
        if (hover == row && selected == row) return;
        hover = row;
        // Highlight follows the pointer but a partially visible row must not
        // make the menu jump under a stationary finger during a wheel event.
        pointing = true;
        emit q->hovered(row);
        pointing = false;
    }
    void locate(wl_fixed_t x, wl_fixed_t y) {
        pointerAt = QPoint(wl_fixed_to_int(x), wl_fixed_to_int(y));
        const int previous = selected;
        updateHover();
        if (selected != previous) paint();
    }
    static void axis(void *p, wl_pointer *, uint32_t, uint32_t kind, wl_fixed_t value) {
        auto &d = *static_cast<Private *>(p);
        if (!d.inside || !d.configured || !d.verified || !d.owner->isActive() ||
            kind != WL_POINTER_AXIS_VERTICAL_SCROLL || !d.maxScroll || !value) return;
        if (d.pendingChoice) return d.cancel();
        // A gesture, including one against an end stop, invalidates a press.
        d.pressed = -1;
        const double distance = 2.4*wl_fixed_to_double(value) + d.remainder;
        const int delta = qRound(distance);
        d.remainder = distance - delta;
        const int offset = qBound(0,d.scroll+delta,d.maxScroll);
        if (d.scroll == offset) return;
        d.scroll = offset;
        d.updateHover();
        d.paint();
    }
    void reveal(int index) {
        pressed = -1;
        remainder = 0;
        const QRect &r = rows[index].rect;
        const int previous = scroll;
        scroll = qBound(r.bottom()-viewport.bottom(),scroll,r.top()-viewport.top());
        if (previous != scroll) hover = -1;
    }
    static void enter(void *p, wl_pointer *, uint32_t, wl_surface *s, wl_fixed_t x, wl_fixed_t y) {
        auto &d = *static_cast<Private *>(p);
        if (s && s == d.surface) {
            d.inside = true;
            d.locate(x, y);
        }
    }
    static void leave(void *p, wl_pointer *, uint32_t, wl_surface *s) {
        auto &d = *static_cast<Private *>(p);
        if (!s || s != d.surface) return;
        d.inside = false;
        d.hover = d.pressed = -1;
        emit d.q->hovered(-1);
    }
    static void motion(void *p, wl_pointer *, uint32_t, wl_fixed_t x, wl_fixed_t y) {
        auto &d = *static_cast<Private *>(p);
        if (d.inside) d.locate(x, y);
    }
    static void button(void *p, wl_pointer *, uint32_t, uint32_t, uint32_t key, uint32_t state) {
        auto &d = *static_cast<Private *>(p);
        if (key != BTN_LEFT || !d.inside || !d.configured || !d.verified || !d.owner->isActive()) return;
        if (state == WL_POINTER_BUTTON_STATE_PRESSED) {
            if (d.pendingChoice) return d.cancel();
            const int previous = d.selected;
            d.updateHover();
            if (d.selected != previous) d.paint();
            d.pressed = d.hit();
        }
        else {
            const int row = d.pressed;
            d.pressed = -1;
            if (row >= 0 && row == d.hit()) d.request(row);
        }
    }
    static void capabilities(void *p, wl_seat *seat, uint32_t caps) {
        auto &d = *static_cast<Private *>(p);
        static const wl_pointer_listener listener = [] {
            wl_pointer_listener l{};
            l.enter = enter; l.leave = leave; l.motion = motion; l.button = button;
            l.axis = axis;
            return l;
        }();
        if (!(caps & WL_SEAT_CAPABILITY_POINTER)) {
            if (d.pointer) wl_pointer_destroy(d.pointer);
            d.pointer = nullptr;
            d.cancel();
        } else if (!d.pointer) {
            d.pointer = wl_seat_get_pointer(seat);
            wl_pointer_add_listener(d.pointer, &listener, p);
        }
    }
    static void global(void *p, wl_registry *reg, uint32_t id, const char *name, uint32_t) {
        auto &d = *static_cast<Private *>(p);
        auto bind = [&](auto *&dst, const wl_interface &iface, int i) {
            if (!dst && !std::strcmp(name, iface.name)) {
                dst = static_cast<std::remove_reference_t<decltype(dst)>>(wl_registry_bind(reg,id,&iface,1));
                d.globals[i] = id;
            }
        };
        bind(d.compositor, wl_compositor_interface, 0);
        bind(d.shm, wl_shm_interface, 1);
        bind(d.shell, zwlr_layer_shell_v1_interface, 2);
        if (!d.effects && !std::strcmp(name, ext_background_effect_manager_v1_interface.name)) {
            bind(d.effects, ext_background_effect_manager_v1_interface, 4);
            static const ext_background_effect_manager_v1_listener listener{
                [](void *ctx,ext_background_effect_manager_v1 *,uint32_t flags) {
                    static_cast<Private *>(ctx)->blurSupported = flags & EXT_BACKGROUND_EFFECT_MANAGER_V1_CAPABILITY_BLUR;
                }};
            ext_background_effect_manager_v1_add_listener(d.effects, &listener, p);
        }
        if (!d.seat && !std::strcmp(name, wl_seat_interface.name)) {
            bind(d.seat, wl_seat_interface, 3);
            static const wl_seat_listener listener{capabilities, nullptr};
            wl_seat_add_listener(d.seat, &listener, p);
        }
    }
    void init() {
        display = wl_display_connect(nullptr);
        if (!display) return;
        registry = wl_display_get_registry(display);
        static const wl_registry_listener listener{global, [](void *p, wl_registry *, uint32_t id) {
            auto &d = *static_cast<Private *>(p);
            for (auto key : d.globals) if (key == id) { d.fail(); break; }
        }};
        wl_registry_add_listener(registry,&listener,this);
        if (wl_display_roundtrip(display) < 0 || wl_display_roundtrip(display) < 0 ||
            failed || !compositor || !shell || !seat || !shm) return fail();
        const int fd = wl_display_get_fd(display);
        reader = new QSocketNotifier(fd,QSocketNotifier::Read,q);
        writer = new QSocketNotifier(fd,QSocketNotifier::Write,q);
        writer->setEnabled(false);
        ready = true;
        connect(reader,&QSocketNotifier::activated,q,[this](int){
            if (wl_display_dispatch(display) < 0) fail();
            else flush();
        });
        connect(writer,&QSocketNotifier::activated,q,[this](int){flush();});
        flush();
    }
    void paint() {
        if (!configured || !surface) return;
        QImage frame(size, QImage::Format_ARGB32_Premultiplied);
        if (frame.isNull()) return cancel();
        frame.fill(Qt::transparent);
        QPainter painter(&frame);
        painter.setRenderHint(QPainter::Antialiasing);
        const QRectF plate = frame.rect().adjusted(pad,pad,-pad,-pad);
        painter.setPen(Qt::NoPen);
        for (int i=pad-2; i>0; --i) {
            painter.setBrush(QColor(10,20,35,4+2*(pad-i)));
            painter.drawRoundedRect(plate.adjusted(-i,2-i,i,2+i),radius+i,radius+i);
        }
        QLinearGradient fill(plate.topLeft(),plate.bottomLeft());
        fill.setColorAt(0,dark ? QColor("#ee263248") : QColor("#f4fbfdff"));
        fill.setColorAt(1,dark ? QColor("#e21b2537") : QColor("#e3eef4fb"));
        painter.setBrush(fill);
        painter.setPen(QColor(255,255,255,dark?62:204));
        painter.drawRoundedRect(plate.adjusted(.5,.5,-.5,-.5),radius,radius);
        const auto ink = dark ? QColor("#f1f5fc") : QColor("#182639");
        const auto muted = dark ? QColor("#b9c6da") : QColor("#53647a");
        painter.save();
        painter.setClipRect(viewport);
        painter.translate(0,-scroll);
        QFont font = QGuiApplication::font();
        for (int i=0; i<rows.size(); ++i) {
            const auto &r = rows[i];
            const auto visibleRow = r.rect.translated(0,-scroll).intersected(viewport);
            if (visibleRow.isEmpty()) continue;
            if (r.divider) {
                painter.fillRect(QRect(r.rect.left()+7,r.rect.top()+5,r.rect.width()-14,1),
                                 dark ? QColor("#37ffffff") : QColor("#220e264c"));
                continue;
            }
            const bool active = i == selected;
            // Fade clipped text at the scroll edges. A partially hidden row
            // cannot receive a click until the entire choice is visible.
            const qreal opacity = visibleRow.height() < r.rect.height()
                ? .65 * visibleRow.height()/r.rect.height() : 1.;
            painter.setOpacity(opacity);
            if (active) {
                painter.setPen(Qt::NoPen);
                painter.setBrush(QColor("#4276ae"));
                painter.drawRoundedRect(r.rect,8,8);
            }
            font.setPixelSize(12);
            painter.setFont(font);
            const int hint = qMin(88,painter.fontMetrics().horizontalAdvance(r.hint)+4);
            painter.setPen(active ? QColor(Qt::white) : muted);
            painter.drawText(r.rect.adjusted(r.rect.width()-hint-10,0,-10,0),
                Qt::AlignRight|Qt::AlignVCenter,painter.fontMetrics().elidedText(r.hint,Qt::ElideRight,hint));
            font.setPixelSize(14);
            painter.setFont(font);
            painter.setOpacity(opacity*(r.disabled?.46:1.));
            painter.setPen(active ? QColor(Qt::white) : ink);
            const QRect label = r.rect.adjusted(11,0,-hint-19,0);
            painter.drawText(label,Qt::AlignLeft|Qt::AlignVCenter,
                             painter.fontMetrics().elidedText(r.text,Qt::ElideRight,label.width()));
            painter.setOpacity(1);
        }
        painter.restore();
        if (maxScroll) {
            const int track = viewport.height()-8;
            const int thumb = qMax(18, track*viewport.height()/(viewport.height()+maxScroll));
            const int top = viewport.top()+4+(track-thumb)*scroll/maxScroll;
            painter.setPen(Qt::NoPen);
            painter.setBrush(dark ? QColor("#83ffffff") : QColor("#63202c42"));
            painter.drawRoundedRect(QRectF(viewport.right()+1,top,3,thumb),1.5,1.5);
        }
        painter.end();
        // A new, immutable backing file per distinct highlight. The compositor
        // owns its reference after commit and no memory is reused while busy.
        const int bytes = int(frame.sizeInBytes());
        const int fd = memfd_create("tandem-menu",MFD_CLOEXEC);
        if (fd < 0) return cancel();
        const auto written = write(fd,frame.constBits(),bytes);
        auto *pool = written==bytes ? wl_shm_create_pool(shm,fd,bytes) : nullptr;
        close(fd);
        if (!pool) return cancel();
        auto *buf = wl_shm_pool_create_buffer(pool,0,size.width(),size.height(),
                                             frame.bytesPerLine(),WL_SHM_FORMAT_ARGB8888);
        wl_shm_pool_destroy(pool);
        if (!buf) return cancel();
        wl_surface_attach(surface,buf,0,0);
        wl_surface_damage(surface,0,0,size.width(),size.height());
        wl_surface_commit(surface);
        wl_buffer_destroy(buf);
        flush();
    }
    static void configure(void *p, zwlr_layer_surface_v1 *s, uint32_t serial, uint32_t w, uint32_t h) {
        auto &d = *static_cast<Private *>(p);
        if (s != d.layer) return;
        zwlr_layer_surface_v1_ack_configure(s,serial);
        if ((w && int(w)!=d.size.width()) || (h && int(h)!=d.size.height())) return d.cancel();
        d.configured = true;
        d.paint();
    }
    bool open(int x,int y,int width,const QVariantList &data,bool night) {
        if (!ready || !pointer || data.isEmpty() || data.size()>128 || width<128 || width>500 ||
            owner->devicePixelRatio()!=1 || QGuiApplication::screens().size()!=1 ||
            owner->size()!=owner->screen()->size()) return false;
        // Qt may receive the bar click before activation from the compositor.
        // Pointer actions still require the owning desktop to be active.
        dark = night;
        int top = pad+inset;
        for (const auto &item : data) {
            const auto m = item.toMap();
            const bool divider = m.value("divider").toBool();
            const QRect rect(pad+inset,top,width-inset*2,divider?10:36);
            rows.push_back({m.value("text").toString(),m.value("hint").toString(),rect,
                            divider,divider || m.value("disabled").toBool()});
            top += rect.height();
        }
        const int full = top-pad-inset;
        const int visible = qMin(full,owner->height()-y-pad-2*inset);
        if (visible < qMin(72,full)) { rows.clear(); return false; }
        viewport = QRect(pad+inset,pad+inset,width-2*inset,visible);
        maxScroll = full-visible;
        size = QSize(width+2*pad,visible+2*(pad+inset));
        if (x<pad || y<pad || x-pad+size.width()>owner->width() || y-pad+size.height()>owner->height()) {
            rows.clear();
            return false;
        }
        observer = first->running() ? first : second;
        if (!observer->running()) {unmap();return false;}
        focusTimer.start(0);
        surface = wl_compositor_create_surface(compositor);
        layer = zwlr_layer_shell_v1_get_layer_surface(shell,surface,nullptr,
                                       ZWLR_LAYER_SHELL_V1_LAYER_TOP,"tandem-menu");
        static const zwlr_layer_surface_v1_listener listener{configure, [](void *p, zwlr_layer_surface_v1 *s) {
            auto &d = *static_cast<Private *>(p);
            if (s == d.layer) d.cancel();
        }};
        zwlr_layer_surface_v1_add_listener(layer,&listener,this);
        zwlr_layer_surface_v1_set_size(layer,size.width(),size.height());
        zwlr_layer_surface_v1_set_anchor(layer,ZWLR_LAYER_SURFACE_V1_ANCHOR_LEFT|ZWLR_LAYER_SURFACE_V1_ANCHOR_TOP);
        zwlr_layer_surface_v1_set_margin(layer,y-pad,0,0,x-pad);
        zwlr_layer_surface_v1_set_exclusive_zone(layer,0);
        zwlr_layer_surface_v1_set_keyboard_interactivity(layer,0);
        // Keep the transparent perimeter click-through.
        wl_region *input = wl_compositor_create_region(compositor);
        const int height = size.height()-2*pad;
        const int r = qMin(radius,height/2);
        for (int line=0; line<r; ++line) {
            const double dy = r-line-.5;
            const int dx = qRound(r-std::sqrt(r*r-dy*dy));
            wl_region_add(input,pad+dx,pad+line,width-2*dx,1);
            wl_region_add(input,pad+dx,pad+height-1-line,width-2*dx,1);
        }
        if (height>2*r) wl_region_add(input,pad,pad+r,width,height-2*r);
        if (blurSupported) {
            effect = ext_background_effect_manager_v1_get_background_effect(effects,surface);
            ext_background_effect_surface_v1_set_blur_region(effect,input);
            qInfo("LAB menu-blur %d %d %d %d %d",x,y,width,height,r);
        }
        wl_surface_set_input_region(surface,input);
        wl_region_destroy(input);
        wl_surface_commit(surface);
        flush();
        return surface;
    }
};

MenuLayer::MenuLayer(QWindow *owner, NativeTask &a, NativeTask &b) : QObject(owner), d(new Private(this,owner,a,b)) {
    d->init();
    d->activation.setSingleShot(true);
    connect(&d->activation,&QTimer::timeout,this,[this]{if (!d->owner->isActive()) d->cancel();});
    connect(owner,&QWindow::activeChanged,this,[this]{
        d->activation.stop();
        if (!d->owner->isActive()) d->cancel();
    });
    connect(owner,&QWindow::widthChanged,this,[this]{ d->cancel(); });
    connect(owner,&QWindow::heightChanged,this,[this]{ d->cancel(); });
    connect(qGuiApp,&QGuiApplication::screenAdded,this,[this]{ d->cancel(); });
    connect(qGuiApp,&QGuiApplication::screenRemoved,this,[this]{ d->cancel(); });
}
MenuLayer::~MenuLayer() = default;
bool MenuLayer::present(int x, int y, int width, const QVariantList &rows, bool dark) {
    dismiss();
    if (!d->open(x,y,width,rows,dark)) return false;
    if (!d->owner->isActive()) d->activation.start(180);
    return true;
}
void MenuLayer::requestChoice(int index) {
    d->request(index);
}
void MenuLayer::highlight(int index) {
    if (index < -1 || index >= d->rows.size() || d->selected == index ||
        (index >= 0 && d->rows[index].disabled)) return;
    if (d->pendingChoice) return d->cancel();
    if (!d->pointing && index >= 0) d->reveal(index);
    d->selected = index;
    if (!d->pointing) d->paint();
}
void MenuLayer::dismiss() {
    d->unmap();
    d->flush();
}
