use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn log(msg: &str) {
    println!("[rweezy] {}", msg);
}
fn ok(msg: &str) {
    println!("[OK] {}", msg);
}
fn warn(msg: &str) {
    eprintln!("[WARNING] {}", msg);
}
fn die(msg: &str) -> ! {
    eprintln!("[ERROR] {}", msg);
    std::process::exit(1);
}

fn run(cmd: &str, args: &[&str], cwd: Option<&Path>) -> Result<(), String> {
    let mut c = Command::new(cmd);
    c.args(args);
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let status = c
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .status()
        .map_err(|e| format!("failed to spawn {}: {}", cmd, e))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("command failed: {} {}", cmd, args.join(" ")))
    }
}

fn run_capture(cmd: &str, args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
    let mut c = Command::new(cmd);
    c.args(args);
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let out = c
        .output()
        .map_err(|e| format!("failed to spawn {}: {}", cmd, e))?;
    if !out.status.success() {
        return Err(format!("command failed: {} {}", cmd, args.join(" ")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn which(name: &str) -> bool {
    env::var_os("PATH")
        .map(|paths| env::split_paths(&paths).any(|p| p.join(name).is_file()))
        .unwrap_or(false)
}

fn require_command(name: &str) {
    if which(name) {
        return;
    }
    let mut msg = format!(
        "Required command not found: {}\n  Install the package that provides `{}` and make sure it is on PATH.",
        name, name
    );
    if let Some(hint) = package_hint(name) {
        msg.push_str("\n  ");
        msg.push_str(hint);
    }
    die(&msg);
}

fn package_hint(name: &str) -> Option<&'static str> {
    match name {
        "bindgen" => Some(
            "Debian/Ubuntu: sudo apt install bindgen | Fedora: sudo dnf install bindgen-cli | or: cargo install bindgen-cli",
        ),
        "clang" => Some("Debian/Ubuntu: sudo apt install clang libclang-dev"),
        "gcc" | "ld" | "make" => Some("Debian/Ubuntu: sudo apt install build-essential"),
        "bison" | "flex" => Some("Debian/Ubuntu: sudo apt install bison flex"),
        "cpio" => Some("Debian/Ubuntu: sudo apt install cpio"),
        "mkfs.ext4" => Some("Debian/Ubuntu: sudo apt install e2fsprogs"),
        "patch" => Some("Debian/Ubuntu: sudo apt install patch"),
        "curl" | "tar" | "gzip" => Some("Debian/Ubuntu: sudo apt install curl tar gzip"),
        _ => None,
    }
}

const LLVM_CONFIG_NAMES: &[&str] = &[
    "llvm-config",
    "llvm-config-23",
    "llvm-config-22",
    "llvm-config-21",
    "llvm-config-20",
    "llvm-config-19",
    "llvm-config-18",
    "llvm-config-17",
    "llvm-config-16",
    "llvm-config-15",
    "llvm-config-14",
];

const LIBCLANG_COMMON_DIRS: &[&str] = &[
    "/usr/lib/x86_64-linux-gnu",
    "/usr/lib/aarch64-linux-gnu",
    "/usr/lib64",
    "/usr/lib",
    "/usr/local/lib",
    "/lib/x86_64-linux-gnu",
    "/usr/local/opt/llvm/lib",
    "/opt/homebrew/opt/llvm/lib",
];

fn find_llvm_config() -> Option<String> {
    for name in LLVM_CONFIG_NAMES {
        if which(name) {
            return Some((*name).to_string());
        }
    }
    for version in 14..=23 {
        let candidate = PathBuf::from(format!("/usr/lib/llvm-{}/bin/llvm-config", version));
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

fn is_libclang_name(name: &str) -> bool {
    if name == "libclang.so" || name == "libclang.dylib" || name.starts_with("libclang.so.") {
        return true;
    }
    match name.strip_prefix("libclang-") {
        Some(rest) => rest
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false),
        None => false,
    }
}

fn dir_has_libclang(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                .any(|name| is_libclang_name(&name))
        })
        .unwrap_or(false)
}

fn libclang_dir_from(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        if dir_has_libclang(path) {
            return Some(path.to_path_buf());
        }
        return None;
    }
    if path.is_file() {
        let name = path.file_name()?.to_str()?;
        if is_libclang_name(name) {
            return path.parent().map(Path::to_path_buf);
        }
    }
    None
}

fn find_libclang_dir() -> Result<PathBuf, String> {
    if let Some(raw) = env::var_os("LIBCLANG_PATH") {
        let path = PathBuf::from(raw);
        if let Some(dir) = libclang_dir_from(&path) {
            return Ok(dir);
        }
        return Err(format!(
            "LIBCLANG_PATH={} does not point to a directory containing libclang (or to the library itself)",
            path.display()
        ));
    }

    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(llvm_config) = find_llvm_config() {
        if let Ok(out) = run_capture(&llvm_config, &["--libdir"], None) {
            let libdir = out.trim();
            if !libdir.is_empty() {
                dirs.push(PathBuf::from(libdir));
            }
        }
    }
    for version in 14..=23 {
        dirs.push(PathBuf::from(format!("/usr/lib/llvm-{}/lib", version)));
    }
    for dir in LIBCLANG_COMMON_DIRS {
        dirs.push(PathBuf::from(dir));
    }
    for dir in &dirs {
        if dir_has_libclang(dir) {
            return Ok(dir.clone());
        }
    }

    // Last resort: ask the dynamic linker cache where libclang lives.
    if let Ok(out) = run_capture("ldconfig", &["-p"], None) {
        for line in out.lines() {
            if let Some((_, path)) = line.rsplit_once("=>") {
                if let Some(dir) = libclang_dir_from(Path::new(path.trim())) {
                    return Ok(dir);
                }
            }
        }
    }

    Err("no libclang shared library was found".to_string())
}

fn rust_src_installed() -> bool {
    if which("rustup") {
        if let Ok(out) = run_capture("rustup", &["component", "list", "--installed"], None) {
            if out
                .lines()
                .filter_map(|line| line.split_whitespace().next())
                .any(|component| component == "rust-src")
            {
                return true;
            }
        }
    }

    // Fallback for non-rustup toolchains: look for the rust-src payload.
    if let Ok(sysroot) = run_capture("rustc", &["--print", "sysroot"], None) {
        let core_lib =
            PathBuf::from(sysroot.trim()).join("lib/rustlib/src/rust/library/core/src/lib.rs");
        if core_lib.is_file() {
            return true;
        }
    }
    false
}

fn require_rust_src() {
    if rust_src_installed() {
        return;
    }
    die(
        "Rust-for-Linux requires the Rust core sources (`rust-src`), but they were not found.\n  \
         Install the component for the active toolchain:\n    rustup component add rust-src\n  \
         Verify with:\n    rustup component list --installed | grep rust-src\n  \
         (The kernel looks for core sources under `$(rustc --print sysroot)/lib/rustlib/src/rust/library`.)",
    );
}

fn check_libclang() {
    match find_libclang_dir() {
        Ok(dir) => {
            // Normalize LIBCLANG_PATH to the directory bindgen expects. This also
            // repairs the case where the user pointed it at libclang.so itself.
            let had_env = env::var_os("LIBCLANG_PATH").is_some();
            env::set_var("LIBCLANG_PATH", &dir);
            if had_env {
                log(&format!("Using libclang from {}", dir.display()));
            } else {
                log(&format!(
                    "Using libclang from {} (exported as LIBCLANG_PATH)",
                    dir.display()
                ));
            }
        }
        Err(reason) => {
            let mut msg = format!(
                "bindgen cannot locate libclang, which is required by the kernel Rust component.\n  {}",
                reason
            );
            if find_llvm_config().is_none() {
                msg.push_str(
                    "\n  No `llvm-config` (or versioned llvm-config-23/22/21/20/19/18/17/16/15/14) was found on PATH or in common LLVM install directories.",
                );
            }
            msg.push_str(
                "\n  Fix this by installing libclang/LLVM development files:\n    \
                 Debian/Ubuntu: sudo apt install libclang-dev llvm-dev\n    \
                 Fedora:        sudo dnf install clang-devel llvm-devel\n    \
                 Arch:          sudo pacman -S clang llvm\n  \
                 Or point LIBCLANG_PATH at the directory containing libclang.so:\n    \
                 export LIBCLANG_PATH=/usr/lib/llvm-18/lib",
            );
            die(&msg);
        }
    }
}

fn find_header(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for var in ["CPATH", "C_INCLUDE_PATH"] {
        if let Some(value) = env::var_os(var) {
            dirs.extend(env::split_paths(&value));
        }
    }
    for dir in [
        "/usr/include",
        "/usr/local/include",
        "/usr/include/x86_64-linux-gnu",
        "/usr/include/aarch64-linux-gnu",
        "/usr/local/opt/llvm/include",
        "/opt/homebrew/include",
    ] {
        dirs.push(PathBuf::from(dir));
    }
    dirs.into_iter()
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

fn config_value<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    contents.lines().find_map(|line| {
        line.trim()
            .strip_prefix(key)
            .and_then(|rest| rest.strip_prefix('='))
            .map(str::trim)
    })
}

fn config_enabled(contents: &str, key: &str) -> bool {
    matches!(config_value(contents, key), Some("y") | Some("m"))
}

#[derive(Clone, Copy, Debug)]
struct KernelConfig {
    rust: bool,
    rweezy: bool,
    objtool: bool,
    unwind_orc: bool,
}

impl KernelConfig {
    fn from_contents(contents: &str) -> Self {
        Self {
            rust: config_enabled(contents, "CONFIG_RUST"),
            rweezy: config_enabled(contents, "CONFIG_RWEEZY"),
            objtool: config_enabled(contents, "CONFIG_OBJTOOL"),
            unwind_orc: config_enabled(contents, "CONFIG_UNWINDER_ORC"),
        }
    }

    fn from_file(path: &Path) -> Option<Self> {
        fs::read_to_string(path)
            .ok()
            .map(|contents| Self::from_contents(&contents))
    }

    fn detect(p: &Paths) -> Self {
        // The config that will actually be installed takes priority.
        let rweezy_cfg = p.root.join("kernel/rweezy.config");
        if let Some(config) = Self::from_file(&rweezy_cfg) {
            return config;
        }
        if let Some(config) = Self::from_file(&p.kernel.join(".config")) {
            return config;
        }

        // No config available yet: assume the kernel Rust component is wanted
        // (the repository enables it) and that objtool is part of the default
        // x86_64 configuration.
        Self {
            rust: true,
            rweezy: true,
            objtool: true,
            unwind_orc: false,
        }
    }

    fn rust_required(&self) -> bool {
        self.rust || self.rweezy
    }
}

fn ensure_libelf_headers(config: &KernelConfig) {
    if !config.objtool && !config.unwind_orc {
        return;
    }
    if find_header("gelf.h").is_some() {
        return;
    }
    let feature = match (config.objtool, config.unwind_orc) {
        (true, true) => "CONFIG_OBJTOOL and CONFIG_UNWINDER_ORC",
        (true, false) => "CONFIG_OBJTOOL",
        (false, true) => "CONFIG_UNWINDER_ORC",
        (false, false) => unreachable!(),
    };
    die(&format!(
        "Kernel configuration enables {}, but libelf development headers (gelf.h) were not found.\n  \
         The kernel build tools (objtool/ORC unwinder) need these headers.\n  \
         Debian/Ubuntu: sudo apt install libelf-dev\n  \
         Fedora:        sudo dnf install elfutils-libelf-devel\n  \
         Arch:          sudo pacman -S libelf\n  \
         Alternatively set CPATH or C_INCLUDE_PATH to the directory containing gelf.h.",
        feature
    ));
}

fn verify_kernel_config(p: &Paths, expected: &KernelConfig, phase: &str) {
    if !expected.rust && !expected.rweezy {
        return;
    }

    let path = p.kernel.join(".config");
    let contents = fs::read_to_string(&path).unwrap_or_else(|e| {
        die(&format!(
            "Failed to read kernel configuration {} {}: {}",
            path.display(),
            phase,
            e
        ))
    });
    let actual = KernelConfig::from_contents(&contents);
    let mut missing = Vec::new();
    if expected.rust && !actual.rust {
        missing.push("CONFIG_RUST");
    }
    if expected.rweezy && !actual.rweezy {
        missing.push("CONFIG_RWEEZY");
    }
    if missing.is_empty() {
        return;
    }

    die(&format!(
        "Kernel configuration lost {} {}.\n  \
         Kconfig drops these options when the Rust-for-Linux prerequisites are unavailable;\n  \
         CONFIG_RWEEZY also depends on CONFIG_RUST.\n  \
         Check the following and re-run the build:\n    \
         - rust-src:  rustup component add rust-src\n    \
         - bindgen:   install bindgen (distro package) or `cargo install bindgen-cli`\n    \
         - libclang:  install libclang-dev/llvm-dev, or set LIBCLANG_PATH to the directory containing libclang.so\n    \
         - toolchain: use a rustc version supported by this kernel\n  \
         Inspect {} and search for CONFIG_RUST_IS_AVAILABLE for the exact reason.",
        missing.join(" and "),
        phase,
        path.display()
    ));
}

fn mkdir_p(p: &Path) {
    if let Err(e) = fs::create_dir_all(p) {
        die(&format!("mkdir {}: {}", p.display(), e));
    }
}

fn rm_rf(p: &Path) {
    if !p.exists() {
        return;
    }
    if p.is_dir() {
        if let Err(e) = fs::remove_dir_all(p) {
            die(&format!("rm -rf {}: {}", p.display(), e));
        }
    } else if let Err(e) = fs::remove_file(p) {
        die(&format!("rm {}: {}", p.display(), e));
    }
}

fn copy_file(src: &Path, dst: &Path) {
    if let Some(parent) = dst.parent() {
        mkdir_p(parent);
    }
    if let Err(e) = fs::copy(src, dst) {
        die(&format!(
            "copy {} -> {}: {}",
            src.display(),
            dst.display(),
            e
        ));
    }
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        mkdir_p(parent);
    }
    if let Err(e) = fs::write(path, content) {
        die(&format!("write {}: {}", path.display(), e));
    }
}

