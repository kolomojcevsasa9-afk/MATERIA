#!/bin/bash
# Скрипт для запуска Redox OS через QEMU

# Проверяем, есть ли образ диска
if [ ! -f "build/x86_64/minimal/harddrive.img" ]; then
    echo "Образ диска не найден. Сначала выполните: make ARCH=x86_64 BOARD= CONFIG_NAME=minimal all"
    exit 1
fi

# Запускаем QEMU с минимальной конфигурацией
make ARCH=x86_64 BOARD= CONFIG_NAME=minimal qemu
