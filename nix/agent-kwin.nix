# Makes a desktop without a screen for each agent, with the KWin of the system. As released by its author, since nixpkgs does not have it; the AppImage takes the same file.
{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
}:

stdenv.mkDerivation (final: {
  pname = "agent-kwin";
  version = "1.1.0";
  src = fetchurl {
    url = "https://github.com/isac322/agent-kwin/releases/download/v${final.version}/agent-kwin-${final.version}-x86_64-linux-gnu.tar.gz";
    hash = "sha256-hXo5ViJt44YgX6oB/KcC0SZCi0isYcUKtz/k/gLsFe0=";
  };

  nativeBuildInputs = [ autoPatchelfHook ];
  buildInputs = [ stdenv.cc.cc.lib ];
  dontStrip = true;

  installPhase = ''
    runHook preInstall
    install -Dm755 agent-kwin $out/bin/agent-kwin
    install -Dm644 -t $out/share/licenses/agent-kwin LICENSE THIRD-PARTY-LICENSES.txt
    runHook postInstall
  '';

  meta = {
    description = "MCP server for programs with windows on a virtual KDE Plasma desktop";
    homepage = "https://github.com/isac322/agent-kwin";
    license = lib.licenses.mit;
    mainProgram = "agent-kwin";
    platforms = [ "x86_64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})