fn chmod_x(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = match fs::metadata(path) {
        Ok(m) => m.permissions(),
        Err(e) => die(&format!("stat {}: {}", path.display(), e)),
    };
    let mode = perms.mode() | 0o111;
    perms.set_mode(mode);
    if let Err(e) = fs::set_permissions(path, perms) {
        die(&format!("chmod {}: {}", path.display(), e));
    }
}

fn symlink_force(target: &str, link: &Path) {
    if link.exists() || link.symlink_metadata().is_ok() {
        let _ = fs::remove_file(link);
    }
    if let Some(parent) = link.parent() {
        mkdir_p(parent);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        if let Err(e) = symlink(target, link) {
            die(&format!("symlink {} -> {}: {}", link.display(), target, e));
        }
    }
}

fn jobs() -> String {
    env::var("JOBS")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            run_capture("nproc", &[], None)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "1".to_string())
        })
}

fn file_has(path: &Path, needle: &str) -> bool {
    fs::read_to_string(path)
        .map(|s| s.contains(needle))
        .unwrap_or(false)
}

fn download_with_fallback(output: &Path, urls: &[&str]) {
    if let Some(parent) = output.parent() {
        mkdir_p(parent);
    }
    for url in urls {
        println!("[download] Trying {}", url);
        let _ = fs::remove_file(output);
        let status = Command::new("curl")
            .args([
                "-fL",
                "--retry",
                "5",
                "--retry-all-errors",
                "--retry-delay",
                "2",
                "--connect-timeout",
                "20",
                "--max-time",
                "0",
                "--http1.1",
                "--proto",
                "=https",
                "--tlsv1.2",
                "-o",
            ])
            .arg(output)
            .arg(url)
            .stdin(std::process::Stdio::inherit())
            .stdout(std::process::Stdio::inherit())
            .stderr(std::process::Stdio::inherit())
            .status();
        match status {
            Ok(s) if s.success() && output.metadata().map(|m| m.len() > 0).unwrap_or(false) => {
                ok(&format!(
                    "Downloaded {}",
                    output.file_name().unwrap_or_default().to_string_lossy()
                ));
                return;
            }
            _ => {}
        }
        warn(&format!("Download failed: {}", url));
    }
    die(&format!(
        "Failed to download: {}",
        output.file_name().unwrap_or_default().to_string_lossy()
    ));
}

