#!/bin/bash
set -e
cd /home/mops/redox
export LD_LIBRARY_PATH=""
export PATH="/home/mops/redox/prefix/x86_64-unknown-redox/sysroot/bin:/usr/local/bin:/usr/bin:/bin"
export COOKBOOK_HOST_SYSROOT="/home/mops/redox/prefix/x86_64-unknown-redox/sysroot"
export RUSTUP_TOOLCHAIN="/home/mops/redox/prefix/x86_64-unknown-redox/sysroot"
export TARGET=x86_64-unknown-redox
./target/release/repo cook --filesystem=config/desktop.toml materia-term
