#!/usr/bin/env bash
#
# Rweezy OS — one-command build and QEMU launcher.
#
# Default behaviour:
#   - builds the OS only if the kernel/initramfs/disk images are missing
#   - opens the graphical desktop when a display server is available
#   - otherwise boots the serial shell in the current terminal
#
# Examples:
#   ./run.sh                  # auto: desktop window if possible, else serial
#   ./run.sh --build          # force a full rebuild, then run
#   ./run.sh --serial         # terminal shell (-nographic)
#   ./run.sh --desktop        # graphical framebuffer desktop window
#   ./run.sh --verify         # headless boot smoke test
#   ./run.sh --ephemeral      # boot a throwaway copy of the disk image
#   ./run.sh --kvm --memory 1G
#   ./run.sh --dry-run        # print what would happen
#
set -Eeuo pipefail

readonly SCRIPT_NAME="$(basename -- "${BASH_SOURCE[0]}")"
readonly ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
readonly VERSION="1.0.0"

KERNEL="${KERNEL:-$ROOT_DIR/build/vmlinuz}"
INITRD="${INITRD:-$ROOT_DIR/build/initramfs.cpio.gz}"
DISK="${DISK:-$ROOT_DIR/disk/rweezy.img}"
QEMU="${QEMU:-qemu-system-x86_64}"
MEMORY="${MEMORY:-512M}"
CPUS="${CPUS:-1}"
DISPLAY_BACKEND="${DISPLAY_BACKEND:-gtk}"
EXTRA_APPEND="${EXTRA_APPEND:-}"
RUN_DISK="$DISK"

MODE="auto"          # auto | serial | desktop
BUILD_MODE="auto"    # auto | always | never
KVM_MODE="auto"      # auto | on | off
RUN_TIMEOUT="0"      # 0 = no timeout
VERIFY="0"
DRY_RUN="0"
VERBOSE="0"
EPHEMERAL="0"        # 1 = boot a temporary copy of DISK

CLEANUP_DIR=""
cleanup() {
    if [[ -n "$CLEANUP_DIR" && -d "$CLEANUP_DIR" ]]; then
        rm -rf -- "$CLEANUP_DIR"
    fi
}
trap cleanup EXIT INT TERM

# ---------------------------------------------------------------------------
# Logging
# ---------------------------------------------------------------------------
if [[ -t 1 ]]; then
    C_RESET=$'\033[0m'
    C_BOLD=$'\033[1m'
    C_BLUE=$'\033[34m'
    C_GREEN=$'\033[32m'
    C_YELLOW=$'\033[33m'
    C_RED=$'\033[31m'
else
    C_RESET=""
    C_BOLD=""
    C_BLUE=""
    C_GREEN=""
    C_YELLOW=""
    C_RED=""
fi

info()  { printf '%s[run]%s %s\n' "$C_BLUE" "$C_RESET" "$*"; }
ok()    { printf '%s[ OK ]%s %s\n' "$C_GREEN" "$C_RESET" "$*"; }
warn()  { printf '%s[WARN]%s %s\n' "$C_YELLOW" "$C_RESET" "$*" >&2; }
error() { printf '%s[FAIL]%s %s\n' "$C_RED" "$C_RESET" "$*" >&2; }
die()   { error "$*"; exit 2; }

