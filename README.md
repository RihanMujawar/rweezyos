# Rweezy OS

A minimal, from-scratch Linux distribution built from source. Rweezy OS compiles a custom Linux kernel with its own identity interface, bundles BusyBox as the userspace, and boots into a fully functional virtual machine with networking support.

**This repository has been converted to a Rust-driven project:** the build orchestrator and the PID 1 init are implemented in Rust (see `crates/`).

## Features

- **Custom Linux Kernel 7.2.0** with the `-rweezy` local version suffix
- **`/proc/rweezy` kernel interface** — a read-only Rust proc entry exposing OS identity, kernel version, ABI version, and build string
- **BusyBox 1.38.0 userspace** — statically linked, hundreds of applets (shell, coreutils, networking, init)
- **Rust init (PID 1)** — `rweezy-init` handles initramfs switch_root and real-root userspace bring-up
- **Rust build system** — `rweezy-build` orchestrates download/bootstrap/compile/image creation
- **Two-stage boot** — initramfs with `switch_root` into a real ext4 root filesystem
- **Networking** — automatic DHCP via `udhcpc` with a DHCP event handler
- **Minimal desktop session** — framebuffer-console `rweezy-desktop` menu (auto-starts on graphical framebuffer console; also opt-in via `rweezy.desktop=1` or `/etc/rweezy-desktop`); not X11 or Wayland
- **Emergency shell** — drops to an interactive shell if the root filesystem fails to mount
- **KVM/QEMU optimized** — virtio drivers, designed for virtual machine deployment

## Prerequisites

- Linux host (x86_64)
- Rust toolchain (`cargo`, `rustc`) plus the `rust-src` component — install via https://rustup.rs, then `rustup component add rust-src`
- `bindgen`, `clang`, `libclang` and `llvm` — needed to build the kernel's Rust code (`/proc/rweezy`)
- `libelf-dev` (provides `gelf.h`) — required by the kernel's objtool/ORC unwinder support
- GCC (15.x or compatible)
- GNU Make
- `curl`, `tar`, `patch`, `cpio`, `gzip`, `mkfs.ext4`, `truncate`, `bison`, `flex`
- `nproc` (coreutils)
- QEMU (`qemu-system-x86_64`) if you want to boot the built images
- Sufficient disk space (~2 GB for source trees and build artifacts)

If `bindgen` cannot find libclang, point it at your LLVM installation, for example:

```bash
export LIBCLANG_PATH=/usr/lib/llvm-18/lib
```

## Quick Start

### 1. Clone the repository

```bash
git clone https://github.com/RihanMujawar/rweezyos.git
cd rweezyos
```

### 2. Run

```bash
chmod +x run.sh build.sh
./run.sh
```

`run.sh` is the one-command launcher. It builds the OS only when the images are
missing, then boots the best default mode: the graphical desktop when a display
server is available, otherwise the serial shell in your terminal.

Common modes:

```bash
./run.sh --build              # force a full rebuild, then run
./run.sh --serial             # terminal shell via -nographic
./run.sh --desktop            # graphical framebuffer desktop window
./run.sh --verify             # headless boot smoke test (shell + desktop)
./run.sh --ephemeral          # boot a throwaway copy of the disk image
./run.sh --kvm --memory 1G    # hardware acceleration + more RAM
./run.sh --help               # all options
```

`run.sh` exits nonzero on build, QEMU, or verification failures and supports
environment overrides such as `KERNEL`, `INITRD`, `DISK`, `QEMU`, `MEMORY`,
`CPUS`, and `DISPLAY_BACKEND`. `--verify` checks the serial shell and desktop
modes unless you pass `--serial` or `--desktop` to select one.

### 3. Manual build (optional)

```bash
./build.sh
```

`build.sh` is a thin wrapper that compiles the Rust orchestrator and runs it. You can also run the orchestrator directly:

```bash
cargo run --release -p rweezy-build -- build
```

Build steps (orchestrated by `rweezy-build`):

| Step | Description |
|------|-------------|
| 1/6 | Compiles the Linux kernel and copies `bzImage` to `build/vmlinuz` |
| 2/6 | Compiles BusyBox |
| 3/6 | Installs BusyBox into the root filesystem and installs `rweezy-init` as `/init` |
| 4/6 | Prepares the initramfs staging tree with BusyBox + Rust init |
| 5/6 | Creates the compressed initramfs (`build/initramfs.cpio.gz`) |
| 6/6 | Creates and populates the ext4 disk image (`disk/rweezy.img`) |

### 4. Manual QEMU boot (optional)

The launcher above is recommended. For direct control, run QEMU manually:

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw console=ttyS0" \
  -nographic \
  -m 512M
