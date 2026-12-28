#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 extent;
    vec2 displaySize;
    vec2 origin;
    vec4 tint;
    float pad;
    float radius;
    float pointer;
    float sigma;
    float power;
    float edge;
    float finish;
    float night;
    vec4 covered;
};

layout(binding = 1) uniform sampler2D source;
layout(binding = 2) uniform sampler2D unfiltered;

float sdf(vec2 p, float r) {
    vec2 q = abs(p) - extent * 0.5 + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
    vec2 xy = qt_TexCoord0 * (extent + pad * 2.0) - pad;
    if (qt_Opacity == 1.0 && xy.x >= covered.x && xy.y >= covered.y
            && xy.x < covered.x + covered.z && xy.y < covered.y + covered.w) {
        fragColor = vec4(0.0);
        return;
    }
    vec2 p = xy - extent * 0.5;
    float r = min(radius, min(extent.x, extent.y) * 0.5);
    // Raise the top boundary towards the menu button. Keeping the
    // pointer in the same distance field avoids a visible join.
    if (pointer >= 0.0 && xy.y < r) {
        float tongue = max(1.0 - abs(xy.x - pointer) / 26.0, 0.0);
        p.y += 13.0 * tongue * tongue * tongue;
    }
    float dist = sdf(p, r);
    float s1 = max(0.0, sdf(p - vec2(0.0, 10.0), r));
    float s2 = max(0.0, sdf(p - vec2(0.0, 2.0), r));
    float alpha = clamp(power * (0.106 * exp(-s1 * s1 / 750.0) + 0.047 * exp(-s2 * s2 / 46.0)), 0.0, 0.68);
    vec4 shadow = vec4(vec3(0.032, 0.082, 0.164) * alpha, alpha);
    if (dist > 20.0) {
        fragColor = qt_Opacity * shadow;
        return;
    }
    // Two soft light sources reflected across the rounded shoulder.
    // Use surface-local distances, so the glints follow a moving panel.
    vec2 a = xy - vec2(r * 0.66, 6.0);
    vec2 b = extent - xy - vec2(r * 0.66, 6.0);
    vec2 radii = vec2(68.0, 43.0) * clamp(r / 38.0, 0.46, 1.26);
    float tl = exp(-dot(a / radii, a / radii));
    float br = exp(-dot(b / radii, b / radii));
    float spot = tl + 0.84 * br;
    float scatter = edge * finish * spot * exp(-abs(dist) * 0.19) * (0.19 + 0.16 * night);
    shadow = mix(shadow, vec4(1.0, 0.96, 1.0, 1.0), scatter);
    if (dist > 0.8) {
        fragColor = qt_Opacity * shadow;
        return;
    }
    // The backdrop is already Gaussian-filtered. Use a smoothly bent
    // sample only at the perimeter, never a sharp strip of wallpaper.
    float depth = max(-dist, 0.0);
    vec2 q = abs(p) - extent * 0.5 + r;
    vec2 grad = max(q, 0.0) * sign(p);
    vec2 normal = dot(grad, grad) > 0.0001 ? normalize(grad) : vec2(0.0);
    float bevel = clamp(r * 0.42, 4.0, 17.0);
    float curve = 1.0 - smoothstep(0.0, bevel, depth);
    vec2 uv = (origin + xy - normal * curve * edge * bevel * 0.76) / displaySize;
    vec3 rgb = texture(source, uv).rgb;
    vec3 sharper = texture(unfiltered, uv).rgb;
    rgb = mix(rgb, sharper, clamp(0.20 - sigma * 0.014, 0.0, 0.18) + curve * edge * 0.055);
    vec3 gray = vec3(dot(rgb, vec3(0.2126, 0.7152, 0.0722)));
    rgb = mix(gray, rgb, mix(0.72, 1.07, night));
    rgb = tint.rgb + (1.0 - tint.a) * rgb;
    float shoulder = exp(-depth * 0.077);
    float line = exp(-pow(abs(depth - 1.52) * (0.60 + 0.13 * night), 2.0));
    float facing = abs(dot(normal, vec2(0.48, 0.877)));
    float key = pow(facing, 4.0);
    float weight = finish * edge;
    vec3 pearl = vec3(1.0, 0.995, 1.0);
    vec3 sheen = vec3(1.0, 0.89, 0.93);
    // Gentle reflected light across large faces, separate from the rim.
    vec2 face = xy / extent;
    vec2 beam = (face - vec2(0.34, 0.25)) * vec2(2.9, 2.55);
    float wash = exp(-dot(beam, beam));
    rgb += weight * (1.0 - night) * (vec3(0.055, 0.038, 0.026) * wash - vec3(0.046, 0.041, 0.034) * smoothstep(0.6, 1.0, face.y));
    // A soft interior bloom, a narrow specular core and a brighter
    // silhouette are independent. This keeps the centre readable.
    float body = (0.016 + key * 0.016 + spot * (0.36 + 0.19 * night)) * shoulder;
    float halo = spot * 0.18 * exp(-depth * 0.022);
    rgb = mix(rgb, mix(pearl, sheen, night * 0.64), weight * (body + halo));
    float seam = exp(-depth * 0.35);
    float band = mix(0.59, 0.095, night) + key * 0.073;
    float flare = pow(spot, 1.8 + night * 0.52);
    float highlight = line * (band + flare * mix(0.37, 0.72, night))
            + seam * (0.11 + key * 0.065 + flare * 0.28);
    rgb = mix(rgb, pearl, clamp(highlight * weight, 0.0, 0.936));
    rgb = mix(rgb, sheen, weight * night * flare * 0.20 * exp(-abs(depth - 4.0) * 0.32));
    fragColor = mix(vec4(rgb, 1.0), shadow, smoothstep(-0.68, 0.68, dist)) * qt_Opacity;
}
