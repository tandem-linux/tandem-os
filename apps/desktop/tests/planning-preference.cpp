// c++ -std=c++17 -fPIC tests/planning-preference.cpp $(pkg-config --cflags --libs Qt6Core) -o /tmp/planning-pref-test
#include "../PlanningPreference.h"
#include <QTemporaryDir>
#include <QFile>
#include <cstdio>

#define CHECK(expr) do { if(!(expr)) { std::fprintf(stderr,"Failed at line %d\n",__LINE__);return 1; } } while(0)

int main(){
    QTemporaryDir dir;
    CHECK(dir.isValid());
    const auto path=dir.filePath("desktop.ini");
    {
        QSettings s(path,QSettings::IniFormat);
        CHECK(PlanningPreference::enabled(s));
        CHECK(!QFile::exists(path));
        s.setValue("session","synthetic");
        CHECK(PlanningPreference::save(s,false));
        CHECK(!PlanningPreference::enabled(s));
    }
    {
        QSettings s(path,QSettings::IniFormat);
        CHECK(!PlanningPreference::enabled(s));
        CHECK(s.value("session").toString()=="synthetic");
        s.setAtomicSyncRequired(false);
        CHECK(!PlanningPreference::save(s,true));
        CHECK(!PlanningPreference::enabled(s));
        s.setAtomicSyncRequired(true);
        CHECK(PlanningPreference::save(s,true));
    }
    QSettings after(path,QSettings::IniFormat);
    CHECK(PlanningPreference::enabled(after));
    after.setValue(PlanningPreference::key,"unknown");
    CHECK(!PlanningPreference::enabled(after));
    CHECK(PlanningPreference::save(after,true));
    // A regular file cannot serve as the parent of another INI file.
    QSettings broken(path+"/missing.ini",QSettings::IniFormat);
    CHECK(!PlanningPreference::save(broken,false));
    CHECK(!broken.contains(PlanningPreference::key));
    std::puts("PASS local planning preference: default, reopen, independent settings and failed persistence");
}
