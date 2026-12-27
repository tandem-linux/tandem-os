#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QTimer>
#include "WeatherNetwork.h"
#include "moc_weather.cpp"

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    const bool live = app.arguments().contains("--live");
    WeatherNetwork network(!live);
    // Live verification covers only the portable release's fixed HTTPS curl
    // request. Do not let a test fall through to a redirect-capable XHR.
    if (live && !network.useSystemTls()) {
        qWarning() << "Live check requires the system TLS weather path";
        return 2;
    }
    QQmlEngine engine;
    engine.rootContext()->setContextProperty("liveTest",live);
    engine.rootContext()->setContextProperty("productionNetwork",&network);
    bool warnings = false;
    QObject::connect(&engine,&QQmlEngine::warnings,[&warnings]{ warnings=true; });
    QObject::connect(&engine,&QQmlEngine::quit,&app,&QCoreApplication::quit);
    QQmlComponent component(&engine,QUrl::fromLocalFile(app.applicationDirPath()+"/weather-test.qml"));
    QScopedPointer<QObject> root(component.create());
    if (!root) {
        qCritical() << component.errors();
        return 1;
    }
    QTimer::singleShot(9000,&app,&QCoreApplication::quit);
    app.exec();
    if (warnings || !root->property("passed").toBool()) {
        qCritical() << "FAIL" << root->property("stage").toString();
        return 1;
    }
    qInfo().noquote() << "PASS" << root->property("stage").toString();
}
