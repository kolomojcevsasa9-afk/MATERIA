# Clawd Pets для OpenCode TUI

Пиксельные маскоты из [abderrahimghazali/clawd-pet](https://github.com/abderrahimghazali/clawd-pet) в левом верхнем углу OpenCode (`top=0`, `left=1`). Плагин автономен: SVG и сеть во время работы не нужны.

- 12 эмоций, 8 кадров на эмоцию.
- Каждый спрайт: **12 колонок × 5 строк**.
- Два вертикальных пикселя упакованы в `▀`, `▄` или `█`; верхний и нижний цвета передаются через foreground/background.
- Автоматические состояния от событий OpenCode V2 и ручное управление через `/clawd`.

## Подключение

Это TUI-only плагин, поэтому он подключается в глобальном `~/.config/opencode/cli.json`, а не в серверном `opencode.jsonc`:

```json
{
  "plugins": [
    {
      "package": "/home/mops/redox/.opencode/plugins/clawd-pets",
      "options": {
        "frameMs": 180,
        "idleAfterMs": 20000,
        "successMs": 4500
      }
    }
  ]
}
```

Дополнительные опции: `"visible": false` скрывает маскота при первом запуске, `"animate": false` отключает смену кадров. Видимость и ручной режим сохраняются через хранилище TUI-плагина.

## `/clawd`

| Команда | Действие |
| --- | --- |
| `/clawd` или `/clawd next` | Переключить эмоцию и закрепить ручной режим |
| `/clawd happy` | Показать конкретную эмоцию |
| `/clawd auto` | Вернуть автоматические состояния |
| `/clawd hide` / `/clawd show` | Скрыть / показать маскота |
| `/clawd list` | Показать доступные эмоции |

Доступны `happy`, `bored`, `thinking`, `wizard`, `debugger`, `coding`, `typing`, `celebrating`, `cool`, `angry`, `crying`, `dizzy`. Также работают псевдонимы `idle`, `success`, `error` и имена вида `clawd-working-thinking`.

## Автоматические состояния

| Событие | Маскот |
| --- | --- |
| Ожидание ввода | `happy`, затем `bored` |
| Reasoning / начало выполнения | `thinking` |
| Поток текста | `typing` |
| `edit`, `write`, `patch` и похожие инструменты | `coding` |
| Другие вызовы инструментов | `wizard`, `debugger` |
| Успешный инструмент | Коротко `cool` |
| Успешное завершение сессии | `celebrating` |
| Ошибка инструмента / выполнения | `angry`, `crying` или `dizzy` |

События учитываются только для открытой сессии и её дочерних сессий. Ручной режим не переключается событиями до `/clawd auto`.

## Регенерация спрайтов

```bash
git clone --depth 1 https://github.com/abderrahimghazali/clawd-pet.git /tmp/opencode/clawd-pet-source
npm run convert -- /tmp/opencode/clawd-pet-source
```

Конвертер читает `<rect>` и небольшие polygon/path/circle-акценты, наследование цветов, transforms и CSS `@keyframes`. Он растрирует восемь фаз в матрицы 12×10 пикселей и сохраняет half-block кадры в `src/pets.ts`. Базовый силуэт дополнительно выравнивается по целым пикселям `clawd-static-base.svg`, чтобы тело и четыре ноги оставались сплошными при масштабировании.

```bash
npm run preview                 # все маскоты, первый кадр
npm run preview -- happy        # один маскот
npm run preview -- happy --all-frames
npm test
npm run typecheck
```

Исходная графика распространяется по MIT; см. `LICENSE` и `NOTICE.md`.
