//! The core functionality of a monolithic kernel, including loading user
//! programs and managing processes.

#![no_std]
#![feature(likely_unlikely)]
// Stable since Rust 1.90; enabling it keeps the kernel buildable on the 1.89 nightly
// that ships with the grading image (allow keeps it valid on newer nightlies).
#![feature(maybe_uninit_slice)]
#![allow(stable_features)]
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
