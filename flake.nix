{
  description = "Statera — Local-first, modular, AI-native Rust operations platform";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      version = "0.16.0";
      repoSlug = "HemangKumawat/statera";
      supportedSystems = {
        x86_64-linux = {
          arch = "amd64";
          # Update after v0.16.0 release tag using SHA256SUMS (`nix hash convert --hash-algo sha256 <hex>`)
          hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        };
        aarch64-linux = {
          arch = "arm64";
          # Update after v0.16.0 release tag using SHA256SUMS (`nix hash convert --hash-algo sha256 <hex>`)
          hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        };
      };
      forEachSystem = f:
        builtins.mapAttrs
          (system: meta: f system meta (import nixpkgs { inherit system; }))
          supportedSystems;
    in
    {
      packages = forEachSystem (system: meta: pkgs: {
        default = pkgs.stdenvNoCC.mkDerivation {
          pname = "statera";
          inherit version;

          src = pkgs.fetchurl {
            url = "https://github.com/${repoSlug}/releases/download/v${version}/statera-linux-${meta.arch}";
            hash = meta.hash;
          };

          dontUnpack = true;
          dontConfigure = true;
          dontBuild = true;
          dontPatchELF = true;
          dontStrip = true;

          installPhase = ''
            runHook preInstall
            install -Dm0755 "$src" "$out/bin/statera"
            runHook postInstall
          '';

          meta = with pkgs.lib; {
            description = "Local-first, modular, AI-native Rust operations platform for organizations";
            homepage = "https://github.com/${repoSlug}";
            license = with licenses; [ mit asl20 ];
            mainProgram = "statera";
            platforms = [ "x86_64-linux" "aarch64-linux" ];
          };
        };
      });

      apps = forEachSystem (system: _meta: _pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/statera";
        };
      });

      nixosModules.default = { config, lib, pkgs, ... }:
        let
          cfg = config.services.statera;
          defaultPkg = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
          startScript = pkgs.writeShellScript "statera-start" ''
            set -euo pipefail
            DB="/var/lib/statera/statera.db"
            if [ -n "''${CREDENTIALS_DIRECTORY:-}" ] && [ -r "''${CREDENTIALS_DIRECTORY}/webhook-secret" ]; then
              STATERA_WEBHOOK_SECRET="$(tr -d '\r\n' < "''${CREDENTIALS_DIRECTORY}/webhook-secret")"
              export STATERA_WEBHOOK_SECRET
            elif [ ! -f /var/lib/statera/.webhook-secret ]; then
              (umask 0077 && od -An -tx1 -N32 /dev/urandom | tr -d ' \n' > /var/lib/statera/.webhook-secret)
            fi
            if [ -z "''${STATERA_WEBHOOK_SECRET:-}" ] && [ -r /var/lib/statera/.webhook-secret ]; then
              STATERA_WEBHOOK_SECRET="$(tr -d '\r\n' < /var/lib/statera/.webhook-secret)"
              export STATERA_WEBHOOK_SECRET
            fi
            if [ ! -f "$DB" ]; then
              ${lib.getExe cfg.package} --db "$DB" init \
                --name ${lib.escapeShellArg cfg.company} \
                --country ${lib.escapeShellArg cfg.country}
              ${lib.getExe cfg.package} --db "$DB" module profile ${lib.escapeShellArg cfg.profile}
              ${lib.getExe cfg.package} --db "$DB" auth invite \
                --email ${lib.escapeShellArg cfg.ownerEmail} \
                --name "Owner" --role owner
            fi
            exec ${lib.getExe cfg.package} --db "$DB" serve \
              --host ${lib.escapeShellArg cfg.host} \
              --port ${toString cfg.port} \
              --fiscal-mode ${lib.escapeShellArg cfg.fiscalMode}
          '';
        in
        {
          options.services.statera = {
            enable = lib.mkEnableOption "Statera local-first operations platform";

            package = lib.mkOption {
              type = lib.types.package;
              default = defaultPkg;
              description = "Statera package to run.";
            };

            host = lib.mkOption {
              type = lib.types.str;
              default = "127.0.0.1";
              description = "Listen address for the Statera HTTP server.";
            };

            port = lib.mkOption {
              type = lib.types.port;
              default = 8432;
              description = "Listen port for the Statera HTTP server.";
            };

            fiscalMode = lib.mkOption {
              type = lib.types.enum [ "de_prod" "dev_sandbox" ];
              default = "de_prod";
              description = "Fiscal enforcement mode (de_prod or dev_sandbox).";
            };

            profile = lib.mkOption {
              type = lib.types.str;
              default = "minimal-books";
              description = "Initial workspace module profile applied on first boot.";
            };

            company = lib.mkOption {
              type = lib.types.str;
              default = "My Company GmbH";
              description = "Initial organization name on first boot.";
            };

            country = lib.mkOption {
              type = lib.types.str;
              default = "DE";
              description = "ISO-3166 country code for initial organization setup.";
            };

            ownerEmail = lib.mkOption {
              type = lib.types.str;
              default = "owner@statera.local";
              description = "Owner email address for the first-boot passkey enrollment invite.";
            };

            webhookSecretFile = lib.mkOption {
              type = lib.types.nullOr lib.types.path;
              default = null;
              description = "Path to a file containing STATERA_WEBHOOK_SECRET, loaded securely via systemd LoadCredential.";
            };

            publicUrl = lib.mkOption {
              type = lib.types.nullOr lib.types.str;
              default = null;
              description = "External HTTPS URL when running behind a reverse proxy.";
            };

            trustProxy = lib.mkOption {
              type = lib.types.bool;
              default = false;
              description = "Trust forwarded headers from trustedProxyIps.";
            };

            trustedProxyIps = lib.mkOption {
              type = lib.types.listOf lib.types.str;
              default = [ ];
              description = "Comma-joined proxy IP addresses or CIDRs passed to STATERA_TRUSTED_PROXY_IPS.";
            };

            allowedOrigins = lib.mkOption {
              type = lib.types.listOf lib.types.str;
              default = [ ];
              description = "Allowed WebAuthn / CORS origins passed to STATERA_ALLOWED_ORIGINS.";
            };

            extraEnvironment = lib.mkOption {
              type = lib.types.attrsOf lib.types.str;
              default = { };
              description = "Additional non-secret environment variables for Statera.";
            };
          };

          config = lib.mkIf cfg.enable {
            systemd.services.statera = {
              description = "Statera Local-First Operations OS";
              after = [ "network-online.target" ];
              wants = [ "network-online.target" ];
              wantedBy = [ "multi-user.target" ];

              environment =
                {
                  STATERA_DB = "/var/lib/statera/statera.db";
                  STATERA_HOST_PORT = toString cfg.port;
                  STATERA_TRUST_PROXY = if cfg.trustProxy then "1" else "0";
                }
                // lib.optionalAttrs (cfg.publicUrl != null) {
                  STATERA_PUBLIC_URL = cfg.publicUrl;
                }
                // lib.optionalAttrs (cfg.trustedProxyIps != [ ]) {
                  STATERA_TRUSTED_PROXY_IPS = lib.concatStringsSep "," cfg.trustedProxyIps;
                }
                // lib.optionalAttrs (cfg.allowedOrigins != [ ]) {
                  STATERA_ALLOWED_ORIGINS = lib.concatStringsSep "," cfg.allowedOrigins;
                }
                // cfg.extraEnvironment;

              serviceConfig = {
                Type = "simple";
                DynamicUser = true;
                StateDirectory = "statera";
                StateDirectoryMode = "0700";
                RuntimeDirectory = "statera";
                RuntimeDirectoryMode = "0700";
                LoadCredential = lib.optional (cfg.webhookSecretFile != null) "webhook-secret:${cfg.webhookSecretFile}";
                ExecStart = "${startScript}";
                Restart = "on-failure";
                RestartSec = "3s";
                UMask = "0077";
                NoNewPrivileges = true;
                PrivateTmp = true;
                PrivateDevices = true;
                ProtectSystem = "strict";
                ProtectHome = true;
                ProtectKernelTunables = true;
                ProtectKernelModules = true;
                ProtectControlGroups = true;
                RestrictAddressFamilies = [ "AF_INET" "AF_INET6" "AF_UNIX" ];
                RestrictNamespaces = true;
                RestrictRealtime = true;
                LockPersonality = true;
                MemoryDenyWriteExecute = true;
                CapabilityBoundingSet = "";
                AmbientCapabilities = "";
                SystemCallArchitectures = "native";
              };
            };
          };
        };
    };
}
