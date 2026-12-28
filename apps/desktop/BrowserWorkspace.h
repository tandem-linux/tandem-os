#pragma once
#include <QJsonDocument>
#include <QJsonArray>
#include <QJsonObject>

// A named workspace can remain empty on a second display. Reuse it only
// when it has no windows, and never focus an unrelated replacement on exit.
struct BrowserWorkspace {
    enum class App { Browser, Terminal };
    static QString name(App app) {
        return app==App::Browser ? QStringLiteral("tandem-browser") : QStringLiteral("tandem-terminal");
    }
    int desktopId=0,workspaceId=0;
    bool desktopFocused=false,focused=false,occupied=false;
    int windowId=0;
    QString appId;
    static BrowserWorkspace fromTree(const QByteArray &bytes,qint64 owner,App app=App::Browser,qint64 child=0) {
        BrowserWorkspace result;
        result.visit(QJsonDocument::fromJson(bytes).object(),owner,name(app),false,child);
        return result;
    }
    bool canOpen() const {
        return desktopFocused && desktopId>0 && workspaceId>=0 && !focused && !occupied;
    }
    bool emptyAt(int original,int expected=0) const {
        return desktopId==original && original>0 && workspaceId>0 && focused && !occupied
            && (!expected || expected==workspaceId);
    }
    bool canFocus(App app,const BrowserWorkspace &entered) const {
        if(!desktopFocused || desktopId<=0 || desktopId!=entered.desktopId ||
           workspaceId<=0 || workspaceId!=entered.workspaceId || windowId<=0 ||
           (entered.windowId && (entered.windowId!=windowId || entered.appId!=appId)))return false;
        if(app==App::Terminal)return appId=="org.tandem.Terminal";
        return appId=="firefox-esr" || appId=="firefox" || appId=="org.mozilla.firefox";
    }
private:
    void visit(const QJsonObject &node,qint64 owner,const QString &target,bool inside,qint64 child) {
        if(node.value("type")=="workspace"){
            inside=node.value("name")==target;
            if(inside){
                const int id=node.value("id").toInt();
                workspaceId=workspaceId || id<=0 ? -1 : id;
                focused=node.value("focused").toBool();
            }
        }
        // Reject another view of the process anywhere in the tree, a moved
        // application, or a second client sharing the dedicated workspace.
        const auto pid=node.value("pid").toInteger();
        if(child>0 && (pid==child || (inside && (pid>0 || node.value("app_id").isString())))){
            const int id=node.value("id").toInt();
            const bool view=node.value("type")=="con" || node.value("type")=="floating_con";
            windowId=windowId || !view || !inside || pid!=child || id<=0 || node.value("focused").toBool() ? -1 : id;
            appId=node.value("app_id").toString();
        }
        if(inside){
            if(node.value("type")!="workspace")occupied=true;
        }else if(owner>0 && pid==owner &&
                 node.value("app_id")=="tandem-os"){
            desktopId=desktopId ? -1 : node.value("id").toInt();
            desktopFocused=node.value("focused").toBool() && node.value("visible").toBool();
        }
        for(const auto key:{"nodes","floating_nodes"})
            for(const auto item:node.value(key).toArray())visit(item.toObject(),owner,target,inside,child);
    }
};
