//! Tests of object emission through the public API.
//!
//! The reference program is built by hand as BIR, lowered with [`lower_program`] and emitted as
//! an object file. The object is inspected with a minimal ELF64 reader in this file (header and
//! symbol table only), so the tests need neither an extra dependency nor a tool from the host:
//! they check the bytes that the compiler produced, independent of the machine they run on.
#![cfg(test)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use backseat_base::Target;
use backseat_codegen_llvm::{LlvmContext, ObjectEmissionError, lower_program};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, LocalId, Program, Statement, Terminator, Type,
};

/// The BIR of the Milestone 1 reference program `examples/answer.bs`:
///
/// ```text
/// function answer() ~> I32 {
///     42
/// }
///
/// function main() ~> I32 {
///     answer()
/// }
/// ```
fn reference_program() -> Program {
    let mut program = Program::new();
    let mut answer = Function::new("answer", [], Type::I32).unwrap();
    answer
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::I32(42).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    let answer: FuncId = program.add_function(answer).unwrap();
    let mut main = Function::new("main", [], Type::I32).unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            answer,
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let main = program.add_function(main).unwrap();
    program.set_entry(main);
    program
}

/// Lowers the reference program for `x86_64-unknown-linux-gnu` in a fresh context and returns
/// its object code.
fn reference_object() -> Vec<u8> {
    let context = LlvmContext::new();
    let module = lower_program(
        &context,
        &reference_program(),
        Target::x86_64_unknown_linux_gnu(),
        "answer.bs",
    )
    .unwrap();
    module.object_code().unwrap()
}

/// A fresh, uniquely named directory under the system temporary directory, removed on drop.
struct TempDir {
    /// The path of the directory.
    path: PathBuf,
}

impl TempDir {
    /// Creates the directory.
    fn new() -> Self {
        /// Distinguishes the directories of tests that run in parallel in this process.
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "backseat-codegen-llvm-object-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

// Constants of the ELF specification (System V ABI, generic and x86-64 supplements).

/// `ELFCLASS64`.
const ELF_CLASS_64: u8 = 2;
/// `ELFDATA2LSB` (little endian).
const ELF_DATA_LSB: u8 = 1;
/// `ET_REL` (relocatable object).
const ET_REL: u16 = 1;
/// `EM_X86_64`.
const EM_X86_64: u16 = 62;
/// `SHT_SYMTAB`.
const SHT_SYMTAB: u32 = 2;
/// `STB_LOCAL`.
const STB_LOCAL: u8 = 0;
/// `STB_GLOBAL`.
const STB_GLOBAL: u8 = 1;
/// `STT_FUNC`.
const STT_FUNC: u8 = 2;
/// `STT_FILE`.
const STT_FILE: u8 = 4;
/// `SHN_UNDEF`.
const SHN_UNDEF: u16 = 0;

/// Reads a little-endian `u16` at `offset`.
fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

/// Reads a little-endian `u32` at `offset`.
fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

/// Reads a little-endian `u64` at `offset` as `usize`.
fn usize_at(bytes: &[u8], offset: usize) -> usize {
    usize::try_from(u64::from_le_bytes(
        bytes[offset..offset + 8].try_into().unwrap(),
    ))
    .unwrap()
}

/// An entry of an ELF64 symbol table.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Symbol {
    /// The symbol name.
    name: String,
    /// The binding (`STB_*`).
    binding: u8,
    /// The type (`STT_*`).
    kind: u8,
    /// The index of the section that defines the symbol (`SHN_UNDEF` if undefined).
    section: u16,
}

/// The section header of an ELF64 file.
struct SectionHeader {
    /// `sh_type`.
    kind: u32,
    /// `sh_offset`.
    offset: usize,
    /// `sh_size`.
    size: usize,
    /// `sh_link`.
    link: u32,
    /// `sh_entsize`.
    entry_size: usize,
}

/// Reads the section header with index `index` of the little-endian ELF64 file `elf`.
fn section_header(elf: &[u8], index: usize) -> SectionHeader {
    let table_offset = usize_at(elf, 0x28); // e_shoff
    let entry_size = usize::from(u16_at(elf, 0x3a)); // e_shentsize
    let header = table_offset + index * entry_size;
    SectionHeader {
        kind: u32_at(elf, header + 0x04),
        offset: usize_at(elf, header + 0x18),
        size: usize_at(elf, header + 0x20),
        link: u32_at(elf, header + 0x28),
        entry_size: usize_at(elf, header + 0x38),
    }
}

/// Reads the NUL-terminated string at `offset` in the string table `strings`.
fn string_at(strings: &[u8], offset: usize) -> String {
    let rest = &strings[offset..];
    let end = rest.iter().position(|&byte| byte == 0).unwrap();
    String::from_utf8(rest[..end].to_vec()).unwrap()
}

/// Reads the symbols of the (only) symbol table of the little-endian ELF64 file `elf`.
fn symbols(elf: &[u8]) -> Vec<Symbol> {
    let section_count = usize::from(u16_at(elf, 0x3c)); // e_shnum
    let symtab = (0..section_count)
        .map(|index| section_header(elf, index))
        .find(|header| header.kind == SHT_SYMTAB)
        .expect("the object should have a symbol table");
    let strtab = section_header(elf, usize::try_from(symtab.link).unwrap());
    let strings = &elf[strtab.offset..strtab.offset + strtab.size];
    assert_eq!(symtab.entry_size, 24, "size of an Elf64_Sym");
    elf[symtab.offset..symtab.offset + symtab.size]
        .chunks_exact(symtab.entry_size)
        .map(|entry| Symbol {
            name: string_at(strings, usize::try_from(u32_at(entry, 0)).unwrap()),
            binding: entry[4] >> 4,
            kind: entry[4] & 0xf,
            section: u16_at(entry, 6),
        })
        .collect()
}

/// The symbol named `name` in `symbols`.
fn symbol<'s>(symbols: &'s [Symbol], name: &str) -> &'s Symbol {
    let mut matches = symbols.iter().filter(|symbol| symbol.name == name);
    let symbol = matches
        .next()
        .unwrap_or_else(|| panic!("no symbol `{name}` in {symbols:#?}"));
    assert_eq!(matches.next(), None, "duplicate symbol `{name}`");
    symbol
}

