// c++ -std=c++17 -fPIC tests/wifi-prompt.cpp $(pkg-config --cflags --libs Qt5Gui Qt5DBus) -o "$tmp/wifi-test"
// Synthetic Sway trees only. No window, wireless device, session or bus.
#include "../WifiPrompt.h"
#include <cstdio>
struct WifiPromptTest {
    using Windows=WifiPrompt::Windows;
    static int run(){
        const auto self=QCoreApplication::applicationPid();
        const int agent=int(self)+10;
        QJsonObject shell{{"type","con"},{"id",8},{"app_id","tandem-os"},{"pid",self},
                          {"focused",true},{"visible",true},{"fullscreen_mode",0}};
        QJsonObject space{{"type","workspace"},{"id",3},{"visible",true}};
        QJsonObject dialog{{"type","floating_con"},{"id",9},{"app_id","nm-applet"},{"pid",agent},
                           {"visible",true},{"focused",true}};
        QJsonObject away{{"type","workspace"},{"id",4},{"visible",false}};
        QJsonObject output{{"type","output"},{"id",2},{"active",true}};
        const auto decision=[&](){
            auto ws=space;
            ws["nodes"]=QJsonArray{shell};
            Windows tree;
            output["nodes"]=QJsonArray{ws,away};
            tree.visit(QJsonObject{{"type","root"},{"nodes",QJsonArray{output}}},agent);
            return tree.recovery(8,3);
        };
#define EXPECT(value) do { if(decision()!=Windows::value){std::fprintf(stderr,"Unexpected recovery at line %d\n",__LINE__);return 1;} }while(false)
        EXPECT(Restore);                         // ordinary dismissal
        shell["focused"]=false;
        space["floating_nodes"]=QJsonArray{dialog};
        EXPECT(Wait);                            // agent still present
        space.remove("floating_nodes");
        space["focused"]=true;
        EXPECT(Restore);                         // workspace retained focus
        space["focused"]=false;
        EXPECT(Restore);                         // no focused node after lock
        space.remove("visible");
        away.remove("visible");
        EXPECT(Restore);                         // view-only visibility, one output
        output["active"]=false;
        EXPECT(Wait);                            // insufficient visibility evidence
        output["active"]=true;
        space["visible"]=true;
        away["visible"]=false;
        shell["fullscreen_mode"]=1;
        EXPECT(Restore);                         // fullscreen without focus
        shell["focused"]=true;
        EXPECT(Complete);                        // verified by next tree only
        shell["focused"]=false;
        away["focused"]=true;
        EXPECT(Wait);                            // switched workspaces
        away["focused"]=false;
        away["visible"]=true;
        EXPECT(Wait);                            // ambiguous no-focus multi-output
        away["visible"]=false;
        dialog["pid"]=agent+1;
        dialog["app_id"]="another";
        space["floating_nodes"]=QJsonArray{dialog};
        EXPECT(Wait);                            // focused unrelated window
        dialog["focused"]=false;
        space["floating_nodes"]=QJsonArray{dialog};
        EXPECT(Wait);                            // visible unrelated window
        space["floating_nodes"]=QJsonArray{shell};
        EXPECT(Wait);                            // ambiguous shell
        space.remove("floating_nodes");
        shell["visible"]=false;
        EXPECT(Wait);
        shell["visible"]=true;
        shell["id"]=42;
        EXPECT(Wait);
        shell["id"]=8;
        space["id"]=12;
        EXPECT(Wait);
        space["id"]=3;
        shell["pid"]=self+1;
        EXPECT(Wait);
#undef EXPECT
        std::puts("PASS synthetic Wi-Fi dialog dismissal, lock focus loss and workspace guards");
        return 0;
    }
};
int main(int argc,char **argv){
    QCoreApplication app(argc,argv);
    return WifiPromptTest::run();
}