```

The `console=ttyS0` and `-nographic` options send the boot log and shell to the
terminal, which is useful for headless hosts and CI. Omit them to use QEMU's
graphical window instead.

Once booted, you'll see the Rweezy welcome banner, network initialization, kernel identity info, and an interactive shell. A scripted boot check is available too:

```bash
./scripts/boot-smoke-test.sh
```

## Project Structure

```
rweezy/
├── Cargo.toml               # Rust workspace (build system + init)
├── crates/
│   ├── rweezy-build/        # Rust build orchestrator (replaces build.sh logic)
│   └── rweezy-init/         # Rust PID 1 init (initramfs + real root)
├── build.sh                 # Wrapper that runs the Rust build orchestrator
├── run.sh                   # One-command build + QEMU launcher (serial/desktop)
├── build/                   # Build outputs (generated, git-ignored)
│   ├── vmlinuz              # Compiled kernel image
│   └── initramfs.cpio.gz    # Compressed initramfs
├── disk/                    # Disk images (generated, git-ignored)
│   └── rweezy.img           # 512 MB ext4 bootable disk image
├── initramfs/
│   └── init                 # Legacy shell init script (kept for reference)
├── kernel/
│   ├── rweezy.config        # Kernel .config
│   ├── rweezy.rs            # /proc/rweezy source (Rust)
│   └── rweezy.patch         # Kernel patch (applies rweezy.rs + Kconfig/Makefile)
├── rootfs/                  # Root filesystem overlay (generated/populated)
│   ├── init                 # (installed by build: rweezy-init binary)
│   ├── etc/rweezy-desktop   # Optional marker; create to enable desktop
│   └── usr/
│       ├── bin/rweezy-desktop  # Framebuffer-console desktop menu
│       └── share/udhcpc/       # DHCP script (installed by build)
├── scripts/
│   └── boot-smoke-test.sh   # Optional QEMU boot smoke test
└── src/                     # Upstream source trees (downloaded, git-ignored)
    ├── linux/               # Linux kernel source
    └── busybox/             # BusyBox 1.38.0 source
```

## Boot Process

```
BIOS/UEFI → Kernel (vmlinuz) → initramfs /init (rweezy-init, Rust)
  │
  ├── Mounts /proc, /sys, /dev
  ├── Mounts /dev/vda (ext4) to /newroot
  ├── Moves virtual filesystems to /newroot
  └── switch_root /newroot /init
        │
        └── /init (rweezy-init, Rust, real-root mode)
              ├── Detects eth0, brings up networking
              ├── Runs udhcpc for DHCP
              ├── Displays uname and /proc/rweezy
              ├── Optional/auto: launches rweezy-desktop when requested or framebuffer present
              └── Launches interactive shell (setsid cttyhack /bin/sh)
```

## Custom Kernel Interface: `/proc/rweezy`

The kernel includes a custom proc entry at `/proc/rweezy` that outputs:

```
Rweezy OS
Kernel: 7.2.0-rweezy-<git-hash>
Rweezy ABI: 1
Build: <kernel build string>
```

The component is implemented in Rust: `kernel/rweezy.rs` (a `kernel::Module`
proc entry) is applied into the kernel tree by `kernel/rweezy.patch`, which also
adds the `CONFIG_RWEEZY` Kconfig symbol and the `fs/proc` Makefile rule. Building
it requires `CONFIG_RUST=y`, plus the host's `rust-src`, `bindgen`, `clang` and
`libclang` packages.

To disable, set `CONFIG_RWEEZY=n` in the kernel config.

## Networking

Rweezy uses BusyBox `udhcpc` for DHCP. When the system boots:

1. The `eth0` interface is detected and brought up
2. `udhcpc` requests an IP address from the DHCP server
3. A DHCP event handler script configures the IP and default route

To use networking in QEMU, add a user-mode network device:

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -netdev user,id=net0 \
  -device virtio-net-pci,netdev=net0 \
  -append "root=/dev/vda rw console=ttyS0" \
  -nographic \
  -m 512M
```

## Desktop Session

Rweezy includes an optional minimal desktop session: a text menu drawn on the
Linux framebuffer console by `/usr/bin/rweezy-desktop`. It is **not** X11,
Wayland, or a full graphical environment — it is a framebuffer-console menu with
entries for a shell, system info, `/proc/rweezy`, networking, processes, reboot,
and power off.

`rweezy-init` starts the desktop when any of these is true:

- the kernel command line contains `rweezy.desktop=1`, or
- the marker file `/etc/rweezy-desktop` exists in the root filesystem, or
- a framebuffer (`/dev/fb0` or a DRM card) exists and the console is not
  serial-only (for example, a graphical QEMU boot without `console=ttyS0`).

Serial-only boots stay on the shell unless `rweezy.desktop=1` is added. If the
desktop exits (or `rweezy-desktop` is missing), init falls back to the normal
interactive shell. You can also run `rweezy-desktop` manually from a shell to
reopen the menu.

