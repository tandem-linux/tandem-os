#pragma once
#include <QJsonDocument>
#include <QJsonArray>
#include <QJsonObject>

// Short-lived snapshot. The browser workspace must be unoccupied when
// entered. Only the exact original desktop can be focused on the way back.
struct BrowserWorkspace {
    int desktopId=0;
    bool desktopFocused=false,exists=false,focused=false,occupied=false;
    static BrowserWorkspace fromTree(const QByteArray &bytes,qint64 owner) {
        BrowserWorkspace result;
        result.visit(QJsonDocument::fromJson(bytes).object(),owner,false);
        return result;
    }
    bool canOpen() const {return desktopFocused && desktopId>0 && !exists;}
    bool emptyAt(int original) const {
        return desktopId==original && original>0 && exists && focused && !occupied;
    }
private:
    void visit(const QJsonObject &node,qint64 owner,bool browser) {
        if(node.value("type")=="workspace"){
            browser=node.value("name")=="tandem-browser";
            if(browser)exists=true;
        }
        if(browser){
            if(node.value("focused").toBool())focused=true;
            if(node.value("type")!="workspace")occupied=true;
        }else if(owner>0 && node.value("pid").toVariant().toLongLong()==owner &&
                 node.value("app_id")=="tandem-os"){
            desktopId=desktopId ? -1 : node.value("id").toInt();
            desktopFocused=node.value("focused").toBool() && node.value("visible").toBool();
        }
        for(const auto key:{"nodes","floating_nodes"})
            for(const auto child:node.value(key).toArray())visit(child.toObject(),owner,browser);
    }
};
