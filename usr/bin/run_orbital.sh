#!/bin/bash

# Function to check if a file exists
check_file() {
    if [ ! -f "$1" ]; then
        echo "Error: Required file '$1' not found!"
        return 1
    fi
    return 0
}

# Function to check if a directory exists
check_dir() {
    if [ ! -d "$1" ]; then
        echo "Error: Required directory '$1' not found!"
        return 1
    fi
    return 0
}

echo "=== Orbital Startup Script ==="
echo "Checking dependencies..."

# Check required files
check_file "usr/share/ui/orbital.toml" || exit 1
check_file "usr/share/cursor.png" || exit 1
check_file "usr/share/background.png" || exit 1

# Check required fonts
check_file "usr/share/fonts/regular.ttf" || exit 1
check_file "usr/share/fonts/bold.ttf" || exit 1
check_file "usr/share/fonts/italic.ttf" || exit 1
check_file "usr/share/fonts/bold_italic.ttf" || exit 1

# Check Orbital binary
check_file "recipes/gui/orbital/target/x86_64-unknown-redox/stage/usr/bin/orbital" || exit 1

echo "All dependencies found!"

# Set environment variables
export REDOX_ORBITAL_CONFIG="usr/share/ui/orbital.toml"
export REDOX_FONT_PATH="usr/share/fonts"

# Display configuration
echo "=== Orbital Configuration ==="
echo "Config file: $REDOX_ORBITAL_CONFIG"
echo "Font path: $REDOX_FONT_PATH"
echo "Resolution: $(grep -E 'width|height' $REDOX_ORBITAL_CONFIG | xargs)"
echo "==============================="

# Start Orbital
echo "Starting Orbital..."
recipes/gui/orbital/target/x86_64-unknown-redox/stage/usr/bin/orbital

echo "Orbital exited with code: $?"