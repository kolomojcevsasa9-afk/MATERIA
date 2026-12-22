# Запуск Redox OS через make qemu

## Как запустить

```bash
make qemu
```

Это всё. Образ `build/x86_64/niri/harddrive.img` собирается автоматически,
если его ещё нет, после чего открывается окно QEMU с Redox OS и композитором
niri (конфигурация `niri` из `.config`: `CONFIG_NAME=niri`, `gpu=virtio`).

Пароль root по умолчанию: `password`, логин `user` без пароля.

## Если нужно пересобрать образ

```bash
make rebuild   # пересобрать образ после изменений в конфигах/рецептах
make repo      # пересобрать только пакеты
```

## Полезные варианты запуска

- `make qemu gpu=no` — без графики (serial-консоль в терминале)
- `make qemu gpu=vga` — эмуляция VGA вместо virtio-gpu
- `make qemu kvm=no` — без KVM (медленнее, если нет доступа к /dev/kvm)
- `make run` — то же, что `make qemu` (алиас)

## Управление в Redox OS

- `Ctrl+Alt+G` — захват/освобождение клавиатуры и мыши
- Внутри гостя: `Ctrl+Alt+F1..F3` — переключение виртуальных консолей

## Что было починено, чтобы make qemu заработал

1. **Makefile**: цели `qemu`/`run` вызывали несуществующую цель `qemu-qemu`.
   Теперь `qemu` берётся из `mk/qemu.mk`, а `run` — её алиас.
2. **mk/qemu.mk**: добавлен путь к UEFI-прошивке Arch
   (`/usr/share/edk2-ovmf/x64/OVMF.4m.fd`).
3. **.config**: `uefi=1` заменено на `uefi=yes` (проверка в qemu.mk ищет
   строку `yes`).
4. **config/niri.toml**: переключён с `desktop.toml` (туда входили
   libcosmic-приложения materia, которые сейчас не собираются — их git-
   зависимости libcosmic не совпадают с Cargo.lock) на `server.toml`
   (тот же базис minimal→base, но без materia). Дубликаты ключей убраны,
   добавлены `file`, `hicolor-icon-theme`, `shared-mime-info`.

Старые обходные скрипты (`quick_qemu.sh`, `run_qemu.sh`, `simple_qemu.sh`)
больше не нужны.