usage() {
    cat <<EOF
Rweezy OS launcher

Usage:
  ./$SCRIPT_NAME [options]

Run modes:
  --auto              Choose desktop when a display is available, otherwise serial (default)
  -s, --serial        Boot a terminal shell with -nographic and console=ttyS0
  -d, --desktop       Boot the graphical framebuffer desktop window

Build:
  -b, --build         Force a build before running
      --no-build      Never build; fail if images are missing (default: auto)

Verification:
      --verify        Run the headless boot smoke test instead of an interactive VM
      --timeout N     Stop QEMU after N seconds (0 = no timeout; verify default: 90)

Virtual machine:
      --memory SIZE   Guest RAM (default: 512M)
      --cpus N        Guest CPUs (default: 1)
      --kvm           Force KVM acceleration
      --no-kvm        Disable KVM
      --display NAME  QEMU display backend for --desktop (default: gtk)
      --append ARGS   Extra kernel command-line arguments
      --ephemeral     Boot a temporary copy of the disk image (image stays untouched)

Other:
      --dry-run       Print commands without executing them
  -v, --verbose       Enable shell tracing
  -h, --help          Show this help
      --version       Show the launcher version

Environment overrides:
  KERNEL, INITRD, DISK, QEMU, MEMORY, CPUS, DISPLAY_BACKEND, EXTRA_APPEND

Examples:
  ./run.sh                     # build if needed, then boot the best default mode
  ./run.sh --build --desktop   # rebuild and open the desktop
  ./run.sh --serial            # build if needed, then open a terminal shell
  ./run.sh --verify            # headless boot check (shell + desktop)
  ./run.sh --ephemeral         # boot without modifying disk/rweezy.img
  ./run.sh --dry-run --serial  # show the QEMU command without running it
EOF
}

# ---------------------------------------------------------------------------
# Argument parsing
# ---------------------------------------------------------------------------
need_arg() {
    [[ $# -ge 2 && -n "${2:-}" ]] || die "option $1 requires an argument"
}

while (($# > 0)); do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --version)
            printf 'Rweezy OS launcher %s\n' "$VERSION"
            exit 0
            ;;
        -b|--build|--rebuild)
            BUILD_MODE="always"
            ;;
        --no-build)
            BUILD_MODE="never"
            ;;
        --auto)
            MODE="auto"
            ;;
        -s|--serial|--shell)
            MODE="serial"
            ;;
        -d|--desktop|--graphical)
            MODE="desktop"
            ;;
        --verify|--smoke)
            VERIFY="1"
            ;;
        --timeout)
            need_arg "$@"
            RUN_TIMEOUT="$2"
            shift
            ;;
        --memory)
            need_arg "$@"
            MEMORY="$2"
            shift
            ;;
        --cpus)
            need_arg "$@"
            CPUS="$2"
            shift
            ;;
        --kvm)
            KVM_MODE="on"
            ;;
        --no-kvm)
            KVM_MODE="off"
            ;;
        --display)
            need_arg "$@"
            DISPLAY_BACKEND="$2"
            shift
            ;;
        --append)
            need_arg "$@"
            EXTRA_APPEND="${EXTRA_APPEND:+$EXTRA_APPEND }$2"
            shift
            ;;
        --ephemeral|--snapshot)
            EPHEMERAL="1"
            ;;
        --dry-run)
            DRY_RUN="1"
            ;;
        -v|--verbose)
            VERBOSE="1"
            ;;
        --)
            shift
            (($# == 0)) || die "unexpected argument: $1"
            break
            ;;
        -*)
            die "unknown option: $1 (try --help)"
            ;;
        *)
            die "unexpected argument: $1 (try --help)"
            ;;
    esac
    shift
done

if [[ "$VERBOSE" == "1" ]]; then
    set -x
fi

[[ "$RUN_TIMEOUT" =~ ^[0-9]+$ ]] || die "--timeout must be a non-negative integer"
[[ "$CPUS" =~ ^[1-9][0-9]*$ ]] || die "--cpus must be a positive integer"
[[ -n "$MEMORY" ]] || die "--memory must not be empty"

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------
have_display() {
    [[ -n "${DISPLAY:-}" || -n "${WAYLAND_DISPLAY:-}" ]]
}

resolve_mode() {
    if [[ "$MODE" == "auto" && "$VERIFY" != "1" ]]; then
        if have_display; then
            MODE="desktop"
        else
            MODE="serial"
        fi
    fi

    if [[ "$MODE" == "desktop" ]] && ! have_display && [[ "$VERIFY" != "1" && "$DRY_RUN" != "1" ]]; then
        die "no DISPLAY/WAYLAND_DISPLAY available for --desktop; use --serial or start a display server"
    fi
}

kvm_enabled() {
    case "$KVM_MODE" in
        on)
            [[ -e /dev/kvm ]] || die "--kvm requested but /dev/kvm is not available"
            echo 1
            ;;
        off)
            echo 0
            ;;
        auto)
            if [[ -e /dev/kvm && -r /dev/kvm && -w /dev/kvm ]]; then
                echo 1
            else
                echo 0
            fi
            ;;
    esac
}

