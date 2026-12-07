// SPDX-License-Identifier: GPL-2.0

//! Rweezy OS -- kernel identity interface.
//!
//! Exposes a read-only /proc/rweezy entry carrying the operating system
//! identity, the running kernel version, the Rweezy ABI version and the
//! kernel build string.

use core::ffi::{c_char, c_int, c_void, CStr};
use kernel::prelude::*;
use kernel::seq_file::{seq_print, SeqFile};
use kernel::{bindings, c_str};

module! {
    type: RweezyProc,
    name: "rweezy",
    authors: ["Rehan Mujawar"],
    description: "Rweezy OS kernel identity interface",
    license: "GPL",
}

struct RweezyProc;

const RWEEZY_ABI_VERSION: i32 = 1;

unsafe extern "C" fn rweezy_show(
    m: *mut bindings::seq_file,
    _v: *mut c_void,
) -> c_int {
    // SAFETY: `m` is a valid seq_file pointer provided by procfs for this callback.
    let seq = unsafe { SeqFile::from_raw(m) };
    seq_print!(seq, "Rweezy OS\n");

    // SAFETY: init_uts_ns is the global initial UTS namespace.
    let uts = unsafe { &(*core::ptr::addr_of!(bindings::init_uts_ns)).name };

    // SAFETY: utsname fields are NUL-terminated fixed-size C char arrays.
    let release = unsafe { CStr::from_ptr(uts.release.as_ptr() as *const c_char) }
        .to_str()
        .unwrap_or("unknown");
    let version = unsafe { CStr::from_ptr(uts.version.as_ptr() as *const c_char) }
        .to_str()
        .unwrap_or("unknown");
    let machine = unsafe { CStr::from_ptr(uts.machine.as_ptr() as *const c_char) }
        .to_str()
        .unwrap_or("unknown");

    seq_print!(seq, "Kernel: {}\n", release);
    seq_print!(seq, "Rweezy ABI: {}\n", RWEEZY_ABI_VERSION);
    seq_print!(seq, "Build: {} {}\n", version, machine);
    0
}

unsafe extern "C" fn rweezy_open(
    _inode: *mut bindings::inode,
    file: *mut bindings::file,
) -> c_int {
    // SAFETY: `file` is a valid file pointer provided by VFS/procfs.
    unsafe { bindings::single_open(file, Some(rweezy_show), core::ptr::null_mut()) }
}

static mut RWEEZY_PROC_OPS: bindings::proc_ops = unsafe { core::mem::zeroed() };

fn init_proc_ops() {
    // SAFETY: Called once during module init before registration; writes static ops.
    unsafe {
        RWEEZY_PROC_OPS.proc_open = Some(rweezy_open);
        RWEEZY_PROC_OPS.proc_read = Some(bindings::seq_read);
        RWEEZY_PROC_OPS.proc_lseek = Some(bindings::seq_lseek);
        RWEEZY_PROC_OPS.proc_release = Some(bindings::single_release);
    }
}

impl kernel::Module for RweezyProc {
    fn init(_module: &'static ThisModule) -> Result<Self> {
        init_proc_ops();

        // SAFETY: name is static NUL-terminated; ops points to initialized static storage;
        // parent/data are NULL for a root proc entry.
        let pde = unsafe {
            bindings::proc_create(
                c_str!("rweezy").as_char_ptr(),
                0o444u16 as _,
                core::ptr::null_mut(),
                core::ptr::addr_of!(RWEEZY_PROC_OPS),
            )
        };

        if pde.is_null() {
            pr_err!("rweezy: failed to create /proc/rweezy\n");
            return Err(ENOMEM);
        }

        pr_info!("Rweezy /proc/rweezy registered (Rust)\n");
        Ok(RweezyProc)
    }
}
