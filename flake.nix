{
  description = "Backseat development environment and release build";

  # The exact revision is pinned in flake.lock. See docs/decisions/0001-toolchain-versions.md
  # for the chosen versions and the update procedure.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      llvmPackages = pkgs.llvmPackages_23;
    in
    {
      # The release archive `backseat-<version>-x86_64-unknown-linux-musl.tar.gz` with a fully
      # static `backseat` (decision 0030 §7). `nix flake check` only evaluates it; building it
      # compiles static LLVM unless the Cachix cache `backseat` has it.
      packages.${system}.backseat-dist = import ./nix/backseat-dist.nix {
        inherit pkgs;
        src = ./.;
      };

      devShells.${system}.default = pkgs.mkShell {
        packages = [
          pkgs.rustc
          pkgs.cargo
          pkgs.rustfmt
          pkgs.clippy
          pkgs.rust-analyzer
          pkgs.cargo-llvm-cov
          pkgs.mdbook
          # Builds, lints, tests and packages the VS Code extension in editors/vscode/
          # (decision 0018 §8). The package includes npm.
          pkgs.nodejs_26
          llvmPackages.llvm
          llvmPackages.clang
          llvmPackages.lld
          # `unshare` runs fixture programs without network access (decision 0002 §3).
          pkgs.util-linux
        ];

        # llvm-sys (used by Inkwell) finds LLVM through the llvm-config in this prefix,
        # so no system LLVM is picked up.
        LLVM_SYS_231_PREFIX = "${llvmPackages.llvm.dev}";

        # cargo-llvm-cov needs llvm-cov and llvm-profdata from the same LLVM as rustc. The
        # nixpkgs rustc has no rustup `llvm-tools` component, so point it at the pinned LLVM.
        # See docs/decisions/0004-test-coverage.md.
        LLVM_COV = "${llvmPackages.llvm}/bin/llvm-cov";
        LLVM_PROFDATA = "${llvmPackages.llvm}/bin/llvm-profdata";

        # The C runtime objects and the static C library (`rcrt1.o`, `crti.o`, `crtn.o`,
        # `libc.a`) with which `backseat build` links static executables for the default target
        # `x86_64-unknown-linux-musl` (decision 0023). musl is deliberately not in `packages`:
        # there it would add its headers and libraries to the flags of the Nix compiler wrapper,
        # which compiles for glibc.
        BACKSEAT_MUSL_DIR = "${pkgs.musl}/lib";
      };
    };
}
