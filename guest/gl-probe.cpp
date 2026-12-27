// Ask the same Qt 5 Wayland platform as the desktop for a real GL context.
// No window is shown. This measures the client context, not the compositor.
#include <QGuiApplication>
#include <QOffscreenSurface>
#include <QOpenGLContext>
#include <QOpenGLFunctions>
#include <cstdio>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QOpenGLContext gl;
    if (!gl.create()) {
        std::fputs("Qt could not create an OpenGL context\n", stderr);
        return 1;
    }
    QOffscreenSurface surface;
    surface.setFormat(gl.format());
    surface.create();
    if (!surface.isValid() || !gl.makeCurrent(&surface)) {
        std::fputs("Qt could not bind the test surface\n", stderr);
        return 1;
    }
    auto *f = gl.functions();
    std::printf("QPA=%s\nGL_VENDOR=%s\nGL_RENDERER=%s\nGL_VERSION=%s\n",
                qPrintable(app.platformName()), f->glGetString(GL_VENDOR),
                f->glGetString(GL_RENDERER), f->glGetString(GL_VERSION));
    gl.doneCurrent();
    return 0;
}
