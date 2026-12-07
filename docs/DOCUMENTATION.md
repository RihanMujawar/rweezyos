# Rweezy OS — Detailed Documentation

## Table of Contents

1. [Overview](#overview)
2. [Architecture](#architecture)
3. [Build System](#build-system)
4. [Kernel](#kernel)
5. [Userspace (BusyBox)](#userspace-busybox)
6. [Initramfs](#initramfs)
7. [Root Filesystem](#root-filesystem)
8. [Boot Process (Detailed)](#boot-process-detailed)
9. [Networking](#networking)
10. [Desktop Session](#desktop-session)
11. [Disk Image](#disk-image)
12. [Custom Kernel Interface](#custom-kernel-interface)
13. [Configuration Reference](#configuration-reference)
14. [QEMU Usage](#qemu-usage)
15. [Troubleshooting](#troubleshooting)
16. [Development Guide](#development-guide)

---

## Overview

Rweezy OS is an independent, minimal Linux distribution built entirely from source. It is designed as an educational and hobbyist project that demonstrates how a complete Linux operating system is assembled from its core components:

- A custom-compiled **Linux kernel** (7.2.0) with Rweezy-specific modifications
- **BusyBox** (1.38.0) providing the entire userspace (shell, coreutils, init, networking tools)
- A hand-crafted **two-stage boot process** using initramfs and `switch_root`
- A custom **kernel identity interface** at `/proc/rweezy`

The target platform is **x86_64 KVM/QEMU virtual machines**. The system boots from a virtio block device (`/dev/vda`) containing an ext4 root filesystem.

---

## Architecture

```
┌─────────────────────────────────────────────────────┐
│                    Rweezy OS                        │
├─────────────────────────────────────────────────────┤
│                                                     │
│  ┌──────────────────────────────────────────────┐   │
│  │              Linux Kernel 7.2.0              │   │
│  │  • x86_64, KVM guest optimized               │   │
│  │  • /proc/rweezy identity interface           │   │
│  │  • Virtio drivers (block, net, SCSI, GPU)    │   │
│  │  • ext4, networking, modules                 │   │
│  └──────────────────────────────────────────────┘   │
│                                                     │
│  ┌──────────────────────────────────────────────┐   │
│  │          BusyBox 1.38.0 Userspace            │   │
│  │  • Statically linked (hundreds of applets)   │   │
│  │  • /bin/sh (ash shell)                       │   │
│  │  • Core utilities (ls, cat, cp, mv, etc.)    │   │
│  │  • Networking (ip, udhcpc, wget)             │   │
│  │  • init, switch_root, mount                  │   │
│  └──────────────────────────────────────────────┘   │
│                                                     │
│  ┌──────────────────────────────────────────────┐   │
│  │        Rust Init (crates/rweezy-init)        │   │
│  │  • initramfs stage: mount + switch_root      │   │
│  │  • real-root stage: network + shell          │   │
│  │  • optional framebuffer-console desktop      │   │
│  │  • DHCP handler (udhcpc default.script)      │   │
│  └──────────────────────────────────────────────┘   │
│                                                     │
│  ┌──────────────────────────────────────────────┐   │
│  │         ext4 Root Filesystem                 │   │
│  │  • /dev/vda (virtio block device)            │   │
│  │  • 512 MB, volume label "RWEEZY"             │   │
│  └──────────────────────────────────────────────┘   │
│                                                     │
└─────────────────────────────────────────────────────┘
```

---

## Build System

The build is orchestrated by a Rust tool (`crates/rweezy-build`). `build.sh` is a thin wrapper that builds and runs it. For day-to-day use, `run.sh` builds only when the images are missing and then boots them with QEMU.

### Build Steps

| Step | Action | Output |
|------|--------|--------|
| 1/6 | Compile Linux kernel with `make -j$(nproc)` | `build/vmlinuz` (bzImage) |
| 2/6 | Compile BusyBox with `make -j$(nproc)` | `src/busybox/busybox` |
| 3/6 | Install BusyBox into rootfs + install Rust init | `rootfs/` + `/init` (rweezy-init) |
| 4/6 | Prepare initramfs staging tree | `initramfs-build/` with busybox + Rust init |
| 5/6 | Create compressed initramfs archive | `build/initramfs.cpio.gz` |
| 6/6 | Create and populate ext4 disk image | `disk/rweezy.img` |

### Build Orchestrator (Rust)

The Rust orchestrator (`rweezy-build`) implements the same pipeline as the original shell script (download/bootstrap sources, apply kernel patch, build kernel + BusyBox, assemble initramfs and ext4 disk image).

Commands:

```bash
cargo run --release -p rweezy-build -- build   # full OS build
cargo run --release -p rweezy-build -- init    # build only rweezy-init
```

### Build Variables (legacy reference)

```bash
ROOT="$(cd "$(dirname "$0")" && pwd)"      # Project root
KERNEL="$ROOT/src/linux"                     # Kernel source tree
BUSYBOX="$ROOT/src/busybox"                 # BusyBox source tree
ROOTFS="$ROOT/rootfs"                        # Root filesystem overlay
INITRAMFS_SRC="$ROOT/initramfs"             # Initramfs source templates
INITRAMFS_BUILD="$ROOT/initramfs-build"     # Initramfs staging (generated)
BUILD="$ROOT/build"                          # Final build outputs
```

### Initramfs Symlinks Created

During step 4, the following BusyBox applet symlinks are created in `initramfs-build/bin/`:

```
sh → busybox
mount → busybox
switch_root → busybox
cttyhack → busybox
setsid → busybox
sleep → busybox
mkdir → busybox
```

These are the minimal set required for the initramfs init script to function.

### Build Requirements

| Dependency | Purpose |
|-----------|---------|
| GCC (15.x or compatible) | Compiles kernel and BusyBox |
| Rust toolchain + `rust-src` | Builds `rweezy-build`, `rweezy-init`, and the kernel's Rust `/proc/rweezy` component |
| `bindgen`, `clang`, `libclang`, `llvm` | Generates kernel Rust bindings (`LIBCLANG_PATH` may be needed) |
| `libelf-dev` (`gelf.h`) | Required by kernel objtool, which is enabled for ORC unwinding |
| GNU Make, `bison`, `flex` | Kernel/BusyBox build orchestration |
| `curl`, `tar`, `patch` | Downloads and applies upstream sources/patches |
| `cpio`, `find` | Creates initramfs archive (newc format) |
| `gzip` | Compresses initramfs |
| `mkfs.ext4`, `truncate` | Creates the ext4 disk image |
| `nproc` | Detects CPU count for parallel builds |
| QEMU (`qemu-system-x86_64`) | Optional: boots the built images / smoke test |

Generated paths (`build/`, `disk/*.img`, `src/`, `initramfs-build/`, `target/`) are
listed in `.gitignore` and should not be committed.

---

## Kernel

### Version

- **Linux 7.2.0** ("Baby Opossum Posse")
- **Local version suffix:** `-rweezy` (from `src/linux/localversion-rweezy`)
- **Full version string:** `7.2.0-rweezy-<git-commit-hash>`

### Key Configuration Options

#### Architecture
- `CONFIG_64BIT=y` — 64-bit kernel
- `CONFIG_X86_64=y` — x86_64 target
- `CONFIG_SMP=y` — Symmetric multiprocessing
- `CONFIG_NR_CPUS=64` — Maximum 64 CPUs

#### Virtualization
- `CONFIG_KVM_GUEST=y` — KVM paravirtualized guest
- `CONFIG_VIRTIO=y` — Virtio subsystem
- `CONFIG_VIRTIO_BLK=y` — Virtio block device driver
- `CONFIG_VIRTIO_NET=y` — Virtio network device driver
- `CONFIG_SCSI_VIRTIO=y` — Virtio SCSI driver

#### Filesystem
- `CONFIG_EXT4_FS=y` — ext4 filesystem (root partition)
- `CONFIG_BLK_DEV_INITRD=y` — Initial RAM filesystem support
- `CONFIG_TMPFS=y` — Temporary filesystem

#### Networking
- `CONFIG_NET=y` — Networking support
- `CONFIG_INET=y` — IPv4 networking
- `CONFIG_IPV6=y` — IPv6 networking
- `CONFIG_NETFILTER=y` — Packet filtering
- `CONFIG_CFG80211=y` — Wireless configuration
- `CONFIG_MAC80211=y` — Wireless MAC layer

#### Kernel Features
- `CONFIG_HZ_1000=y` — 1000 Hz tick rate (low latency)
- `CONFIG_PREEMPT_LAZY=y` — Preemptible kernel
- `CONFIG_MODULES=y` — Loadable kernel modules
- `CONFIG_RUST=y` — Rust support (required by `/proc/rweezy`)
- `CONFIG_RWEEZY=y` — Rweezy OS identity interface
- `CONFIG_OBJTOOL=y` — Kernel object validation (normal x86_64 default)
- `CONFIG_UNWINDER_ORC=y` — ORC stack unwinder (normal x86_64 default)

Objtool needs libelf (`gelf.h`, usually from `libelf-dev`). If that dependency
is genuinely unavailable, the local fallback is to disable objtool/ORC and select
the frame-pointer unwinder, but the repository config keeps the safer defaults.

#### Framebuffer / Desktop
- `CONFIG_VT=y` — Virtual terminals
- `CONFIG_DRM=y` — Direct Rendering Manager
- `CONFIG_DRM_VIRTIO_GPU=y` — Virtio GPU driver for the QEMU graphical device
- `CONFIG_DRM_SIMPLEDRM=y` — Simple framebuffer DRM fallback
- `CONFIG_DRM_FBDEV_EMULATION=y` — DRM fbdev compatibility (provides `/dev/fb0`)
- `CONFIG_FRAMEBUFFER_CONSOLE=y` — Framebuffer console (`tty0`)

These options are required for the graphical desktop window and only take effect
after rebuilding the kernel. The optional desktop menu itself is a userspace
script and can also run over the serial console.

#### Hardware
- `CONFIG_SATA_AHCI=y` — SATA AHCI controller
- `CONFIG_EFI=y` — EFI boot support
- `CONFIG_BLK_DEV_SD=y` — SCSI disk support
- `CONFIG_USB_SUPPORT=y` — USB support

### Kernel Source Modifications

The Rweezy kernel includes the following custom additions to the upstream Linux 7.2.0 source:

1. **`kernel/rweezy.rs`** → `src/linux/fs/proc/rweezy.rs` — Rust `/proc/rweezy` proc entry
2. **`src/linux/fs/proc/Kconfig`** — Added `CONFIG_RWEEZY` option (depends on `RUST`)
3. **`src/linux/fs/proc/Makefile`** — Added build rule for `rweezy.o`
4. **`src/linux/rust/bindings/bindings_helper.h`** — Exposes procfs/utsname headers to bindgen
5. **`src/linux/localversion-rweezy`** — Contains `-rweezy` suffix

The patch source of truth is `kernel/rweezy.patch`; `kernel/rweezy.rs` is copied
into the tree by the build orchestrator as a safety net. The component uses the
kernel Rust API (`kernel::Module`, `SeqFile`), so a kernel built with
`CONFIG_RUST=y` is required.

---

## Userspace (BusyBox)

### Version

- **BusyBox 1.38.0** (downloaded by the build orchestrator)
- **Static linking** (`CONFIG_STATIC=y`) — no shared library dependencies
- **Defconfig-based configuration** with `CONFIG_STATIC=y` and `CONFIG_TC` disabled
- **Hundreds of applet symlinks** generated by `make install`

### Key Applets

| Category | Applets |
|----------|---------|
| Shell | `sh` (ash), `bash`-compatible builtins |
| Coreutils | `ls`, `cat`, `cp`, `mv`, `rm`, `mkdir`, `chmod`, `chown`, `date`, `echo`, `head`, `tail`, `wc`, `grep`, `find`, `sort`, `uniq` |
| Filesystem | `mount`, `umount`, `fdisk`, `mkfs.ext4`, `df`, `du`, `sync` |
| Networking | `ip`, `ifconfig`, `ping`, `wget`, `udhcpc`, `udhcpd`, `nslookup`, `telnet`, `ssh` |
| Init | `init`, `reboot`, `halt`, `poweroff`, `switch_root` |
| Process | `ps`, `top`, `kill`, `nice`, `nohup`, `xargs` |
| Archiving | `tar`, `gzip`, `gunzip`, `cpio`, `zip`, `unzip` |
| Text | `vi`, `sed`, `awk`, `cut`, `tr`, `diff`, `tee` |
| System | `mount`, `umount`, `sysctl`, `dmesg`, `free`, `uptime`, `uname` |

### Build Configuration

The BusyBox `.config` file at `src/busybox/.config` controls which applets are compiled. Key options:

- `CONFIG_STATIC=y` — Statically linked binary
- `CONFIG_CROSS_COMPILER_PREFIX=""` — Native compilation (no cross-compiler)
- `CONFIG_PREFIX="$ROOTFS"` — Install prefix set during build

---

## Initramfs

The initramfs (initial RAM filesystem) is the first userspace environment loaded by the kernel. Its sole purpose is to mount the real root filesystem and `switch_root` into it. In Rweezy OS this is handled by the Rust `rweezy-init` binary (used as PID 1).

### Source

- **Init binary/script:** `/init` is the Rust `rweezy-init` binary (legacy shell script kept at `initramfs/init`)
- **BusyBox binary:** Copied from `rootfs/bin/busybox` during build

### Initramfs Directory Structure

```
initramfs-build/
├── init              # Rust rweezy-init binary (PID 1)
├── bin/
│   ├── busybox       # Statically linked BusyBox
│   ├── sh → busybox
│   ├── mount → busybox
│   ├── switch_root → busybox
│   ├── cttyhack → busybox
│   ├── setsid → busybox
│   ├── sleep → busybox
│   ├── mkdir → busybox
│   ├── ip → busybox
│   └── udhcpc → busybox
├── dev/              # Device nodes (devtmpfs mount point)
├── proc/             # Proc filesystem mount point
├── sys/              # Sysfs mount point
├── run/              # Runtime mount point
├── tmp/              # Temporary directory
└── newroot/          # Mount point for real root filesystem
```

### Initramfs Init Behavior (Rust)

The initramfs `/init` is the Rust `rweezy-init` binary (`crates/rweezy-init`). It
runs the following sequence (see `do_initramfs` in `crates/rweezy-init/src/main.rs`):

1. Displays the Rweezy welcome banner (`Welcome to Rweezy`)
2. Mounts `/proc`, `/sys`, `/dev` (kernel virtual filesystems)
3. Creates the `/newroot` mount point
4. Waits 1 second for the virtio disk to become ready
5. Mounts `/dev/vda` (ext4) at `/newroot`
6. If mount fails → drops to an emergency shell (`setsid cttyhack /bin/sh`)
7. Creates `/proc`, `/sys`, `/dev` directories in `/newroot`
8. Moves the virtual filesystems from the old root to `/newroot`
9. Executes `switch_root /newroot /init` to pivot into the real root

The legacy shell implementation is kept at `initramfs/init` for reference, but it
is only used if the Rust init binary is missing at build time.

### Initramfs Archive Creation

```bash
cd initramfs-build
find . -print0 | cpio --null -ov --format=newc | gzip -9 > build/initramfs.cpio.gz
```

- **Format:** newc (the standard initramfs format for Linux)
- **Compression:** gzip at maximum compression level (9)
- **Typical size:** ~1.3 MB compressed

---

## Root Filesystem

The root filesystem is stored on the ext4 disk image (`disk/rweezy.img`) and contains the full Rweezy userspace.

### Directory Structure

```
rootfs/
├── init                          # Rust rweezy-init binary (PID 1 after switch_root)
├── etc/rweezy.realroot           # Marker written by the build (real-root mode)
├── etc/rweezy-desktop            # Optional marker; create to enable the desktop
├── init.backup                   # Legacy alternate init (no switch_root)
├── init.network                  # Legacy alternate init with network + switch_root
├── init-realroot                 # Legacy switch_root variant
├── bin/
│   ├── busybox                   # Installed BusyBox binary
│   ├── sh → busybox              # Shell
│   ├── ls → busybox              # (and hundreds of other applet symlinks)
│   └── ...
├── sbin/                         # System binaries (generated)
├── usr/
│   ├── bin/                      # User binaries (generated)
│   │   └── rweezy-desktop        # Framebuffer-console desktop menu (overlay)
│   ├── sbin/                     # System binaries (generated)
│   └── share/
│       └── udhcpc/
│           └── default.script    # DHCP event handler
├── proc/                         # Mount point (created at boot)
├── sys/                          # Mount point (created at boot)
├── dev/                          # Mount point (created at boot)
├── tmp/                          # Temporary directory
├── run/                          # Runtime directory
└── var/                          # Variable data
```

### Real-Root Init (`rootfs/init`, Rust)

After `switch_root`, the same Rust `rweezy-init` binary runs in real-root mode
(the build writes `/etc/rweezy.realroot` to mark the image). It performs:

1. **Mode detection:** Finds `/etc/rweezy.realroot` (or the absence of `/newroot`)
2. **Filesystem safety net:** Mounts `/proc`, `/sys`, `/dev` if they are not already mounted
3. **Network detection:** Checks for `eth0` via sysfs or `ip link show eth0`
4. **Interface activation:** Brings up `eth0` with `ip link set eth0 up`
5. **DHCP:** Runs `udhcpc -i eth0` with the installed event-handler script
6. **Identity display:** Prints `uname`-style information and `/proc/rweezy`
7. **Optional desktop:** If `rweezy.desktop=1` is on the kernel command line or
   `/etc/rweezy-desktop` exists, launches `/usr/bin/rweezy-desktop` and
   supervises it (falling back to the shell when it exits)
8. **Shell launch:** Starts an interactive shell with `setsid cttyhack /bin/sh`

### Legacy Init Variants

`rootfs/init` is replaced by the Rust binary at build time. The following legacy
shell variants are retained for reference/debugging:

| Script | Description | Use Case |
|--------|-------------|----------|
| `rootfs/init.backup` | Mounts proc/sys/dev + shell | Debugging without switch_root |
| `rootfs/init.network` | Network + switch_root | Alternate boot path |
| `rootfs/init-realroot` | switch_root variant | Alternate boot path |

---

## Boot Process (Detailed)

### Stage 1: Kernel + Initramfs

```
1. BIOS/UEFI loads kernel (build/vmlinuz) and initramfs (build/initramfs.cpio.gz)
2. Kernel initializes, extracts initramfs to rootfs
3. Kernel executes /init (Rust rweezy-init) as PID 1
4. rweezy-init mounts /proc, /sys, /dev
5. Mounts /dev/vda (ext4) at /newroot
6. Moves virtual filesystems to /newroot
7. Executes switch_root /newroot /init
```

### Stage 2: Real Root

```
8. Kernel executes /init (Rust rweezy-init) as PID 1 on real root
9. Detects eth0 network interface
10. Brings up eth0 and runs udhcpc for DHCP
11. Displays kernel identity (uname-style) and /proc/rweezy
12. Optionally launches the desktop menu (rweezy.desktop=1 or /etc/rweezy-desktop)
13. Launches interactive shell (setsid cttyhack /bin/sh)
```

### Visual Flow

```
Power On
  │
  ▼
BIOS/UEFI
  │
  ▼
Kernel Loading (vmlinuz + initramfs.cpio.gz)
  │
  ▼
Kernel Initialization
  │
  ▼
rweezy-init (PID 1)
  │
  ├── Mount /proc, /sys, /dev
  ├── Mount /dev/vda → /newroot (ext4)
  │     └── If fail → emergency shell
  ├── Move /proc, /sys, /dev to /newroot
  └── switch_root /newroot /init
        │
        ▼
rweezy-init real-root mode (PID 1)
  │
  ├── ip link set eth0 up
  ├── udhcpc -i eth0
  ├── uname -a
  ├── cat /proc/rweezy
  ├── if rweezy.desktop=1 or /etc/rweezy-desktop exists
  │     └── run /usr/bin/rweezy-desktop (menu)
  └── exec setsid cttyhack /bin/sh
        │
        ▼
Interactive Shell
```

---

## Networking

### DHCP Configuration

Rweezy uses BusyBox's built-in DHCP client (`udhcpc`) with a custom event handler script.

### Default Script (`rootfs/usr/share/udhcpc/default.script`)

```sh
#!/bin/sh

case "$1" in
    deconfig)
        ip addr flush dev "$interface"
        ;;

    bound|renew)
        ip addr flush dev "$interface"
        ip addr add "$ip/${subnet:-24}" dev "$interface"

        if [ -n "$router" ]; then
            ip route del default 2>/dev/null || true
            ip route add default via "$router" dev "$interface"
        fi
        ;;
esac
```

### DHCP Events

| Event | Action |
|-------|--------|
| `deconfig` | Flushes all IP addresses from the interface |
| `bound` | Assigns the leased IP address and default gateway |
| `renew` | Replaces the IP address and updates the default gateway |

### Environment Variables Provided by udhcpc

| Variable | Description |
|----------|-------------|
| `$interface` | Network interface name (e.g., `eth0`) |
| `$ip` | Assigned IP address |
| `$subnet` | Subnet mask |
| `$router` | Default gateway |
| `$dns` | DNS server(s) |
| `$hostname` | Hostname from DHCP |
| `$lease` | Lease time in seconds |

---

## Desktop Session

Rweezy ships an optional minimal desktop session implemented as the shell script
`/usr/bin/rweezy-desktop` (source: `rootfs/usr/bin/rweezy-desktop`). It draws a
colored bar and a text menu on the Linux virtual/framebuffer console and offers
shell, system information, `/proc/rweezy`, networking, process listing, reboot
and power-off actions.

**It is not X11 or Wayland.** There is no display server, window manager, or
graphical toolkit; the "desktop" is a framebuffer-console menu. It works on the
serial console as well as on a real framebuffer.

### Enabling the desktop

The desktop is enabled explicitly, or automatically on a graphical framebuffer
console. `rweezy-init` starts it when any of these is true:

| Method | How |
|--------|-----|
| Kernel command line | Add `rweezy.desktop=1` to `-append` |
| Marker file | Create `/etc/rweezy-desktop` in the root filesystem |
| Auto-detection | A framebuffer (`/dev/fb0` or DRM card) exists and the console is not serial-only (e.g. no `console=ttyS0`) |

Example of creating the marker persistently in the disk image:

```bash
sudo mount -o loop disk/rweezy.img /mnt
sudo touch /mnt/etc/rweezy-desktop
sudo umount /mnt
```

Or add `rootfs/etc/rweezy-desktop` before building so it is included in the image.
Serial-only boots (for example `console=ttyS0`) stay on the shell unless
`rweezy.desktop=1` is explicitly added. If the desktop process exits, or
`rweezy-desktop` cannot be found, init falls back to the normal shell. You can
also run `rweezy-desktop` manually from a shell to reopen the menu.

### Serial-console desktop

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw console=ttyS0 rweezy.desktop=1" \
  -nographic \
  -m 512M
```

### Graphical framebuffer desktop

Attach a virtio GPU and use a graphical QEMU display. Omit `console=ttyS0` (and
`-nographic`) so the kernel console stays on the framebuffer (`tty0`):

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

### Kernel requirements

The checked-in `kernel/rweezy.config` enables the needed DRM/fbdev console
support (`CONFIG_DRM_VIRTIO_GPU`, `CONFIG_DRM_SIMPLEDRM`,
`CONFIG_DRM_FBDEV_EMULATION`, `CONFIG_FRAMEBUFFER_CONSOLE`, `CONFIG_VT`). These
options take effect only after the kernel is rebuilt — if `build/vmlinuz` predates
desktop support or the config was changed, run `./build.sh` again. A missing
`/dev/fb0` or a blank graphical window usually means the kernel was not rebuilt
with these options.

---

## Disk Image

### Pre-built Image

- **Location:** `disk/rweezy.img`
- **Size:** 512 MB
- **Filesystem:** ext4
- **Volume label:** `RWEEZY`

### Creating a New Disk Image

```bash
# Create raw disk image
qemu-img create -f raw disk/rweezy.img 512M

# Format with ext4
mkfs.ext4 -L RWEEZY disk/rweezy.img

# Mount and populate (optional)
mkdir -p /tmp/rweezy-mount
sudo mount -o loop disk/rweezy.img /tmp/rweezy-mount
# ... copy files ...
sudo umount /tmp/rweezy-mount
```

### Partitioning (Optional)

For more complex setups, you can partition the disk image:

```bash
# Create partitioned image
qemu-img create -f raw disk/rweezy.img 512M
fdisk disk/rweezy.img  # Create single partition, type 83

# Format the partition
sudo losetup -fP disk/rweezy.img
sudo mkfs.ext4 -L RWEEZY /dev/loop0p1
```

---

## Custom Kernel Interface

### `/proc/rweezy` Interface

**Source:** `kernel/rweezy.rs` (copied to `src/linux/fs/proc/rweezy.rs` by the build)

This Rust `kernel::Module` creates a read-only entry at `/proc/rweezy` that exposes
the following information:

```
Rweezy OS
Kernel: 7.2.0-rweezy-08dbfad3f504
Rweezy ABI: 1
Build: #1 SMP PREEMPT_DYNAMIC x86_64
```

### Implementation Details

The module uses the kernel's Rust `SeqFile` abstraction plus the `bindings` crate
to register a `proc_ops` table:

```rust
unsafe extern "C" fn rweezy_show(
    m: *mut bindings::seq_file,
    _v: *mut c_void,
) -> c_int {
    let seq = unsafe { SeqFile::from_raw(m) };
    seq_print!(seq, "Rweezy OS\n");

    let uts = unsafe { &(*core::ptr::addr_of!(bindings::init_uts_ns)).name };
    // release / version / machine are parsed from the C strings...
    seq_print!(seq, "Kernel: {}\n", release);
    seq_print!(seq, "Rweezy ABI: {}\n", RWEEZY_ABI_VERSION);
    seq_print!(seq, "Build: {} {}\n", version, machine);
    0
}
```

- Registers `proc_create()` with mode `0444` in `Module::init`
- Uses `single_open()` / `seq_read` / `single_release` for read-only output
- Keeps a static `proc_ops` table initialized before registration
- Requires `CONFIG_RUST=y`; the `kernel/rweezy.patch` also exposes the needed
  procfs/utsname headers through `rust/bindings/bindings_helper.h`

### Kconfig Option

```kconfig
config RWEEZY
    bool "Rweezy OS identity interface"
    default y
    depends on PROC_FS
    depends on RUST
    help
      Creates the read-only /proc/rweezy entry which exposes the
      Rweezy OS identity, kernel version, ABI version and build string.
```

### Build Integration

In `src/linux/fs/proc/Makefile`:
```makefile
proc-$(CONFIG_RWEEZY)	+= rweezy.o
```

---

## Configuration Reference

### Kernel Configuration (`src/linux/.config`)

#### Critical Options

| Option | Value | Description |
|--------|-------|-------------|
| `CONFIG_64BIT` | y | 64-bit kernel |
| `CONFIG_X86_64` | y | x86_64 architecture |
| `CONFIG_SMP` | y | Symmetric multiprocessing |
| `CONFIG_KVM_GUEST` | y | KVM paravirtualization |
| `CONFIG_VIRTIO` | y | Virtio subsystem |
| `CONFIG_VIRTIO_BLK` | y | Virtio block device |
| `CONFIG_VIRTIO_NET` | y | Virtio network device |
| `CONFIG_SCSI_VIRTIO` | y | Virtio SCSI |
| `CONFIG_EXT4_FS` | y | ext4 filesystem |
| `CONFIG_BLK_DEV_INITRD` | y | initramfs support |
| `CONFIG_RUST` | y | Rust support for the kernel |
| `CONFIG_RWEEZY` | y | Rweezy identity interface |
| `CONFIG_OBJTOOL` | y | Kernel object validation |
| `CONFIG_UNWINDER_ORC` | y | ORC stack unwinder |
| `CONFIG_NET` | y | Networking |
| `CONFIG_INET` | y | IPv4 |
| `CONFIG_IPV6` | y | IPv6 |
| `CONFIG_HZ_1000` | y | 1000 Hz tick rate |
| `CONFIG_PREEMPT_LAZY` | y | Preemptible kernel |
| `CONFIG_MODULES` | y | Loadable modules |
| `CONFIG_EFI` | y | EFI boot |
| `CONFIG_SATA_AHCI` | y | SATA AHCI |
| `CONFIG_VT` | y | Virtual terminals |
| `CONFIG_DRM` | y | Direct Rendering Manager |
| `CONFIG_DRM_VIRTIO_GPU` | y | Virtio GPU (QEMU graphical device) |
| `CONFIG_DRM_SIMPLEDRM` | y | Simple framebuffer DRM fallback |
| `CONFIG_DRM_FBDEV_EMULATION` | y | DRM fbdev compatibility (`/dev/fb0`) |
| `CONFIG_FRAMEBUFFER_CONSOLE` | y | Framebuffer console (`tty0`) |

### BusyBox Configuration (`src/busybox/.config`)

#### Critical Options

| Option | Value | Description |
|--------|-------|-------------|
| `CONFIG_STATIC` | y | Statically linked |
| `CONFIG_CROSS_COMPILER_PREFIX` | "" | Native compilation |
| `CONFIG_PREFIX` | (set at build) | Install prefix |
| `CONFIG_ASH` | y | ash shell |
| `CONFIG_FEATURE_SH_MATH` | y | Shell math support |
| `CONFIG_FEATURE_SH_ESCAPED_N` | y | Escaped newlines |

---

## QEMU Usage

### One-Command Launcher (recommended)

`run.sh` builds the OS when needed and boots it with sensible defaults:

```bash
./run.sh                 # desktop if DISPLAY/WAYLAND is available, else serial shell
./run.sh --build         # force a full rebuild, then run
./run.sh --serial        # terminal shell (-nographic)
./run.sh --desktop       # graphical framebuffer desktop window
./run.sh --verify        # headless boot smoke test (shell + desktop)
./run.sh --ephemeral     # boot a throwaway copy of the disk image
./run.sh --help          # full option list
```

It supports `KERNEL`, `INITRD`, `DISK`, `QEMU`, `MEMORY`, `CPUS`, and
`DISPLAY_BACKEND` environment overrides and returns nonzero on failure.

### Basic Boot

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw" \
  -m 512M
```

### With Networking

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

### With Serial Console (Headless)

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw console=ttyS0" \
  -nographic \
  -m 512M
```

### With Desktop Session (Serial)

```bash
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw console=ttyS0 rweezy.desktop=1" \
  -nographic \
  -m 512M
```

### With Desktop Session (Graphical Framebuffer)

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

Omit `console=ttyS0`/`-nographic` for the graphical window so the kernel console
uses the framebuffer (`tty0`). The desktop is a framebuffer-console menu, not
X11/Wayland. See [Desktop Session](#desktop-session) for enabling it via
`/etc/rweezy-desktop` and the kernel config requirements.

### QEMU Options Reference

| Option | Description |
|--------|-------------|
| `-kernel` | Path to the kernel image |
| `-initrd` | Path to the initramfs |
| `-drive` | Disk image with virtio interface |
| `-append` | Kernel command line arguments |
| `-m` | Amount of RAM (e.g., `512M`, `1G`) |
| `-netdev user` | User-mode networking (NAT) |
| `-device virtio-net-pci` | Virtio network device |
| `-device virtio-gpu-pci` | Virtio GPU for framebuffer/graphical output |
| `-display gtk` | QEMU graphical window |
| `-nographic` | Disable graphical output |
| `-serial mon:stdio` | Redirect serial console to terminal |
| `-smp` | Number of CPUs (e.g., `-smp 4`) |
| `-enable-kvm` | Enable KVM acceleration (if available) |

### Performance Optimization

```bash
# With KVM acceleration (requires KVM support)
qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw" \
  -enable-kvm \
  -smp 4 \
  -m 1G
```

### Boot Smoke Test

`scripts/boot-smoke-test.sh` boots the built images headlessly, captures the
serial console, and verifies that the expected boot markers appear. It exits
nonzero on timeout or when a marker is missing, so it can be used manually or in
an optional CI job with prebuilt artifacts.

```bash
# Defaults: build/vmlinuz, build/initramfs.cpio.gz, disk/rweezy.img, 90s.
./scripts/boot-smoke-test.sh

# Override inputs and command line.
KERNEL=build/vmlinuz \
INITRD=build/initramfs.cpio.gz \
DISK=disk/rweezy.img \
TIMEOUT=120 \
APPEND="root=/dev/vda rw console=ttyS0" \
./scripts/boot-smoke-test.sh

# Opt in to KVM acceleration.
KVM=1 ./scripts/boot-smoke-test.sh

# Desktop mode: appends rweezy.desktop=1 and expects the desktop markers.
DESKTOP=1 ./scripts/boot-smoke-test.sh
MODE=desktop ./scripts/boot-smoke-test.sh
```

The default `MODE=shell` requires `Welcome to Rweezy`, `Rweezy userspace
started`, `Rweezy ABI:` and a shell prompt. `MODE=desktop` (or `DESKTOP=1`)
appends `rweezy.desktop=1` to the kernel command line unless it is already
present, requires `Starting Rweezy desktop...` and `Rweezy Desktop Menu`, and
does not require the shell prompt; a fallback to the shell fails the check. The
full serial log is kept in a temporary file and printed only when the test fails.

---

## Troubleshooting

### Kernel doesn't boot

- Verify the kernel image exists: `ls -lh build/vmlinuz`
- Check QEMU command line for correct paths
- Ensure `root=/dev/vda rw` is in the `-append` argument
- Try adding `console=ttyS0 console=tty0` for more output

### Root filesystem fails to mount

- Verify the disk image exists: `ls -lh disk/rweezy.img`
- Check the disk image is valid: `file disk/rweezy.img`
- Ensure the disk is formatted as ext4: `blkid disk/rweezy.img`
- The Rust init drops to an emergency shell on failure

### Network doesn't come up

- Verify QEMU includes a network device (`-netdev user` + `-device virtio-net-pci`)
- Check if `eth0` exists: `ip link show`
- Try manual DHCP: `udhcpc -i eth0`
- Check the DHCP script: `cat /usr/share/udhcpc/default.script`

### Desktop session doesn't start

- Verify the trigger: `cat /proc/cmdline | grep rweezy.desktop=1`,
  `ls -l /etc/rweezy-desktop`, or check that `/dev/fb0` exists when relying on
  framebuffer auto-detection
- Confirm the script exists and is executable: `ls -l /usr/bin/rweezy-desktop`
- Check the serial log for `[rweezy-init] desktop requested but ... not found`
  or `[rweezy-init] failed to start ...`
- A blank graphical window usually means the kernel lacks framebuffer/DRM
  support; rebuild with `./build.sh` after checking the `CONFIG_DRM*` and
  `CONFIG_FRAMEBUFFER_CONSOLE` options
- Run `./scripts/boot-smoke-test.sh` (default) or
  `DESKTOP=1 ./scripts/boot-smoke-test.sh` to automate the check

### /proc/rweezy not found

- Ensure `CONFIG_RWEEZY=y` in the kernel config
- Rebuild the kernel after changing the config
- Check the kernel version includes `-rweezy` suffix

### Build fails

- Ensure all dependencies are installed (gcc, make, cpio, gzip, Rust + `rust-src`,
  `bindgen`, `clang`/`libclang`, `libelf-dev`)
- If bindgen cannot find libclang, set `LIBCLANG_PATH` (for example
  `export LIBCLANG_PATH=/usr/lib/llvm-18/lib`)
- If the kernel build reports a missing `gelf.h`, install `libelf-dev`
- Check that source trees exist in `src/linux/` and `src/busybox/`
- Verify sufficient disk space (2+ GB)
- Check compiler output for specific errors

---

## Development Guide

### Making Changes

#### Kernel Modifications

1. Edit source files in `src/linux/`
2. Modify kernel config: `cd src/linux && make menuconfig`
3. Rebuild: `cd src/linux && make -j$(nproc)`
4. Copy new kernel: `cp src/linux/arch/x86/boot/bzImage build/vmlinuz`

#### BusyBox Modifications

1. Edit source files in `src/busybox/`
2. Modify config: `cd src/busybox && make menuconfig`
3. Rebuild: `cd src/busybox && make -j$(nproc)`
4. Reinstall: `cd src/busybox && make CONFIG_PREFIX=../rootfs install`

#### Init Changes

1. Edit `crates/rweezy-init/src/main.rs` (both the initramfs and real-root stages)
2. Rebuild: `./build.sh` (reinstalls `rweezy-init` into rootfs and initramfs)

#### Root Filesystem Changes

1. Modify files in `rootfs/`
2. Note: `rootfs/bin/`, `rootfs/sbin/`, `rootfs/usr/` are generated by BusyBox install
3. Custom files (like `rootfs/usr/share/udhcpc/default.script`) persist across rebuilds

### Testing Changes

The primary testing method is booting in QEMU:

```bash
# Quick rebuild and headless test
./build.sh && qemu-system-x86_64 \
  -kernel build/vmlinuz \
  -initrd build/initramfs.cpio.gz \
  -drive file=disk/rweezy.img,format=raw,if=virtio \
  -append "root=/dev/vda rw console=ttyS0" \
  -nographic \
  -m 512M

# Or run the automated boot check against existing artifacts.
./scripts/boot-smoke-test.sh
```

### Git Workflow

```bash
# Check status
git status

# Stage changes
git add <files>

# Commit
git commit -m "Description of changes"

# View log
git log --oneline
```

### Adding New Features

1. **New kernel component:** Add the source/patch under `kernel/`, then update the kernel patch's `Kconfig` and `Makefile` hunks
2. **New BusyBox applet:** Enable in `src/busybox/.config` via `make menuconfig`
3. **New init behavior:** Extend `crates/rweezy-init/src/main.rs`
4. **New userspace tool:** Add to `rootfs/` or enable in BusyBox config

---

## Directory Reference

| Directory | Description | Generated |
|-----------|-------------|-----------|
| `build/` | Final build outputs | Yes |
| `disk/` | Bootable disk images | Partial |
| `docs/` | Documentation | No |
| `initramfs/` | Initramfs source templates | No |
| `initramfs-build/` | Initramfs staging tree | Yes |
| `iso/` | ISO image output (reserved) | — |
| `kernel/` | Kernel config, Rust `/proc/rweezy` source and patch | No |
| `rootfs/` | Root filesystem overlay | Partial |
| `scripts/` | Helper scripts (e.g. `boot-smoke-test.sh`) | No |
| `src/linux/` | Linux kernel source | Yes (downloaded) |
| `src/busybox/` | BusyBox source | Yes (downloaded) |

Top-level entrypoints: `build.sh` builds the images only; `run.sh` builds when
needed and launches QEMU (serial shell or graphical desktop).
