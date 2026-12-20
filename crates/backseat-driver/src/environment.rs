//! The process environment as the provider of the environment variables that compile-time code
//! reads through granted capabilities (decision 0015-capability-gate, §3).

use std::ffi::OsString;

use backseat_sema::Environment;

/// The environment of the running process, read with [`std::env::var_os`].
///
/// [`Compilation::load`](crate::Compilation::load) installs it. The semantic database asks it
/// only for a variable whose `Capability::ReadEnv` the execution policy grants, at most once
/// per name and revision; since nothing is granted by default, a compilation reads no variable
/// unless its caller grants one. A change of the process environment is seen only after a new
/// revision, e.g. after [`Compilation::set_environment`](crate::Compilation::set_environment).
#[derive(Clone, Copy, Default, Debug)]
pub struct ProcessEnvironment;

impl Environment for ProcessEnvironment {
    fn variable(&self, name: &str) -> Option<OsString> {
        std::env::var_os(name)
    }
}
