//! Windows-Adapter. Der lokale Hardwaretest funktioniert weiterhin ohne Netzwerksitzung.
#[cfg(any(windows, test))]
mod assets;
#[cfg(any(windows, test))]
mod audio;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod controller;
#[cfg(any(windows, test))]
mod controls;
#[cfg(windows)]
mod couch;
#[cfg(any(windows, test))]
mod crop;
#[cfg(any(windows, test))]
mod driver;
#[cfg(any(windows, test))]
mod limits;
#[cfg(any(windows, test))]
mod pacing;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod trial;

#[cfg(windows)]
pub use couch::{StreamOutput, preview_window, run_split, run_window, validate_window, windows};
#[cfg(windows)]
pub use driver::{DriverStatus, driver_status, install_driver};
#[cfg(windows)]
pub use pacing::Timing;
#[cfg(windows)]
pub use platform::driver_present;
#[cfg(windows)]
pub use trial::run as run_local;
