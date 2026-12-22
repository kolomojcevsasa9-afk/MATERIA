#!/bin/bash
# Скрипт для исправления ошибок Orbital в Redox OS

set -e

echo "=== Исправление ошибок Orbital ==="
echo ""

# Путь к файловой системе
FS_DIR="build/x86_64/desktop-minimal/filesystem"

# Проверяем, существует ли файловая система
if [ ! -d "$FS_DIR" ]; then
    echo "❌ Ошибка: Файловая система не найдена"
    echo "Сначала выполните: make ARCH=x86_64 BOARD= CONFIG_NAME=desktop-minimal build"
    exit 1
fi

echo "✓ Файловая система найдена: $FS_DIR"
echo ""

# Создаем директории
echo "Создаем директории..."
mkdir -p "$FS_DIR/usr/share/ui"
mkdir -p "$FS_DIR/usr/share/fonts/truetype"
mkdir -p "$FS_DIR/usr/share/fonts/TTF"
echo "✓ Директории созданы"
echo ""

# Создаем конфигурацию orbital.toml
echo "Создаем конфигурацию orbital.toml..."
cat > "$FS_DIR/usr/share/ui/orbital.toml" << 'EOF'
# Orbital Configuration

[general]
enabled = false

[display]
width = 1280
height = 800
fullscreen = false

[cursor]
size = 24
color = "#ffffff"
blink = true

[fonts]
main = "DejaVu Sans"
size = 12

[theme]
background = "#1a1a2e"
foreground = "#e0e0e0"
accent = "#4ecca3"

[panels]
left = true
right = false
bottom = true
top = false
EOF
echo "✓ Конфигурация создана"
echo ""

# Создаем symlinks для шрифтов
echo "Создаем symlinks для шрифтов..."
cd "$FS_DIR/usr/share/fonts"
ln -sf truetype/DejaVuSans.ttf TTF/DejaVuSans.ttf 2>/dev/null || true
ln -sf truetype/DejaVuSans.ttf DejaVuSans.ttf 2>/dev/null || true
echo "✓ Symlinks созданы"
echo ""

# Проверяем результат
echo "=== Проверка ==="
echo "Проверка файлов:"
ls -lh "$FS_DIR/usr/share/ui/orbital.toml"
echo ""
ls -lh "$FS_DIR/usr/share/fonts/"
echo ""
echo "=== Готово! ==="
echo ""
echo "Теперь можно запустить Redox OS:"
echo "  make run-simple"
echo ""
