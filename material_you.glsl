// 1. Классический Squircle (суперэллипс Material You / Android иконок)
float sdSquircle(vec2 p, vec2 r, float n) {
    p = abs(p) / r;
    float d = pow(pow(p.x, n) + pow(p.y, n), 1.0 / n) - 1.0;
    return d * min(r.x, r.y);
}

// 2. Фирменный волнистый круг / цветок Material You (Scalloped Circle / Cookie shape)
float sdMaterialFlower(vec2 p, float r, float petals, float depth) {
    float a = atan(p.y, p.x);
    float wave = cos(a * petals) * depth;
    return length(p) - (r + wave);
}

// 3. Асимметричная капля-виджет (Pin / Tear / Organic Blob)
float sdMaterialBlob(vec2 p, float r, float time) {
    float a = atan(p.y, p.x);
    float morph = 0.015 * sin(a * 3.0 + time * 2.0) + 0.01 * cos(a * 2.0 - time * 1.5);
    return length(p) - (r + morph);
}

// 4. Капсула-пилюля (Stadium / Pill button)
float sdPill(vec2 p, vec2 b) {
    float r = min(b.x, b.y);
    vec2 q = abs(p) - (b - r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = (fragCoord - 0.5 * iResolution.xy) / iResolution.y;
    vec2 mouse = (iMouse.z > 0.0) ? (iMouse.xy - 0.5 * iResolution.xy) / iResolution.y : vec2(0.0);
    
    // Палитра Material You (Tonal Palette: Sage Green / Lavender / Cream)
    vec3 surface     = vec3(0.95, 0.96, 0.92); // Светлый фон Surface
    vec3 container   = vec3(0.86, 0.90, 0.81); // Secondary Container
    vec3 primary     = vec3(0.22, 0.42, 0.18); // Primary Accent
    vec3 tertiary    = vec3(0.45, 0.34, 0.55); // Tertiary Accent
    vec3 onContainer = vec3(0.10, 0.16, 0.08); // Текст/иконки внутри

    vec3 col = surface;

    // 1. Большой фоновый контейнер-сквиркл слева
    float dCard = sdSquircle(uv - vec2(-0.32, 0.0), vec2(0.26, 0.34), 4.2);
    col = mix(col, container, 1.0 - smoothstep(0.0, 0.0025, dCard));

    // 2. Знаменитый 8-лепестковый "цветок" (Material 3 Expressive Badge)
    float dFlower = sdMaterialFlower(uv - vec2(-0.32, 0.08), 0.14, 8.0, 0.016);
    col = mix(col, primary, 1.0 - smoothstep(0.0, 0.0025, dFlower));

    // 3. Сквиркл-кнопка снизу в карточке
    float dPill = sdPill(uv - vec2(-0.32, -0.18), vec2(0.16, 0.045));
    col = mix(col, onContainer, 1.0 - smoothstep(0.0, 0.0025, dPill));

    // 4. Живой морфинг-виджет справа (реагирует на мышь и время)
    vec2 blobCenter = (iMouse.z > 0.0) ? mouse : vec2(0.28, 0.04);
    float dBlob = sdMaterialBlob(uv - blobCenter, 0.20, iTime);
    col = mix(col, vec3(0.88, 0.84, 0.95), 1.0 - smoothstep(0.0, 0.0025, dBlob));
    
    // Внутренний акцентный сквиркл внутри блоба
    float dInner = sdSquircle(uv - blobCenter, vec2(0.075, 0.075), 3.2);
    col = mix(col, tertiary, 1.0 - smoothstep(0.0, 0.0025, dInner));

    fragColor = vec4(col, 1.0);
}
