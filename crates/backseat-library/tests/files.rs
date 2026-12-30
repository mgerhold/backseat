//! The explicit file list of the embedded libraries names exactly the `.bs` files of the
//! repository's directory `library/core/` (decision 0033-core-library-and-prelude, §1), and every
//! embedded file passes the formatter's check, as `backseat fmt --check` does.
#![cfg(test)]

use std::path::Path;

use backseat_base::SourceMap;
use backseat_fmt::OperatorEnvironment;

/// The `.bs` files below `directory`, relative to `root`, with `/` as the separator.
fn source_files(root: &Path, directory: &Path, files: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_files(root, &path, files);
        } else if path.extension().is_some_and(|extension| extension == "bs") {
            let relative = path.strip_prefix(root).unwrap();
            let segments: Vec<String> = relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy().into_owned())
                .collect();
            files.push(segments.join("/"));
        }
    }
}

#[test]
fn the_file_list_names_exactly_the_files_of_the_library_directory() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library");
    let mut on_disk = Vec::new();
    source_files(&root, &root.join("core"), &mut on_disk);
    on_disk.sort();
    let mut listed: Vec<String> = backseat_library::FILES
        .iter()
        .map(|file| file.path().to_owned())
        .collect();
    listed.sort();
    assert_eq!(listed, on_disk);
    // The embedded text is the text on disk.
    for file in backseat_library::FILES {
        let text = std::fs::read_to_string(root.join(file.path())).unwrap();
        assert_eq!(file.text(), text, "{}", file.path());
    }
}

#[test]
fn the_embedded_files_are_formatted() {
    for file in backseat_library::FILES {
        let mut sources = SourceMap::new();
        let id = sources.add(file.path(), file.text()).unwrap();
        let formatted = backseat_fmt::format(id, file.text(), &OperatorEnvironment::new()).unwrap();
        assert!(
            formatted.diagnostics().is_empty(),
            "{}: {:?}",
            file.path(),
            formatted.diagnostics()
        );
        assert_eq!(
            formatted.text(),
            file.text(),
            "{} is not formatted",
            file.path()
        );
    }
}

#[test]
fn the_core_file_parses_without_diagnostics() {
    let mut sources = SourceMap::new();
    let file = backseat_library::add_core(&mut sources).unwrap();
    let parse = backseat_library::parse_core(file).unwrap();
    assert!(parse.diagnostics().is_empty(), "{:?}", parse.diagnostics());
}
