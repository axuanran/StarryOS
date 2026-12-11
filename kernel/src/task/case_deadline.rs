//! Kernel-side per-case deadline.
//!
//! Killing a stuck test case with a signal does not work: a task spinning in user
//! mode does not process signals (STAGES.md 45-54), and `timeout`'s SIGTERM and
//! our own SIGKILL both failed to remove it. So the runner arms a deadline here
//! instead and the kernel terminates the task at the next safe point.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use axtask::current;

use super::AsThread;

use super::do_exit;

/// Up to this many case deadlines may be armed at once: the runner sweeps leftover
/// processes one by one, and a single target slot made each arm discard the
/// previous one (STAGES.md 63).
const MAX_TARGETS: usize = 8;
static TARGET_PIDS: [AtomicI32; MAX_TARGETS] = [const { AtomicI32::new(0) }; MAX_TARGETS];
static TARGET_DEADLINES: [AtomicU64; MAX_TARGETS] = [const { AtomicU64::new(0) }; MAX_TARGETS];
/// Threads that have to exit at their next trap (the cases and their descendants).
const MAX_KILL_TIDS: usize = 16;
static KILL_TIDS: [AtomicU64; MAX_KILL_TIDS] = [const { AtomicU64::new(0) }; MAX_KILL_TIDS];

/// Arms a deadline for `pid` `ms` milliseconds from now. `pid == 0` clears them all.
pub fn arm(pid: i32, ms: u64) {
    if pid <= 0 || ms == 0 {
        for i in 0..MAX_TARGETS {
            TARGET_PIDS[i].store(0, Ordering::Relaxed);
            TARGET_DEADLINES[i].store(0, Ordering::Relaxed);
        }
        clear_kill_tids();
        return;
    }
    let now = axhal::time::monotonic_time_nanos();
    let deadline = now + ms * 1_000_000;
    for i in 0..MAX_TARGETS {
        if TARGET_PIDS[i].load(Ordering::Relaxed) == pid {
            TARGET_DEADLINES[i].store(deadline, Ordering::Relaxed);
            return;
        }
    }
    for i in 0..MAX_TARGETS {
        if TARGET_PIDS[i]
            .compare_exchange(0, pid, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            TARGET_DEADLINES[i].store(deadline, Ordering::Relaxed);
            return;
        }
    }
}

/// Returns `(armed_count, min_remaining_ms)`.
pub fn status() -> (i32, u64) {
    let now = axhal::time::monotonic_time_nanos();
    let mut count = 0;
    let mut min_left = u64::MAX;
    for i in 0..MAX_TARGETS {
        if TARGET_PIDS[i].load(Ordering::Relaxed) == 0 {
            continue;
        }
        count += 1;
        min_left = min_left.min(TARGET_DEADLINES[i].load(Ordering::Relaxed).saturating_sub(now));
    }
    (count, if count == 0 { 0 } else { min_left / 1_000_000 })
}

/// Called once per second from the timer tick.
pub fn check() {
    let now = axhal::time::monotonic_time_nanos();
    for i in 0..MAX_TARGETS {
        let pid = TARGET_PIDS[i].load(Ordering::Relaxed);
        if pid == 0 || now < TARGET_DEADLINES[i].load(Ordering::Relaxed) {
            continue;
        }
        let Ok(data) = super::get_process_data(pid as u32) else {
            // Target is gone; free the slot.
            TARGET_PIDS[i].store(0, Ordering::Relaxed);
            continue;
        };
        static LAST_WARN: AtomicU64 = AtomicU64::new(0);
        if now.saturating_sub(LAST_WARN.load(Ordering::Relaxed)) > 5_000_000_000 {
            LAST_WARN.store(now, Ordering::Relaxed);
            // Report what the target is actually doing: this is what decides
            // whether the deadline can ever reach it (STAGES.md 69-70).
            for tid in data.proc.threads() {
                if let Ok(task) = super::get_task(tid) {
                    let pending_exit = task
                        .try_as_thread()
                        .map(|t| t.pending_exit())
                        .unwrap_or(false);
                    warn!(
                        "case deadline: pid {pid} tid {tid} state={:?} pending_exit={pending_exit}",
                        task.state()
                    );
                }
            }
        }
        let _ = &data;
        for p in super::processes() {
            if !is_self_or_descendant(&p, pid as u32, 0) {
                continue;
            }
            for tid in p.proc.threads() {
                let tid = tid as u64;
                let known = (0..MAX_KILL_TIDS)
                    .any(|i| KILL_TIDS[i].load(Ordering::Relaxed) == tid);
                if !known
                    && let Some(slot) =
                        (0..MAX_KILL_TIDS).find(|i| KILL_TIDS[*i].load(Ordering::Relaxed) == 0)
                {
                    KILL_TIDS[slot].store(tid, Ordering::Relaxed);
                }
                // A task blocked inside the kernel never reaches the user loop, so
                // the deadline flag alone cannot retire it. Mark the thread as
                // exiting as well: the user loop breaks on pending_exit() the moment
                // it wakes for any reason, and the SIGKILL below makes it wake.
                if let Ok(task) = super::get_task(tid as u32)
                    && let Some(thr) = task.try_as_thread()
                {
                    thr.set_exit();
                }
                let _ = super::send_signal_to_thread(
                    None,
                    tid as u32,
                    Some(starry_signal::SignalInfo::new_kernel(starry_signal::Signo::SIGKILL)),
                );
            }
        }
    }
}

/// Called from the user task loop: exits the task if its deadline expired.
pub fn exit_if_expired() {
    let me = current().id().as_u64();
    for slot in 0..MAX_KILL_TIDS {
        if KILL_TIDS[slot].load(Ordering::Relaxed) == me {
            KILL_TIDS[slot].store(0, Ordering::Relaxed);
            do_exit(137, true);
        }
    }
}

fn clear_kill_tids() {
    for slot in 0..MAX_KILL_TIDS {
        KILL_TIDS[slot].store(0, Ordering::Relaxed);
    }
}

/// Returns true if `p` is `target` or one of its descendants.
fn is_self_or_descendant(
    p: &alloc::sync::Arc<super::ProcessData>,
    target: u32,
    depth: usize,
) -> bool {
    if p.proc.pid() == target {
        return true;
    }
    if depth > 8 {
        return false;
    }
    match p.proc.parent() {
        Some(parent) => {
            if parent.pid() == target {
                true
            } else {
                match super::get_process_data(parent.pid()) {
                    Ok(pp) => is_self_or_descendant(&pp, target, depth + 1),
                    Err(_) => false,
                }
            }
        }
        None => false,
    }
}
