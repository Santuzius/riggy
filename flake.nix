{
  description = "Riggy: a small drone on your desktop that speaks for your AI agent and shows what it is doing";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in
    {
      # The Rust toolchain comes from rustup, pinned by rust-toolchain.toml; the shell adds Godot and what the crates link.
      devShells.${system}.default = pkgs.mkShell {
        nativeBuildInputs = [
          pkgs.pkg-config
          pkgs.godot_4
          # libclang for signalsmith-stretch, which is written in C++.
          pkgs.rustPlatform.bindgenHook
        ];
        buildInputs = [ pkgs.alsa-lib ];
        # The linker that comes with Rust does not record where the libraries of Nix are, so the programs would not find libstdc++.
        CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS = "-Clinker-features=-lld";
      };
    };
}
