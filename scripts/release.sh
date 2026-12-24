#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
bin=$(sed -n 's/^name = "\(.*\)"/\1/p' Cargo.toml | head -1)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
publish=0
[[ ${1:-} == --publish ]] && publish=1
if ! command -v cargo-zigbuild >/dev/null; then
  PATH="$(nix build --no-link --print-out-paths nixpkgs#cargo-zigbuild)/bin:$PATH"
fi
if ! command -v rcodesign >/dev/null; then
  PATH="$(nix build --no-link --print-out-paths nixpkgs#rcodesign)/bin:$PATH"
fi
if ((publish)); then
  [[ -z $(git status --porcelain) ]] || { echo "commit your changes first" >&2; exit 1; }
  [[ $(git rev-parse HEAD) == $(git rev-parse "v$version^{commit}") ]] || { echo "check out tag v$version first" >&2; exit 1; }
fi
targets=(
  x86_64-unknown-linux-musl:linux-x64
  aarch64-unknown-linux-musl:linux-arm64
  aarch64-apple-darwin:darwin-arm64
  x86_64-apple-darwin:darwin-x64
  x86_64-pc-windows-gnu:win-x64.exe
)
rustup target add "${targets[@]%%:*}"
cargo test --locked
for target in x86_64_unknown_linux_musl x86_64_apple_darwin x86_64_pc_windows_gnu; do
  export "CFLAGS_$target=-DLIBDEFLATE_ASSEMBLER_DOES_NOT_SUPPORT_AVX512VNNI -DLIBDEFLATE_ASSEMBLER_DOES_NOT_SUPPORT_VPCLMULQDQ"
done
args=()
for entry in "${targets[@]}"; do args+=(--target "${entry%%:*}"); done
cargo zigbuild --locked --release "${args[@]}"
rm -rf dist
mkdir dist
for entry in "${targets[@]}"; do
  target=${entry%%:*} asset=${entry#*:}
  ext=""
  [[ $asset == *.exe ]] && ext=.exe
  cp "${CARGO_TARGET_DIR:-target}/$target/release/$bin$ext" "dist/$bin-$asset"
done
rcodesign sign "dist/$bin-darwin-arm64"
ls -l dist
if ((publish)); then
  gh release view "v$version" >/dev/null 2>&1 || gh release create "v$version" --verify-tag --title "v$version" --generate-notes
  gh release upload "v$version" dist/* --clobber
fi
