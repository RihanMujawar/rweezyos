use std::ffi::CString;
use std::fs;
use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::thread;
use std::time::Duration;

const HOSTNAME: &str = "rweezy";

/// Common locations for the BusyBox udhcpc lease script.
const DHCP_SCRIPTS: [&str; 2] = [
    "/usr/share/udhcpc/default.script",
    "/etc/udhcpc/default.script",
];

fn log(msg: &str) {
    println!("{}", msg);
    let _ = io::stdout().flush();
}

fn warn(msg: &str) {
    eprintln!("{}", msg);
    let _ = io::stderr().flush();
}

fn path_exists(p: &str) -> bool {
    Path::new(p).exists()
}

fn mkdir_p(p: &str) {
    let _ = fs::create_dir_all(p);
}

fn ensure_dir(p: &str) {
    if let Err(e) = fs::create_dir_all(p) {
        warn(&format!("[rweezy-init] could not create {}: {}", p, e));
    }
}

fn mount(
    dev: &str,
    target: &str,
    fstype: &str,
    flags: libc::c_ulong,
    data: Option<&str>,
) -> io::Result<()> {
    mkdir_p(target);
    let dev_c = CString::new(dev).unwrap();
    let target_c = CString::new(target).unwrap();
    let fs_c = CString::new(fstype).unwrap();
    let data_c = data.map(|d| CString::new(d).unwrap());
    let data_ptr = data_c
        .as_ref()
        .map(|c| c.as_ptr() as *const libc::c_void)
        .unwrap_or(std::ptr::null());
    let rc = unsafe {
        libc::mount(
            dev_c.as_ptr(),
            target_c.as_ptr(),
            fs_c.as_ptr(),
            flags,
            data_ptr,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn mount_move(src: &str, target: &str) -> io::Result<()> {
    let src_c = CString::new(src).unwrap();
    let target_c = CString::new(target).unwrap();
    let rc = unsafe {
        libc::mount(
            src_c.as_ptr(),
            target_c.as_ptr(),
            std::ptr::null(),
            libc::MS_MOVE,
            std::ptr::null(),
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Extract the mount target from a line in /proc/mounts.
fn mount_entry_target(line: &str) -> Option<&str> {
    let mut fields = line.split_whitespace();
    fields.next()?; // source/device
    fields.next() // target
}

fn mounts_contain(contents: &str, target: &str) -> bool {
    contents
        .lines()
        .filter_map(mount_entry_target)
        .any(|entry_target| entry_target == target)
}

fn is_mounted(target: &str) -> bool {
    for path in ["/proc/mounts", "/proc/self/mounts"] {
        if let Ok(contents) = fs::read_to_string(path) {
            return mounts_contain(&contents, target);
        }
    }
    false
}

fn mount_if_needed(
    dev: &str,
    target: &str,
    fstype: &str,
    flags: libc::c_ulong,
    data: Option<&str>,
) {
    ensure_dir(target);
    if is_mounted(target) {
        log(&format!("[rweezy-init] {} is already mounted.", target));
        return;
    }
    match mount(dev, target, fstype, flags, data) {
        Ok(()) => log(&format!("[rweezy-init] mounted {} on {}.", fstype, target)),
        Err(e) if e.raw_os_error() == Some(libc::EBUSY) => {
            log(&format!(
                "[rweezy-init] {} appears to already be mounted.",
                target
            ));
        }
        Err(e) => warn(&format!(
            "[rweezy-init] could not mount {} on {}: {}",
            fstype, target, e
        )),
    }
}

fn resolve_cmd(name: &str, candidates: &[&str]) -> String {
    for c in candidates {
        if Path::new(c).exists() {
            return (*c).to_string();
        }
    }
    // Fall back to PATH lookup by returning the bare name.
    name.to_string()
}

fn cmd_ip() -> String {
    resolve_cmd(
        "ip",
        &["/sbin/ip", "/bin/ip", "/usr/sbin/ip", "/usr/bin/ip"],
    )
}
fn cmd_udhcpc() -> String {
    resolve_cmd(
        "udhcpc",
        &[
            "/sbin/udhcpc",
            "/usr/sbin/udhcpc",
            "/bin/udhcpc",
            "/usr/bin/udhcpc",
        ],
    )
}
fn cmd_setsid() -> String {
    resolve_cmd(
        "setsid",
        &["/usr/bin/setsid", "/bin/setsid", "/sbin/setsid"],
    )
}
fn cmd_cttyhack() -> String {
    resolve_cmd(
        "cttyhack",
        &["/usr/bin/cttyhack", "/bin/cttyhack", "/sbin/cttyhack"],
    )
}
fn cmd_switch_root() -> String {
    resolve_cmd(
        "switch_root",
        &[
            "/sbin/switch_root",
            "/bin/switch_root",
            "/usr/bin/switch_root",
        ],
    )
}
fn cmd_sh() -> String {
    resolve_cmd("sh", &["/bin/sh", "/usr/bin/sh", "/sbin/sh"])
}

fn run(cmd: &str, args: &[&str]) -> bool {
    match Command::new(cmd)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(s) => s.success(),
        Err(e) => {
            warn(&format!("[rweezy-init] failed to run {}: {}", cmd, e));
            false
        }
    }
}

fn run_quiet(cmd: &str, args: &[&str]) -> bool {
    match Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(s) => s.success(),
        Err(_) => false,
    }
}

fn emergency_shell() -> ! {
    warn("Dropping to emergency shell.");
    // Try a few ways to get an interactive shell
    let _ = Command::new(cmd_setsid())
        .args([cmd_cttyhack(), cmd_sh()])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();
    let _ = Command::new(cmd_sh())
        .arg("-i")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();
    let _ = Command::new("/bin/busybox")
        .args(["sh", "-i"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

fn mount_virtual_fs(base: &str) {
    let proc = format!("{}/proc", base.trim_end_matches('/'));
    let sys = format!("{}/sys", base.trim_end_matches('/'));
    let dev = format!("{}/dev", base.trim_end_matches('/'));
    // When base is "/", avoid double slashes
    let (proc, sys, dev) = if base == "/" {
        ("/proc".to_string(), "/sys".to_string(), "/dev".to_string())
    } else {
        (proc, sys, dev)
    };
    if let Err(e) = mount("proc", &proc, "proc", 0, None) {
        // may already be mounted
        if !path_exists(&format!("{}/1", proc)) {
            warn(&format!("[rweezy-init] mount proc failed: {}", e));
        }
    }
    if let Err(e) = mount("sysfs", &sys, "sysfs", 0, None) {
        if !path_exists(&format!("{}/kernel", sys)) {
            warn(&format!("[rweezy-init] mount sysfs failed: {}", e));
        }
    }
    if let Err(e) = mount("devtmpfs", &dev, "devtmpfs", 0, None) {
        // fallback: try tmpfs
        if !path_exists(&format!("{}/null", dev)) {
            let _ = mount("tmpfs", &dev, "tmpfs", 0, Some("mode=0755"));
            warn(&format!("[rweezy-init] mount devtmpfs failed: {}", e));
        }
    }
}

fn is_real_root_with<F>(exists: F) -> bool
where
    F: Fn(&str) -> bool,
{
    // In initramfs we expect /newroot to exist as a mount target.
    // In the real root filesystem, /newroot is not part of the image.
    // Also allow an explicit marker.
    exists("/etc/rweezy.realroot") || !exists("/newroot")
}

fn is_real_root() -> bool {
    is_real_root_with(path_exists)
}

fn set_hostname(name: &str) -> io::Result<()> {
    let name_c = CString::new(name)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "hostname contains a NUL byte"))?;
    let rc = unsafe { libc::sethostname(name_c.as_ptr(), name.len()) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Prepare the pieces of the system that the real-root userspace expects.
///
/// This is deliberately tolerant: a fully formed root filesystem may already
/// have some of these mounts, and initramfs hand-off may have brought others.
fn setup_real_root_system() {
    match set_hostname(HOSTNAME) {
        Ok(()) => log(&format!("[rweezy-init] hostname set to {}.", HOSTNAME)),
        Err(e) => warn(&format!(
            "[rweezy-init] could not set hostname to {}: {}",
            HOSTNAME, e
        )),
    }

    for dir in ["/dev/pts", "/run", "/tmp", "/root"] {
        ensure_dir(dir);
    }

    // devpts provides the ptmx/pseudo-terminal devices used by shells and login.
    mount_if_needed(
        "devpts",
        "/dev/pts",
        "devpts",
        0,
        Some("mode=0620,ptmxmode=0666"),
    );
    // Keep runtime state and temporary files off the root filesystem.
    mount_if_needed("tmpfs", "/run", "tmpfs", 0, Some("mode=0755"));
    mount_if_needed("tmpfs", "/tmp", "tmpfs", 0, Some("mode=1777"));
}

fn do_initramfs() -> ! {
    log("");
    log("================================");
    log("        Welcome to Rweezy");
    log("================================");
    log("");
    log("Starting Rweezy...");
    log("");

    mount_virtual_fs("/");

    mkdir_p("/newroot");
    log("Waiting for root disk...");
    thread::sleep(Duration::from_secs(1));

    log("Mounting real root filesystem...");
    let dev_c = CString::new("/dev/vda").unwrap();
    let target_c = CString::new("/newroot").unwrap();
    let fs_c = CString::new("ext4").unwrap();
    let rc = unsafe {
        libc::mount(
            dev_c.as_ptr(),
            target_c.as_ptr(),
            fs_c.as_ptr(),
            0,
            std::ptr::null(),
        )
    };
    if rc != 0 {
        let err = io::Error::last_os_error();
        warn(&format!("ERROR: Could not mount /dev/vda: {}", err));
        emergency_shell();
    }

    log("Root filesystem mounted.");
    log("Switching to real Rweezy...");

    mkdir_p("/newroot/proc");
    mkdir_p("/newroot/sys");
    mkdir_p("/newroot/dev");

    if let Err(e) = mount_move("/proc", "/newroot/proc") {
        warn(&format!("[rweezy-init] move /proc failed: {}", e));
    }
    if let Err(e) = mount_move("/sys", "/newroot/sys") {
        warn(&format!("[rweezy-init] move /sys failed: {}", e));
    }
    if let Err(e) = mount_move("/dev", "/newroot/dev") {
        warn(&format!("[rweezy-init] move /dev failed: {}", e));
    }

    // exec switch_root /newroot /init
    let sr = cmd_switch_root();
    let err = Command::new(&sr)
        .args(["/newroot", "/init"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    warn(&format!(
        "[rweezy-init] switch_root exec failed ({}): {}",
        sr, err
    ));
    let err2 = Command::new("/bin/busybox")
        .args(["switch_root", "/newroot", "/init"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    warn(&format!(
        "[rweezy-init] busybox switch_root failed: {}",
        err2
    ));
    emergency_shell();
}

fn show_identity() {
    // uname -a style info
    let mut uts: libc::utsname = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::uname(&mut uts) };
    if rc == 0 {
        let to_s = |a: &[libc::c_char]| -> String {
            let bytes: Vec<u8> = a
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| c as u8)
                .collect();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        log(&format!(
            "{} {} {} {} {}",
            to_s(&uts.sysname),
            to_s(&uts.nodename),
            to_s(&uts.release),
            to_s(&uts.version),
            to_s(&uts.machine)
        ));
    } else {
        let _ = run("uname", &["-a"]);
    }
    if let Ok(content) = fs::read_to_string("/proc/rweezy") {
        print!("{}", content);
        let _ = io::stdout().flush();
    }
}

fn select_dhcp_script<F>(exists: F) -> &'static str
where
    F: Fn(&str) -> bool,
{
    DHCP_SCRIPTS
        .iter()
        .copied()
        .find(|script| exists(script))
        .unwrap_or(DHCP_SCRIPTS[0])
}

fn udhcpc_args(iface: &str, script: Option<&str>, one_shot: bool) -> Vec<String> {
    let mut args = vec!["-i".to_string(), iface.to_string()];
    if one_shot {
        args.push("-n".to_string());
        args.push("-q".to_string());
    }
    if let Some(script) = script {
        args.push("-s".to_string());
        args.push(script.to_string());
    }
    args
}

fn try_udhcpc(script: Option<&str>, one_shot: bool) -> io::Result<bool> {
    let udhcpc = cmd_udhcpc();
    let status = Command::new(&udhcpc)
        .args(udhcpc_args("eth0", script, one_shot))
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()?;
    Ok(status.success())
}

fn bring_up_network() {
    let ip = cmd_ip();
    if !path_exists("/sys/class/net/eth0") && !run_quiet(&ip, &["link", "show", "eth0"]) {
        log("[rweezy-init] no eth0 interface detected; skipping network.");
        return;
    }

    log("[rweezy-init] starting network...");
    if !run(&ip, &["link", "set", "eth0", "up"]) {
        warn("[rweezy-init] could not bring eth0 up; continuing anyway.");
    }

    let script = select_dhcp_script(path_exists);
    log(&format!(
        "[rweezy-init] using DHCP client script: {}",
        script
    ));

    match try_udhcpc(Some(script), true) {
        Ok(true) => {
            log("[rweezy-init] DHCP lease acquired.");
            return;
        }
        Ok(false) => warn(&format!(
            "[rweezy-init] udhcpc with {} failed; retrying without a client script.",
            script
        )),
        Err(e) => {
            warn(&format!(
                "[rweezy-init] udhcpc is unavailable ({}); continuing to shell without network.",
                e
            ));
            return;
        }
    }

    match try_udhcpc(None, true) {
        Ok(true) => log(
            "[rweezy-init] DHCP lease acquired without a client script; interface configuration may need manual attention.",
        ),
        Ok(false) => {
            warn("[rweezy-init] DHCP failed; continuing to shell without a lease.");
        }
        Err(e) => warn(&format!(
            "[rweezy-init] udhcpc is unavailable ({}); continuing to shell without network.",
            e
        )),
    }
}

static SHUTDOWN_SIGNAL: AtomicI32 = AtomicI32::new(0);
static CHILD_EVENT: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_shutdown_signal(signal: libc::c_int) {
    SHUTDOWN_SIGNAL.store(signal, Ordering::SeqCst);
}

extern "C" fn handle_sigchld(_signal: libc::c_int) {
    CHILD_EVENT.store(true, Ordering::SeqCst);
}

fn install_signal(signal: libc::c_int, handler: extern "C" fn(libc::c_int)) -> io::Result<()> {
    let previous = unsafe { libc::signal(signal, handler as libc::sighandler_t) };
    if previous == libc::SIG_ERR {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn install_signal_handlers() -> io::Result<()> {
    install_signal(libc::SIGCHLD, handle_sigchld)?;
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGQUIT] {
        install_signal(signal, handle_shutdown_signal)?;
    }
    Ok(())
}

fn reboot_how(signal: libc::c_int) -> libc::c_int {
    match signal {
        // Ctrl-Alt-Del is delivered to PID 1 as SIGINT.
        libc::SIGINT => libc::RB_AUTOBOOT,
        _ => libc::RB_POWER_OFF,
    }
}

fn shutdown(signal: libc::c_int) -> ! {
    let reboot = signal == libc::SIGINT;
    let action = if reboot { "reboot" } else { "power off" };
    log(&format!(
        "[rweezy-init] received signal {}; syncing and attempting to {}.",
        signal, action
    ));
    unsafe {
        libc::sync();
    }

    if unsafe { libc::reboot(reboot_how(signal)) } != 0 {
        let error = io::Error::last_os_error();
        let fallback = if reboot { "reboot" } else { "poweroff" };
        warn(&format!(
            "[rweezy-init] {} failed: {}; trying {}.",
            action, error, fallback
        ));
        let _ = run(fallback, &["-f"]);
    }

    warn("[rweezy-init] shutdown did not complete; waiting for external power cycle.");
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

fn reap_children(shell_pid: libc::pid_t) -> Option<libc::c_int> {
    let mut shell_status = None;
    loop {
        let mut status: libc::c_int = 0;
        let pid = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
        if pid > 0 {
            if pid == shell_pid {
                shell_status = Some(status);
            } else {
                log(&format!("[rweezy-init] reaped child process {}.", pid));
            }
        } else if pid == 0 {
            break;
        } else {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            break;
        }
    }
    shell_status
}

fn spawn_shell() -> Option<Child> {
    let setsid = cmd_setsid();
    let cttyhack = cmd_cttyhack();
    let sh = cmd_sh();
    match Command::new(&setsid)
        .args([cttyhack.as_str(), sh.as_str()])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(child) => {
            log(&format!(
                "[rweezy-init] interactive shell started ({} {} {}).",
                setsid, cttyhack, sh
            ));
            Some(child)
        }
        Err(e) => {
            warn(&format!(
                "[rweezy-init] could not start {} {} {}: {}; trying {}.",
                setsid, cttyhack, sh, e, sh
            ));
            match Command::new(&sh)
                .arg("-i")
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .spawn()
            {
                Ok(child) => Some(child),
                Err(e) => {
                    warn(&format!("[rweezy-init] failed to start {}: {}", sh, e));
                    let _ = Command::new("/bin/busybox").args(["sh", "-i"]).spawn();
                    None
                }
            }
        }
    }
}

/// PID 1 must stick around to reap children and react to shutdown signals, so
/// run the interactive shell as a child instead of exec'ing over init.
fn supervise_shell() -> ! {
    let signal_handlers_ready = match install_signal_handlers() {
        Ok(()) => true,
        Err(e) => {
            warn(&format!(
                "[rweezy-init] could not install signal handlers: {}",
                e
            ));
            false
        }
    };

    let shell = spawn_shell();
    let shell_pid = match shell.as_ref() {
        Some(child) => child.id() as libc::pid_t,
        None => emergency_shell(),
    };
    log(&format!(
        "[rweezy-init] supervising shell process {}.",
        shell_pid
    ));

    loop {
        let signal = SHUTDOWN_SIGNAL.swap(0, Ordering::SeqCst);
        if signal != 0 {
            shutdown(signal);
        }

        // The SIGCHLD handler only marks that work is pending; reaping is done
        // here in normal context so wait status and logs are available.
        let child_event = CHILD_EVENT.swap(false, Ordering::SeqCst);
        if !signal_handlers_ready || child_event {
            if let Some(status) = reap_children(shell_pid) {
                log(&format!(
                    "[rweezy-init] shell exited with wait status {}; starting emergency shell.",
                    status
                ));
                emergency_shell();
            }
        }

        thread::sleep(Duration::from_millis(100));
    }
}

fn exec_shell() -> ! {
    let setsid = cmd_setsid();
    let cttyhack = cmd_cttyhack();
    let sh = cmd_sh();
    let err = Command::new(&setsid)
        .args([cttyhack.as_str(), sh.as_str()])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    warn(&format!(
        "[rweezy-init] failed to exec {} {} {}: {}",
        setsid, cttyhack, sh, err
    ));
    let err2 = Command::new(&sh)
        .arg("-i")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    warn(&format!("[rweezy-init] failed to exec {}: {}", sh, err2));
    emergency_shell();
}

fn kernel_cmdline() -> String {
    fs::read_to_string("/proc/cmdline").unwrap_or_default()
}

fn desktop_requested_by_cmdline(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|token| token == "rweezy.desktop=1")
}

fn desktop_requested_with<F>(exists: F, cmdline: &str) -> bool
where
    F: Fn(&str) -> bool,
{
    exists("/etc/rweezy-desktop") || desktop_requested_by_cmdline(cmdline)
}

fn framebuffer_present_with<F>(exists: F) -> bool
where
    F: Fn(&str) -> bool,
{
    exists("/dev/fb0")
        || exists("/sys/class/graphics/fb0")
        || exists("/dev/dri/card0")
        || exists("/sys/class/drm/card0")
}

fn console_token_is_serial(token: &str) -> bool {
    let Some(value) = token.strip_prefix("console=") else {
        return false;
    };
    let name = value.split(',').next().unwrap_or(value);
    name.starts_with("ttyS")
        || name.starts_with("ttyAMA")
        || name.starts_with("ttyUSB")
        || name.starts_with("hvc")
        || name.starts_with("ttyHV")
        || name.starts_with("ttymxc")
}

fn console_token_is_graphical(token: &str) -> bool {
    let Some(value) = token.strip_prefix("console=") else {
        return false;
    };
    let name = value.split(',').next().unwrap_or(value);
    name == "tty0"
        || name == "tty"
        || name.starts_with("tty")
            && name[3..]
                .chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
            && !console_token_is_serial(token)
}

fn serial_console_only_cmdline(cmdline: &str) -> bool {
    let mut saw_console = false;
    let mut saw_serial = false;
    let mut saw_graphical = false;
    for token in cmdline.split_whitespace() {
        if !token.starts_with("console=") {
            continue;
        }
        saw_console = true;
        if console_token_is_serial(token) {
            saw_serial = true;
        }
        if console_token_is_graphical(token) {
            saw_graphical = true;
        }
    }
    saw_console && saw_serial && !saw_graphical
}

fn should_start_desktop_with<F>(exists: F, cmdline: &str) -> bool
where
    F: Fn(&str) -> bool,
{
    if desktop_requested_with(&exists, cmdline) {
        return true;
    }
    framebuffer_present_with(&exists) && !serial_console_only_cmdline(cmdline)
}

fn desktop_requested() -> bool {
    desktop_requested_with(path_exists, &kernel_cmdline())
}

fn should_start_desktop() -> bool {
    should_start_desktop_with(path_exists, &kernel_cmdline())
}

fn spawn_desktop() -> Option<Child> {
    let desktop = resolve_cmd(
        "rweezy-desktop",
        &[
            "/usr/bin/rweezy-desktop",
            "/bin/rweezy-desktop",
            "/usr/local/bin/rweezy-desktop",
        ],
    );
    if !Path::new(&desktop).exists() && desktop == "rweezy-desktop" {
        return None;
    }
    match Command::new(&desktop)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(child) => {
            log(&format!(
                "[rweezy-init] desktop session started ({}).",
                desktop
            ));
            Some(child)
        }
        Err(e) => {
            warn(&format!("[rweezy-init] failed to start {}: {}", desktop, e));
            None
        }
    }
}

fn do_real_root() -> ! {
    log("");
    log("Rweezy userspace started.");
    log("");

    // Ensure virtual fs mounted (in case we booted directly)
    if !path_exists("/proc/1") || !path_exists("/sys/kernel") {
        mount_virtual_fs("/");
    }

    setup_real_root_system();
    bring_up_network();

    log("");
    log("Network initialized.");
    log("");
    show_identity();
    log("");

    let requested = desktop_requested();
    let auto_detected = !requested && should_start_desktop();
    if requested || auto_detected {
        if requested {
            log("Starting Rweezy desktop (requested)...");
        } else {
            log("Framebuffer/graphical console detected; starting Rweezy desktop...");
        }
        log("");

        if unsafe { libc::getpid() } == 1 {
            // Supervise desktop; if it exits or fails to start, fall back to shell.
            match spawn_desktop() {
                Some(mut child) => loop {
                    let _ = reap_children(child.id() as libc::pid_t);
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            warn(&format!(
                                "[rweezy-init] desktop exited ({}); falling back to shell.",
                                status
                            ));
                            break;
                        }
                        Ok(None) => {}
                        Err(e) => {
                            warn(&format!(
                                "[rweezy-init] could not poll desktop status ({}); falling back to shell.",
                                e
                            ));
                            let _ = child.kill();
                            let _ = child.wait();
                            break;
                        }
                    }
                    let signal = SHUTDOWN_SIGNAL.swap(0, Ordering::SeqCst);
                    if signal != 0 {
                        shutdown(signal);
                    }
                    thread::sleep(Duration::from_millis(200));
                },
                None => {
                    warn(
                        "[rweezy-init] desktop requested/auto-detected but rweezy-desktop not found; starting shell.",
                    );
                }
            }
        } else {
            match spawn_desktop() {
                Some(mut child) => match child.wait() {
                    Ok(status) => {
                        warn(&format!(
                            "[rweezy-init] desktop exited ({}); falling back to shell.",
                            status
                        ));
                    }
                    Err(e) => {
                        warn(&format!(
                            "[rweezy-init] desktop wait failed ({}); falling back to shell.",
                            e
                        ));
                    }
                },
                None => {
                    warn(
                        "[rweezy-init] desktop requested/auto-detected but rweezy-desktop not found; starting shell.",
                    );
                }
            }
        }
    }

    log("Starting Rweezy shell...");
    log("");

    if unsafe { libc::getpid() } == 1 {
        supervise_shell();
    } else {
        exec_shell();
    }
}

fn main() {
    // Ensure we're PID 1-friendly: mount basics early if possible
    // Determine mode.
    if is_real_root() {
        do_real_root();
    } else {
        do_initramfs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mount_table_targets() {
        let mounts = concat!(
            "proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0\n",
            "/dev/vda / ext4 rw,relatime 0 0\n",
            "tmpfs /run tmpfs rw,nosuid,nodev 0 0\n",
        );

        assert!(mounts_contain(mounts, "/"));
        assert!(mounts_contain(mounts, "/proc"));
        assert!(mounts_contain(mounts, "/run"));
        assert!(!mounts_contain(mounts, "/tmp"));
        assert!(!mounts_contain(mounts, "/dev/pts"));
        assert_eq!(mount_entry_target("proc /proc proc rw 0 0"), Some("/proc"));
        assert_eq!(mount_entry_target("incomplete"), None);
    }

    #[test]
    fn detects_real_root_from_marker_or_missing_newroot() {
        assert!(is_real_root_with(|path| path == "/etc/rweezy.realroot"));
        assert!(!is_real_root_with(|path| path == "/newroot"));
        assert!(is_real_root_with(|_| false));
    }

    #[test]
    fn selects_the_first_available_dhcp_script() {
        assert_eq!(
            select_dhcp_script(|path| path == DHCP_SCRIPTS[1]),
            DHCP_SCRIPTS[1]
        );
        assert_eq!(
            select_dhcp_script(|path| path == DHCP_SCRIPTS[0]),
            DHCP_SCRIPTS[0]
        );
        assert_eq!(
            select_dhcp_script(|path| path == DHCP_SCRIPTS[0] || path == DHCP_SCRIPTS[1]),
            DHCP_SCRIPTS[0]
        );
    }

    #[test]
    fn falls_back_to_the_default_dhcp_script() {
        assert_eq!(select_dhcp_script(|_| false), DHCP_SCRIPTS[0]);
    }

    #[test]
    fn builds_udhcpc_arguments() {
        assert_eq!(
            udhcpc_args("eth0", Some("/etc/udhcpc/default.script"), true),
            ["-i", "eth0", "-n", "-q", "-s", "/etc/udhcpc/default.script"]
        );
        assert_eq!(
            udhcpc_args("eth0", None, false),
            ["-i".to_string(), "eth0".to_string()]
        );
    }

    #[test]
    fn maps_signals_to_shutdown_actions() {
        // SIGINT is what Ctrl-Alt-Del sends to PID 1: reboot.
        assert_eq!(reboot_how(libc::SIGINT), libc::RB_AUTOBOOT);
        // SIGTERM is the normal ordered-shutdown request: power off.
        assert_eq!(reboot_how(libc::SIGTERM), libc::RB_POWER_OFF);
        assert_eq!(reboot_how(libc::SIGQUIT), libc::RB_POWER_OFF);
    }

    #[test]
    fn detects_desktop_request_from_marker_or_cmdline() {
        assert!(desktop_requested_with(|p| p == "/etc/rweezy-desktop", ""));
        assert!(desktop_requested_with(|_| false, "quiet rweezy.desktop=1"));
        assert!(desktop_requested_by_cmdline(
            "console=ttyS0 rweezy.desktop=1"
        ));
        assert!(!desktop_requested_with(|_| false, "quiet console=ttyS0"));
    }

    #[test]
    fn detects_framebuffer_presence() {
        assert!(framebuffer_present_with(|p| p == "/dev/fb0"));
        assert!(framebuffer_present_with(|p| p == "/sys/class/graphics/fb0"));
        assert!(framebuffer_present_with(|p| p == "/dev/dri/card0"));
        assert!(!framebuffer_present_with(|_| false));
    }

    #[test]
    fn classifies_console_cmdlines() {
        assert!(serial_console_only_cmdline("console=ttyS0,115200n8"));
        assert!(serial_console_only_cmdline(
            "console=ttyAMA0 earlycon=pl011"
        ));
        assert!(!serial_console_only_cmdline("console=tty0 console=ttyS0"));
        assert!(!serial_console_only_cmdline("console=tty1"));
        assert!(!serial_console_only_cmdline("quiet"));
    }

    #[test]
    fn auto_starts_desktop_for_graphical_framebuffer_but_not_serial_only() {
        // Explicit request always wins.
        assert!(should_start_desktop_with(|_| false, "rweezy.desktop=1"));
        assert!(should_start_desktop_with(
            |p| p == "/etc/rweezy-desktop",
            "console=ttyS0"
        ));

        // Framebuffer + graphical/no-console => auto desktop.
        assert!(should_start_desktop_with(|p| p == "/dev/fb0", "quiet"));
        assert!(should_start_desktop_with(
            |p| p == "/dev/fb0",
            "console=tty0 console=ttyS0"
        ));

        // Serial-only console should keep shell fallback even with framebuffer.
        assert!(!should_start_desktop_with(
            |p| p == "/dev/fb0",
            "console=ttyS0,115200n8"
        ));

        // No framebuffer, no request => shell.
        assert!(!should_start_desktop_with(|_| false, "console=tty0"));
    }
}