print_command() {
    printf '  '
    printf '%q ' "$@"
    printf '\n'
}

validate_artifacts() {
    local missing=0
    local f

    for f in "$KERNEL" "$INITRD"; do
        if [[ ! -f "$f" ]]; then
            warn "missing artifact: $f"
            missing=1
        fi
    done

    if [[ -n "$DISK" && ! -f "$DISK" ]]; then
        warn "missing artifact: $DISK"
        missing=1
    fi

    return "$missing"
}

build_if_needed() {
    local missing=0
    validate_artifacts || missing=1

    if [[ "$BUILD_MODE" == "never" ]]; then
        ((missing == 0)) || die "images are missing and --no-build was requested; run ./run.sh --build"
        return 0
    fi

    if [[ "$BUILD_MODE" == "always" || "$missing" -eq 1 ]]; then
        if [[ "$DRY_RUN" == "1" ]]; then
            info "would build Rweezy OS"
            print_command bash -c "cd '$ROOT_DIR' && ./build.sh"
            return 0
        fi

        [[ -x "$ROOT_DIR/build.sh" ]] || die "build.sh is missing or not executable"
        info "Building Rweezy OS (this can take a while)..."
        (
            cd "$ROOT_DIR"
            export RWEEZY_ROOT="$ROOT_DIR"
            ./build.sh
        )
        ok "Build complete"
    else
        info "Using existing images (pass --build to rebuild)"
    fi
}

# Boot from a throwaway copy of the disk image so the real image is untouched
# and multiple VMs can run at the same time.
prepare_disk() {
    if [[ "$EPHEMERAL" != "1" || -z "$DISK" ]]; then
        return 0
    fi

    [[ -f "$DISK" ]] || die "cannot create ephemeral disk: $DISK is missing"

    CLEANUP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/rweezy-run.XXXXXX")" \
        || die "failed to create a temporary directory for the ephemeral disk"

    RUN_DISK="$CLEANUP_DIR/rweezy.img"

    if [[ "$DRY_RUN" == "1" ]]; then
        info "would copy $DISK to an ephemeral image"
        return 0
    fi

    info "Creating an ephemeral copy of the disk image..."
    if ! cp --sparse=always --reflink=auto -- "$DISK" "$RUN_DISK" 2>/dev/null; then
        if ! cp --sparse=always -- "$DISK" "$RUN_DISK" 2>/dev/null; then
            cp -- "$DISK" "$RUN_DISK" || die "failed to copy $DISK to $RUN_DISK"
        fi
    fi
    ok "Ephemeral disk ready: $RUN_DISK"
}

smoke_args() {
    local smoke_mode="$1"
    local smoke_timeout="$2"
    local kvm="$3"

    printf '%s\n' \
        KERNEL="$KERNEL" \
        INITRD="$INITRD" \
        DISK="$RUN_DISK" \
        QEMU="$QEMU" \
        MEMORY="$MEMORY" \
        KVM="$kvm" \
        MODE="$smoke_mode" \
        TIMEOUT="$smoke_timeout"
}

run_verify_one() {
    local smoke_mode="$1"
    local smoke_timeout="$2"
    local kvm="$3"
    local -a cmd

    mapfile -t cmd < <(smoke_args "$smoke_mode" "$smoke_timeout" "$kvm")

    if [[ "$DRY_RUN" == "1" ]]; then
        info "would run boot verification (${smoke_mode}, ${smoke_timeout}s)"
        print_command env "${cmd[@]}" bash "$ROOT_DIR/scripts/boot-smoke-test.sh"
        return 0
    fi

    info "Running headless boot verification (${smoke_mode}, ${smoke_timeout}s)..."
    env "${cmd[@]}" bash "$ROOT_DIR/scripts/boot-smoke-test.sh"
}

