# Riggy as released: the programs from the release's AppImage, linked against nixpkgs' libraries instead of being compiled. Nix only downloads them, with no binary cache to set up.
{
  lib,
  stdenv,
  callPackage,
  fetchurl,
  appimageTools,
  autoPatchelfHook,
  alsa-lib,
  fontconfig,
  searxng,
  libGL,
  libx11,
  libxcursor,
  libxext,
  libxfixes,
  libxi,
  libxinerama,
  libxkbcommon,
  libxrandr,
  libxrender,
  playwright-driver,
  vulkan-loader,
  wireproxy,
}:

let
  agent-kwin = callPackage ./agent-kwin.nix { };
  release = lib.importJSON ./release.json;
  inherit (release) version;
in
stdenv.mkDerivation {
  pname = "riggy";
  inherit version;
  src = appimageTools.extract {
    pname = "riggy";
    inherit version;
    src = fetchurl {
      url = "https://github.com/Santuzius/riggy/releases/download/v${version}/Riggy-${version}-x86_64.AppImage";
      inherit (release) hash;
    };
  };

  nativeBuildInputs = [ autoPatchelfHook ];
  buildInputs = [
    alsa-lib
    stdenv.cc.cc.lib
    vulkan-loader
  ];
  # What Godot loads while running.
  runtimeDependencies = [
    fontconfig.lib
    libGL
    libx11
    libxcursor
    libxext
    libxfixes
    libxi
    libxinerama
    libxkbcommon
    libxrandr
    libxrender
    vulkan-loader
  ];
  # The programs are stripped already.
  dontStrip = true;

  # Each program looks for the others next to itself, so they stay in one folder. SearXNG and wireproxy, behind the search, and the browser that reads pages come from nixpkgs and are updated with it. agent-kwin is linked anew for Nix. As riggy-mcp and riggy-browser the core is one of the MCP servers, for entries of agents made before 0.14.
  installPhase = ''
    runHook preInstall
    mkdir -p $out/libexec $out/bin $out/share
    cp -r usr/bin $out/libexec/riggy
    ln -s ${searxng}/bin/searxng-run $out/libexec/riggy/searxng-run
    ln -sf ${wireproxy}/bin/wireproxy $out/libexec/riggy/wireproxy
    ln -sf ${agent-kwin}/bin/agent-kwin $out/libexec/riggy/agent-kwin
    ln -s ${playwright-driver.components.chromium-headless-shell}/chrome-headless-shell-*/chrome-headless-shell $out/libexec/riggy/chrome-headless-shell
    ln -s $out/libexec/riggy/riggy $out/bin/riggy
    ln -s $out/libexec/riggy/riggy $out/bin/riggy-mcp
    ln -s $out/libexec/riggy/riggy $out/bin/riggy-browser
    cp -r usr/share/{applications,icons,licenses} $out/share/
    runHook postInstall
  '';

  meta = {
    description = "Small drone on your desktop that speaks for your AI agent and shows what it is doing";
    homepage = "https://github.com/Santuzius/riggy";
    # The program and the avatar.
    license = with lib.licenses; [
      agpl3Plus
      cc-by-40
    ];
    mainProgram = "riggy";
    platforms = [ "x86_64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
}
