#iChannel0 "file://./graph_state.glsl"

float sdSegment(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a, ba = b - a;
    float h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = (fragCoord - 0.5 * iResolution.xy) / iResolution.y;
    vec2 mouse = (iMouse.xy - 0.5 * iResolution.xy) / iResolution.y;

    vec3 bgCol     = vec3(0.118, 0.118, 0.118); // #1e1e1e
    vec3 lineCol   = vec3(0.240, 0.240, 0.240);
    vec3 nodeCol   = vec3(0.720, 0.720, 0.720);
    vec3 accentCol = vec3(0.498, 0.427, 0.949); // #7f6df2

    vec3 col = bgCol;

    vec2 pos[15];
    float rad[15];
    int parent[15];
    int hovered = -1;

    for (int i = 0; i < 15; i++) {
        pos[i] = texelFetch(iChannel0, ivec2(i, 0), 0).xy;
        vec4 s1 = texelFetch(iChannel0, ivec2(i, 1), 0);
        rad[i] = s1.x;
        parent[i] = int(s1.z);
        if (rad[i] > 0.002 && length(mouse - pos[i]) < rad[i] + 0.01) {
            hovered = i;
        }
    }

    // 1. Отрисовка связей
    for (int i = 1; i < 15; i++) {
        int p = parent[i];
        if (rad[i] > 0.002 && p >= 0 && rad[p] > 0.002) {
            float d = sdSegment(uv, pos[i], pos[p]) - 0.0012;
            bool isActive = (hovered == i || hovered == p);
            vec3 c = (hovered != -1) ? (isActive ? accentCol : lineCol * 0.65) : lineCol;
            float alpha = clamp(rad[i] / 0.014, 0.0, 1.0);
            col = mix(col, c, alpha * (1.0 - smoothstep(0.0, 0.002, d)));
        }
    }

    // 2. Отрисовка узлов
    for (int i = 0; i < 15; i++) {
        if (rad[i] <= 0.001) continue;
        float d = length(uv - pos[i]) - rad[i];
        bool isNeighbor = (hovered == i) || (hovered != -1 && (parent[i] == hovered || parent[hovered] == i));
        vec3 c = (hovered == i || (hovered == -1 && i == 0)) ? accentCol : (isNeighbor ? nodeCol : (hovered != -1 ? nodeCol * 0.45 : nodeCol));
        col = mix(col, c, 1.0 - smoothstep(0.0, 0.002, d));
    }

    fragColor = vec4(col, 1.0);
}
