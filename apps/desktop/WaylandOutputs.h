#pragma once

// Observe only wl_output on Qt's existing Wayland connection. Never read
// Qt's socket, attach to a surface or round-trip inside an event callback.
#include <QGuiApplication>
#include <QHash>
#include <QObject>
#include <qpa/qplatformnativeinterface.h>
#include <wayland-client.h>
#include <cstring>
#include <functional>
#include <utility>

class WaylandOutputs final : public QObject {
    wl_registry *registry = nullptr;
    QHash<uint32_t, wl_output *> outputs;
    const std::function<void()> changed;

    static void added(void *data, wl_registry *registry, uint32_t id,
                      const char *interface, uint32_t version) {
        if (std::strcmp(interface, wl_output_interface.name) != 0) return;
        auto &self = *static_cast<WaylandOutputs *>(data);
        // wl_output v2 has geometry, mode, done and integer scale. Do not
        // bind names, monitor descriptions, management or capture protocols.
        static const wl_output_listener events = [] {
            wl_output_listener listener{};
            listener.geometry = [](void *ctx, wl_output *, int32_t, int32_t, int32_t, int32_t,
                                   int32_t, const char *, const char *, int32_t) { notify(ctx); };
            listener.mode = [](void *ctx, wl_output *, uint32_t flags, int32_t, int32_t, int32_t) {
                if (flags & WL_OUTPUT_MODE_CURRENT) notify(ctx);
            };
            listener.scale = [](void *ctx, wl_output *, int32_t) { notify(ctx); };
            listener.done = [](void *, wl_output *) {};
            return listener;
        }();
        auto *out = static_cast<wl_output *>(wl_registry_bind(
            registry, id, &wl_output_interface, qMin(version, 2u)));
        if (out) {
            wl_output_add_listener(out, &events, data);
            self.outputs.insert(id, out);
        }
        notify(data);
    }
    static void removed(void *data, wl_registry *, uint32_t id) {
        auto &self = *static_cast<WaylandOutputs *>(data);
        if (auto *out = self.outputs.take(id)) {
            wl_output_destroy(out);
            notify(data);
        }
    }
    static void notify(void *ctx) { static_cast<WaylandOutputs *>(ctx)->changed(); }

public:
    WaylandOutputs(QObject *parent, std::function<void()> callback)
        : QObject(parent), changed(std::move(callback)) {}
    bool watch() {
        auto *native = QGuiApplication::platformNativeInterface();
        if (!native || registry) return false;
        auto *display = static_cast<wl_display *>(native->nativeResourceForIntegration("wl_display"));
        if (!display) return false;
        registry = wl_display_get_registry(display);
        static const wl_registry_listener globals{added, removed};
        return registry && wl_registry_add_listener(registry, &globals, this) == 0;
    }
    ~WaylandOutputs() override {
        for (auto *out : outputs) wl_output_destroy(out);
        if (registry) wl_registry_destroy(registry);
    }
};
