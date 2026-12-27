// Real IndexClient against a private, deliberately slow Qt local socket.
// Drive the production wire protocol, including its actual 25 s timer.
#include "IndexClient.h"
#include <QtCore>
#include <QLocalServer>
#include <cstdio>
#include <cstdlib>

namespace {
void require(bool ok, const char *message) {
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", message);
        std::exit(1);
    }
}

template<class F> void until(F ready, const char *message, int timeout = 5000) {
    QElapsedTimer clock;
    clock.start();
    while (!ready()) {
        require(clock.elapsed() < timeout, message);
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        QThread::msleep(5);
    }
}

QJsonObject receive(QLocalSocket *peer) {
    until([&]{ return peer->canReadLine(); }, "missing client request");
    const auto request = QJsonDocument::fromJson(peer->readLine()).object();
    require(!request.isEmpty(), "invalid client frame");
    return request;
}

void sendFrame(QLocalSocket *peer, const QJsonObject &frame) {
    const auto line = QJsonDocument(frame).toJson(QJsonDocument::Compact) + '\n';
    require(peer->write(line) == line.size(), "failed to send server frame");
}

struct Reply {
    QString tag;
    QVariantList rows;
    QString error;
};
}

int main(int argc, char **argv) {
    QTemporaryDir profile;
    require(profile.isValid(), "private profile");
    const auto home = profile.path().toUtf8();
    qputenv("HOME", home);
    qputenv("XDG_CONFIG_HOME", home + "/config");
    qputenv("XDG_CONFIG_DIRS", home + "/config");
    qputenv("XDG_CACHE_HOME", home + "/cache");
    qputenv("XDG_RUNTIME_DIR", home + "/run");
    qputenv("TANDEM_INDEX_MODE", "service");
    QCoreApplication app(argc, argv);
    const QString root = profile.filePath("Fixtures");
    const QString path = profile.filePath("run/tandem/index.sock");
    require(QDir().mkpath(root) && QDir().mkpath(profile.filePath("run/tandem")), "test folders");
    QLocalServer server;
    require(server.listen(path) && QFile::setPermissions(path, QFile::ReadOwner | QFile::WriteOwner),
            "listen on private socket");

    IndexClient client;
    require(client.remote() && !client.online(), "must wait for service state");
    QQueue<Reply> replies;
    QList<QString> scopes;
    QList<QPair<int,bool>> applied;
    int refreshed = 0;
    QObject::connect(&client, &IndexClient::results, [&](QString tag, QVariantList rows, QString error){
        replies.enqueue({tag, rows, error});
    });
    QObject::connect(&client, &IndexClient::scopeChanged, [&](QString grant){ scopes.append(grant); });
    QObject::connect(&client, &IndexClient::applied, [&](int ticket, bool ok){ applied.append(qMakePair(ticket, ok)); });
    QObject::connect(&client, &IndexClient::refreshed, [&]{ ++refreshed; });
    auto reply = [&](const QString &tag, int timeout = 5000) {
        until([&]{ return !replies.isEmpty(); }, "missing client result", timeout);
        const auto r = replies.dequeue();
        require(r.tag == tag, "result delivered to wrong caller");
        return r;
    };
    auto hello = [&]{
        until([&]{ return server.hasPendingConnections(); }, "client did not connect");
        auto *peer = server.nextPendingConnection();
        const auto frame = receive(peer);
        require(!client.online() && frame.size() == 4 && frame["op"] == "hello" &&
                frame["version"].toInt() == FileIndex::protocolVersion &&
                frame["store"] == profile.filePath("cache") && frame["config"] == profile.filePath("config"),
                "handshake must bind both private paths before going online");
        return peer;
    };
    auto uuid = []{ return QUuid::createUuid().toString(QUuid::WithoutBraces); };
    const auto grant = uuid();
    auto *peer = hello();
    auto state = [&](const QString &revision){
        sendFrame(peer, {{"op","state"},{"version",FileIndex::protocolVersion},{"revision",revision},
                         {"grantId",grant},{"root",root},{"status","ready"},{"reviewSearch",true}});
        until([&]{ return client.online() && client.revision() == revision; }, "missing online state");
        require(client.root() == root && client.grantId() == grant && scopes.last() == grant, "wrong scope");
    };
    auto search = [&](const QString &tag, const QString &text){
        client.search(tag, text, root, {});
        const auto frame = receive(peer);
        require(frame["op"] == "search" && frame["query"] == text && frame["scope"] == root &&
                !frame["tag"].toString().isEmpty() && frame["revision"] == client.revision(),
                "search replayed or sent against wrong revision");
        return frame;
    };
    auto answer = [&](const QJsonObject &request, const QString &name){
        sendFrame(peer, {{"op","results"},{"tag",request["tag"]},{"revision",request["revision"]},
                         {"entries",QJsonArray{QJsonObject{{"name",name}}}},{"error",""}});
    };
    auto success = [&](const QString &tag, const QString &name){
        const auto r = reply(tag);
        require(r.error.isEmpty() && r.rows.size() == 1 && r.rows.first().toMap()["name"] == name,
                "wrong, stale or missing result");
    };

    client.search("early", "not ready", root, {});
    require(!reply("early").error.isEmpty(), "search before handshake must fail");
    peer->abort();
    peer = hello();
    state(uuid());
    require(refreshed == 1, "only a completed handshake refreshes the client");
    std::puts("PASS incomplete hello and retry");

    const auto interrupted = search("same", "before disconnect");
    const int ticket = client.submitSettings(root, false, true, client.directoryKey(root));
    require(ticket && receive(peer)["op"] == "apply", "expected pending settings request");
    peer->abort();
    const auto failed = reply("same");
    require(!client.online() && scopes.last().isEmpty() && failed.rows.isEmpty() && !failed.error.isEmpty(),
            "disconnect must revoke scope and fail pending searches");
    require(applied.size() == 1 && applied.first() == qMakePair(ticket, false), "pending write not failed");
    peer = hello();
    state(uuid());
    require(refreshed == 2 && client.revision() != interrupted["revision"].toString(), "fresh revision");
    const auto retried = search("same", "after reconnect");
    require(retried["tag"] != interrupted["tag"], "wire tag reused across restart");
    answer(interrupted, "late");
    answer(retried, "new");
    success("same", "new");
    const auto stale = search("changed", "before revision change");
    state(uuid());
    answer(stale, "stale");
    const auto rejected = reply("changed");
    require(rejected.rows.isEmpty() && !rejected.error.isEmpty(), "stale revision exposed rows");
    std::puts("PASS pending settings and searches revoked, reconnect, stale revision rejected");

    QElapsedTimer clock;
    clock.start();
    const auto slow = search("shared", "stall");
    answer(search("fast", "quick"), "quick");
    success("fast", "quick");
    // Stagger deadlines so a second request is in flight at the first expiry.
    until([&]{ return clock.elapsed() >= 6000; }, "wait for staggered request", 10000);
    const auto other = search("shared", "still pending");
    const auto expired = reply("shared", 26000);
    require(clock.elapsed() >= 24000 && expired.rows.isEmpty() && expired.error.contains("超时"),
            "missing individual 25 second query timeout");
    require(client.online() && scopes.last() == grant && refreshed == 2 && replies.isEmpty(),
            "timeout reset the connection or failed another request");
    answer(slow, "too late");
    answer(other, "on time");
    success("shared", "on time");
    answer(search("final", "normal"), "normal");
    success("final", "normal");
    require(replies.isEmpty() && applied.size() == 1 && !server.hasPendingConnections(),
            "unexpected duplicate result, write or reconnect");
    std::puts("PASS real query deadline, late reply ignored, parallel and subsequent searches succeeded");
}
