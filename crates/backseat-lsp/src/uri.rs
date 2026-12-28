//! `file:` URIs and paths (decision 0028-ide-semantic-services, §1, owner D8): the server
//! converts them itself, by percent-decoding and percent-encoding the path, and keeps every
//! other URI as a string (decision 0007, §1). A document with another scheme, such as
//! `untitled:`, has no path.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The local path of the `file:` URI `uri` with an empty or `localhost` authority,
/// percent-decoded; `None` for other URIs and for paths that are not valid UTF-8.
pub(crate) fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path = if rest.starts_with('/') {
        rest
    } else {
        rest.strip_prefix("localhost")
            .filter(|path| path.starts_with('/'))?
    };
    let path = path.split(['?', '#']).next().unwrap_or_default();
    percent_decode(path).map(PathBuf::from)
}

/// The `file:` URI of the absolute path `path`: `file://` followed by the path, with every byte
/// percent-encoded except the unreserved characters of RFC 3986 and `/`.
pub(crate) fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            uri.push(char::from(byte));
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// `text` with each `%XX` replaced by the byte `XX`, or `None` if an escape is malformed or
/// the result is not valid UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let hex = tail.get(..2)?;
            let hex = std::str::from_utf8(hex).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = tail.get(2..)?;
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_are_decoded() {
        assert_eq!(
            file_path("file:///a%20b/c%C3%A9/project.bs"),
            Some(PathBuf::from("/a b/cé/project.bs"))
        );
        assert_eq!(
            file_path("file://localhost/a/project.bs?x#y"),
            Some(PathBuf::from("/a/project.bs"))
        );
        assert_eq!(
            file_path("file:///p/sr%63/a.bs"),
            Some(PathBuf::from("/p/src/a.bs"))
        );
    }

    #[test]
    fn other_uris_have_no_path() {
        for uri in [
            "untitled:Untitled-1",
            "file://host/root/a.bs",
            "file://localhostx/a",
            "file:relative",
            "file:///root/%ZZ/a.bs",
            "file:///root/%FF/a.bs",
            "file:///root/%2",
        ] {
            assert_eq!(file_path(uri), None, "{uri}");
        }
    }

    #[test]
    fn paths_are_encoded_and_decoded_back() {
        let path = Path::new("/home/u/a b/c#d%e/é/shapes_demo-1.0~x.bs");
        let uri = file_uri(path);
        assert_eq!(
            uri,
            "file:///home/u/a%20b/c%23d%25e/%C3%A9/shapes_demo-1.0~x.bs"
        );
        assert_eq!(file_path(&uri).as_deref(), Some(path));
    }
}
