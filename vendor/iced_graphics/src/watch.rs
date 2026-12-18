//! hyprdesk (MLG-687): calls into the graphics driver that never return.
//!
//! Before configuring or destroying a surface, wgpu waits without any limit
//! for the GPU to finish its work. When the driver lost a submission (NVIDIA,
//! waking from suspend), that wait never ends and the event loop is stuck for
//! good. Nothing in this thread can tell: another one compares
//! [`running_call`] from time to time.

use std::sync::atomic::{AtomicU64, Ordering};

/// Odd while a call runs; changes at each start and each end.
static CALLS: AtomicU64 = AtomicU64::new(0);

/// Runs a call into the graphics driver. Not nested: the event loop is the
/// only caller, one call at a time.
pub fn graphics<R>(call: impl FnOnce() -> R) -> R {
    struct End;
    impl Drop for End {
        fn drop(&mut self) {
            let _ = CALLS.fetch_add(1, Ordering::Release);
        }
    }
    let _ = CALLS.fetch_add(1, Ordering::Release);
    let _end = End;
    call()
}

/// The call into the graphics driver being run, if any. The same number seen
/// again later is the same call, still not finished.
pub fn running_call() -> Option<u64> {
    let calls = CALLS.load(Ordering::Acquire);
    (calls % 2 == 1).then_some(calls)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_the_running_call() {
        assert_eq!(running_call(), None);
        let first = graphics(running_call);
        assert!(first.is_some());
        assert_eq!(running_call(), None);
        assert_ne!(graphics(running_call), first);
        let panicked = std::panic::catch_unwind(|| graphics(|| panic!("driver")));
        assert!(panicked.is_err());
        assert_eq!(running_call(), None);
    }
}
