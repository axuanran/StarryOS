//! Kernel-side per-case deadline.
//!
//! Killing a stuck test case with a signal does not work: a task spinning in user
//! mode does not process signals (STAGES.md 45-54), and `timeout`'s SIGTERM and
//! our own SIGKILL both failed to remove it. So the runner arms a deadline here
//! instead and the kernel terminates the task at the next safe point.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use axtask::current;

use super::do_exit;

static TARGET_PID: AtomicI32 = AtomicI32::new(0);
static DEADLINE_NS: AtomicU64 = AtomicU64::new(0);
/// Threads that have to exit at their next trap (the case and its children).
const MAX_KILL_TIDS: usize = 8;
static KILL_TIDS: [AtomicU64; MAX_KILL_TIDS] = [const { AtomicU64::new(0) }; MAX_KILL_TIDS];

/// Arms (or clears, with `pid == 0`) a deadline for `pid` `ms` milliseconds from now.
pub fn arm(pid: i32, ms: u64) {
    if pid <= 0 || ms == 0 {
        TARGET_PID.store(0, Ordering::Relaxed);
        DEADLINE_NS.store(0, Ordering::Relaxed);
        clear_kill_tids();
        return;
    }
    let now = axhal::time::monotonic_time_nanos();
    TARGET_PID.store(pid, Ordering::Relaxed);
    DEADLINE_NS.store(now + ms * 1_000_000, Ordering::Relaxed);
    // Deliberately keep already-recorded kill flags: the runner arms targets one
    // at a time, and wiping them here let an earlier target escape (STAGES.md 61).
}

/// Returns `(pid, remaining_ms)` for the armed deadline.
pub fn status() -> (i32, u64) {
    let pid = TARGET_PID.load(Ordering::Relaxed);
    if pid == 0 {
        return (0, 0);
    }
    let now = axhal::time::monotonic_time_nanos();
    let deadline = DEADLINE_NS.load(Ordering::Relaxed);
    (pid, deadline.saturating_sub(now) / 1_000_000)
}

/// Called once per second from the timer tick: when the deadline passes, remember
/// which task has to go. It must not exit the task here (this is IRQ context,
/// where do_exit does not take effect, see STAGES.md 46).
pub fn check() {
    let pid = TARGET_PID.load(Ordering::Relaxed);
    if pid == 0 {
        return;
    }
    let now = axhal::time::monotonic_time_nanos();
    if now < DEADLINE_NS.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(data) = super::get_process_data(pid as u32) {
        // Kill the case and its descendants -- but NOT by process group: a
        // background job of a non-interactive shell shares the shell's group, so a
        // group sweep would kill the runner itself (observed in STAGES.md 60).
        let pgid = data.proc.group().pgid();
        let _ = pgid;
        static LAST_WARN: AtomicU64 = AtomicU64::new(0);
        if now.saturating_sub(LAST_WARN.load(Ordering::Relaxed)) > 5_000_000_000 {
            LAST_WARN.store(now, Ordering::Relaxed);
            warn!("case deadline: pid {pid} exceeded its deadline");
        }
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
                let _ = super::send_signal_to_thread(
                    None,
                    tid as u32,
                    Some(starry_signal::SignalInfo::new_kernel(starry_signal::Signo::SIGKILL)),
                );
            }
        }
    }
    // Deliberately keep TARGET_PID armed: if the case or one of its children is
    // still alive, the next tick fires again. A single shot was not enough.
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