struct Paths {
    root: PathBuf,
    kernel: PathBuf,
    busybox: PathBuf,
    rootfs: PathBuf,
    initramfs_src: PathBuf,
    initramfs_build: PathBuf,
    build: PathBuf,
    disk_dir: PathBuf,
    kernel_tarball: PathBuf,
    busybox_tarball: PathBuf,
    disk_img: PathBuf,
}

impl Paths {
    fn new() -> Self {
        let root = env::var("RWEEZY_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| env::current_dir().expect("cwd"));
        let src = root.join("src");
        Self {
            kernel: src.join("linux"),
            busybox: src.join("busybox"),
            rootfs: root.join("rootfs"),
            initramfs_src: root.join("initramfs"),
            initramfs_build: root.join("initramfs-build"),
            build: root.join("build"),
            disk_dir: root.join("disk"),
            kernel_tarball: src.join("linux-7.2.tar.xz"),
            busybox_tarball: src.join("busybox-1.38.0.tar.bz2"),
            disk_img: root.join("disk/rweezy.img"),
            root,
        }
    }
}

fn check_dependencies(p: &Paths) {
    log("Checking host dependencies...");
    let tools = [
        "curl",
        "tar",
        "patch",
        "make",
        "gcc",
        "ld",
        "bison",
        "flex",
        "cpio",
        "gzip",
        "mkfs.ext4",
        "truncate",
        "sed",
        "grep",
        "find",
        "cargo",
        "rustc",
        "bindgen",
        "clang",
    ];
    for t in tools {
        require_command(t);
    }

    let config = KernelConfig::detect(p);
    if config.rust_required() {
        log("Kernel Rust component enabled; checking Rust-for-Linux prerequisites...");
        require_rust_src();
        check_libclang();
    } else {
        log("Kernel Rust component disabled in config; skipping rust-src/libclang checks.");
    }
    ensure_libelf_headers(&config);

    ok("Host dependencies available");
}

fn bootstrap_linux(p: &Paths) {
    mkdir_p(&p.root.join("src"));
    if p.kernel.join("Makefile").is_file() {
        log("Existing Linux kernel source detected.");
    } else {
        log("Linux kernel source not found.");
        log("Downloading Linux 7.2 source...");
        download_with_fallback(
            &p.kernel_tarball,
            &[
                "https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-7.2.tar.xz",
                "https://mirrors.edge.kernel.org/pub/linux/kernel/v7.x/linux-7.2.tar.xz",
            ],
        );
        rm_rf(&p.kernel);
        run(
            "tar",
            &[
                "-xf",
                p.kernel_tarball.to_str().unwrap(),
                "-C",
                p.root.join("src").to_str().unwrap(),
            ],
            None,
        )
        .unwrap_or_else(|e| {
            die(&format!(
                "Failed to extract Linux source archive {}: {}",
                p.kernel_tarball.display(),
                e
            ))
        });
        // detect extracted dir
        let listing = run_capture("tar", &["-tf", p.kernel_tarball.to_str().unwrap()], None)
            .unwrap_or_else(|e| {
                die(&format!(
                    "Failed to inspect Linux source archive {}: {}",
                    p.kernel_tarball.display(),
                    e
                ))
            });
        let first = listing.lines().next().unwrap_or("");
        let top = first.split('/').next().unwrap_or("");
        if top.is_empty() {
            die(&format!(
                "Kernel archive extraction failed: {} does not contain a top-level source directory.",
                p.kernel_tarball.display()
            ));
        }
        let extracted = p.root.join("src").join(top);
        if !extracted.is_dir() {
            die(&format!(
                "Kernel archive extraction failed: expected directory {} was not created.",
                extracted.display()
            ));
        }
        fs::rename(&extracted, &p.kernel).unwrap_or_else(|e| {
            die(&format!(
                "Failed to move extracted kernel source {} -> {}: {}",
                extracted.display(),
                p.kernel.display(),
                e
            ))
        });
        ok("Linux source extracted");
    }

    if !p.kernel.join("Makefile").is_file() {
        die(&format!(
            "Invalid kernel source tree: {}",
            p.kernel.display()
        ));
    }

    let patch = p.root.join("kernel/rweezy.patch");
    if patch.is_file() {
        log("Checking Rweezy kernel patch...");
        let has_kconfig = file_has(&p.kernel.join("fs/proc/Kconfig"), "config RWEEZY");
        let has_make = file_has(&p.kernel.join("fs/proc/Makefile"), "rweezy.o");
        let has_rs = p.kernel.join("fs/proc/rweezy.rs").is_file();
        let has_c = p.kernel.join("fs/proc/rweezy.c").is_file();
        let has_rust_dep = file_has(&p.kernel.join("fs/proc/Kconfig"), "depends on RUST");
        if has_kconfig && has_make && has_rs && has_rust_dep {
            if has_c {
                log("Removing stale C rweezy implementation...");
                let _ = fs::remove_file(p.kernel.join("fs/proc/rweezy.c"));
            }
            ok("Rweezy kernel patch already applied");
        } else {
            // Remove stale C implementation before re-applying Rust patch.
            if has_c {
                log("Removing old C rweezy implementation before Rust migration...");
                let _ = fs::remove_file(p.kernel.join("fs/proc/rweezy.c"));
            }
            log("Applying Rweezy kernel patch...");
            let patch_file = fs::File::open(&patch).unwrap_or_else(|e| {
                die(&format!(
                    "Failed to open Rweezy kernel patch {}: {}",
                    patch.display(),
                    e
                ))
            });
            let status = Command::new("patch")
                .args(["-p1"])
                .stdin(patch_file)
                .current_dir(&p.kernel)
                .stdout(std::process::Stdio::inherit())
                .stderr(std::process::Stdio::inherit())
                .status()
                .unwrap_or_else(|e| die(&format!("Failed to run `patch`: {}", e)));
            if !status.success() {
                die(&format!(
                    "Failed to apply Rweezy kernel patch {}.\n  \
                     The kernel source may be already patched, locally modified, or from a different Linux version.\n  \
                     Inspect the rejected hunks with:\n    \
                     (cd {} && patch -p1 --dry-run < {})\n  \
                     If the tree is stale, remove it and re-run so it is re-extracted.",
                    patch.display(),
                    p.kernel.display(),
                    patch.display()
                ));
            }
            ok("Rweezy kernel patch applied");
        }
    } else {
        warn("No kernel/rweezy.patch found.");
    }

    // Safety checks
    let rweezy_rs_src = p.root.join("kernel/rweezy.rs");
    let rweezy_rs_dst = p.kernel.join("fs/proc/rweezy.rs");
    if !rweezy_rs_dst.is_file() && rweezy_rs_src.is_file() {
        log("Installing rweezy.rs...");
        copy_file(&rweezy_rs_src, &rweezy_rs_dst);
    }
    // Ensure stale C file does not conflict
    let stale_c = p.kernel.join("fs/proc/rweezy.c");
    if stale_c.is_file() && rweezy_rs_dst.is_file() {
        let _ = fs::remove_file(&stale_c);
    }
    if !rweezy_rs_dst.is_file() {
        die(&format!(
            "Rweezy Rust proc implementation is missing: {}\n  \
             Ensure kernel/rweezy.rs exists, or that kernel/rweezy.patch applies cleanly to the kernel source.",
            rweezy_rs_dst.display()
        ));
    }
    let makefile = p.kernel.join("fs/proc/Makefile");
    if !file_has(&makefile, "rweezy.o") {
        log("Adding Rweezy object to proc Makefile...");
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(&makefile)
            .unwrap_or_else(|e| {
                die(&format!(
                    "Failed to open {} to register the Rweezy object: {}",
                    makefile.display(),
                    e
                ))
            });
        writeln!(f, "proc-$(CONFIG_RWEEZY) += rweezy.o").unwrap_or_else(|e| {
            die(&format!(
                "Failed to update {} with the Rweezy object rule: {}",
                makefile.display(),
                e
            ))
        });
    }

    // version suffix
    write_file(&p.kernel.join("localversion-rweezy"), "-rweezy\n");

    // config
    let cfg = p.root.join("kernel/rweezy.config");
    let expected = if cfg.is_file() {
        log("Installing Rweezy kernel configuration...");
        copy_file(&cfg, &p.kernel.join(".config"));
        KernelConfig::from_file(&cfg).unwrap_or_else(|| {
            die(&format!(
                "Failed to read Rweezy kernel configuration {}",
                cfg.display()
            ))
        })
    } else if !p.kernel.join(".config").is_file() {
        log("No kernel configuration found.");
        log("Generating default x86_64 configuration...");
        run("make", &["x86_64_defconfig"], Some(&p.kernel)).unwrap_or_else(|e| {
            die(&format!(
                "Failed to generate default kernel configuration (`make x86_64_defconfig`): {}",
                e
            ))
        });
        KernelConfig::detect(p)
    } else {
        KernelConfig::detect(p)
    };

    log("Updating kernel configuration...");
    run("make", &["olddefconfig"], Some(&p.kernel)).unwrap_or_else(|e| {
        die(&format!(
            "Failed to update kernel configuration (`make olddefconfig`) in {}: {}\n  \
             Check that the toolchain, headers, and Rust-for-Linux prerequisites are installed.",
            p.kernel.display(),
            e
        ))
    });
    verify_kernel_config(p, &expected, "after `make olddefconfig`");
    ok("Kernel configuration ready");
}

fn bootstrap_busybox(p: &Paths) {
    if p.busybox.join("Makefile").is_file() {
        log("Existing BusyBox source detected.");
        return;
    }
    mkdir_p(&p.root.join("src"));
    log("BusyBox source not found.");
    log("Downloading BusyBox 1.38.0...");
    download_with_fallback(
        &p.busybox_tarball,
        &[
            "https://busybox.net/downloads/busybox-1.38.0.tar.bz2",
            "https://www.busybox.net/downloads/busybox-1.38.0.tar.bz2",
        ],
    );
    rm_rf(&p.busybox);
    run(
        "tar",
        &[
            "-xf",
            p.busybox_tarball.to_str().unwrap(),
            "-C",
            p.root.join("src").to_str().unwrap(),
        ],
        None,
    )
    .unwrap_or_else(|e| die(&e));
    let listing = run_capture("tar", &["-tjf", p.busybox_tarball.to_str().unwrap()], None)
        .unwrap_or_else(|e| die(&e));
    let first = listing.lines().next().unwrap_or("");
    let top = first.split('/').next().unwrap_or("");
    let extracted = p.root.join("src").join(top);
    if !extracted.is_dir() {
        die("BusyBox archive extraction failed.");
    }
    fs::rename(&extracted, &p.busybox)
        .unwrap_or_else(|e| die(&format!("move busybox source: {}", e)));

    run("make", &["defconfig"], Some(&p.busybox)).unwrap_or_else(|e| die(&e));
    // Enable static
    let config = p.busybox.join(".config");
    if p.busybox.join("scripts/config").is_file() {
        let _ = run("scripts/config", &["--enable", "STATIC"], Some(&p.busybox));
    } else if config.is_file() {
        let s = fs::read_to_string(&config).unwrap_or_default();
        let s = s.replace("# CONFIG_STATIC is not set", "CONFIG_STATIC=y");
        fs::write(&config, s).unwrap();
    }
    // disable TC
    if config.is_file() {
        let s = fs::read_to_string(&config).unwrap_or_default();
        let s = s.replace("CONFIG_TC=y", "# CONFIG_TC is not set");
        fs::write(&config, s).unwrap();
    }
    // oldconfig (accept defaults)
    let status = Command::new("sh")
        .args(["-c", "yes '' | make oldconfig"])
        .current_dir(&p.busybox)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .status();
    match status {
        Ok(s) if s.success() => {}
        _ => {
            warn("busybox oldconfig had issues; continuing");
        }
    }

    ok("BusyBox configuration ready");
}

fn rweezy_init_bin(p: &Paths) -> PathBuf {
    // Prefer a statically-linked target build when present.
    let target = p
        .root
        .join("target/x86_64-unknown-linux-gnu/release/rweezy-init");
    if target.is_file() {
        return target;
    }
    p.root.join("target/release/rweezy-init")
}

fn build_rweezy_init(p: &Paths) {
    log("Building rweezy-init (Rust, static)...");
    // Build a static-pie binary so it can run as PID 1 in a minimal rootfs without glibc.
    let mut cmd = Command::new("cargo");
    cmd.args([
        "build",
        "--release",
        "-p",
        "rweezy-init",
        "--target",
        "x86_64-unknown-linux-gnu",
    ]);
    cmd.current_dir(&p.root);
    cmd.env("RUSTFLAGS", "-C target-feature=+crt-static");
    let status = cmd
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .status()
        .unwrap_or_else(|e| die(&format!("failed to spawn cargo: {}", e)));
    if !status.success() {
        warn("Static target build failed; falling back to host release build");
        run(
            "cargo",
            &["build", "--release", "-p", "rweezy-init"],
            Some(&p.root),
        )
        .unwrap_or_else(|e| die(&e));
    }
    let bin = rweezy_init_bin(p);
    if !bin.is_file() {
        die("rweezy-init binary not found after build");
    }
    ok(&format!("rweezy-init built: {}", bin.display()));
}

fn build_kernel(p: &Paths) {
    println!();
    println!("[1/6] Building Linux kernel...");
    let makefile = p.kernel.join("Makefile");
    if !makefile.is_file() {
        die(&format!(
            "Kernel source is missing or incomplete: {} was not found.",
            makefile.display()
        ));
    }

    let expected = KernelConfig::detect(p);
    verify_kernel_config(p, &expected, "before kernel build");
    if let Some(actual) = KernelConfig::from_file(&p.kernel.join(".config")) {
        ensure_libelf_headers(&actual);
    }

    let j = jobs();
    log(&format!("Kernel source: {}", p.kernel.display()));
    log(&format!("Build jobs: {}", j));
    run("make", &["-j", &j, "bzImage"], Some(&p.kernel)).unwrap_or_else(|e| {
        die(&format!(
            "Kernel build failed: {}\n  \
             If the error mentions Rust, bindgen, or libclang, verify the Rust-for-Linux prerequisites:\n    \
             - rust-src:  rustup component add rust-src\n    \
             - bindgen:   install the bindgen package or `cargo install bindgen-cli`\n    \
             - libclang:  install libclang-dev/llvm-dev and/or set LIBCLANG_PATH\n    \
             - headers:   install libelf-dev (gelf.h) when CONFIG_OBJTOOL/CONFIG_UNWINDER_ORC is enabled\n  \
             Also verify CONFIG_RUST/CONFIG_RWEEZY are still enabled in {}.",
            e,
            p.kernel.join(".config").display()
        ))
    });
    let bz = p.kernel.join("arch/x86/boot/bzImage");
    if !bz.is_file() {
        die(&format!(
            "Kernel build completed but bzImage was not produced at {}.\n  \
             Check the build output above for errors or a misconfigured kernel.",
            bz.display()
        ));
    }
    mkdir_p(&p.build);
    copy_file(&bz, &p.build.join("vmlinuz"));
    ok("Kernel built successfully");
}

fn build_busybox(p: &Paths) {
    println!();
    println!("[2/6] Building BusyBox...");
    let j = jobs();
    run("make", &["-j", &j], Some(&p.busybox)).unwrap_or_else(|e| die(&e));
    ok("BusyBox built successfully");
}

fn prepare_rootfs(p: &Paths) {
    println!();
    println!("[3/6] Preparing root filesystem...");
    mkdir_p(&p.rootfs);
    let prefix = format!("CONFIG_PREFIX={}", p.rootfs.display());
    run("make", &[&prefix, "install"], Some(&p.busybox)).unwrap_or_else(|e| die(&e));

    // Install our Rust init as /init (and keep busybox init available)
    let rweezy_init = rweezy_init_bin(p);
    if rweezy_init.is_file() {
        copy_file(&rweezy_init, &p.rootfs.join("init"));
        chmod_x(&p.rootfs.join("init"));
        // mark real root
        write_file(&p.rootfs.join("etc/rweezy.realroot"), "rweezy\n");
    } else {
        warn("rweezy-init binary missing; leaving existing rootfs/init");
    }

    // Ensure udhcpc script exists
    let udhcpc_dir = p.rootfs.join("usr/share/udhcpc");
    mkdir_p(&udhcpc_dir);
    let script = udhcpc_dir.join("default.script");
    if !script.exists() {
        // provide a minimal udhcpc script
        let content = r#"#!/bin/sh
# udhcpc script edited by Tim Riker <Tim@Rikers.org>
# minimal for Rweezy OS
RESOLV_CONF="/etc/resolv.conf"
[ -e $RESOLV_CONF ] || touch $RESOLV_CONF
[ -n "$broadcast" ] && BROADCAST="broadcast $broadcast"
[ -n "$subnet" ] && NETMASK="netmask $subnet"
case "$1" in
  deconfig)
    /sbin/ip addr flush dev $interface
    ;;
  renew|bound)
    /sbin/ip addr flush dev $interface
    /sbin/ip addr add $ip/$mask dev $interface $BROADCAST
    if [ -n "$router" ]; then
      while /sbin/ip route del default dev $interface 2>/dev/null; do :; done
      for i in $router; do
        /sbin/ip route add default via $i dev $interface
      done
    fi
    echo -n > $RESOLV_CONF
    [ -n "$domain" ] && echo "search $domain" >> $RESOLV_CONF
    for i in $dns; do
      echo "nameserver $i" >> $RESOLV_CONF
    done
    ;;
esac
exit 0
"#;
        write_file(&script, content);
        chmod_x(&script);
    }

    ok("Root filesystem prepared");
}

