#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 delta;
};

layout(binding = 1) uniform sampler2D source;

void main() {
    vec4 sum = vec4(0.0);
    float weight = 0.0;
    for (int i = -10; i <= 10; i++) {
        float n = float(i);
        float k = exp(-0.03125 * n * n);
        sum += texture(source, qt_TexCoord0 + n * delta) * k;
        weight += k;
    }
    fragColor = qt_Opacity * sum / weight;
}
