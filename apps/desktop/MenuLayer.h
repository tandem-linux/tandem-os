#pragma once
#include <QObject>
#include <QVariant>
#include <memory>
class QWindow;
class NativeTask;

// Non-focusable, single-output layer for the paired Wayland desktop only.
// No QML callbacks, task channels or window identities cross the protocol.
class MenuLayer final : public QObject {
    Q_OBJECT
    struct Private;
    std::unique_ptr<Private> d;
public:
    MenuLayer(QWindow *owner, NativeTask &first, NativeTask &second);
    ~MenuLayer() override;
    Q_INVOKABLE bool present(int x, int y, int width, const QVariantList &rows, bool dark);
    Q_INVOKABLE void requestChoice(int index);
    Q_INVOKABLE void highlight(int index);
    Q_INVOKABLE void dismiss();
signals:
    void hovered(int index);
    void chosen(int index);
    void cancelled();
};
