import QtQuick 2.15
import "WidgetData.js" as Data

Item {
    id: store
    property string city: "上海"
    property bool observing: true
    property var report: Data.emptyForecast()
    property string status: "暂无数据"
    property string note: "暂无预报。"
    property var request: null
    property int nextRequest: 0
    readonly property bool busy: request !== null
    readonly property int minimum: !report.days.length ? 0 : Math.floor(Math.min.apply(Math,report.days.map(function(d){return d.low})))
    readonly property int maximum: !report.days.length ? 0 : Math.ceil(Math.max.apply(Math,report.days.map(function(d){return d.high})))
    readonly property int ttl: 1200000
    function schedule(delay) {
        if (!observing) return
        // The five labels start with "today" in the forecast's UTC+8 zone.
        var untilMidnight = 86400000 - (Date.now()+8*3600000)%86400000
        refresh.interval = Math.max(100,Math.min(delay,untilMidnight+100))
        refresh.restart()
    }
    function cancel() {
        watchdog.stop()
        refresh.stop()
        var previous = request
        request = null
        if (typeof previous === "number") weatherNetwork.cancel()
        else if (previous) previous.abort()
    }
    function failed() {
        cancel()
        if (!Data.validate(report)) report=Data.emptyForecast()
        status = report.time ? "缓存" : "暂无数据"
        note = report.time ? "暂时无法更新，显示 "+Qt.formatTime(new Date(report.time),"hh:mm")+" 的缓存。"
                           : "天气服务暂不可用。"
        schedule(ttl)
    }
    function receive(response) {
        var data
        try { data=Data.readForecast(response) } catch(e) {}
        if (!Data.validate(data)) { failed(); return }
        watchdog.stop()
        request=null
        report=data
        var saved = bridge.write("weather.forecast."+city,JSON.stringify(data))
        status=""
        note="上次更新 "+Qt.formatTime(new Date(data.time),"hh:mm")+(saved===false?" · 未能保存缓存":"")
        schedule(ttl)
    }
    Connections {
        target: typeof weatherNetwork !== "undefined" ? weatherNetwork : null
        function onResultReady(requestId, body) {
            if (store.request === requestId) store.receive(body)
        }
    }
    function update(force) {
        cancel()
        if (!observing && !force) return
        if (Data.cities.indexOf(city)<0) { failed(); return }
        var key = "weather.forecast."+city, saved
        try {
            var raw = bridge.read(key,"null")
            if (raw.length<=65536) saved=JSON.parse(raw)
        } catch(e) {}
        var cached = Data.validate(saved)
        // A failed settings write must not discard a newer in-memory forecast.
        // onCityChanged clears report before a different city's cache is read.
        if (Data.validate(report) && (!cached || report.time>saved.time)) {
            saved=report
            cached=true
        }
        report = cached ? saved : Data.emptyForecast()
        status = cached ? "缓存" : "暂无数据"
        if (typeof offlineMode !== "undefined" && offlineMode) {
            note=cached?"离线显示缓存天气。":"离线。联网启动后自动更新天气。"
            schedule(ttl)
            return
        }
        var remaining = cached ? ttl-(Date.now()-saved.time) : 0
        if (remaining>0 && !force) {
            status=""
            note="上次更新 "+Qt.formatTime(new Date(saved.time),"hh:mm")
            schedule(remaining)
            return
        }
        note = "正在获取最新预报…"
        var coords = Data.places[city]
        if (typeof weatherNetwork !== "undefined" && weatherNetwork.useSystemTls()) {
            request = ++nextRequest
            watchdog.start()
            if (!weatherNetwork.start(request, coords[0], coords[1])) failed()
            return
        }
        var url = "https://api.open-meteo.com/v1/forecast?latitude="+coords[0]+"&longitude="+coords[1]
                +"&timezone=Asia%2FShanghai&forecast_days=5&current=temperature_2m,weather_code,is_day"
                +"&daily=weather_code,temperature_2m_max,temperature_2m_min"
        var xhr = new XMLHttpRequest()
        request = xhr
        xhr.onreadystatechange = function() {
            if (xhr.readyState !== XMLHttpRequest.DONE || store.request !== xhr) return
            store.receive(xhr.status===200 ? xhr.responseText : "")
        }
        watchdog.start()
        try { xhr.open("GET",url); xhr.send() } catch(e) { failed() }
    }
    onCityChanged: {
        cancel()
        report=Data.emptyForecast()
        status="暂无数据"
        note="暂无预报。"
    }
    Timer { id: watchdog; interval: 5500; onTriggered: store.failed() }
    Timer { id: refresh; onTriggered: store.update(false) }
    Component.onDestruction: cancel()
}
