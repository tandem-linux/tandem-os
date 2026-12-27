// Explicit public feeds only. Do not open any item link or log article data.
#include "WidgetsBackend.h"
#include "moc_widgets.cpp"
#include <QCoreApplication>

static int fail(const char *stage) {
    qCritical().noquote() << "FAIL public feed:" << stage;
    return 1;
}

int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    const auto option = app.arguments().value(1);
    struct Feed { const char *option, *source, *prefix, *label; };
    const Feed feeds[] = {
        {"--niri", "https://github.com/niri-wm/niri/releases.atom",
         "/niri-wm/niri/releases/tag/", "niri Atom"},
        {"--debian", "https://www.debian.org/News/news.en.rdf", "/News/", "Debian RSS"},
        {"--pyside", "https://pypi.org/rss/project/PySide6/releases.xml",
         "/project/pyside6/", "PySide6 RSS"}
    };
    const Feed *chosen = nullptr;
    for (const auto &entry : feeds) if (option == entry.option) chosen = &entry;
    if (argc != 2 || !chosen) return 2;
    const QString source = chosen->source;
    WidgetsBackend backend;
    if (backend.offline() || !backend.publicFeed(source)) return fail("source rejected");
    int changed = 0;
    QObject::connect(&backend, &WidgetsBackend::feedChanged, &app, [&] {
        ++changed;
        if (!backend.loading()) app.quit();
    });
    backend.subscribe(source);
    backend.subscribe(source);
    const auto transfers = backend.findChildren<QProcess *>();
    if (!backend.loading() || transfers.size() != 1 ||
        transfers.front()->program() != "/usr/bin/curl" ||
        transfers.front()->arguments().last() != source)
        return fail("expected one production curl request");

    QTimer::singleShot(10500, &app, &QCoreApplication::quit);
    app.exec();
    if (backend.loading() || changed != 2) return fail("timeout or incomplete refresh");
    for (auto *process : backend.findChildren<QProcess *>())
        if (process->state() != QProcess::NotRunning) return fail("transfer still active");
    if (!backend.feedStatus().startsWith("更新于 ")) {
        // Only internal, fixed failure categories reach the report.
        if (backend.feedStatus().contains("RSS")) return fail("invalid feed format");
        if (backend.feedStatus().contains("HTTP")) return fail("HTTP error");
        if (backend.feedStatus().contains("暂无文章")) return fail("empty feed");
        return fail("transport, TLS or size limit");
    }

    const auto articles = backend.articles();
    if (articles.isEmpty() || articles.size() > 12) return fail("article count");
    int sourceLinks = 0;
    for (const auto &value : articles) {
        const auto item = value.toMap();
        if (item.value("title").toString().trimmed().isEmpty()) return fail("empty title");
        const QString link = item.value("link").toString();
        if (link.isEmpty()) continue;
        const QUrl url(link, QUrl::StrictMode);
        if (!url.isValid() || url.scheme() != "https" || !url.userInfo().isEmpty())
            return fail("unsafe article link");
        if (url.host() == QUrl(source).host() && url.path().startsWith(chosen->prefix)) ++sourceLinks;
    }
    if (!sourceLinks) return fail("missing source article links");
    backend.subscribe("");
    if (!backend.articles().isEmpty() || backend.loading()) return fail("unsubscribe");
    qInfo().noquote() << "PASS" << chosen->label
                      << "titles" << articles.size() << "source HTTPS links" << sourceLinks
                      << "one transfer, no link opened, unsubscribed";
    return 0;
}
