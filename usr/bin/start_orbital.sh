#!/bin/bash

# Set correct paths for Orbital
export REDOX_ORBITAL_CONFIG="/usr/share/ui/orbital.toml"
export REDOX_FONT_PATH="/usr/share/fonts"

# Start Orbital
echo "Starting Orbital..."
/home/mops/redox/recipes/gui/orbital/target/x86_64-unknown-redox/stage/usr/bin/orbital

echo "Orbital exited with code: $?"