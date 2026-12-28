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
    static BrowserWorkspace fromTree(const QByteArray &bytes,qint64 owner,App app=App::Browser) {
        BrowserWorkspace result;
        result.visit(QJsonDocument::fromJson(bytes).object(),owner,name(app),false);
        return result;
    }
    bool canOpen() const {
        return desktopFocused && desktopId>0 && workspaceId>=0 && !focused && !occupied;
    }
    bool emptyAt(int original,int expected=0) const {
        return desktopId==original && original>0 && workspaceId>0 && focused && !occupied
            && (!expected || expected==workspaceId);
    }
private:
    void visit(const QJsonObject &node,qint64 owner,const QString &target,bool inside) {
        if(node.value("type")=="workspace"){
            inside=node.value("name")==target;
            if(inside){
                const int id=node.value("id").toInt();
                workspaceId=workspaceId || id<=0 ? -1 : id;
                focused=node.value("focused").toBool();
            }
        }
        if(inside){
            if(node.value("type")!="workspace")occupied=true;
        }else if(owner>0 && node.value("pid").toVariant().toLongLong()==owner &&
                 node.value("app_id")=="tandem-os"){
            desktopId=desktopId ? -1 : node.value("id").toInt();
            desktopFocused=node.value("focused").toBool() && node.value("visible").toBool();
        }
        for(const auto key:{"nodes","floating_nodes"})
            for(const auto child:node.value(key).toArray())visit(child.toObject(),owner,target,inside);
    }
};
