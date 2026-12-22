# Troubleshooting Redox OS - Ошибки и решения

## Ошибки при запуске Redox OS

### 1. Ошибки Orbital (Desktop Environment)

**Ошибка:**
```
[orbital@orbital::config:114 ERROR] failed to open config '/usr/share/ui/orbital.toml': No such file or directory
[orbital@orbital::config:99 ERROR] failed to parse config 'TOML parse error at line 1, column 1
  |
1 |
  | ^
missing field `cursor`'
[orbital@orbital:84 ERROR] error during daemon execution, exiting with status=1: could not open display, caused by: failed to read font: No such file or directory
```

**Причина:**
- Orbital (графическая оболочка) требует конфигурационный файл `orbital.toml`
- Отсутствует файл шрифта для отображения
- Конфигурация incomplete

**Решения:**

1. **Использовать minimal конфигурацию:**
   ```bash
   make run-simple
   ```
   Это запустит систему без графического окружения.

2. **Использовать текстовую консоль:**
   ```bash
   make qemu-minimal
   ```
   Запустит Redox OS в текстовом режиме.

### 2. Ошибки скан-кодов клавиатуры

**Ошибка:**
```
[@ps2d::state:175 WARN] unknown extended scancode 2A
[@ps2d::state:175 WARN] unknown extended scancode 37
```

**Причина:**
Это нормальное поведение для некоторых клавиш (например, Windows/Menu клавиши).

**Решение:**
- Игнорировать эти предупреждения
- Они не влияют на работу системы

### 3. Отсутствие шрифтов

**Ошибка:**
```
failed to read font: No such file or directory
```

**Причина:**
Шрифты не установлены или путь к ним incorrect.

**Решение:**
- Использовать minimal конфигурацию без графического окружения
- Или установить необходимые пакеты в Redox OS

## Как запустить Redox OS

### Вариант 1: Графический режим (с ошибками)
```bash
make run
```
Запускает desktop-minimal с Orbital (может иметь ошибки конфигурации)

### Вариант 2: Текстовый режим
```bash
make run-simple
```
Запускает в текстовом режиме без графического окружения

### Вариант 3: Минимальная конфигурация
```bash
make qemu-minimal
```
Запускает с минимальным набором пакетов

## Рекомендуемый запуск

**Для тестирования:** используйте `make run-simple` или `make qemu-minimal`

**Для полноценного опыта:** установите необходимые пакеты в Redox OS:
1. Войдите в систему
2. Установите графическое окружение (если доступно)
3. Настройте конфигурацию Orbital

## Дополнительные ресурсы

- `QEMU_README.md` - инструкции по запуску
- `BUGFIXES.md` - описание исправлений ошибок компиляции
- `CHANGES.md` - список изменений

## Проверка работоспособности

```bash
# Проверка образа диска
ls -lh build/x86_64/desktop-minimal/harddrive.img

# Запуск в текстовом режиме
make run-simple

# Проверка логов
tail -f build/logs/x86_64-unknown-redox/*.log
```