fn prepare_initramfs(p: &Paths) {
    println!();
    println!("[4/6] Preparing initramfs...");
    if !p.initramfs_src.join("init").is_file() {
        warn("Missing initramfs/init (legacy); will use Rust init binary");
    }
    rm_rf(&p.initramfs_build);
    for d in ["bin", "dev", "proc", "sys", "run", "tmp", "newroot"] {
        mkdir_p(&p.initramfs_build.join(d));
    }
    // Busybox for rescue/tools inside initramfs
    let bb_src = p.rootfs.join("bin/busybox");
    if !bb_src.is_file() {
        die("rootfs/bin/busybox missing; build busybox first");
    }
    copy_file(&bb_src, &p.initramfs_build.join("bin/busybox"));
    for applet in [
        "sh",
        "mount",
        "switch_root",
        "cttyhack",
        "setsid",
        "sleep",
        "mkdir",
        "ip",
        "udhcpc",
    ] {
        symlink_force("busybox", &p.initramfs_build.join("bin").join(applet));
    }
    // Install Rust init as /init
    let rweezy_init = rweezy_init_bin(p);
    if rweezy_init.is_file() {
        copy_file(&rweezy_init, &p.initramfs_build.join("init"));
    } else {
        // fallback to shell script
        copy_file(
            &p.initramfs_src.join("init"),
            &p.initramfs_build.join("init"),
        );
    }
    chmod_x(&p.initramfs_build.join("init"));
    ok("Initramfs prepared");
}

