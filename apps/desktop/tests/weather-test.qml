import QtQuick 2.15

Item {
    id: test
    property bool passed: false
    property string stage: "startup"
    property bool offlineMode: false
    property var weatherNetwork: liveTest ? productionNetwork : fake
    property var bridge: memory
    readonly property string shanghai: "weather.forecast.上海"
    readonly property string beijing: "weather.forecast.北京"

    QtObject {
        id: memory
        property var values: ({})
        property int writes: 0
        property bool writable: true
        function read(key, fallback) { return values[key] || fallback }
        function write(key, value) {
            if (!writable) return false
            writes++
            values[key] = value
            return true
        }
    }
    QtObject {
        id: fake
        property int requests: 0
        property int cancelled: 0
        signal resultReady(int requestId, string body)
        function start(id, lat, lon) {
            requests++
            return (lat===31.2304 && lon===121.4737) || (lat===39.9042 && lon===116.4074)
        }
        function cancel() { cancelled++ }
    }
    WeatherStore { id: store }
    function check(ok, name) {
        if (!ok) {
            stage=name
            throw new Error(name)
        }
    }
    function sample() {
        var dates=[]
        for (var i=0; i<5; ++i)
            dates.push(new Date(Date.now()+28800000+i*86400000).toISOString().slice(0,10))
        return {current:{time:dates[0]+"T00:00",temperature_2m:12.5,weather_code:2,is_day:0},
                daily:{time:dates,temperature_2m_min:[-3,-2,0,1,2],temperature_2m_max:[14,11,13,16,17],
                       weather_code:[2,45,61,71,95]}}
    }
    function replay() {
        stage="cache"
        var body=JSON.stringify(sample())
        store.update(false)
        check(store.busy && fake.requests===1, "first request")
        fake.resultReady(store.request,body)
        check(!store.busy && store.report.night && store.minimum===-3 && store.maximum===17
              && memory.writes===1, "real QML parsing and five-day range")
        var saved=memory.values[shanghai]
        var legacy=JSON.parse(saved)
        delete legacy.night
        memory.values[shanghai]=JSON.stringify(legacy)
        store.update(false)
        check(!store.busy && store.report.temp===12.5 && fake.requests===1,"existing cache")
        offlineMode=true
        store.update(true)
        check(!store.busy && store.status==="缓存" && store.note.indexOf("离线")>=0
              && fake.requests===1, "offline force cannot fetch")
        offlineMode=false

        var invalidCache=[
            function(d){ d.days[0]=null },
            function(d){ d.days[2].date=d.days[1].date },
            function(d){ d.time=Date.now()+86400000 },
            function(d){ d.time=Date.now()-86400000 },
            function(d){ d.night="false" }
        ]
        for (var i=0; i<invalidCache.length; ++i) {
            var bad=JSON.parse(saved)
            invalidCache[i](bad)
            memory.values[shanghai]=JSON.stringify(bad)
            store.report={days:[]}
            store.update(false)
            check(store.busy && !store.report.time,"invalid cache "+i)
            fake.resultReady(store.request,body)
            check(!store.busy && store.report.time && JSON.parse(memory.values[shanghai]).temp===12.5,
                  "repair damaged cache "+i)
        }
        saved=memory.values[shanghai]
        var writes=memory.writes
        weatherNetwork=null
        store.update(true)
        check(!store.busy && store.status==="缓存" && memory.writes===writes,"backend unavailable")
        weatherNetwork=productionNetwork
        store.update(true)
        check(!store.busy && store.status==="缓存" && memory.writes===writes,"offline backend refused")
        weatherNetwork=fake
        var invalidResponse=[
            function(d){ d.current.temperature_2m=1e200 },
            function(d){ d.current.is_day=7 },
            function(d){ d.current.weather_code=-1 },
            function(d){ d.current.time="2001-01-01T00:00" },
            function(d){ d.daily.time.reverse() },
            function(d){ d.daily.temperature_2m_min[1]=40 },
            function(d){ d.daily.temperature_2m_max[1]=null },
            function(d){ d.daily.weather_code=[0] },
            function(d){ d.daily.weather_code[1]="<script>" }
        ]
        var errors=["", "{", "null", new Array(65538).join(" ")+body]
        invalidResponse.forEach(function(change) {
            var bad=sample()
            change(bad)
            errors.push(JSON.stringify(bad))
        })
        for (i=0; i<errors.length; ++i) {
            store.update(true)
            fake.resultReady(store.request,errors[i])
            check(!store.busy && store.status==="缓存" && store.report.temp===12.5
                  && memory.writes===writes && memory.values[shanghai]===saved, "preserve cache "+i)
        }
        store.update(true)
        var previous=store.request, cancels=fake.cancelled
        store.city="北京"
        check(!store.busy && !store.report.time && fake.cancelled===cancels+1, "city cancels old request")
        store.update(false)
        fake.resultReady(previous,body)
        check(store.busy && !store.report.time && !memory.values[beijing], "late response ignored")
        memory.writable=false
        fake.resultReady(store.request,body)
        check(store.report.temp===12.5 && store.note.indexOf("未能保存")>=0 && !memory.values[beijing],
              "failed cache write")
        store.update(true)
        fake.resultReady(store.request,"")
        check(store.report.temp===12.5 && store.status==="缓存" && !memory.values[beijing],
              "failed refresh after failed write keeps the current city in memory")
        memory.writable=true
        store.city="上海"
        store.update(true)
        stage="watchdog"
        finish.interval=6000
        finish.start()
    }
    Timer {
        interval:1
        running:true
        onTriggered:{
            if (!liveTest) { test.replay(); return }
            test.stage="Open-Meteo Shanghai"
            store.update(true)
            finish.start()
        }
    }
    Timer {
        id: finish
        interval:100
        onTriggered:{
            if (liveTest) {
                if (store.busy) { restart(); return }
                test.check(store.report.time && memory.writes===1 && store.report.days.length===5,
                           "No current validated Shanghai forecast received")
                test.stage="Open-Meteo Shanghai, "+transportName+", five validated days, one in-memory write"
            } else {
                test.check(!store.busy && store.status==="缓存" && store.report.temp===12.5,"timeout fallback")
                store.update(true)
                fake.resultReady(store.request,JSON.stringify(test.sample()))
                test.check(!store.busy && store.status==="" && store.report.time,"retry after timeout")
                test.stage="Qt weather cache, 5 damaged caches, 13 failed responses, city switch, cancellation, timeout and retry"
            }
            test.passed=true
            Qt.quit()
        }
    }
}
