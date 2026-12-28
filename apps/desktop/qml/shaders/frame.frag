#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 box;
    float corner;
    float waist;
};

layout(binding = 1) uniform sampler2D source;

void main() {
    vec2 uv = qt_TexCoord0;
    uv.x = (uv.x - 0.5) / (1.0 - waist * sin(3.14159265 * uv.y)) + 0.5;
    vec2 d = abs((uv - 0.5) * box) - box * 0.5 + corner;
    float edge = length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - corner;
    vec4 col = texture(source, uv);
    fragColor = qt_Opacity * col * (1.0 - smoothstep(-1.3, 0.1, edge));
}
