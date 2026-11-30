#!/usr/bin/env bash
set -euo pipefail

packages_dir=${1:?Package directory required}
site_dir=${2:?Pages output directory required}
: "${REPOSITORY_GPG_KEY:?OpenPGP private key required}"

export GNUPGHOME
GNUPGHOME=$(mktemp -d)
trap 'gpgconf --kill all || :; rm -rf "$GNUPGHOME"' EXIT

# RPM also invokes GnuPG with this home directory.
(
    umask 077
    printf 'batch\npinentry-mode loopback\n' > "$GNUPGHOME/gpg.conf"
    if [[ -n ${REPOSITORY_GPG_PASSPHRASE:-} ]]; then
        if [[ $REPOSITORY_GPG_PASSPHRASE == *$'\n'* ]]; then
            echo 'REPOSITORY_GPG_PASSPHRASE must be a single line.' >&2
            exit 1
        fi
        printf '%s\n' "$REPOSITORY_GPG_PASSPHRASE" > "$GNUPGHOME/passphrase"
        printf 'passphrase-file %s\n' "$GNUPGHOME/passphrase" >> "$GNUPGHOME/gpg.conf"
    fi
)
unset REPOSITORY_GPG_PASSPHRASE

printf '%s\n' "$REPOSITORY_GPG_KEY" | gpg --batch --import
unset REPOSITORY_GPG_KEY
fingerprint=$(gpg --batch --with-colons --list-secret-keys | awk -F: '
    $1 == "sec" { primary = 1 }
    $1 == "fpr" && primary { print $10; primary = 0 }
')
if [[ ! $fingerprint =~ ^[0-9A-F]{40}$ ]]; then
    echo 'Import exactly one OpenPGP signing key.' >&2
    exit 1
fi

debs=("$packages_dir"/*.deb)
rpms=("$packages_dir"/*.rpm)
if [[ ${#debs[@]} != 1 || ${#rpms[@]} != 1 || ! -f ${debs[0]} || ! -f ${rpms[0]} ]]; then
    echo 'Expected one DEB and one RPM.' >&2
    exit 1
fi
[[ $(dpkg-deb -f "${debs[0]}" Package Architecture) == $'Package: landguard\nArchitecture: amd64' ]]
[[ $(rpm -qp --qf '%{NAME} %{ARCH}' "${rpms[0]}") == 'landguard x86_64' ]]

mkdir -p "$site_dir/apt/pool/main/v/landguard" "$site_dir/apt/dists/stable/main/binary-amd64" "$site_dir/rpm"
cp "${debs[0]}" "$site_dir/apt/pool/main/v/landguard/"
rpm_file="$site_dir/rpm/${rpms[0]##*/}"
cp "${rpms[0]}" "$rpm_file"
gpg --batch --armor --export "$fingerprint" > "$site_dir/landguard-archive-key.asc"

(
    cd "$site_dir/apt"
    index=dists/stable/main/binary-amd64/Packages
    apt-ftparchive packages pool > "$index"
    gzip -n -c "$index" > "$index.gz"
    release=$(apt-ftparchive \
        -o APT::FTPArchive::Release::Origin=Landguard \
        -o APT::FTPArchive::Release::Label=Landguard \
        -o APT::FTPArchive::Release::Suite=stable \
        -o APT::FTPArchive::Release::Codename=stable \
        -o APT::FTPArchive::Release::Architectures=amd64 \
        -o APT::FTPArchive::Release::Components=main \
        release dists/stable)
    printf '%s\n' "$release" > dists/stable/Release
    gpg --batch --local-user "$fingerprint" --clearsign \
        --output dists/stable/InRelease dists/stable/Release
)

rpmsign --define "_gpg_name $fingerprint" --define '__gpg /usr/bin/gpg' --addsign "$rpm_file"
mkdir "$GNUPGHOME/rpmdb"
rpmkeys --dbpath "$GNUPGHOME/rpmdb" --import "$site_dir/landguard-archive-key.asc"
rpmkeys --dbpath "$GNUPGHOME/rpmdb" --checksig "$rpm_file"
createrepo_c "$site_dir/rpm"
gpg --batch --local-user "$fingerprint" --armor --detach-sign "$site_dir/rpm/repodata/repomd.xml"
