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
static KILL_TID: AtomicU64 = AtomicU64::new(0);

/// Arms (or clears, with `pid == 0`) a deadline for `pid` `ms` milliseconds from now.
pub fn arm(pid: i32, ms: u64) {
    if pid <= 0 || ms == 0 {
        TARGET_PID.store(0, Ordering::Relaxed);
        DEADLINE_NS.store(0, Ordering::Relaxed);
        KILL_TID.store(0, Ordering::Relaxed);
        return;
    }
    let now = axhal::time::monotonic_time_nanos();
    TARGET_PID.store(pid, Ordering::Relaxed);
    DEADLINE_NS.store(now + ms * 1_000_000, Ordering::Relaxed);
    KILL_TID.store(0, Ordering::Relaxed);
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
    if pid == 0 || KILL_TID.load(Ordering::Relaxed) != 0 {
        return;
    }
    let now = axhal::time::monotonic_time_nanos();
    if now < DEADLINE_NS.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(data) = super::get_process_data(pid as u32) {
        let tids = data.proc.threads();
        if let Some(tid) = tids.first() {
            warn!("case deadline: pid {pid} (tid {tid}) exceeded its deadline");
            // Two prongs: the flag lets a user-mode spinner exit at its next trap,
            // and the signal wakes a task that is blocked in a syscall (which
            // never returns to the loop on its own).
            KILL_TID.store(*tid as u64, Ordering::Relaxed);
            for tid in tids {
                let _ = super::send_signal_to_thread(
                    None,
                    tid,
                    Some(starry_signal::SignalInfo::new_kernel(starry_signal::Signo::SIGKILL)),
                );
            }
        }
    }
    TARGET_PID.store(0, Ordering::Relaxed);
}

/// Called from the user task loop: exits the task if its deadline expired.
pub fn exit_if_expired() {
    let tid = KILL_TID.load(Ordering::Relaxed);
    if tid != 0 && current().id().as_u64() == tid {
        KILL_TID.store(0, Ordering::Relaxed);
        do_exit(137, true);
    }
}
