#!/usr/bin/env bash
# Ubuntu 24.04 x86_64. Run from a normal user account.
set -euo pipefail
cd "$(dirname "$0")"
[[ $(dpkg --print-architecture) = amd64 ]]
cargo build --release --locked
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["version"])')
target=$(cargo metadata --no-deps --format-version 1 --locked | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
mkdir -p "$target" dist
stage=$(mktemp -d "$target/nexora-deb.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
pkg="$stage/pkg"
app="$pkg/usr/lib/nexora-assist"
doc="$pkg/usr/share/doc/nexora-assist"
mkdir -p "$pkg/DEBIAN" "$pkg/usr/bin" "$app/engine" "$doc"
url='https://registry.npmjs.org/@openai/codex/-/codex-0.177.4-linux-x64.tgz'
sha='0d1bc20aa46de24ac3013cb17046151c79e20ac846912943380c995e9d003ded72f45dd91650e734a6529c656d41550f86347f879b7819e4fc8c2a7f9149df17'
curl -fsSL --retry 3 "$url" -o "$stage/codex.tgz"
echo "$sha  $stage/codex.tgz" | sha512sum -c
tar -xzf "$stage/codex.tgz" --strip-components=3 -C "$app/engine" package/vendor/x86_64-unknown-linux-musl
chmod 755 "$app/engine/bin/"* "$app/engine/codex-path/rg" "$app/engine/codex-resources/bwrap"
"$app/engine/bin/codex" --version
install -m 755 "$target/release/nexora-assist" "$app/nexora-assist"
ln -s ../lib/nexora-assist/nexora-assist "$pkg/usr/bin/nexora-assist"
install -Dm644 assets/spark-256.png "$pkg/usr/share/icons/hicolor/256x256/apps/nexora-assist.png"
mkdir -p "$pkg/usr/share/applications"
cat > "$pkg/usr/share/applications/nexora-assist.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Nexora Assist
Comment=Desktop client for Codex
Comment[ru]=Клиент для работы с Codex
Exec=nexora-assist
Icon=nexora-assist
Terminal=false
Categories=Development;Utility;
DESKTOP
cp -r README.md LICENSE NOTICE DATA.md CHANGES-1.0.0.md licenses "$doc/"
cat LICENSE NOTICE > "$doc/copyright"
cargo metadata --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu > "$stage/meta.json"
python3 - "$stage/meta.json" > "$doc/licenses/Rust-dependencies.txt" <<'PY'
import json, pathlib, sys
for p in json.load(open(sys.argv[1]))["packages"]:
    if p["name"] == "nexora-assist":
        continue
    print(p["name"], p["version"], p["license"], p["repository"])
    for f in pathlib.Path(p["manifest_path"]).parent.iterdir():
        if f.is_file() and f.name.lower().startswith(("license", "licence", "notice", "copying", "unlicense")):
            print(f.read_text(errors="replace"))
PY
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: nexora-assist
Version: $version
Section: devel
Priority: optional
Architecture: amd64
Maintainer: Roman Zhurakovskiy <130534672+RZhurakovskiy@users.noreply.github.com>
Homepage: https://github.com/RZhurakovskiy/nexora-assist
Depends: libc6 (>= 2.39), libgcc-s1, libstdc++6, libgtk-3-0t64, libwebkit2gtk-4.1-0, libx11-6, libxkbcommon-x11-0, libgl1, libegl1, fonts-dejavu-core, xdg-utils, libnotify-bin, ca-certificates
Recommends: gnome-keyring, xwayland
Description: Nexora Assist desktop client for Codex
 Native GTK web preview, independent profiles and formatted conversations.
CONTROL
file=nexora-assist-linux-amd64.deb
dpkg-deb --root-owner-group -Zxz -z3 --build "$pkg" "$stage/$file"
dpkg-deb --info "$stage/$file"
dpkg-deb --extract "$stage/$file" "$stage/verify"
test -x "$stage/verify/usr/bin/nexora-assist"
test -x "$stage/verify/usr/lib/nexora-assist/engine/bin/codex"
if ldd "$stage/verify/usr/bin/nexora-assist" | grep 'not found'; then exit 1; fi
mv "$stage/$file" "dist/$file"
(cd dist && sha256sum "$file" > "$file.sha256")
