# Rweezy OS

A minimal, from-scratch Linux distribution built from source. Rweezy OS compiles a custom Linux kernel with a proprietary identity interface, bundles BusyBox as the userspace, and boots into a fully functional virtual machine with networking support.

**This repository has been converted to a Rust-driven project:** the build orchestrator and the PID 1 init are implemented in Rust (see `crates/`).

## Features

- **Custom Linux Kernel 7.2.0** with the `-rweezy` local version suffix
- **`/proc/rweezy` kernel interface** — a read-only proc entry exposing OS identity, kernel version, ABI version, and build string
- **BusyBox 1.39.0 userspace** — statically linked, ~408 applets (shell, coreutils, networking, init)
- **Rust init (PID 1)** — `rweezy-init` handles initramfs switch_root and real-root userspace bring-up
- **Rust build system** — `rweezy-build` orchestrates download/bootstrap/compile/image creation
- **Two-stage boot** — initramfs with `switch_root` into a real ext4 root filesystem
- **Networking** — automatic DHCP via `udhcpc` with a DHCP event handler
- **Emergency shell** — drops to an interactive shell if the root filesystem fails to mount
- **KVM/QEMU optimized** — virtio drivers, designed for virtual machine deployment

## Prerequisites

- Linux host (x86_64)
- Rust toolchain (`cargo`, `rustc`) — install via https://rustup.rs
- GCC (15.x or compatible)
- GNU Make
- `curl`, `tar`, `patch`, `cpio`, `gzip`, `mkfs.ext4`, `truncate`, `bison`, `flex`
- `nproc` (coreutils)
- Sufficient disk space (~2 GB for source trees and build artifacts)

## Quick Start

### 1. Clone the repository

```bash
git clone https://github.com/RihanMujawar/rweezyos.git
cd rweezyos
```

### 2. Build

```bash
chmod +x build.sh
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

### 3. Boot in QEMU

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw" \
  -m 512M
```

Once booted, you'll see the Rweezy welcome banner, network initialization, kernel identity info, and an interactive shell.

## Project Structure

```
rweezy/
├── Cargo.toml               # Rust workspace (build system + init)
├── crates/
│   ├── rweezy-build/        # Rust build orchestrator (replaces build.sh logic)
│   └── rweezy-init/         # Rust PID 1 init (initramfs + real root)
├── build.sh                 # Wrapper that runs the Rust build orchestrator
├── build/                   # Build outputs (generated)
│   ├── vmlinuz              # Compiled kernel image
│   └── initramfs.cpio.gz    # Compressed initramfs
├── disk/
│   └── rweezy.img           # 512 MB ext4 bootable disk image (generated)
├── initramfs/
│   └── init                 # Legacy shell init script (kept for reference)
├── kernel/
│   ├── rweezy.config        # Kernel .config
│   ├── rweezy.c             # /proc/rweezy source
│   └── rweezy.patch         # Kernel patch
├── rootfs/                  # Root filesystem overlay (generated/populated)
│   ├── init                 # (installed by build: rweezy-init binary)
│   └── usr/share/udhcpc/    # DHCP script (installed by build)
└── src/                     # Upstream source trees (downloaded by build)
    ├── linux/               # Linux kernel source
    └── busybox/             # BusyBox source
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
              └── Launches interactive shell (setsid cttyhack /bin/sh)
```

## Custom Kernel Module: `/proc/rweezy`

The kernel includes a custom proc entry at `/proc/rweezy` that outputs:

```
Rweezy OS
Kernel: 7.2.0-rweezy-<git-hash>
Rweezy ABI: 1
Build: <kernel build string>
```

Source: `kernel/rweezy.c` (also applied into the kernel tree via `kernel/rweezy.patch`).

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
  -append "root=/dev/vda rw" \
  -m 512M
```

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

- The original shell-based init scripts are kept under `initramfs/init` and `rootfs/` for reference, but the build now installs the Rust `rweezy-init` binary.
- Building the full OS still requires the usual kernel/BusyBox host toolchain; Rust is used for the project’s own tooling/init.
