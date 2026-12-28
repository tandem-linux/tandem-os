// c++ -std=c++17 -fPIC tests/browser-workspace.cpp $(pkg-config --cflags --libs Qt6Core) -o /tmp/browser-workspace-test
#include "../BrowserWorkspace.h"
#include <cstdio>

#define CHECK(expr) do { if(!(expr)) { std::fprintf(stderr,"Failed at line %d\n",__LINE__);return 1; } } while(0)

int main(){
    QJsonObject desktop{{"type","con"},{"id",23},{"pid",1405},{"app_id","tandem-os"},
                        {"focused",true},{"visible",true}};
    QJsonObject home{{"type","workspace"},{"name","1"},{"nodes",QJsonArray{desktop}}};
    QJsonObject other{{"type","workspace"},{"id",27},{"name","tandem-browser"},{"focused",true}};
    QJsonObject window{{"type","con"},{"id",71},{"app_id","firefox-esr"}};
    auto state=[](const QJsonArray &spaces,qint64 pid=1405){
        QJsonObject root{{"type","root"},{"nodes",spaces}};
        return BrowserWorkspace::fromTree(QJsonDocument(root).toJson(),pid);
    };
    CHECK(!BrowserWorkspace::fromTree("invalid",1405).canOpen());
    CHECK(!state({home},0).canOpen());
    CHECK(!state({home},1111).canOpen());
    CHECK(!state({home,home}).canOpen());
    CHECK(state({home}).canOpen());
    CHECK(!state({home}).emptyAt(23));
    CHECK(!state({home,other}).canOpen());
    desktop["focused"]=false;
    desktop["visible"]=false;
    home["nodes"]=QJsonArray{desktop};
    CHECK(!state({home}).canOpen());
    CHECK(!state({home,other}).emptyAt(25));
    CHECK(!state({home,other},1500).emptyAt(23));
    CHECK(state({home,other}).emptyAt(23));
    other["focused"]=false;
    CHECK(!state({home,other}).emptyAt(23));
    other["focused"]=true;
    for(const auto key:{"nodes","floating_nodes"}){
        other[key]=QJsonArray{window};
        CHECK(!state({home,other}).emptyAt(23));
        other.remove(key);
    }
    other["name"]="tandem-terminal";
    CHECK(!state({home,other}).emptyAt(23));
    auto terminal=[](const QJsonArray &spaces){
        QJsonObject root{{"type","root"},{"nodes",spaces}};
        return BrowserWorkspace::fromTree(QJsonDocument(root).toJson(),1405,BrowserWorkspace::App::Terminal);
    };
    CHECK(terminal({home,other}).emptyAt(23,27));
    CHECK(!terminal({home,other}).emptyAt(23,28));
    CHECK(!terminal({home,other}).emptyAt(22,27));
    CHECK(!terminal({home,other,other}).emptyAt(23,27));
    for(const auto key:{"nodes","floating_nodes"}){
        other[key]=QJsonArray{window};
        CHECK(!terminal({home,other}).emptyAt(23,27));
        other.remove(key);
    }
    other["focused"]=false;
    CHECK(!terminal({home,other}).emptyAt(23,27));
    desktop["focused"]=true;
    home["nodes"]=QJsonArray{desktop};
    CHECK(!state({home}).canOpen());
    desktop["visible"]=true;
    home["nodes"]=QJsonArray{desktop};
    CHECK(terminal({home,other}).canOpen());
    other["floating_nodes"]=QJsonArray{window};
    CHECK(!terminal({home,other}).canOpen());
    CHECK(state({home,other}).canOpen());
    desktop["app_id"]="unrelated";
    home["nodes"]=QJsonArray{desktop};
    CHECK(!state({home}).canOpen());
    std::puts("PASS browser and terminal: foreground, owner, duplicate, occupancy and exact return");
}