fn create_initramfs(p: &Paths) {
    println!();
    println!("[5/6] Creating initramfs...");
    mkdir_p(&p.build);
    let out = p.build.join("initramfs.cpio.gz");
    // find . -print0 | cpio --null -ov --format=newc | gzip -9 > out
    let cmd = format!(
        "set -euo pipefail; cd '{}' && find . -print0 | cpio --null -ov --format=newc | gzip -9 > '{}'",
        p.initramfs_build.display(),
        out.display()
    );
    run("bash", &["-c", &cmd], None).unwrap_or_else(|e| die(&e));
    if !out.is_file() || out.metadata().map(|m| m.len() == 0).unwrap_or(true) {
        die("Initramfs creation failed.");
    }
    ok("Initramfs created");
}

fn create_disk_image(p: &Paths) {
    println!();
    println!("[6/6] Creating disk image...");
    mkdir_p(&p.disk_dir);
    let _ = fs::remove_file(&p.disk_img);
    run(
        "truncate",
        &["-s", "512M", p.disk_img.to_str().unwrap()],
        None,
    )
    .unwrap_or_else(|e| die(&e));
    run(
        "mkfs.ext4",
        &[
            "-L",
            "RWEEZY",
            "-F",
            "-d",
            p.rootfs.to_str().unwrap(),
            p.disk_img.to_str().unwrap(),
        ],
        None,
    )
    .unwrap_or_else(|e| die(&e));
    if !p.disk_img.is_file() || p.disk_img.metadata().map(|m| m.len() == 0).unwrap_or(true) {
        die("Disk image creation failed.");
    }
    ok("Disk image created");
}