#[test]
fn reference_object_is_relocatable_x86_64_elf() {
    let elf = reference_object();

    assert_eq!(&elf[..4], b"\x7fELF", "ELF magic");
    assert_eq!(elf[4], ELF_CLASS_64, "EI_CLASS");
    assert_eq!(elf[5], ELF_DATA_LSB, "EI_DATA");
    assert_eq!(u16_at(&elf, 0x10), ET_REL, "e_type");
    assert_eq!(u16_at(&elf, 0x12), EM_X86_64, "e_machine");
}

#[test]
fn reference_object_contains_expected_symbols() {
    let symbols = symbols(&reference_object());

    let main = symbol(&symbols, "main");
    assert_eq!(
        (main.binding, main.kind),
        (STB_GLOBAL, STT_FUNC),
        "the C-ABI wrapper `main` is a global function: {main:?}"
    );
    assert_ne!(main.section, SHN_UNDEF, "`main` is defined: {main:?}");
    for name in ["answer", "backseat.main"] {
        let function = symbol(&symbols, name);
        assert_eq!(
            (function.binding, function.kind),
            (STB_LOCAL, STT_FUNC),
            "`{name}` is a local function: {function:?}"
        );
        assert_ne!(function.section, SHN_UNDEF, "`{name}` is defined");
    }
    // The module name ends up in the `STT_FILE` symbol; it contains no directories.
    let file = symbol(&symbols, "answer.bs");
    assert_eq!((file.binding, file.kind), (STB_LOCAL, STT_FILE));
    // `main` is the only global symbol, and nothing is undefined except the null symbol.
    let globals: Vec<&str> = symbols
        .iter()
        .filter(|symbol| symbol.binding != STB_LOCAL)
        .map(|symbol| symbol.name.as_str())
        .collect();
    assert_eq!(globals, ["main"]);
}

#[test]
fn emission_is_deterministic() {
    // Emitting the same module twice and lowering the program again in a fresh context both
    // yield identical bytes.
    let context = LlvmContext::new();
    let module = lower_program(
        &context,
        &reference_program(),
        Target::x86_64_unknown_linux_gnu(),
        "answer.bs",
    )
    .unwrap();
    let first = module.object_code().unwrap();

    assert_eq!(module.object_code().unwrap(), first);
    assert_eq!(reference_object(), first);
}

#[test]
fn written_object_matches_emitted_bytes() {
    let directory = TempDir::new();
    let path = directory.path.join("answer.o");
    std::fs::write(&path, b"stale contents").unwrap();
    let context = LlvmContext::new();
    let module = lower_program(
        &context,
        &reference_program(),
        Target::x86_64_unknown_linux_gnu(),
        "answer.bs",
    )
    .unwrap();

    module.write_object(&path).unwrap();

    assert_eq!(std::fs::read(&path).unwrap(), module.object_code().unwrap());
}

#[test]
fn unwritable_path_is_reported_as_error() {
    let directory = TempDir::new();
    let path = directory.path.join("missing-directory").join("answer.o");
    let context = LlvmContext::new();
    let module = lower_program(
        &context,
        &reference_program(),
        Target::x86_64_unknown_linux_gnu(),
        "answer.bs",
    )
    .unwrap();

    let error = module
        .write_object(&path)
        .expect_err("the parent directory does not exist");

    let ObjectEmissionError::Write {
        path: error_path,
        source,
    } = &error
    else {
        panic!("unexpected error: {error}");
    };
    assert_eq!(error_path, &path);
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
    let message = error.to_string();
    assert!(
        message.starts_with(&format!(
            "cannot write the object file {}: ",
            path.display()
        )),
        "{message}"
    );
    assert!(std::error::Error::source(&error).is_some());
    assert!(!path.exists());
}
