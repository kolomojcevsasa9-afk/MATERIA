#!/usr/bin/env bash
set -e

cargo build --target x86_64-unknown-uefi --release
mkdir -p esp/EFI/BOOT
cp target/x86_64-unknown-uefi/release/*.efi esp/EFI/BOOT/BOOTX64.EFI

# Audio backend for the PC speaker beep and the HD Audio stream. Override
# with QEMU_AUDIO_BACKEND=alsa|pipewire|... if "pa" is not available.
AUDIO_BACKEND="${QEMU_AUDIO_BACKEND:-pa}"

qemu-system-x86_64 -bios /usr/share/edk2/x64/OVMF.4m.fd \
  -drive format=raw,file=fat:rw:esp -net none \
  -audiodev "${AUDIO_BACKEND},id=snd0" \
  -machine q35,pcspk-audiodev=snd0 \
  -device intel-hda -device hda-output,audiodev=snd0 \
  -usb -device qemu-xhci -device usb-kbd -device usb-tablet



