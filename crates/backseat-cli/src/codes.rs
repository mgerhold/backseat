//! The diagnostic codes of the errors that the CLI reports itself (development guide §6.1).
//! Errors of the driver carry their code ([`backseat_driver::DriverError::code`]); the codes
//! here that share a cause with a driver error have the same value, which the tests check.

/// A source file exceeds a limit of the compiler; the code of
/// [`backseat_driver::DriverError::Source`].
pub(crate) const SOURCE_LIMIT: &str = "E0029";

/// An output file (or stdout) cannot be written; the code of
/// [`backseat_driver::DriverError::WriteObject`].
pub(crate) const UNWRITABLE_OUTPUT: &str = "E0031";

/// `backseat fmt --check` found a file that would be reformatted.
pub(crate) const NOT_FORMATTED: &str = "E0035";

/// The language server stopped because its connection to the client failed.
pub(crate) const LANGUAGE_SERVER_CONNECTION: &str = "E0036";

/// `backseat run` cannot start the program that it built (decision 0028-ide-semantic-services,
/// §14).
pub(crate) const PROGRAM_START: &str = "E0075";

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use backseat_base::AddFileError;
    use backseat_driver::DriverError;

    use super::*;

    #[test]
    fn shared_causes_have_the_codes_of_the_driver_errors() {
        let too_large = DriverError::Source(AddFileError::FileTooLarge {
            name: "a.bs".to_owned(),
            len: 1 << 32,
        });
        assert_eq!(too_large.code().as_str(), SOURCE_LIMIT);
        let unwritable = DriverError::WriteObject {
            path: PathBuf::from("a.o"),
            source: std::io::Error::other("failure"),
        };
        assert_eq!(unwritable.code().as_str(), UNWRITABLE_OUTPUT);
    }
}
