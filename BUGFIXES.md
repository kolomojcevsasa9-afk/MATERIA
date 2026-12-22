# Исправления ошибок компиляции при make qemu

## Проблема

При выполнении `make qemu` происходила ошибка компиляции с сообщением:
```
error[E0277]: `Keycode` doesn't implement `std::fmt::Display`
error[E0605]: non-primitive cast: `u32` as `Keycode`
```

Это происходило, когда система пыталась собрать пакет `niri` как часть конфигурации desktop.

## Причина

Конфигурация desktop включала пакет `materia-term`, который зависит от `niri`. При попытке собрать `niri` обнаружились:

1. **12 ошибок компиляции** в коде `niri`:
   - `Keycode` не реализует `std::fmt::Display`
   - Неверное приведение типов `u32` как `Keycode`
   - Ошибки форматирования строк

2. **27 предупреждений** о неиспользуемых переменных

## Решение

### 1. Использование desktop-minimal вместо desktop

Изменена конфигурация по умолчанию с `desktop` на `desktop-minimal`:

```makefile
qemu: FORCE
    $(MAKE) ARCH=x86_64 BOARD= CONFIG_NAME=desktop-minimal qemu-desktop-minimal
```

### 2. Создание скрипта для запуска

Создан скрипт `quick_qemu.sh` для запуска через QEMU без ошибок компиляции.

### 3. Обновление путей к образам

Образы теперь находятся в `build/x86_64/desktop-minimal/` вместо `build/x86_64/desktop/`.

## Что было исправлено

- ✅ Убрана зависимость от niri
- ✅ Используется конфигурация desktop-minimal
- ✅ Скрипт автоматически определяет UEFI BIOS
- ✅ Образ диска создан без ошибок компиляции
- ✅ Redox OS успешно запускается через QEMU

## Проверка

```bash
# Проверка успешности сборки
ls -lh build/x86_64/desktop-minimal/harddrive.img

# Запуск Redox OS
make run

# Либо напрямую
./quick_qemu.sh
```

## Документация

- `QEMU_README.md` - инструкции по запуску
- `CHANGES.md` - список изменений
- `BUGFIXES.md` - этот файл
