#!/usr/bin/env bash
set -euo pipefail

source_dir=${1:?Source directory required}
output_dir=${2:?Output directory required}
work_dir=$(mktemp -d)
trap 'rm -rf "$work_dir"' EXIT

export CARGO_TARGET_DIR="$work_dir/target"
cd "$source_dir"
cargo test --locked
cargo build --locked --release
version=$(sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]

mkdir -p "$output_dir" "$work_dir/deb/DEBIAN" "$work_dir/deb/etc/landguard/rules.d"
install -Dm0755 "$CARGO_TARGET_DIR/release/landguard" "$work_dir/deb/usr/bin/landguard"
install -Dm0644 LICENSE "$work_dir/deb/usr/share/doc/landguard/copyright"
cat > "$work_dir/deb/DEBIAN/control" <<CONTROL
Package: landguard
Version: $version
Architecture: amd64
Section: utils
Priority: optional
Depends: libc6 (>= 2.36)
Maintainer: nexryai <nexryai@sda1.net>
Description: Profile-based Landlock application launcher
CONTROL
dpkg-deb --root-owner-group --build "$work_dir/deb" "$output_dir/landguard_${version}_amd64.deb"

mkdir -p "$work_dir/rpm/SOURCES"
cp "$CARGO_TARGET_DIR/release/landguard" LICENSE "$work_dir/rpm/SOURCES/"
rpmbuild -bb packaging/landguard.spec --define "_topdir $work_dir/rpm" --define "landguard_version $version"
cp "$work_dir"/rpm/RPMS/x86_64/*.rpm "$output_dir"/
