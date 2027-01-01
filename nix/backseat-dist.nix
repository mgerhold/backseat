# The release archive of the compiler (decision 0030): a fully static musl `backseat` with static
# LLVM, a static `ld.lld`, the musl files that `backseat build` links against, Backseat's license
# and the generated THIRD-PARTY-NOTICES, packed reproducibly into
# `backseat-<version>-x86_64-unknown-linux-musl.tar.gz`.
#
# Built by the flake output `packages.x86_64-linux.backseat-dist`. Static LLVM and LLD are not in
# cache.nixos.org; CI builds them once and keeps them in the Cachix cache `backseat`
# (development guide §3, §4).
{ pkgs, src }:

let
  inherit (pkgs) lib pkgsStatic;

  version = (lib.importTOML (src + "/Cargo.toml")).workspace.package.version;
  name = "backseat-${version}-x86_64-unknown-linux-musl";

  # What static LLVM and LLD leave out (decision 0030 §2): only the X86 backend, which is all
  # that Inkwell's `target-x86` uses, and no libxml2, libffi, zlib or zstd, none of which code
  # generation or the musl link uses. These are CMake options of the nixpkgs derivations, not
  # patches to LLVM's sources. The C and C++ libraries left in the binaries are listed in
  # THIRD-PARTY-NOTICES: musl and GCC's libstdc++ and libgcc.
  llvmCmakeFlags = [
    "-DLLVM_TARGETS_TO_BUILD=X86"
    "-DLLVM_ENABLE_LIBXML2=OFF"
    "-DLLVM_ENABLE_FFI=OFF"
    "-DLLVM_ENABLE_ZLIB=OFF"
    "-DLLVM_ENABLE_ZSTD=OFF"
  ];

  # LLVM and LLD 23.1.6, the dev shell's version (decision 0001), for the static musl host.
  # Overriding the scope makes LLD build against the same reduced LLVM.
  llvmPackages = pkgsStatic.llvmPackages_23.overrideScope (
    _final: prev: {
      libllvm = prev.libllvm.override {
        libffi = null;
        libxml2 = null;
        zlib = null;
        ncurses = null;
        enablePFM = false;
        enablePolly = false;
        enableTerminfo = false;
        devExtraCmakeFlags = llvmCmakeFlags;
      };
      lld = prev.lld.override {
        libxml2 = null;
        devExtraCmakeFlags = llvmCmakeFlags;
      };
    }
  );

  # Only what the Rust build reads, so that changes to the documentation, the examples or the
  # tests do not rebuild the compiler.
  rustSource = lib.fileset.toSource {
    root = src;
    fileset = lib.fileset.unions [
      (src + "/Cargo.toml")
      (src + "/Cargo.lock")
      (src + "/crates")
      # The embedded sources of the core library (`include_str!` in `backseat-library`).
      (src + "/library")
      (src + "/about.toml")
      (src + "/about.hbs")
    ];
  };

  # `backseat` with static LLVM (decision 0030 §2), and the notices of every Rust crate linked
  # into it, generated offline from the vendored crate sources with the committed `about.toml`
  # and `about.hbs` (decision 0030 §6). `--fail` and the list of accepted licenses make a crate
  # with another license fail the build.
  backseat = pkgsStatic.rustPlatform.buildRustPackage {
    pname = "backseat";
    inherit version;
    src = rustSource;
    cargoLock.lockFile = src + "/Cargo.lock";

    cargoBuildFlags = [
      "--package"
      "backseat-cli"
    ];
    buildNoDefaultFeatures = true;
    buildFeatures = [ "llvm-static" ];

    # The tests need the dev shell's toolchain (Clang, LLD, musl and dynamic LLVM); CI runs
    # them there.
    doCheck = false;

    nativeBuildInputs = [ pkgs.cargo-about ];

    env = {
      # llvm-sys finds the static LLVM through its `llvm-config`.
      LLVM_SYS_231_PREFIX = "${llvmPackages.llvm.dev}";
      # A static executable that is not position independent: the musl target of Rust links a
      # static PIE by default, but the `libstdc++.a` of `pkgsStatic` is not compiled as PIC.
      # `-lc` once more after `-lstdc++`, which llvm-sys adds after the C library, so that the
      # linker resolves the C functions that `libstdc++.a` uses.
      RUSTFLAGS = "-C relocation-model=static -C link-arg=-lc";
    };

    postInstall = ''
      mkdir -p "$out/share/doc/backseat"
      cargo about generate --frozen --fail \
        --manifest-path crates/backseat-cli/Cargo.toml \
        --no-default-features --features llvm-static \
        --output-file "$out/share/doc/backseat/rust-crates.txt" \
        about.hbs
    '';
  };

  # The license texts of the C and C++ code in the archive, from the Nix sources (decision
  # 0030 §6): musl (in `libc.a` and inside both binaries), LLVM and LLD (LLVM's license also
  # covers the libunwind that Rust's musl target links into `backseat`), and GCC's libstdc++
  # (in both binaries) and libgcc (in `ld.lld`), the C++ runtime of the static build.
  gcc = pkgsStatic.stdenv.cc.cc;
  cLicenses = pkgs.runCommand "backseat-c-licenses" { } ''
    mkdir -p "$out" musl gcc
    tar -xf ${pkgs.musl.src} -C musl --strip-components=1 --wildcards '*/COPYRIGHT'
    tar -xf ${gcc.src} -C gcc --strip-components=1 --wildcards '*/COPYING3' '*/COPYING.RUNTIME'
    cp musl/COPYRIGHT "$out/musl"
    cp ${llvmPackages.llvm.src}/llvm/LICENSE.TXT "$out/llvm"
    cp ${llvmPackages.lld.src}/lld/LICENSE.TXT "$out/lld"
    cat gcc/COPYING.RUNTIME gcc/COPYING3 > "$out/gcc"
  '';

  notices = pkgs.writeText "THIRD-PARTY-NOTICES-header" ''
    Third-party notices for Backseat ${version} (${name})

    The files of this archive contain code of the following projects:

    - bin/backseat: the Rust crates listed in part 1 (among them the mimalloc C library of
      libmimalloc-sys); Rust's standard library; LLVM ${llvmPackages.llvm.version},
      and LLVM's libunwind, which Rust's musl target links; musl ${pkgs.musl.version}; GCC ${gcc.version}'s libstdc++.
    - lib/backseat/bin/ld.lld: LLD and LLVM ${llvmPackages.lld.version}; musl ${pkgs.musl.version}; GCC ${gcc.version}'s libstdc++
      and libgcc.
    - lib/backseat/x86_64-unknown-linux-musl/: musl ${pkgs.musl.version}.

    Rust's standard library is licensed under the MIT license or the Apache License 2.0;
    the copyrights are retained by the contributors to the Rust project
    (https://www.rust-lang.org/policies/licenses). Both license texts are in part 1.
    LLVM's libunwind has the license of LLVM in part 2.

    Programs that `backseat build` links for the default target contain musl, whose
    license is in part 2.
  '';
in
pkgs.runCommand "${name}.tar.gz"
  {
    nativeBuildInputs = [ pkgs.binutils ];
    passthru = {
      inherit backseat llvmPackages;
      inherit (llvmPackages) llvm lld;
    };
  }
  ''
    root="$TMPDIR/${name}"
    mkdir -p "$root/bin" "$root/lib/backseat/bin" "$root/lib/backseat/x86_64-unknown-linux-musl" \
      "$root/share/doc/backseat"

    install -m 0755 ${backseat}/bin/backseat "$root/bin/backseat"
    install -m 0755 ${llvmPackages.lld}/bin/ld.lld "$root/lib/backseat/bin/ld.lld"
    strip --strip-all "$root/bin/backseat" "$root/lib/backseat/bin/ld.lld"
    for file in rcrt1.o crti.o crtn.o libc.a; do
      install -m 0644 ${pkgs.musl}/lib/$file "$root/lib/backseat/x86_64-unknown-linux-musl/$file"
    done

    install -m 0644 ${src + "/LICENSE"} "$root/share/doc/backseat/LICENSE"
    section() {
      printf '\n%s\n%s\n\n' "================================================================================" "$1"
    }
    {
      cat ${notices}
      section "Part 1: Rust crates"
      cat ${backseat}/share/doc/backseat/rust-crates.txt
      section "Part 2: C and C++ libraries"
      section "musl ${pkgs.musl.version} (MIT): COPYRIGHT"
      cat ${cLicenses}/musl
      section "LLVM ${llvmPackages.llvm.version} (Apache-2.0 WITH LLVM-exception, and the legacy NCSA license): llvm/LICENSE.TXT"
      cat ${cLicenses}/llvm
      section "LLD ${llvmPackages.lld.version} (Apache-2.0 WITH LLVM-exception, and the legacy NCSA license): lld/LICENSE.TXT"
      cat ${cLicenses}/lld
      section "GCC ${gcc.version} libstdc++ and libgcc (GPL-3.0-or-later WITH GCC-exception-3.1): COPYING.RUNTIME and COPYING3"
      cat ${cLicenses}/gcc
    } > "$root/share/doc/backseat/THIRD-PARTY-NOTICES"
    chmod 0644 "$root/share/doc/backseat/THIRD-PARTY-NOTICES"

    mkdir -p "$out"
    tar --create --format=gnu --sort=name --mtime="@$SOURCE_DATE_EPOCH" \
      --owner=0 --group=0 --numeric-owner --directory="$TMPDIR" "${name}" \
      | gzip -9 -n > "$out/${name}.tar.gz"
  ''
