#!/bin/bash

echo "=== Orbital Configuration Checker ==="
echo "Checking Redox OS Orbital setup..."

# Function to check if a file exists
check_file() {
    if [ ! -f "$1" ]; then
        echo "❌ Error: Required file '$1' not found!"
        return 1
    fi
    echo "✅ Found: $1"
    return 0
}

# Function to check if a directory exists
check_dir() {
    if [ ! -d "$1" ]; then
        echo "❌ Error: Required directory '$1' not found!"
        return 1
    fi
    echo "✅ Found: $1"
    return 0
}

echo ""
echo "=== Checking Required Files ==="

# Check required files
check_file "usr/share/ui/orbital.toml" || exit 1
check_file "usr/share/cursor.png" || exit 1
check_file "usr/share/background.png" || exit 1

# Check required fonts
check_file "usr/share/fonts/regular.ttf" || exit 1
check_file "usr/share/fonts/bold.ttf" || exit 1
check_file "usr/share/fonts/italic.ttf" || exit 1
check_file "usr/share/fonts/bold_italic.ttf" || exit 1

echo ""
echo "=== Checking Orbital Binary ==="
check_file "recipes/gui/orbital/target/x86_64-unknown-redox/stage/usr/bin/orbital" || exit 1
echo "✅ Binary found: recipes/gui/orbital/target/x86_64-unknown-redox/stage/usr/bin/orbital"

echo ""
echo "=== Configuration Summary ==="
echo "Config file: usr/share/ui/orbital.toml"
echo "Font path: usr/share/fonts"
echo "Resolution: $(grep -E 'width|height' usr/share/ui/orbital.toml | xargs)"
echo "Cursor image: usr/share/cursor.png"
echo "Background: usr/share/background.png"

echo ""
echo "=== Instructions to Run Orbital in Redox OS ==="
echo "1. Copy all files to your Redox OS system:"
echo "   - cp -r usr/share /"
echo "   - cp recipes/gui/orbital/target/x86_64-unknown-redox/stage/usr/bin/orbital /usr/bin/"
echo ""
echo "2. Set environment variables in Redox OS:"
echo "   - export REDOX_ORBITAL_CONFIG=\"/usr/share/ui/orbital.toml\""
echo "   - export REDOX_FONT_PATH=\"/usr/share/fonts\""
echo ""
echo "3. Run Orbital:"
echo "   - /usr/bin/orbital"
echo ""
echo "4. Or use the startup script:"
echo "   - /usr/bin/start_orbital.sh"
echo ""
echo "=== All checks passed! ==="