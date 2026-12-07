#!/usr/bin/env bash
#
# Boot the built Rweezy OS images in QEMU and verify the expected boot markers.
#
# Environment overrides:
#   KERNEL   kernel image            (default: build/vmlinuz)
#   INITRD   initramfs archive       (default: build/initramfs.cpio.gz)
#   DISK     ext4 root disk image    (default: disk/rweezy.img; empty disables)
#   TIMEOUT  seconds before QEMU is stopped (default: 90)
#   APPEND   kernel command line     (default: root=/dev/vda rw console=ttyS0)
#   MODE     boot mode: shell (default) or desktop
#   DESKTOP  set to 1 as shorthand for MODE=desktop
#   MEMORY   guest RAM               (default: 512M)
#   KVM      set to 1 to pass -enable-kvm (default: 0)
#   QEMU     QEMU binary             (default: qemu-system-x86_64)
#
# MODE=desktop (or DESKTOP=1) appends rweezy.desktop=1 to APPEND (unless it is
# already present) and requires the framebuffer-console desktop session markers
# instead of a shell prompt. The default MODE=shell is unchanged.
#
# Exits 0 when all markers are found, 1 when the boot check fails, and 2 for
# usage or missing-tool errors.

set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
root_dir="$(cd -- "$script_dir/.." && pwd)"

KERNEL="${KERNEL:-$root_dir/build/vmlinuz}"
INITRD="${INITRD:-$root_dir/build/initramfs.cpio.gz}"
DISK="${DISK:-$root_dir/disk/rweezy.img}"
TIMEOUT="${TIMEOUT:-90}"
APPEND="${APPEND:-root=/dev/vda rw console=ttyS0}"
MODE="${MODE:-shell}"
DESKTOP="${DESKTOP:-0}"
MEMORY="${MEMORY:-512M}"
KVM="${KVM:-0}"
QEMU="${QEMU:-qemu-system-x86_64}"

usage() {
    sed -n '3,22p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    usage
    exit 0
fi

if (($# > 0)); then
    echo "error: unknown argument: $1" >&2
    usage >&2
    exit 2
fi

if [[ "$DESKTOP" == "1" ]]; then
    MODE=desktop
fi

case "$MODE" in
    shell|desktop) ;;
    *)
        echo "error: invalid MODE: $MODE (expected 'shell' or 'desktop')" >&2
        usage >&2
        exit 2
        ;;
esac

if [[ "$MODE" == "desktop" && " $APPEND " != *" rweezy.desktop=1 "* ]]; then
    APPEND="${APPEND:+$APPEND }rweezy.desktop=1"
fi

for required_file in "$KERNEL" "$INITRD"; do
    if [[ ! -f "$required_file" ]]; then
        echo "error: missing file: $required_file" >&2
        echo "Build the OS first (./build.sh) or override KERNEL/INITRD." >&2
        exit 1
    fi
done

if [[ -n "$DISK" && ! -f "$DISK" ]]; then
    echo "error: missing disk image: $DISK" >&2
    echo "Build the OS first (./build.sh), set DISK=/path/to/image, or DISK= to skip." >&2
    exit 1
fi

if ! command -v "$QEMU" >/dev/null 2>&1; then
    echo "error: QEMU binary not found: $QEMU" >&2
    echo "Install qemu-system-x86_64 or set QEMU=/path/to/qemu-system-x86_64." >&2
    exit 2
fi

if ! command -v timeout >/dev/null 2>&1; then
    echo "error: 'timeout' is required (coreutils)" >&2
    exit 2
fi

log_file="$(mktemp "${TMPDIR:-/tmp}/rweezy-boot.XXXXXX.log")"
trap 'rm -f -- "$log_file"' EXIT

qemu_args=(
    -kernel "$KERNEL"
    -initrd "$INITRD"
    -m "$MEMORY"
    -append "$APPEND"
    -display none
    -monitor none
    -serial "file:$log_file"
    -no-reboot
)

if [[ -n "$DISK" ]]; then
    qemu_args+=(-drive "file=$DISK,format=raw,if=virtio")
fi

if [[ "$KVM" == "1" ]]; then
    qemu_args+=(-enable-kvm)
fi

echo "Booting Rweezy under QEMU (mode ${MODE}, timeout ${TIMEOUT}s)..."
set +e
timeout --foreground --kill-after=5s "${TIMEOUT}s" \
    "$QEMU" "${qemu_args[@]}" </dev/null >/dev/null 2>&1
qemu_status=$?
set -e

# 0: guest exited/powered off, 124: timeout, 137: timeout's kill-after fired.
case "$qemu_status" in
    0|124|137) ;;
    *)
        echo "error: QEMU exited with status $qemu_status" >&2
        if [[ -s "$log_file" ]]; then
            echo "--- serial log (last 120 lines) ---" >&2
            tail -n 120 "$log_file" >&2
        fi
        exit 1
        ;;
esac

missing=()
while IFS= read -r marker; do
    if ! grep -Fq -- "$marker" "$log_file"; then
        missing+=("$marker")
    fi
done <<'EOF'
Welcome to Rweezy
Rweezy userspace started.
Rweezy ABI:
EOF

if [[ "$MODE" == "desktop" ]]; then
    # rweezy-init logs the first marker and the /usr/bin/rweezy-desktop menu
    # script prints the second. Requiring both proves the session actually
    # started; a silent fallback to the shell is treated as a failure.
    for marker in "Starting Rweezy desktop" "Rweezy Desktop Menu"; do
        if ! grep -Fq -- "$marker" "$log_file"; then
            missing+=("$marker")
        fi
    done
else
    # BusyBox ash prints a prompt ending in '#' (root) or '$' (non-root).
    # Kernel log lines can be interleaved after the prompt text on the same line.
    if ! grep -Eq '^[^[]*[#$]([[:space:]]|$)' "$log_file"; then
        missing+=("interactive shell prompt (# or \$)")
    fi
fi

if ((${#missing[@]} > 0)); then
    echo "FAIL: boot markers missing after ${TIMEOUT}s:" >&2
    for marker in "${missing[@]}"; do
        echo "  - $marker" >&2
    done
    echo "--- serial log (last 120 lines) ---" >&2
    tail -n 120 "$log_file" >&2
    exit 1
fi

if [[ "$MODE" == "desktop" ]]; then
    echo "PASS: Rweezy booted, started userspace, exposed /proc/rweezy, and launched the desktop session."
else
    echo "PASS: Rweezy booted, started userspace, exposed /proc/rweezy, and reached a shell."
fi
