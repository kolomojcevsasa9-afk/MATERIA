// Базовый SDF скругленного прямоугольника
float sdRoundBox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

// Отрезок для рисования иконок кнопок (крестик, минус, квадрат)
float sdSegment(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a, ba = b - a;
    float h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = (fragCoord - 0.5 * iResolution.xy) / iResolution.y;
    
    // Размеры окна (половина ширины и высоты) и радиус скругления углов
    vec2 winSize = vec2(0.45, 0.28);
    float radius = 0.018;
    float headerH = 0.055; // Высота верхней шапки (titlebar)
    
    // Спокойный темный фон рабочего стола
    vec3 col = vec3(0.10, 0.12, 0.15);
    
    // 1. Расстояние до основного корпуса окна
    float dWin = sdRoundBox(uv, winSize, radius);
    
    // 2. Мягкая тень под окном (как в Windows 11)
    float dShadow = sdRoundBox(uv + vec2(0.0, 0.012), winSize, radius);
    col = mix(col, vec3(0.0), 0.55 * (1.0 - smoothstep(0.0, 0.045, dShadow)));
    
    // 3. Заливка окна: темная рабочая область + чуть более светлая шапка сверху
    vec3 bodyCol = vec3(0.14, 0.15, 0.17);
    vec3 headCol = vec3(0.18, 0.19, 0.22);
    float isHeader = step(winSize.y - headerH, uv.y);
    vec3 winFill = mix(bodyCol, headCol, isHeader);
    
    // Тонкая разделительная линия под шапкой
    float sep = 1.0 - smoothstep(0.0, 0.002, abs(uv.y - (winSize.y - headerH)));
    winFill = mix(winFill, vec3(0.25, 0.27, 0.30), sep * step(abs(uv.x), winSize.x));
    
    // Накладываем окно на фон
    col = mix(col, winFill, 1.0 - smoothstep(0.0, 0.002, dWin));
    
    // 4. Тонкая внешняя рамка по контуру окна (1px border)
    float border = 1.0 - smoothstep(0.0, 0.002, abs(dWin) - 0.0008);
    col = mix(col, vec3(0.32, 0.34, 0.38), border);
    
    // 5. Классические кнопки управления в правом верхнем углу (—  □  ×)
    float btnY = winSize.y - headerH * 0.5;
    float s = 0.009; // Размер иконок
    
    // Кнопка закрытия [ × ] (с красной подсветкой при наведении)
    vec2 closePos = vec2(winSize.x - 0.035, btnY);
    float hoverClose = 1.0 - smoothstep(0.0, 0.002, sdRoundBox(uv - closePos, vec2(0.024, headerH * 0.42), 0.006));
    // Если мышь наведена на кнопку закрытия — подсвечиваем красным
    vec2 mouse = (iMouse.xy - 0.5 * iResolution.xy) / iResolution.y;
    float isHovered = step(sdRoundBox(mouse - closePos, vec2(0.024, headerH * 0.42), 0.006), 0.0);
    col = mix(col, vec3(0.85, 0.18, 0.22), hoverClose * isHovered);
    
    float dCross = min(
        sdSegment(uv - closePos, vec2(-s, -s), vec2(s, s)),
        sdSegment(uv - closePos, vec2(-s, s), vec2(s, -s))
    ) - 0.0015;
    col = mix(col, vec3(0.92), 1.0 - smoothstep(0.0, 0.0018, dCross));
    
    // Кнопка разворачивания [ □ ]
    vec2 maxPos = vec2(winSize.x - 0.088, btnY);
    float dMax = abs(sdRoundBox(uv - maxPos, vec2(s, s), 0.002)) - 0.0015;
    col = mix(col, vec3(0.80), 1.0 - smoothstep(0.0, 0.0018, dMax));
    
    // Кнопка сворачивания [ — ]
    vec2 minPos = vec2(winSize.x - 0.140, btnY);
    float dMin = sdSegment(uv - minPos, vec2(-s, 0.0), vec2(s, 0.0)) - 0.0015;
    col = mix(col, vec3(0.80), 1.0 - smoothstep(0.0, 0.0018, dMin));

    fragColor = vec4(col, 1.0);
}
