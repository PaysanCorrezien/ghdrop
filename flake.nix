{
  description = "ghdrop: upload files to Cloudflare R2 and print public URLs";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in {
      packages = forAll (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "ghdrop";
          version = "0.1.0";
          src = self;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.makeWrapper ];
          postInstall = "wrapProgram $out/bin/ghdrop --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.ffmpeg-headless ]}";
          meta = { license = pkgs.lib.licenses.mit; mainProgram = "ghdrop"; };
        };
      });
      overlays.default = final: _: { ghdrop = self.packages.${final.system}.default; };
    };
}
