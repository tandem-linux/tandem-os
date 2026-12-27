#pragma once

// Optional lab adapter for Qt 5 Wayland. Own only the protocol objects we
// create. Qt owns the display, wl_surface, rendering queue and frame commits.
#include <QGuiApplication>
#include <QPlatformSurfaceEvent>
#include <QQuickItem>
#include <QQuickView>
#include <qpa/qplatformnativeinterface.h>
#include <wayland-client.h>
#include <algorithm>
#include <cmath>
#include <cstring>
#include "blur-client.h"

class TitleBlur final : public QObject {
public:
    explicit TitleBlur(QQuickView &view): window(view) {}
    ~TitleBlur() override {
        window.removeEventFilter(this);
        detach();
        if (manager) ext_background_effect_manager_v1_destroy(manager);
        if (compositor) wl_compositor_destroy(compositor);
        if (registry) wl_registry_destroy(registry);
        if (queue) wl_event_queue_destroy(queue);
    }
    bool start() {
        auto *native = QGuiApplication::platformNativeInterface();
        if (!native || QGuiApplication::platformName() != "wayland") return false;
        auto *display = static_cast<wl_display *>(native->nativeResourceForIntegration("wl_display"));
        auto *surface = static_cast<wl_surface *>(native->nativeResourceForWindow("surface", &window));
        if (!display || !surface || !(queue = wl_display_create_queue(display))) return false;
        // A wrapper lets us subscribe without changing Qt's queue or
        // dispatching its events recursively from a display round trip.
        auto *wrap = static_cast<wl_display *>(wl_proxy_create_wrapper(display));
        if (!wrap) return false;
        wl_proxy_set_queue(reinterpret_cast<wl_proxy *>(wrap),queue);
        registry = wl_display_get_registry(wrap);
        wl_proxy_wrapper_destroy(wrap);
        static const wl_registry_listener listener{global,removed};
        if (!registry || wl_registry_add_listener(registry,&listener,this) != 0 ||
            wl_display_roundtrip_queue(display,queue) < 0 ||
            wl_display_roundtrip_queue(display,queue) < 0 ||
            !enabled || !manager || !compositor) return false;
        effect = ext_background_effect_manager_v1_get_background_effect(manager,surface);
        if (!effect) return false;
        window.installEventFilter(this);
        connect(&window,&QQuickWindow::afterAnimating,this,[this,display] {
            if (wl_display_dispatch_queue_pending(display,queue)<0 || !enabled) {
                detach();
                QCoreApplication::exit(6);
                return;
            }
            sync();
        });
        sync();
        window.update();
        return true;
    }

private:
    static void global(void *data, wl_registry *reg, uint32_t name, const char *iface, uint32_t version) {
        auto &self = *static_cast<TitleBlur *>(data);
        if (!version) return;
        if (!self.compositor && !std::strcmp(iface,wl_compositor_interface.name)) {
            self.compositor = static_cast<wl_compositor *>(wl_registry_bind(reg,name,&wl_compositor_interface,1));
            self.compositorName = name;
        } else if (!self.manager && !std::strcmp(iface,ext_background_effect_manager_v1_interface.name)) {
            self.manager = static_cast<ext_background_effect_manager_v1 *>(
                wl_registry_bind(reg,name,&ext_background_effect_manager_v1_interface,1));
            self.managerName = name;
            static const ext_background_effect_manager_v1_listener caps{capabilities};
            if (self.manager) ext_background_effect_manager_v1_add_listener(self.manager,&caps,&self);
        }
    }
    static void removed(void *data,wl_registry *,uint32_t name) {
        auto &self = *static_cast<TitleBlur *>(data);
        if (name==self.managerName || name==self.compositorName) self.enabled=false;
    }
    static void capabilities(void *data,ext_background_effect_manager_v1 *,uint32_t flags) {
        static_cast<TitleBlur *>(data)->enabled = flags & EXT_BACKGROUND_EFFECT_MANAGER_V1_CAPABILITY_BLUR;
    }
    void detach() {
        if (effect) ext_background_effect_surface_v1_destroy(effect);
        effect=nullptr;
    }
    bool eventFilter(QObject *obj, QEvent *event) override {
        if (obj==&window && event->type()==QEvent::PlatformSurface &&
            static_cast<QPlatformSurfaceEvent *>(event)->surfaceEventType()==QPlatformSurfaceEvent::SurfaceAboutToBeDestroyed)
            detach();
        return false;
    }
    void sync() {
        auto *root=window.rootObject();
        if (!root || !effect) return;
        const auto bar=root->property("barHeight").toInt();
        const auto corner=root->property("radius").toInt();
        // Use surface-local logical pixels, independent of the buffer scale.
        const QRect bounds(0,0,window.width(),window.height());
        QRect shape;
        if (root->opacity()>.02 && root->isVisible()) {
            const QRectF title(0,0,root->width(),bar);
            shape=root->mapRectToScene(title).toAlignedRect().intersected(bounds);
        }
        const int r=std::max(0,std::min({qRound(corner*root->scale()),shape.width()/2,shape.height()}));
        if (initialized && shape==last && radius==r) return;
        wl_region *region=wl_compositor_create_region(compositor);
        if (!region) { QCoreApplication::exit(6); return; }
        if (!shape.isEmpty()) {
            for (int y=0;y<r;++y) {
                const double dy=r-y-.5;
                int dx=qRound(r-std::sqrt(r*r-dy*dy));
                if (shape.width()>2*dx)
                    wl_region_add(region,shape.x()+dx,shape.y()+y,shape.width()-2*dx,1);
            }
            if (shape.height()>r)
                wl_region_add(region,shape.x(),shape.y()+r,shape.width(),shape.height()-r);
        }
        // Empty region when invisible. Never request blur on the rest of the surface.
        ext_background_effect_surface_v1_set_blur_region(effect,region);
        wl_region_destroy(region);
        qInfo("LAB title-blur %d %d %d %d",shape.x(),shape.y(),shape.width(),shape.height());
        initialized=true;
        last=shape;
        radius=r;
    }
    QQuickView &window;
    wl_event_queue *queue=nullptr;
    wl_registry *registry=nullptr;
    wl_compositor *compositor=nullptr;
    ext_background_effect_manager_v1 *manager=nullptr;
    ext_background_effect_surface_v1 *effect=nullptr;
    uint32_t compositorName=0, managerName=0;
    bool enabled=false, initialized=false;
    QRect last;
    int radius=0;
};
