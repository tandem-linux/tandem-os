// Read-only, session-local host helper. Only the trusted launcher gets the
// grant socket. No caller-selected app, compositor path or IPC command.
#include <QByteArray>
#include <QDeadlineTimer>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <chrono>
#include <cstring>
#include <fcntl.h>
#include <optional>
#include <poll.h>
#include <sys/socket.h>
#include <tuple>
#include <unistd.h>

namespace {
using Clock = std::chrono::steady_clock;
constexpr quint32 Subscribe = 2, GetTree = 4, Event = 1u << 31;

bool peerIs(int sock, pid_t pid) {
    ucred peer{};
    socklen_t size = sizeof(peer);
    return pid > 0 && getsockopt(sock, SOL_SOCKET, SO_PEERCRED, &peer, &size) == 0
        && size == sizeof(peer) && peer.uid == geteuid() && peer.pid == pid;
}

// A dead pidfd can never start identifying a new process reusing the same PID.
int pinnedPid(int pidfd) {
    QFile info(QString("/proc/self/fdinfo/%1").arg(pidfd));
    if (!info.open(QIODevice::ReadOnly)) return -1;
    for (const auto &line : info.readAll().split('\n'))
        if (line.startsWith("Pid:")) return line.mid(4).trimmed().toInt();
    return -1;
}

// Retain only the geometry of the authorized surface and its parent output.
// A rational output scale can change without changing any logical rectangle.
using Rect = std::tuple<int, int, int, int>;
using Output = std::tuple<int, Rect, double, int, int, QString>;

struct Snapshot {
    int window;
    int workspace;
    bool floating;
    Rect frame;
    Output output;

    bool matches(const Snapshot &previous) const {
        return window == previous.window && workspace == previous.workspace
            && floating == previous.floating && frame == previous.frame
            && output == previous.output;
    }
};

// No general request API. Events, even if focus leaves and returns before the
// next read, invalidate the old grant. Drop event bodies without logging them.
class Sway {
public:
    explicit Sway(int socket) : fd(socket) {}
    bool subscribe() {
        return transact(Subscribe, R"(["window","workspace","output","shutdown"])")["success"].toBool();
    }
    std::optional<Snapshot> focused(int pid) {
        auto root = transact(GetTree, {});
        std::optional<Snapshot> result;
        int focusedCount = 0;
        find(root, pid, 0, false, 0, {}, focusedCount, result);
        if (focusedCount != 1) return std::nullopt;
        return result;
    }
    void discardEvent() {
        QDeadlineTimer timeout(500);
        if (!(packet(timeout).type & Event)) throw Invalid{};
    }
    struct Invalid {};
private:
    int fd;
    struct Packet { quint32 type; QByteArray data; };

    QByteArray receive(int size, QDeadlineTimer &deadline) {
        QByteArray bytes(size, Qt::Uninitialized);
        for (int at = 0; at < size;) {
            pollfd ready{fd, POLLIN, 0};
            auto remaining = deadline.remainingTime();
            if (remaining <= 0 || poll(&ready, 1, int(remaining)) != 1) throw Invalid{};
            auto n = recv(fd, bytes.data() + at, size - at, MSG_DONTWAIT);
            if (n <= 0) throw Invalid{};
            at += int(n);
        }
        return bytes;
    }
    Packet packet(QDeadlineTimer &deadline) {
        auto header = receive(14, deadline);
        if (!header.startsWith("i3-ipc")) throw Invalid{};
        quint32 size, type;
        std::memcpy(&size, header.constData() + 6, 4);
        std::memcpy(&type, header.constData() + 10, 4);
        if (size > 1024 * 1024) throw Invalid{};
        return {type, receive(int(size), deadline)};
    }
    QJsonObject transact(quint32 type, const QByteArray &body) {
        QDeadlineTimer deadline(500);
        QByteArray request("i3-ipc");
        quint32 n = body.size();
        request.append(reinterpret_cast<const char *>(&n), 4);
        request.append(reinterpret_cast<const char *>(&type), 4);
        request.append(body);
        if (send(fd, request.data(), request.size(), MSG_DONTWAIT | MSG_NOSIGNAL) != request.size())
            throw Invalid{};
        bool stale = false;
        for (;;) {
            auto response = packet(deadline);
            if (response.type & Event) { stale = true; continue; }
            if (response.type != type) throw Invalid{};
            auto doc = QJsonDocument::fromJson(response.data);
            if (!doc.isObject()) throw Invalid{};
            return stale ? QJsonObject{} : doc.object();
        }
    }

