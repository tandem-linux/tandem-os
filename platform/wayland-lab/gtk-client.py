"""Independent control case using an actual GTK 3 client-drawn header."""
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk

GLib.set_prgname("org.tandem.LabGtk")
window = Gtk.Window()
window.set_default_size(510, 310)
header = Gtk.HeaderBar(title="GTK", show_close_button=True)
header.connect("size-allocate", lambda _, rect: print("LAB HeaderBar", rect.height, flush=True))
window.set_titlebar(header)
window.add(Gtk.Label(label="GTK 3"))
window.connect("destroy", Gtk.main_quit)
window.show_all()
Gtk.main()
