{
  description = "Riggy: a small drone on your desktop that speaks for your AI agent and shows what it is doing";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # The speech server that the AppImage contains.
    qwentts-nix = {
      url = "github:Santuzius/qwentts-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      qwentts-nix,
    }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in
    {
      packages.${system} = {
        default = pkgs.callPackage ./nix/package-bin.nix { };
        # For scripts/build-appimage.sh.
        speech-server-source = qwentts-nix.packages.${system}.default.src;
        # Without the C library, so it runs on any distribution.
        wireproxy = pkgs.wireproxy.overrideAttrs (old: {
          env = (old.env or { }) // {
            CGO_ENABLED = "0";
          };
        });
      };

      nixosModules.default = import ./nix/module.nix self;

      devShells.${system} = {
        # The Rust toolchain comes from rustup, pinned by rust-toolchain.toml; the shell adds Godot and what the crates link.
        default = pkgs.mkShell {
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

        # For scripts/build-room.sh.
        room = pkgs.mkShell {
          packages = [
            pkgs.blender
            pkgs.godot_4
            pkgs.openimagedenoise
            pkgs.unzip
          ];
          RIGGY_ROOM_SHELL = 1;
        };
      };
    };
}
