"""Export through the real ACI adapter, import and re-export with libical 3."""
import ctypes as c
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import unittest

DESKTOP = Path(__file__).resolve().parents[1]


class Libical:
    """Bind only public functions with opaque handles. libical owns all child objects."""

    def __init__(self, library):
        ptr, string, kind = c.c_void_p, c.c_char_p, c.c_int

        def bind(name, result, *args):
            fn = getattr(library, "ical"+name)
            fn.restype, fn.argtypes = result, args
            return fn

        self.parse = bind("component_new_from_string", ptr, string)
        self.free = bind("component_free", None, ptr)
        self.serialize = bind("component_as_ical_string", string, ptr)
        self.valid = bind("component_is_valid", kind, ptr)
        self.errors = bind("component_count_errors", kind, ptr)
        self.check = bind("component_check_restrictions", kind, ptr)
        self.kind = bind("component_string_to_kind", kind, string)
        self.type = bind("component_isa", kind, ptr)
        self.first = bind("component_get_first_component", ptr, ptr, kind)
        self.next = bind("component_get_next_component", ptr, ptr, kind)
        self.prop = bind("property_string_to_kind", kind, string)
        self.property = bind("component_get_first_property", ptr, ptr, kind)
        self.value = bind("property_get_value_as_string", string, ptr)
        self.value_handle = bind("property_get_value", ptr, ptr)
        self.value_type = bind("value_isa", kind, ptr)
        self.value_name = bind("value_kind_to_string", string, kind)
        self.summary = bind("property_get_summary", string, ptr)
        self.description = bind("property_get_description", string, ptr)


class CalendarInterop(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        try:
            lib = c.CDLL(os.environ.get("TANDEM_LIBICAL", "libical.so.3"))
        except OSError as error:
            if __name__ == "__main__" or "TANDEM_LIBICAL" in os.environ:
                raise
            raise unittest.SkipTest("requires libical 3") from error
        cls.lib = Libical(lib)
        if not os.access(DESKTOP/"aci-manager", os.X_OK):
            if __name__ == "__main__":
                raise RuntimeError("Build the ACI manager before running this test")
            raise unittest.SkipTest("requires a built aci-manager")

    def export(self, home, event):
        runtime = home/"run"
        runtime.mkdir(mode=0o700)
        env = dict(PATH="/usr/bin:/bin", HOME=str(home), XDG_RUNTIME_DIR=str(runtime), LANG="C.UTF-8")
        with subprocess.Popen([sys.executable, "-IB", DESKTOP/"tools/calendar_file.py"],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env) as proc:
            def exchange(data):
                proc.stdin.write(json.dumps(data).encode()+b"\n")
                proc.stdin.flush()
                self.assertTrue(select.select([proc.stdout], [], [], 15)[0])
                return json.loads(proc.stdout.readline())

            draft = exchange(event)
            self.assertEqual(draft["status"], "draft")
            base = home/"Documents/Tandem/Calendar"
            self.assertFalse(base.exists())
            op = draft["op_id"]
            self.assertEqual(exchange({"op_id": op, "confirm": "export"}),
                             {"op_id": op, "status": "created"})
            self.assertEqual(proc.wait(timeout=15), 0)
        return base/(op+".ics")

    def read(self, path, expected, uid):
        lib = self.lib
        calendar = lib.parse(path.read_bytes())
        self.assertTrue(calendar)

        def prop(component, name):
            result = lib.property(component, lib.prop(name))
            self.assertTrue(result, name)
            return result

        try:
            self.assertEqual(lib.type(calendar), lib.kind(b"VCALENDAR"))
            self.assertTrue(lib.valid(calendar))
            self.assertEqual(lib.errors(calendar), 0)
            lib.check(calendar)
            self.assertEqual(lib.errors(calendar), 0, lib.serialize(calendar))
            event = lib.first(calendar, lib.kind(b"VEVENT"))
            self.assertTrue(event)
            self.assertFalse(lib.next(calendar, lib.kind(b"VEVENT")))
            self.assertEqual(lib.summary(prop(event, b"SUMMARY")).decode(), expected["text"])
            self.assertEqual(lib.value(prop(event, b"UID")).decode(), uid)
            start = prop(event, b"DTSTART")
            value = lib.value_handle(start)
            self.assertTrue(value)
            day = expected["date"].replace("-", "")
            clock = expected["time"].replace(":", "")
            alarm = lib.first(event, lib.kind(b"VALARM"))
            if clock:
                self.assertEqual(lib.value_name(lib.value_type(value)), b"DATE-TIME")
                self.assertEqual(lib.value(start).decode(), day+"T"+clock+"00")
                self.assertTrue(alarm)
                self.assertFalse(lib.next(event, lib.kind(b"VALARM")))
                self.assertEqual(lib.value(prop(alarm, b"ACTION")), b"DISPLAY")
                self.assertEqual(lib.value(prop(alarm, b"TRIGGER")), b"PT0S")
                self.assertEqual(lib.description(prop(alarm, b"DESCRIPTION")).decode(), expected["text"])
            else:
                self.assertEqual(lib.value_name(lib.value_type(value)), b"DATE")
                self.assertEqual(lib.value(start).decode(), day)
                self.assertFalse(alarm)
            return lib.serialize(calendar)
        finally:
            lib.free(calendar)

    def roundtrip(self, day, clock, title):
        event = dict(date=day, time=clock, text=title, source="6"*64)
        with tempfile.TemporaryDirectory(prefix="td-ical-roundtrip-", dir="/tmp") as temp:
            home = Path(temp)
            path = self.export(home, event)
            original = path.read_bytes()
            uid = path.stem+"@tandem.invalid"
            exported = home/"libical.ics"
            exported.write_bytes(self.read(path, event, uid))
            self.read(exported, event, uid)
            self.assertEqual(path.read_bytes(), original)

    def test_chinese_local_time_and_alarm(self):
        self.roundtrip("2032-02-29", "09:05", "核对差旅报销, 发票; 凭证\\附件 · "+"上海往返车票🚄"*12)

    def test_all_day_without_alarm(self):
        self.roundtrip("2031-12-31", "", "年末盘点，核对账单与电子发票")


if __name__ == "__main__":
    unittest.main()
