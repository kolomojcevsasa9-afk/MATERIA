#!/bin/bash
# Быстрый запуск Redox OS через QEMU

# Проверяем, есть ли образ диска
if [ ! -f "build/x86_64/desktop-minimal/harddrive.img" ]; then
    echo "Образ диска не найден. Сначала выполните: make ARCH=x86_64 BOARD= CONFIG_NAME=desktop-minimal build"
    exit 1
fi

# Ищем UEFI BIOS
UEFI_BIOS=""
if [ -f "/usr/share/ovmf/OVMF.fd" ]; then
    UEFI_BIOS="/usr/share/ovmf/OVMF.fd"
elif [ -f "/usr/share/edk2/x64/OVMF_CODE.4m.fd" ]; then
    UEFI_BIOS="/usr/share/edk2/x64/OVMF_CODE.4m.fd"
elif [ -f "/usr/share/OVMF/OVMF_CODE.fd" ]; then
    UEFI_BIOS="/usr/share/OVMF/OVMF_CODE.fd"
elif [ -f "/usr/share/qemu/edk2-x86_64-code.fd" ]; then
    UEFI_BIOS="/usr/share/qemu/edk2-x86_64-code.fd"
else
    echo "Предупреждение: UEFI BIOS не найден. Попытка запуска без UEFI..."
    UEFI_BIOS=""
fi

# Запускаем QEMU напрямую с правильными параметрами
echo "Запуск Redox OS через QEMU..."
CMD="qemu-system-x86_64 \
    -m 2048 \
    -smp 4 \
    -drive file=build/x86_64/desktop-minimal/harddrive.img,format=raw \
    -drive file=build/x86_64/desktop-minimal/extra.img,format=raw \
    -name \"Redox OS x86_64\" \
    -machine q35 \
    -cpu core2duo"

if [ -n "$UEFI_BIOS" ]; then
    # Для QEMU 11+ используем -drive для UEFI
    CMD="$CMD -drive if=pflash,format=raw,file=$UEFI_BIOS,readonly=on"
    echo "Используется UEFI BIOS: $UEFI_BIOS"
fi

CMD="$CMD \
    -serial mon:stdio"

eval $CMD
