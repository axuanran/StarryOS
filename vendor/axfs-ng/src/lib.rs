//! ArceOS filesystem module.
//!
//! Provides high-level filesystem operations built on top of the VFS layer,
//! including file I/O with page caching, directory traversal, and
//! `std::fs`-like APIs.

#![cfg_attr(all(not(test), not(doc)), no_std)]
#![feature(doc_cfg)]
#![allow(clippy::new_ret_no_self)]

extern crate alloc;

#[macro_use]
extern crate log;

use alloc::{format, string::{String, ToString}, sync::Arc, vec::Vec};

use axdriver::{AxBlockDevice, AxDeviceContainer, prelude::*};
use axfs_ng_vfs::{Filesystem, Mountpoint, NodePermission};

mod fs;

mod highlevel;
pub use highlevel::*;

const DIR_PERMISSION: NodePermission = NodePermission::from_bits_truncate(0o755);

/// Filesystem types that are probed on each block device, in order.
static ROOT_MARKER: &str = "bin";

/// Initializes the filesystem subsystem.
///
/// Every block device is probed. The one containing a `bin` directory is used as
/// the root filesystem, all others are mounted under `/mnt/diskN` where `N` is
/// the index of the device as reported by the driver. This keeps the kernel
/// working when the root filesystem is not the first block device (e.g. when a
/// test-case image is attached as disk 0 and the rootfs as disk 1).
pub fn init_filesystems(mut block_devs: AxDeviceContainer<AxBlockDevice>) {
    info!("Initialize filesystem subsystem...");

    if block_devs.is_empty() {
        panic!("No block device found!");
    }

    let mut root: Option<(usize, Filesystem, Arc<Mountpoint>)> = None;
    let mut extra: Vec<(usize, Filesystem)> = Vec::new();

    for (idx, dev) in block_devs.drain(..).enumerate() {
        let name = dev.device_name().to_string();
        match fs::new_default(dev) {
            Ok(fs) => {
                let mp = Mountpoint::new_root(&fs);
                let is_root = mp
                    .root_location()
                    .lookup_no_follow(ROOT_MARKER)
                    .is_ok();
                if is_root && root.is_none() {
                    info!("  use block device {idx} ({name:?}) as root filesystem");
                    root = Some((idx, fs, mp));
                } else {
                    extra.push((idx, fs));
                }
            }
            Err(e) => warn!("  block device {idx} ({name:?}): unsupported filesystem: {e:?}"),
        }
    }

    if root.is_none() {
        if let Some((idx, fs)) = if extra.is_empty() { None } else { Some(extra.remove(0)) } {
            info!("  no rootfs signature on any device, falling back to block device {idx}");
            let mp = Mountpoint::new_root(&fs);
            root = Some((idx, fs, mp));
        } else {
            panic!("Failed to initialize filesystem: no usable block device");
        }
    }

    let (_root_idx, _root_fs, root_mp) = root.unwrap();
    ROOT_FS_CONTEXT.call_once(|| FsContext::new(root_mp.root_location()));

    if extra.is_empty() {
        return;
    }

    let ctx = ROOT_FS_CONTEXT.get().expect("root fs context not initialized");
    for (idx, fs) in extra {
        let path: String = format!("/mnt/disk{idx}");
        let result = (|| -> axfs_ng_vfs::VfsResult<()> {
            if ctx.resolve(&path).is_err() {
                ctx.create_dir(&path, DIR_PERMISSION)?;
            }
            ctx.resolve(&path)?.mount(&fs)?;
            Ok(())
        })();
        match result {
            Ok(()) => info!("  mount block device {idx} at {path}"),
            Err(e) => warn!("  failed to mount block device {idx} at {path}: {e:?}"),
        }
    }
}