    static Rect rect(const QJsonObject &node) {
        const auto r = node["rect"].toObject();
        const int w = r["width"].toInt(), h = r["height"].toInt();
        const int x = r["x"].toInt(), y = r["y"].toInt();
        if (w <= 0 || h <= 0 || r["x"] != QJsonValue(x) || r["y"] != QJsonValue(y))
            throw Invalid{};
        return {x, y, w, h};
    }

    static Output display(const QJsonObject &node) {
        const auto mode = node["current_mode"].toObject();
        const int id = node["id"].toInt();
        const int w = mode["width"].toInt(), h = mode["height"].toInt();
        const auto transform = node["transform"].toString();
        const double scale = node["scale"].toDouble();
        if (id <= 0 || w <= 0 || h <= 0 || transform.isEmpty() || !(scale > 0))
            throw Invalid{};
        return {id, rect(node), scale, w, h, transform};
    }

    static void find(const QJsonObject &node, int pid, int workspace, bool floating,
                     int depth, QJsonObject output, int &count, std::optional<Snapshot> &result) {
        if (depth > 64) throw Invalid{};
        int id = node["id"].toInt();
        if (node["type"] == "output") output = node;
        if (node["type"] == "workspace") workspace = id;
        if (node["focused"].toBool()) {
            ++count;
            if (id > 0 && workspace > 0 && node["pid"].toInt() == pid
                && node["app_id"] == "org.tandem.LabOwn" && node["shell"] == "xdg_shell"
                && node["visible"].toBool())
                result = Snapshot{id, workspace, floating, rect(node), display(output)};
        }
        for (bool side : {false, true})
            for (auto child : node[side ? "floating_nodes" : "nodes"].toArray())
                find(child.toObject(), pid, workspace, floating || side, depth + 1, output, count, result);
    }
};

int serve(int ipc, int ctrl, int child, pid_t compositor, int client) {
    if (!peerIs(ipc, compositor) || !peerIs(ctrl, getppid()) || client <= 0 || pinnedPid(child) != client)
        return 2;
    Sway source(ipc);
    if (!source.subscribe()) return 2;
    if (fcntl(1, F_SETFL, O_NONBLOCK) < 0 || send(ctrl, "S", 1, MSG_NOSIGNAL) != 1) return 2;
    std::optional<Snapshot> grant;
    Clock::time_point expiry;
    pollfd channels[]{{child, POLLIN, 0}, {ctrl, POLLIN, 0}, {ipc, POLLIN, 0}, {0, POLLIN, 0}};
    auto stable = [&] { return poll(channels, 3, 0) == 0; };
    while (true) {
        const auto current = Clock::now();
        if (grant && current >= expiry) grant.reset();
        int timeout = grant
            ? int(std::chrono::ceil<std::chrono::milliseconds>(expiry - current).count())
            : -1;
        int events = poll(channels, 4, timeout);
        if (events < 0) return 2;
        if (!events) continue;
        if (channels[0].revents || (channels[1].revents & (POLLHUP | POLLERR))) return 0;
        if (channels[2].revents) {
            grant.reset();
            source.discardEvent();
            continue;
        }
        char op;
        if (channels[1].revents) {
            if (recv(ctrl, &op, 1, 0) != 1) return 0;
            grant.reset();
            if (op == 'G') {
                auto state = source.focused(client);
                if (state && stable()) {
                    grant = state;
                    expiry = Clock::now() + std::chrono::seconds(30);
                }
            }
            if (send(ctrl, grant ? "1" : "0", 1, MSG_NOSIGNAL) != 1) return 0;
            continue;
        }
        if (read(0, &op, 1) != 1) return 0;
        const char *answer = "\"unavailable\"\n";
        if (op == '?' && grant && Clock::now() < expiry) {
            auto now = source.focused(client);
            if (now && now->matches(*grant)
                && Clock::now() < expiry && stable()) {
                answer = now->floating ? "\"focused_floating\"\n" : "\"focused_tiled\"\n";
            } else grant.reset();
        } else grant.reset();
        const auto size = ssize_t(std::strlen(answer));
        if (write(1, answer, size) != size) return 0;
    }
}
} // namespace

int main(int argc, char **argv) {
    if (argc != 6 || !qEnvironmentVariableIsSet("TANDEM_PRIVATE_LAB")) return 2;
    int args[5];
    for (int i = 0; i < 5; ++i) {
        bool ok;
        args[i] = QByteArray(argv[i+1]).toInt(&ok);
        if (!ok || args[i] <= 0) return 2;
    }
    try {
        return serve(args[0], args[1], args[2], args[3], args[4]);
    } catch (const Sway::Invalid &) {
        return 2;
    }
}
