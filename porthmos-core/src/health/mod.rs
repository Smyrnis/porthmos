use std::time::Duration;

pub(crate) const PROBE_INTERVAL: Duration = Duration::from_secs(10);
pub(crate) use porthmos_kernel::tasks::wait_unless_cancelled;

#[cfg(test)]
mod tests;
