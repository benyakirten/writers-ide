#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod evidence;
#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod exit;
#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
mod linux;
mod mode;
#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
mod status_linux;
#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod work;

#[cfg(test)]
pub(crate) use evidence::{withhold_host_release, StatusClose};
#[cfg(test)]
pub(crate) use exit::dispatch_exit;
#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
pub(crate) use linux::run;
pub(crate) use mode::check;
#[cfg(feature = "manuscript-window-benchmark")]
pub(crate) use mode::MANUSCRIPT_PRODUCT;
