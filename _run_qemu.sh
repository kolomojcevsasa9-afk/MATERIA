echo "helper script, don't call this directly!"

set -e

# QEMU mounts this dir as local FAT partition inside the VMs UEFI environment
QEMU_TO_IMG_DIR=$1

EDK2_REPOSITORY_PATH="../edk2"
OVMF_BUILD_ARTIFACT_PATH="${EDK2_REPOSITORY_PATH}/Build/OvmfX64/DEBUG_GCC5/FV"
OVMF_FW_PATH="${OVMF_BUILD_ARTIFACT_PATH}/OVMF_CODE.fd"
OVMF_VARS_PATH="${OVMF_BUILD_ARTIFACT_PATH}/OVMF_VARS.fd"

# main allows us to move all function definitions to the end of the file
main() {

  # Audio backend for the PC speaker beep. Override with
  # QEMU_AUDIO_BACKEND=alsa|pipewire|... if "pa" is not available.
  AUDIO_BACKEND="${QEMU_AUDIO_BACKEND:-pa}"

  QEMU_ARGS=(
        # Disable default devices
        # QEMU by default enables a ton of devices which slow down boot.
        "-nodefaults"

        # Audio backend used by the PC speaker device.
        "-audiodev"
        "${AUDIO_BACKEND},id=snd0"

        # Use a standard VGA for graphics
        "-vga"
        "std"

        # Use a modern machine, with acceleration if possible.
        # pcspk-audiodev wires the emulated PC speaker to the audio backend
        # above; without it the OS beeps are silent under QEMU.
        "-machine"
        "q35,accel=kvm:tcg,pcspk-audiodev=snd0"

        # Allocate some memory
        "-m"
        "128M"

        # Set up OVMF
        "-drive"
        "if=pflash,format=raw,readonly,file=${OVMF_FW_PATH}"
        "-drive"
        "if=pflash,format=raw,file=${OVMF_VARS_PATH}"

        # Mount a local directory as a FAT partition
        "-drive"
        "format=raw,file=fat:rw:${QEMU_TO_IMG_DIR}"

        # Enable serial
        #
        # Connect the serial port to the host. OVMF is kind enough to connect
        # the UEFI stdout and stdin to that port too.
        "-serial"
        "stdio"

        # Setup monitor
        "-monitor"
        "vc:1024x768"

        # Input devices: USB keyboard + USB tablet (absolute pointing device).
        # OVMF exposes the tablet through EFI_SIMPLE_POINTER, which is what the
        # app polls for mouse / touchpad cursor movement. Without this, QEMU
        # (-nodefaults) provides no input devices at all.
        "-usb"
        "-device"
        "qemu-xhci"
        "-device"
        "usb-kbd"
        "-device"
        "usb-tablet"

        # HD Audio controller + output codec: the OS synthesizes PCM and
        # streams it over DMA through this device.
        "-device"
        "intel-hda"
        "-device"
        "hda-output,audiodev=snd0"
  )

  echo "Executing: qemu-system-x86_64 " "${QEMU_ARGS[@]}"
  qemu-system-x86_64 "${QEMU_ARGS[@]}"


}

################## all function definitions ##################



# call main
main