fn human_size(p: &Path) -> String {
    fs::metadata(p)
        .map(|m| {
            let b = m.len() as f64;
            if b >= 1024.0 * 1024.0 {
                format!("{:.1}M", b / 1024.0 / 1024.0)
            } else if b >= 1024.0 {
                format!("{:.1}K", b / 1024.0)
            } else {
                format!("{}B", b as u64)
            }
        })
        .unwrap_or_else(|_| "?".into())
}

fn build_summary(p: &Paths) {
    println!();
    println!("================================");
    println!("       Build complete!");
    println!("================================");
    println!();
    println!("Kernel:");
    println!(
        "  {} {}",
        p.build.join("vmlinuz").display(),
        human_size(&p.build.join("vmlinuz"))
    );
    println!();
    println!("Initramfs:");
    println!(
        "  {} {}",
        p.build.join("initramfs.cpio.gz").display(),
        human_size(&p.build.join("initramfs.cpio.gz"))
    );
    println!();
    println!("Disk Image:");
    println!("  {} {}", p.disk_img.display(), human_size(&p.disk_img));
    println!();
    println!("Rweezy OS build finished successfully!");
}

fn cmd_build() {
    let p = Paths::new();
    println!("================================");
    println!("       Rweezy Build System");
    println!("       (Rust orchestrator)");
    println!("================================");
    check_dependencies(&p);
    mkdir_p(&p.build);
    bootstrap_linux(&p);
    bootstrap_busybox(&p);
    build_rweezy_init(&p);
    build_kernel(&p);
    build_busybox(&p);
    prepare_rootfs(&p);
    prepare_initramfs(&p);
    create_initramfs(&p);
    create_disk_image(&p);
    build_summary(&p);
}

