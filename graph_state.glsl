#iKeyboard

// Храним до 16 узлов в текстуре состояния:
// Пиксель (i, 0): xy = текущая позиция, zw = скорость (vx, vy)
// Пиксель (i, 1): x = текущий радиус (для анимации появления/удаления), y = целевой радиус (0 = удален), z = индекс родителя
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    ivec2 id = ivec2(fragCoord);
    if (id.x >= 16 || id.y >= 2) discard;

    // Инициализация стартового графа на 0-м кадре
    if (iFrame == 0) {
        if (id.y == 0) {
            vec2 initPos[6] = vec2[6](
                vec2(0.0, 0.0), vec2(-0.22, 0.14), vec2(-0.25, -0.12),
                vec2(0.05, -0.22), vec2(0.24, -0.08), vec2(0.18, 0.18)
            );
            fragColor = (id.x < 6) ? vec4(initPos[id.x], 0.0, 0.0) : vec4(0.0);
        } else {
            // y = targetRadius (0.015 или 0.022 для центра), z = parentIndex
            float r = (id.x == 0) ? 0.022 : ((id.x < 6) ? 0.014 : 0.0);
            float parent = (id.x > 0 && id.x < 6) ? 0.0 : -1.0;
            fragColor = vec4(r, r, parent, 0.0);
        }
        return;
    }

    vec4 state0 = texelFetch(iChannel0, ivec2(id.x, 0), 0);
    vec4 state1 = texelFetch(iChannel0, ivec2(id.x, 1), 0);
    // Глобальный слот (15, 1): x = индекс перетаскиваемого узла (-1 если нет), y = была ли нажата мышь в прошлом кадре
    vec4 sys = texelFetch(iChannel0, ivec2(15, 1), 0);

    vec2 mouse = (iMouse.xy - 0.5 * iResolution.xy) / iResolution.y;
    bool mouseDown = iMouse.z > 0.0;
    bool justClicked = mouseDown && (sys.y < 0.5);
    bool shiftHeld = texelFetch(iKeyboard, ivec2(16, 0), 0).x > 0.5; // Key_Shift = 16

    // 1. Обработка клика (создание / удаление / захват узла)
    int dragged = int(sys.x);
    if (!mouseDown) dragged = -1;

    if (justClicked) {
        // Ищем, попали ли в существующий узел
        int hit = -1;
        for (int i = 0; i < 15; i++) {
            vec2 p = texelFetch(iChannel0, ivec2(i, 0), 0).xy;
            float r = texelFetch(iChannel0, ivec2(i, 1), 0).y;
            if (r > 0.001 && length(mouse - p) < r + 0.015) {
                hit = i;
                break;
            }
        }

        if (hit != -1) {
            if (shiftHeld && hit != 0) {
                // Удаление узла (ставим целевой радиус в 0 для плавной анимации)
                if (id.x == hit && id.y == 1) state1.y = 0.0;
            } else {
                // Захват узла для перетаскивания
                dragged = hit;
            }
        } else {
            // Клик в пустоту -> ищем свободный слот и ближайший узел для связи
            int freeSlot = -1;
            int nearest = 0;
            float minDist = 1e9;
            for (int i = 0; i < 15; i++) {
                vec2 p = texelFetch(iChannel0, ivec2(i, 0), 0).xy;
                float r = texelFetch(iChannel0, ivec2(i, 1), 0).y;
                if (r <= 0.001 && freeSlot == -1) freeSlot = i;
                if (r > 0.001) {
                    float d = length(mouse - p);
                    if (d < minDist) { minDist = d; nearest = i; }
                }
            }
            if (freeSlot != -1 && id.x == freeSlot) {
                if (id.y == 0) state0 = vec4(mouse, 0.0, 0.0);
                if (id.y == 1) state1 = vec4(0.001, 0.014, float(nearest), 0.0);
                dragged = freeSlot;
            }
        }
    }

    // Сохраняем системное состояние в слот (15, 1)
    if (id.x == 15 && id.y == 1) {
        fragColor = vec4(float(dragged), mouseDown ? 1.0 : 0.0, 0.0, 0.0);
        return;
    }

    // 2. Анимация радиуса (плавное появление и сжатие при удалении)
    if (id.y == 1) {
        state1.x = mix(state1.x, state1.y, 0.18);
        fragColor = state1;
        return;
    }

    // 3. Физика пружин и перетаскивания (для активных узлов)
    if (state1.y > 0.001) {
        if (dragged == id.x) {
            // Плавное следование за курсором
            vec2 diff = mouse - state0.xy;
            state0.zw = diff * 0.35;
            state0.xy += state0.zw;
        } else {
            // Отталкивание от других узлов + притяжение к родителю (force-directed граф)
            vec2 force = vec2(0.0);
            int parent = int(state1.z);
            if (parent >= 0) {
                vec2 pPos = texelFetch(iChannel0, ivec2(parent, 0), 0).xy;
                float pRad = texelFetch(iChannel0, ivec2(parent, 1), 0).y;
                if (pRad > 0.001) {
                    vec2 toP = pPos - state0.xy;
                    float dist = length(toP) + 1e-4;
                    force += (toP / dist) * (dist - 0.22) * 0.03; // Пружина связи
                }
            }
            for (int j = 0; j < 15; j++) {
                if (j == id.x) continue;
                vec2 oPos = texelFetch(iChannel0, ivec2(j, 0), 0).xy;
                float oRad = texelFetch(iChannel0, ivec2(j, 1), 0).y;
                if (oRad > 0.001) {
                    vec2 away = state0.xy - oPos;
                    float dist = length(away) + 1e-4;
                    if (dist < 0.28) force += (away / dist) * (0.28 - dist) * 0.015;
                }
            }
            state0.zw = (state0.zw + force) * 0.82; // Затухание (трение)
            state0.xy += state0.zw;
        }
    }

    fragColor = state0;
}
