"""Apply the tandem session's drawing changes to a clean swaylock 1.8.2 tree."""
from pathlib import Path
import shutil
import sys

dest = Path(sys.argv[1])
here = Path(__file__).resolve().parent


def replace(name, old, new):
    path = dest / name
    data = path.read_text()
    if data.count(old) != 1:
        raise ValueError(f"unexpected upstream {name}")
    path.write_text(data.replace(old, new))


replace("meson.build", "dependencies = [\n\tcairo,",
        "dependencies = [\n\tcairo,\n\tdependency('pangocairo'),")
# Retain upstream's parent surface, frame callbacks and buffer management.
# Only change the background shading and the indicator subsurface.
render = dest / "render.c"
src = render.read_text()
begin = src.index("#define M_PI")
callbacks = src.index("static void surface_frame_handle_done")
end = src.index("static void configure_font_drawing")
render.write_text(src[:begin] + '#include "tandem-face.h"\n\n' + src[callbacks:end])
replace("render.c", "\t\tcairo_identity_matrix(cairo);",
        "\t\tcairo_identity_matrix(cairo);\n\t\ttandem_shade(cairo, buffer_height);")
replace("render.c", "static bool render_frame(struct swaylock_surface *surface);", "")
replace("main.c", "\tstate.run_display = true;",
        "\textern void tandem_clock_start(struct swaylock_state *state);\n"
        "\ttandem_clock_start(&state);\n\tstate.run_display = true;")
shutil.copyfile(here / "tandem-face.h", dest / "tandem-face.h")
