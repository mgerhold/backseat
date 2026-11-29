{
  description = "Backseat development environment";

  # The exact revision is pinned in flake.lock. See docs/decisions/0001-toolchain-versions.md
  # for the chosen versions and the update procedure.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
  inputs.flake-utils.url = "github:numtide/flake-utils";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      llvmPackages = pkgs.llvmPackages_23;
    in
    {
      devShells.${system}.default = pkgs.mkShell {
        packages = [
          pkgs.rustc
          pkgs.cargo
          pkgs.rustfmt
          pkgs.clippy
          pkgs.rust-analyzer
          llvmPackages.llvm
          llvmPackages.clang
          llvmPackages.lld
        ];

        # llvm-sys (used by Inkwell) finds LLVM through the llvm-config in this prefix,
        # so no system LLVM is picked up.
        LLVM_SYS_231_PREFIX = "${llvmPackages.llvm.dev}";
      };
    };
}
