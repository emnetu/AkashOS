#version 300 es
precision mediump float;
in vec4 pigment;
in vec2 grain;
out vec4 color;

void main() {
    vec2 p = gl_PointCoord - 0.5;
    float coverage = 1.0 - smoothstep(0.14, 0.50, length(vec3(p, dot(p, grain))));
    float alpha = pigment.a * coverage;
    color = vec4(pigment.rgb * alpha, alpha);
}