run_verify() {
    local smoke_timeout="$RUN_TIMEOUT"
    local kvm
    local -a modes

    [[ "$smoke_timeout" == "0" ]] && smoke_timeout="90"
    kvm="$(kvm_enabled)"

    [[ -f "$ROOT_DIR/scripts/boot-smoke-test.sh" ]] || die "scripts/boot-smoke-test.sh is missing"

    case "$MODE" in
        auto)
            # No explicit mode: verify both the serial shell and the desktop.
            modes=(shell desktop)
            ;;
        serial)
            modes=(shell)
            ;;
        desktop)
            modes=(desktop)
            ;;
        *)
            die "internal error: unresolved mode '$MODE'"
            ;;
    esac

    local m
    for m in "${modes[@]}"; do
        run_verify_one "$m" "$smoke_timeout" "$kvm"
    done
}

run_qemu() {
    local kvm
    local append
    local -a qemu_args
    local -a cmd

    kvm="$(kvm_enabled)"

    if [[ "$DRY_RUN" != "1" ]]; then
        [[ -f "$KERNEL" ]] || die "kernel image not found: $KERNEL"
        [[ -f "$INITRD" ]] || die "initramfs not found: $INITRD"
    fi

    append="root=/dev/vda rw"
    qemu_args=(
        -kernel "$KERNEL"
        -initrd "$INITRD"
        -m "$MEMORY"
        -smp "$CPUS"
        -netdev "user,id=net0"
        -device "virtio-net-pci,netdev=net0"
    )

    if [[ -n "$RUN_DISK" ]]; then
        if [[ "$DRY_RUN" != "1" ]]; then
            [[ -f "$RUN_DISK" ]] || die "disk image not found: $RUN_DISK"
        fi
        qemu_args+=(-drive "file=$RUN_DISK,format=raw,if=virtio")
    fi

    case "$MODE" in
        serial)
            append="$append console=ttyS0"
            qemu_args+=(-display none -serial stdio -monitor none)
            ;;
        desktop)
            append="$append rweezy.desktop=1"
            qemu_args+=(
                -vga none
                -device virtio-gpu-pci
                -display "$DISPLAY_BACKEND"
                -serial none
                -monitor none
            )
            ;;
        *)
            die "internal error: unresolved mode '$MODE'"
            ;;
    esac

    if [[ -n "$EXTRA_APPEND" ]]; then
        append="$append $EXTRA_APPEND"
    fi
    qemu_args+=(-append "$append" -no-reboot)

    if [[ "$kvm" == "1" ]]; then
        qemu_args+=(-enable-kvm -cpu host)
    fi

    cmd=("$QEMU" "${qemu_args[@]}")

    if [[ "$RUN_TIMEOUT" != "0" ]]; then
        command -v timeout >/dev/null 2>&1 || die "--timeout requires the 'timeout' command (coreutils)"
        cmd=(timeout --foreground --kill-after=5s "${RUN_TIMEOUT}s" "${cmd[@]}")
    fi

    if [[ "$DRY_RUN" == "1" ]]; then
        info "would boot Rweezy (${MODE}, KVM=${kvm}, memory=${MEMORY}, cpus=${CPUS})"
        print_command "${cmd[@]}"
        return 0
    fi

    info "Booting Rweezy (${MODE}, KVM=${kvm}, memory=${MEMORY}, cpus=${CPUS})..."
    if [[ "$MODE" == "serial" ]]; then
        info "Press Ctrl-A X to quit QEMU; Ctrl-C exits the guest shell when supported."
    else
        info "Close the QEMU window or press Ctrl-C in this terminal to stop the VM."
    fi

    local rc=0
    "${cmd[@]}" || rc=$?

    case "$rc" in
        0)
            ok "QEMU exited"
            ;;
        124)
            if [[ "$RUN_TIMEOUT" != "0" ]]; then
                warn "QEMU stopped after ${RUN_TIMEOUT}s timeout"
                rc=0
            fi
            ;;
        130)
            info "QEMU interrupted"
            ;;
        *)
            error "QEMU exited with status $rc"
            ;;
    esac

    return "$rc"
}

# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------
command -v "$QEMU" >/dev/null 2>&1 || die "QEMU not found: $QEMU (install qemu-system-x86_64 or set QEMU=...)"

resolve_mode
build_if_needed
prepare_disk

if [[ "$VERIFY" == "1" ]]; then
    run_verify
else
    run_qemu
fi
