#!/bin/bash

echo "=== Orbital Installation Script for Redox OS ==="
echo ""

# Check if we're running as root
if [ "$(id -u)" -ne 0 ]; then
    echo "⚠️  Warning: This script should be run as root to install system-wide."
    echo "   You can run it with: sudo $0"
    echo ""
fi

# Function to check if a command exists
command_exists() {
    command -v "$1" >/dev/null 2>&1
}

# Check required commands
echo "Checking required commands..."
for cmd in cp mkdir; do
    if command_exists "$cmd"; then
        echo "✅ Found: $cmd"
    else
        echo "❌ Error: Command '$cmd' not found!"
        exit 1
    fi
done

echo ""
echo "=== Creating directories ==="

# Create directories
echo "Creating /usr/share/ui..."
mkdir -p /usr/share/ui

echo "Creating /usr/share/fonts..."
mkdir -p /usr/share/fonts

echo "Creating /usr/bin..."
mkdir -p /usr/bin

echo ""
echo "=== Copying files ==="

# Copy configuration files
echo "Copying orbital.toml..."
cp usr/share/ui/orbital.toml /usr/share/ui/orbital.toml

echo "Copying cursor.png..."
cp usr/share/cursor.png /usr/share/cursor.png

echo "Copying background.png..."
cp usr/share/background.png /usr/share/background.png

# Copy fonts
echo "Copying fonts..."
cp usr/share/fonts/regular.ttf /usr/share/fonts/regular.ttf
cp usr/share/fonts/bold.ttf /usr/share/fonts/bold.ttf
cp usr/share/fonts/italic.ttf /usr/share/fonts/italic.ttf
cp usr/share/fonts/bold_italic.ttf /usr/share/fonts/bold_italic.ttf

# Copy Orbital binary
echo "Copying orbital binary..."
cp recipes/gui/orbital/target/x86_64-unknown-redox/stage/usr/bin/orbital /usr/bin/orbital

# Copy startup scripts
echo "Copying startup scripts..."
cp usr/bin/start_orbital.sh /usr/bin/start_orbital.sh
cp usr/bin/run_orbital.sh /usr/bin/run_orbital.sh
cp usr/bin/check_orbital.sh /usr/bin/check_orbital.sh

echo ""
echo "=== Setting permissions ==="

# Set permissions
chmod 644 /usr/share/ui/orbital.toml
chmod 644 /usr/share/cursor.png
chmod 644 /usr/share/background.png
chmod 644 /usr/share/fonts/*.ttf
chmod 755 /usr/bin/orbital
chmod 755 /usr/bin/start_orbital.sh
chmod 755 /usr/bin/run_orbital.sh
chmod 755 /usr/bin/check_orbital.sh

echo ""
echo "=== Installation complete! ==="
echo ""
echo "To run Orbital:"
echo "1. Set environment variables:"
echo "   export REDOX_ORBITAL_CONFIG=\"/usr/share/ui/orbital.toml\""
echo "   export REDOX_FONT_PATH=\"/usr/share/fonts\""
echo ""
echo "2. Run Orbital:"
echo "   /usr/bin/orbital"
echo ""
echo "Or use the startup script:"
echo "   /usr/bin/start_orbital.sh"
echo ""
echo "To check the configuration:"
echo "   /usr/bin/check_orbital.sh"