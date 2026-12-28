"""Private Wayland desktop with the real ACI file provider and a disposable user calendar."""


def check_calendar_file(run, tap, find, wait, capture, start, stop, sleep_fixture, home, request, when):
    root = home/"Documents/Tandem/Calendar"

    def inspect():
        tap("widgetReminderExport-0")
        wait(lambda: find("calendar-file-confirm"), 12)
        assert find("calendar-file-title")[1] == "交报销单"

    def reopen(direct=False):
        assert not find("calendar-file-close") and not find("reminder-export")
        request("查看上次提醒")
        wait(lambda: find("reminder-open"))
        assert find("reminder-time")[1] == when
        assert not find("reminder-file-next") and not find("calendar-file-close")
        assert find("reminder-content")[1] == "交报销单"
        if direct:
            assert find("reminder-export")[1] == "日历文件"
            tap("reminder-export")
            wait(lambda: find("calendar-file-confirm"), 12)
            assert find("calendar-file-title")[1] == "交报销单"
            return
        tap("reminder-open")
        wait(lambda: find("widgetReminderExport-0"))
        inspect()

    inspect()
    assert find("calendar-file-confirm")[1] == "确认导出" and not root.exists()
    capture("calendar-file-preview")
    tap("calendar-file-close")
    assert not root.exists()
    inspect()
    sleep_fixture(True)
    try:
        wait(lambda: not find("calendar-file-close"))
    finally:
        sleep_fixture(False)
    assert not root.exists()
    # A new login session must not resume the old file authorization.
    stop()
    start()
    reopen(direct=True)
    assert not root.exists() and find("calendar-file-confirm")[1] == "确认导出"
    destination = find("calendar-file-path")[1]
    tap("calendar-file-confirm")
    wait(lambda: find("calendar-file-recheck"), 10)
    path, = root.glob("*.ics")
    assert str(path)[:48] == destination and path.resolve() == path
    body = path.read_bytes()
    day = when[:10].replace("-", "")
    assert b"DTSTART:"+day.encode()+b"T090000\r\n" in body
    assert "SUMMARY:交报销单\r\n".encode() in body
    assert b"BEGIN:VALARM\r\n" in body and b"TRIGGER:PT0S\r\n" in body
    assert b"UID:"+path.stem.encode()+b"@tandem.invalid\r\n" in body
    capture("calendar-file-created")
    tap("calendar-file-reveal")
    wait(lambda: run()["active"] == "files" and run()["files"]["located"] == str(path))
    assert not run()["files"]["selected"] and not run()["files"]["taskRefs"]
    stop()
    start()
    reopen()
    assert find("calendar-file-confirm")[1] == "撤销导出"
    assert list(root.glob("*.ics")) == [path] and path.read_bytes() == body
    tap("calendar-file-confirm")
    wait(lambda: find("已归档日历文件"), 12)
    archived = root/"archive"/path.name
    assert archived.read_bytes() == body and not path.exists()
    assert not find("calendar-file-confirm")
    tap("calendar-file-close")
    tap("widgetReminderExport-0")
    wait(lambda: find("已归档日历文件"))
    assert not find("calendar-file-confirm") and archived.read_bytes() == body
    tap("calendar-file-close")
    # Manual rows have no assistant identifier or time. Preserve all-day
    # semantics and leave an external calendar editor's modification alone.
    tap("widgetAddReminder")
    run("text", text="核对, 行程")
    tap("widgetReminderAdd")
    tap("widgetReminderExport-1")
    wait(lambda: find("calendar-file-confirm"), 12)
    assert find("calendar-file-title")[1] == "核对, 行程"
    tap("calendar-file-confirm")
    wait(lambda: find("calendar-file-recheck"), 12)
    manual, = root.glob("*.ics")
    assert manual != path
    data = manual.read_bytes()
    assert b"DTSTART;VALUE=DATE:"+day.encode()+b"\r\n" in data and b"VALARM" not in data
    assert "SUMMARY:核对\\, 行程\r\n".encode() in data
    edited = data.replace("行程".encode(), "行程和附件".encode())
    manual.write_bytes(edited)
    tap("calendar-file-recheck")
    wait(lambda: find("日历文件已变化"))
    assert not find("calendar-file-confirm") and manual.read_bytes() == edited
    tap("calendar-file-close")
    assert find("widgetReminderAt-0")[1] == "09:00"
    print("PASS assistant to iCalendar, separate approval, suspend revocation, ACI export, reveal, restart, archive and manual takeover",
          flush=True)