### Serial console

Use the normal headless boot and add `rweezy.desktop=1`:

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw console=ttyS0 rweezy.desktop=1" \
  -nographic \
  -m 512M
```

### Graphical window (framebuffer)

For a real framebuffer, attach a virtio GPU and use QEMU's graphical display.
Omit `console=ttyS0` and `-nographic` so the kernel console stays on the
framebuffer (`tty0`):

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -device virtio-gpu-pci \
  -display gtk \
  -append "root=/dev/vda rw rweezy.desktop=1" \
  -m 512M
```

To enable the desktop persistently, create the marker file
`/etc/rweezy-desktop` in the root filesystem — for example by adding it to
`rootfs/etc/` before building, or by mounting `disk/rweezy.img` and running
`touch /etc/rweezy-desktop`.

### Kernel requirements

The checked-in kernel config already enables framebuffer/DRM console support:

- `CONFIG_DRM=y`, `CONFIG_DRM_VIRTIO_GPU=y`, `CONFIG_DRM_SIMPLEDRM=y`
- `CONFIG_DRM_FBDEV_EMULATION=y`
- `CONFIG_FRAMEBUFFER_CONSOLE=y`, `CONFIG_VT=y`

These options only take effect after the kernel is rebuilt. If your current
`build/vmlinuz` predates desktop support (or you changed the kernel config), run
`./build.sh` again. The serial-console menu does not require the GPU, but the
graphical QEMU window needs these framebuffer/DRM drivers.

## Boot Smoke Test

`scripts/boot-smoke-test.sh` boots the built images under QEMU with a timeout and
checks the serial log for the expected Rweezy boot markers (`Welcome to Rweezy`,
`Rweezy userspace started`, `Rweezy ABI:`, and a shell prompt). It exits nonzero
if any marker is missing.

```bash
# Uses build/vmlinuz, build/initramfs.cpio.gz and disk/rweezy.img by default.
./scripts/boot-smoke-test.sh

# Override inputs, timeout, or console command line.
KERNEL=build/vmlinuz INITRD=build/initramfs.cpio.gz DISK=disk/rweezy.img \
  TIMEOUT=90 APPEND="root=/dev/vda rw console=ttyS0" \
  ./scripts/boot-smoke-test.sh

# KVM is opt-in.
KVM=1 ./scripts/boot-smoke-test.sh

# Desktop mode appends rweezy.desktop=1 and requires the desktop markers
# instead of a shell prompt.
DESKTOP=1 ./scripts/boot-smoke-test.sh
# Equivalent:
MODE=desktop ./scripts/boot-smoke-test.sh
```

In the default `MODE=shell`, the required markers are `Welcome to Rweezy`,
`Rweezy userspace started`, `Rweezy ABI:`, and a shell prompt. In
`MODE=desktop`, the test instead requires `Starting Rweezy desktop...` and
`Rweezy Desktop Menu`; a silent fallback to the shell fails the test. The full
serial log is kept in a temporary file and printed only when the test fails.

The test is intended for local use or an optional CI job with prebuilt artifacts;
it is not part of the default Rust-only CI workflow.

## Disk Image

A 512 MB ext4 disk image is created at `disk/rweezy.img` with volume label `RWEEZY`. To recreate it manually:

```bash
qemu-img create -f raw disk/rweezy.img 512M
mkfs.ext4 -L RWEEZY disk/rweezy.img
```

## Rust components

- `crates/rweezy-init` — static-friendly Rust init binary used as PID 1 in both initramfs and the real root. It mounts virtual filesystems, performs `switch_root`, brings up networking, prints `/proc/rweezy`, and execs a shell.
- `crates/rweezy-build` — Rust build orchestrator that reproduces the original `build.sh` pipeline (download/bootstrap sources, apply kernel patch, build kernel+BusyBox, assemble initramfs and ext4 disk image).

## Notes

- `build/`, `disk/`, `src/`, `initramfs-build/`, `rootfs/` install output and `target/` are generated and covered by `.gitignore`; do not commit them.
- The original shell-based init scripts are kept under `initramfs/init` and `rootfs/` for reference, but the build now installs the Rust `rweezy-init` binary.
- Building the full OS still requires the usual kernel/BusyBox host toolchain; Rust is used for the project's own tooling/init and for the `/proc/rweezy` kernel component.
- The kernel config enables `CONFIG_OBJTOOL=y` and `CONFIG_UNWINDER_ORC=y` (the normal x86_64 defaults). Install `libelf-dev`/`gelf.h` so objtool can build. If your host cannot provide libelf and you intentionally need the fallback, disable objtool/ORC and select the frame-pointer unwinder locally; that workaround is not the repository default.
- A full kernel build is intentionally not run in the default CI workflow; the CI only builds the Rust workspace and checks shell scripts.
