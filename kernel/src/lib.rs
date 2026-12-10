//! The core functionality of a monolithic kernel, including loading user
//! programs and managing processes.

#![no_std]
#![feature(likely_unlikely)]
#![feature(bstr)]
#![allow(missing_docs)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

extern crate alloc;
extern crate axruntime;

use core::sync::atomic::AtomicUsize;

/// Lifecycle counters exposed through /proc/starry_stats.
pub static FORK_COUNT: AtomicUsize = AtomicUsize::new(0);
pub static EXIT_COUNT: AtomicUsize = AtomicUsize::new(0);

#[macro_use]
extern crate axlog;

pub mod entry;

mod config;
mod file;
mod mm;
mod pseudofs;
mod syscall;
mod task;
mod time;
