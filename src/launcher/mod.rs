//! User-triggered launch shortcuts (JNE, CubeLab, and anything from config).

mod process;
mod spec;
#[cfg(any(windows, test))]
mod windows;

pub use process::{LaunchManager, LaunchOutcome, ProcState};
pub use spec::{Availability, LauncherSpec, default_specs, find_in_path};
