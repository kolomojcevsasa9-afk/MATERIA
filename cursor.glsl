// Точный SDF для 7-вершинного многоугольника
float sdPolygon(vec2 p, vec2[7] v) {
    float d = dot(p - v[0], p - v[0]);
    float s = 1.0;
    for (int i = 0, j = 6; i < 7; j = i, i++) {
        vec2 e = v[j] - v[i];
        vec2 w = p - v[i];
        vec2 b = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
        d = min(d, dot(b, b));
        bvec3 cond = bvec3(p.y >= v[i].y, p.y < v[j].y, e.x * w.y > e.y * w.x);
        if (all(cond) || all(not(cond))) s *= -1.0;
    }
    return s * sqrt(d);
}

// Симметричный классический курсор с острием в (0, 0)
float sdCursorPro(vec2 p, vec2 mouse, float scale, float roundness) {
    vec2 uv = (p - mouse) / scale;
    
    // 7 вершин правильной стрелки
    vec2 v[7] = vec2[7](
        vec2( 0.00,  0.00),  // 0: Острие (hotspot)
        vec2( 0.00, -1.00),  // 1: Левый нижний угол крыла
        vec2( 0.25, -0.78),  // 2: Внутренний угол (левый стык хвостика)
        vec2( 0.44, -1.16),  // 3: Левый низ хвостика
        vec2( 0.58, -1.10),  // 4: Правый низ хвостика
        vec2( 0.39, -0.72),  // 5: Внутренний угол (правый стык хвостика)
        vec2( 0.71, -0.71)   // 6: Правый угол крыла (45 градусов от острия)
    );
    
    return (sdPolygon(uv, v) - roundness) * scale;
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.y;
    vec2 mouse = (iMouse.z > 0.0) ? (iMouse.xy / iResolution.y) : vec2(0.5 * (iResolution.x / iResolution.y), 0.5);
    
    float d = sdCursorPro(uv, mouse, 0.14, 0.02);
    
    // Визуализация SDF-поля
    vec3 col = (d > 0.0) ? vec3(0.9, 0.6, 0.3) : vec3(0.65, 0.85, 1.0);
    col *= 1.0 - exp(-6.0 * abs(d));
    col *= 0.8 + 0.2 * cos(180.0 * d);
    
    // Тень + Черная обводка + Белая заливка
    col = mix(col, vec3(0.0), 0.35 * (1.0 - smoothstep(0.0, 0.012, sdCursorPro(uv + vec2(-0.003, 0.005), mouse, 0.14, 0.02))));
    col = mix(col, vec3(0.05), 1.0 - smoothstep(0.0, 0.002, d - 0.0025));
    col = mix(col, vec3(1.0),  1.0 - smoothstep(0.0, 0.002, d));
    
    fragColor = vec4(col, 1.0);
}
