use std::ffi::CString;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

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
    let _ = Command::new("/bin/setsid")
        .args(["cttyhack", "/bin/sh"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();
    let _ = Command::new("/bin/sh")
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

fn is_real_root() -> bool {
    // In initramfs we expect /newroot to exist as a mount target.
    // In the real root filesystem, /newroot is not part of the image.
    // Also allow an explicit marker.
    if path_exists("/etc/rweezy.realroot") {
        return true;
    }
    !path_exists("/newroot")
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
    let err = Command::new("/bin/switch_root")
        .args(["/newroot", "/init"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    // If switch_root not at /bin/switch_root, try busybox
    warn(&format!("[rweezy-init] switch_root exec failed: {}", err));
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

use std::os::unix::process::CommandExt;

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

fn bring_up_network() {
    if path_exists("/sys/class/net/eth0") || run_quiet("ip", &["link", "show", "eth0"]) {
        log("Starting network...");
        let _ = run("ip", &["link", "set", "eth0", "up"]);
        // udhcpc: -i eth0, use default script location if present
        let script = if path_exists("/usr/share/udhcpc/default.script") {
            "/usr/share/udhcpc/default.script"
        } else if path_exists("/etc/udhcpc/default.script") {
            "/etc/udhcpc/default.script"
        } else {
            "/usr/share/udhcpc/default.script"
        };
        let status = Command::new("udhcpc")
            .args(["-i", "eth0", "-s", script, "-n", "-q"])
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status();
        match status {
            Ok(s) if s.success() => {}
            Ok(_) => {
                // fallback: try without -n/-q for compatibility
                let _ = run("udhcpc", &["-i", "eth0", "-s", script]);
            }
            Err(_) => {
                warn("[rweezy-init] udhcpc not available");
            }
        }
    } else {
        log("No eth0 interface detected; skipping network.");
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

    bring_up_network();

    log("");
    log("Network initialized.");
    log("");
    show_identity();
    log("");
    log("Starting Rweezy shell...");
    log("");

    let err = Command::new("/bin/setsid")
        .args(["cttyhack", "/bin/sh"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    warn(&format!("[rweezy-init] failed to exec shell: {}", err));
    let err2 = Command::new("/bin/sh")
        .arg("-i")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    warn(&format!("[rweezy-init] failed to exec /bin/sh: {}", err2));
    emergency_shell();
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
