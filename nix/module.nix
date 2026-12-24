# Installs Riggy with its start menu entry. Everything else belongs to the user: Riggy starts its speech server itself and enters itself for autostart.
self:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.services.riggy;
in
{
  options.services.riggy = {
    enable = lib.mkEnableOption "Riggy, the small drone that speaks for your AI agent";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "riggy.packages.\${system}.default";
      description = "The Riggy package.";
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];
  };
}
