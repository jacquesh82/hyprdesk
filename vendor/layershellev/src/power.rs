//! hyprdesk (MLG-630): when a surface may be drawn.
//!
//! An output turned off (DPMS) releases no buffer: drawing there blocks on
//! the swapchain, and every rebuilt swapchain stays allocated until the
//! output is back. `wlr-output-power-management` says which outputs are off;
//! their surfaces wait, then are redrawn as soon as the output is on.

use std::time::{Duration, Instant};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, globals::GlobalList,
    protocol::wl_output::WlOutput,
};
use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1,
    zwlr_output_power_v1::{self, ZwlrOutputPowerV1},
};

use crate::WindowState;

/// Longest wait between two attempts on a surface that keeps failing.
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

/// Power state of the outputs, when the compositor tells it.
#[derive(Debug, Default)]
pub(crate) struct OutputPowers {
    manager: Option<ZwlrOutputPowerManagerV1>,
    outputs: Vec<(WlOutput, ZwlrOutputPowerV1, bool)>,
}

impl OutputPowers {
    pub(crate) fn bind<T: 'static>(
        &mut self,
        globals: &GlobalList,
        qh: &QueueHandle<WindowState<T>>,
    ) {
        self.manager = globals
            .bind::<ZwlrOutputPowerManagerV1, _, _>(qh, 1..=1, ())
            .ok();
    }

    pub(crate) fn watch<T: 'static>(
        &mut self,
        output: &WlOutput,
        qh: &QueueHandle<WindowState<T>>,
    ) {
        if let Some(manager) = &self.manager
            && !self.outputs.iter().any(|(o, ..)| o == output)
        {
            let power = manager.get_output_power(output, qh, output.clone());
            self.outputs.push((output.clone(), power, false));
        }
    }

    pub(crate) fn forget(&mut self, output: &WlOutput) {
        for (_, power, _) in self.outputs.extract_if(.., |(o, ..)| o == output) {
            power.destroy();
        }
    }

    fn set_off(&mut self, output: &WlOutput, off: bool) {
        for entry in self.outputs.iter_mut().filter(|(o, ..)| o == output) {
            entry.2 = off;
        }
    }

    /// Is the output of a surface off? A surface that is on no known output
    /// waits only when all of them are off.
    pub(crate) fn is_off(&self, output: Option<&WlOutput>) -> bool {
        match output {
            Some(output) => self.outputs.iter().any(|(o, _, off)| o == output && *off),
            None => !self.outputs.is_empty() && self.outputs.iter().all(|(.., off)| *off),
        }
    }
}

impl<T: 'static> Dispatch<ZwlrOutputPowerV1, WlOutput> for WindowState<T> {
    fn event(
        state: &mut Self,
        _proxy: &ZwlrOutputPowerV1,
        event: <ZwlrOutputPowerV1 as Proxy>::Event,
        output: &WlOutput,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_power_v1::Event::Mode { mode } => {
                let off = mode == WEnum::Value(zwlr_output_power_v1::Mode::Off);
                log::debug!(
                    "output {:?}: {}",
                    output.id(),
                    if off { "off" } else { "on" }
                );
                state.output_powers.set_off(output, off);
            }
            // No longer told: drawn as before.
            zwlr_output_power_v1::Event::Failed => state.output_powers.forget(output),
            _ => {}
        }
    }
}

delegate_noop!(@<T> WindowState<T>: ignore ZwlrOutputPowerManagerV1);

/// Failed presentations of a surface since the compositor last showed it.
#[derive(Debug, Default)]
pub(crate) struct PresentFailures {
    count: u32,
    retry_at: Option<Instant>,
}

impl PresentFailures {
    /// Notes a failure; returns whether the swapchain should be rebuilt. The
    /// first failure is retried at once on a new swapchain (MLG-588), the
    /// next ones less and less often: each rebuild may hold memory until the
    /// output shows the surface again.
    pub(crate) fn note(&mut self, now: Instant) -> bool {
        self.count = self.count.saturating_add(1);
        self.retry_at = Some(now + retry_delay(self.count));
        self.count.is_power_of_two()
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Time left before the next attempt.
    pub(crate) fn wait(&self, now: Instant) -> Duration {
        self.retry_at
            .map_or(Duration::ZERO, |at| at.saturating_duration_since(now))
    }
}

/// 0 s, then 2, 4, 8, 16, 30, 30… s.
fn retry_delay(count: u32) -> Duration {
    match count {
        0 | 1 => Duration::ZERO,
        n => Duration::from_secs(1 << (n - 1).min(5)).min(MAX_RETRY_DELAY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_failure_is_repaired_at_once() {
        let now = Instant::now();
        let mut f = PresentFailures::default();
        assert_eq!(f.wait(now), Duration::ZERO);
        assert!(f.note(now));
        assert_eq!(f.wait(now), Duration::ZERO);
    }

    #[test]
    fn repeated_failures_rebuild_rarely() {
        let mut now = Instant::now();
        let start = now;
        let mut f = PresentFailures::default();
        let mut rebuilt = 0;
        // A whole night with the output off, on a compositor that does not
        // tell it.
        while now - start < Duration::from_secs(8 * 3600) {
            rebuilt += u32::from(f.note(now));
            now += f.wait(now).max(Duration::from_secs(1));
        }
        assert!(rebuilt <= 11, "{rebuilt}");
        assert_eq!(f.wait(now - MAX_RETRY_DELAY), MAX_RETRY_DELAY);
        f.clear();
        assert!(f.note(now));
        assert_eq!(f.wait(now), Duration::ZERO);
    }
}
