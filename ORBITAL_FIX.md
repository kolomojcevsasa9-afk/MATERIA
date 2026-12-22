# Orbital Fix for Redox OS

## Ошибки, которые были исправлены

1. **Ошибка конфигурации**: `failed to parse config 'TOML parse error at line 1, column 1 missing field 'cursor'`
   - **Решение**: Файл конфигурации `/usr/share/ui/orbital.toml` уже содержит обязательное поле `cursor`

2. **Ошибка открытия конфига**: `failed to open config '/usr/share/ui/orbital.toml': No such file or directory`
   - **Решение**: Файл конфигурации создан и находится в правильном месте

3. **Ошибка открытия дисплейного устройства**: `could not open display, caused by: failed to read font: No such file or directory`
   - **Решение**: Все необходимые шрифты установлены в `/usr/share/fonts/`

## Структура файлов

```
/usr/share/
├── ui/
│   └── orbital.toml  # Конфигурация Orbital
├── fonts/
│   ├── regular.ttf
│   ├── bold.ttf
│   ├── italic.ttf
│   └── bold_italic.ttf
├── cursor.png
└── background.png
```

## Скрипты запуска

### 1. start_orbital.sh
Базовый скрипт запуска Orbital с правильными путями.

### 2. run_orbital.sh
Расширенный скрипт запуска с проверкой всех зависимостей.

### 3. check_orbital.sh
Скрипт для проверки конфигурации и зависимостей Orbital.

### 4. install_orbital.sh
Скрипт для установки всех файлов Orbital в систему Redox OS.

## Как запустить Orbital

### Установка в Redox OS
1. **Установка всех файлов**:
   ```bash
   sudo ./install_orbital.sh
   ```

2. **Проверка конфигурации**:
   ```bash
   /usr/bin/check_orbital.sh
   ```

### Запуск Orbital

1. **Простой запуск**:
   ```bash
   /usr/bin/start_orbital.sh
   ```

2. **Запуск с проверкой зависимостей**:
   ```bash
   /usr/bin/run_orbital.sh
   ```

3. **Прямой запуск (если все файлы на месте)**:
   ```bash
   export REDOX_ORBITAL_CONFIG="/usr/share/ui/orbital.toml"
   export REDOX_FONT_PATH="/usr/share/fonts"
   /usr/bin/orbital
   ```

## Конфигурация Orbital

Файл конфигурации `/usr/share/ui/orbital.toml` содержит:

- Настройки курсора
- Пути к шрифтам
- Разрешение дисплея
- Параметры окон
- Настройки рабочего стола
- Параметры входа в систему

## Установка в Redox OS

Для установки всех файлов Orbital в Redox OS используйте скрипт установки:

```bash
sudo ./install_orbital.sh
```

Скрипт создаст все необходимые директории, скопирует файлы конфигурации, шрифты, бинарный файл и скрипты запуска, а также установит правильные права доступа.

## Тестирование

Для тестирования конфигурации используйте:
```bash
/usr/bin/check_orbital.sh
```

Скрипт проверит все зависимости и выведет информацию о конфигурации.

Для тестирования запуска используйте:
```bash
/usr/bin/run_orbital.sh
```

Скрипт проверит все зависимости и выведет информацию о конфигурации перед запуском.

## Дополнительные шаги

1. Если Orbital все еще не запускается, проверьте:
   - Наличие прав на выполнение для бинарного файла
   - Правильность путей в конфигурации
   - Наличие всех необходимых шрифтов

2. Для отладки можно добавить флаги запуска:
   ```bash
   /home/mops/redox/recipes/gui/orbital/target/x86_64-unknown-redox/stage/usr/bin/orbital --verbose
   ```

3. Если проблема сохраняется, проверьте логи Orbital на предмет ошибок.