fn cmd_init_build() {
    let p = Paths::new();
    check_dependencies_minimal();
    build_rweezy_init(&p);
    ok("rweezy-init build complete");
}

fn check_dependencies_minimal() {
    for t in ["cargo", "rustc"] {
        require_command(t);
    }
}

fn usage() {
    println!("rweezy-build - Rweezy OS build orchestrator (Rust)");
    println!();
    println!("Usage:");
    println!("  rweezy-build build        Build everything (kernel, busybox, init, images)");
    println!("  rweezy-build init         Build only the Rust rweezy-init binary");
    println!("  rweezy-build help         Show this help");
    println!();
    println!("Env:");
    println!("  RWEEZY_ROOT   Project root (default: current directory)");
    println!("  JOBS          Parallel build jobs (default: nproc)");
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("build") => {
            cmd_build();
            ExitCode::SUCCESS
        }
        Some("init") => {
            cmd_init_build();
            ExitCode::SUCCESS
        }
        Some("help") | Some("-h") | Some("--help") | None => {
            usage();
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("unknown command: {}", other);
            usage();
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_enabled_matches_exact_keys_only() {
        let contents = "\
CONFIG_RUST=y
CONFIG_RUSTC_HAS_SPAN_FILE=y
# CONFIG_RWEEZY is not set
CONFIG_OBJTOOL=m
";
        assert!(config_enabled(contents, "CONFIG_RUST"));
        assert!(!config_enabled(contents, "CONFIG_RWEEZY"));
        assert!(config_enabled(contents, "CONFIG_OBJTOOL"));
        assert!(!config_enabled(contents, "CONFIG_UNWINDER_ORC"));
    }

    #[test]
    fn kernel_config_parses_relevant_flags() {
        let contents = "\
CONFIG_RUST=y
CONFIG_RWEEZY=y
# CONFIG_OBJTOOL is not set
CONFIG_UNWINDER_ORC=y
";
        let config = KernelConfig::from_contents(contents);
        assert!(config.rust_required());
        assert!(!config.objtool);
        assert!(config.unwind_orc);
    }

    #[test]
    fn libclang_names_exclude_cpp_library() {
        assert!(is_libclang_name("libclang.so"));
        assert!(is_libclang_name("libclang.so.18"));
        assert!(is_libclang_name("libclang-21.so.21"));
        assert!(!is_libclang_name("libclang-cpp.so.22.1"));
        assert!(!is_libclang_name("libelf.so"));
    }
}
