#version 300 es
precision highp float;
precision highp int;

uniform vec4 screen;  // CSS width, height, backing scale, seconds
uniform vec3 home;    // centre and radius
uniform vec2 pointer;
uniform vec4 motion;  // release, gather, opacity, alarm
uniform vec4 card;    // centre and half extents
uniform float radius;
uniform vec3 ink;
uniform vec3 glint;
uniform vec2 light;
uniform vec4 stones[8];
uniform int count;
out vec4 pigment;
out vec2 grain;

const float PI = 3.14159265;

// Stable point identities, even if the frame rate changes.
float seed(uint x) {
    x ^= x >> 16;
    x *= 0x7feb352du;
    x ^= x >> 15;
    x *= 0x846ca68bu;
    x ^= x >> 16;
    return float(x) * (1.0 / 4294967296.0);
}

vec2 rotate(vec2 p, float angle) {
    float c = cos(angle), s = sin(angle);
    return mat2(c, s, -s, c) * p;
}

// Let a few fibres travel together. The long folds move more slowly than the flecks.
vec2 current(float along, float across, float t, vec2 loose) {
    float s = (along - 0.5) * 1.34 + 0.083 * sin(t * 0.41 + across * 6.28);
    float v = across * 2.0 * PI;
    v += 0.53 * sin(2.0 * v) + t * 0.39 + s * 2.7;
    s += 0.116 * loose.x;
    float ridge = 0.14 * sin(5.1 * s + t * 0.43) - 0.18 * s;
    float bend = 0.167 + 0.126 * sin(s * 6.4 - t * 0.20);
    float lift = bend * sin(v) + 0.078 * cos(2.0 * v + 4.6 * s - t * 0.26);
    return vec2(s + 0.062 * cos(v), ridge + lift + 0.008 * loose.y);
}

// Fold the corners of a cloud back inside the actual round rectangle.
vec2 sheet(vec2 samplePoint, float softness) {
    vec2 p = samplePoint * card.zw;
    float r = min(radius, min(card.z, card.w));
    vec2 corner = max(abs(p) - card.zw + r, 0.0);
    float distance = length(corner);
    if (distance > r) {
        p -= sign(p) * corner * (1.0 - r * (0.76 + 0.24 * softness) / distance);
    }
    return card.xy + p;
}

void main() {
    uint id = uint(gl_VertexID) * 5u + 1u;
    float a = seed(id), b = seed(id + 1u), c = seed(id + 2u);
    float d = seed(id + 3u), e = seed(id + 4u);
    float t = screen.w;
    float spread = motion.x, gather = motion.y;
    float scale = smoothstep(12.0, 110.0, home.z);

    float angle = a * 2.0 * PI + 0.104 * t + 0.16 * sin(0.32 * t + b * 6.0);
    float width = sin((b - 0.5) * PI);
    float curl = angle + 0.15 * t + 0.37 * sin(angle - 0.23 * t);
    float height = 0.34 * sin(2.0 * angle + 0.24 * t) + 0.31 * width * sin(curl);
    float orbit = 0.82 + 0.25 * width * cos(curl) + 0.027 * sin(2.0 * angle + t * 0.24);
    float fringe = pow(d, 7.0);
    orbit += (c - 0.5) * (0.045 + 0.75 * fringe);
    vec2 fold = orbit * vec2(0.62 * cos(angle), sin(angle)) + vec2(0.16 * height, 0.15 * height);
    fold = rotate(fold, 0.09 + 0.08 * sin(t * 0.27));
    vec2 pos = home.xy + home.z * fold;
    vec2 away = pos - pointer;
    float near = 1.0 - smoothstep(0.0, 112.0, length(away));
    pos += near * near * rotate(away, 0.44) * 0.46;

    float flight = smoothstep(0.0, 1.0, spread * (1.02 + 0.55 * b));
    grain = vec2(0.0);
    if (spread > 0.0) {
        uint tuft = uint(gl_VertexID) / 37u + 3921u;
        vec2 loose = (vec2(c, e) - 0.5) * (0.8 + fringe * 4.0);
        float s = seed(tuft), v = seed(tuft + 1931u);
        vec2 field = current(s, v, t, loose);
        vec2 tangent = (current(s + 0.005, v, t, loose) - field) * screen.xy;
        grain = normalize(vec2(-tangent.y, tangent.x));
        vec2 far = (field + 0.5) * screen.xy;
        for (int i = 0; i < count; ++i) {
            vec2 delta = far - stones[i].xy;
            vec2 side = abs(delta) - stones[i].zw;
            vec2 axis = side.x > side.y ? vec2(1., 0.) : vec2(0., 1.);
            far += axis * sign(delta) * max(0., 6. + 18. * d - max(side.x, side.y));
        }
        pos += flight * rotate(far - pos, (1.0 - flight) * (b - 0.32) * 1.25);
    }

    vec2 tile = vec2(a, b) * 2.0 - 1.0;
    float rim = max(abs(tile.x), abs(tile.y));
    float arriving = smoothstep(d * 0.23, 0.46 + rim * 0.24 + d * 0.11, gather);
    if (gather > 0.0) {
        vec2 target = sheet(tile, e);
        pos += arriving * rotate(target - pos, (1.0 - arriving) * (c - 0.5) * 0.86);
    }
    grain *= 2.7 * flight * (1.0 - arriving);

    float amount = mix(0.038 + scale * 0.96, 1.0, smoothstep(0.0, 0.4, spread));
    float alpha = smoothstep(e - 0.025, e + 0.025, amount);
    float weight = 0.62 + 0.34 * height + 0.22 * c - 0.31 * fringe;
    alpha *= mix(weight, 0.30 + 0.20 * d, flight);
    alpha *= 1.0 + arriving * (0.72 - smoothstep(0.78, 1.0, rim));
    alpha *= 1.0 - smoothstep(0.78 + 0.13 * c, 1.0, gather);
    alpha *= motion.z;
    float lit = smoothstep(-0.14, 0.44, dot(fold, normalize(light)));
    float fleck = lit * smoothstep(0.29, 0.96, b + 0.31 * height);
    vec3 color = mix(ink, glint, fleck);
    color = mix(color, vec3(0.78, 0.30, 0.16), motion.w);
    pigment = vec4(color, alpha);
    gl_PointSize = max(1.2, screen.z * (1.20 + 1.3 * c * c + 1.1 * fringe) * mix(0.67, 1.0, max(flight, scale)));
    gl_PointSize *= 1.0 + flight * (2.5 - 2.06 * arriving);
    gl_Position = vec4((pos / screen.xy - 0.5) * vec2(2.0, -2.0), 0.0, 1.0);
}
