# Landguard

Landguard launches Linux applications with Landlock rules that control which files they can open and which directories they can write to. It requires Landlock ABI 3 or later (Linux 6.2 or later). If the kernel cannot apply the rules, Landguard stops before launching the application.

## Debian and Ubuntu

```sh
curl -fLO https://nexryai.github.io/landguard/landguard-archive-key.asc
sudo install -D -m 0644 landguard-archive-key.asc /etc/apt/keyrings/landguard-archive-key.asc
echo 'deb [arch=amd64 signed-by=/etc/apt/keyrings/landguard-archive-key.asc] https://nexryai.github.io/landguard/apt stable main' \
  | sudo tee /etc/apt/sources.list.d/landguard.list
sudo apt update
sudo apt install landguard
```

## Fedora

```sh
sudo tee /etc/yum.repos.d/landguard.repo >/dev/null <<'EOF_REPO'
[landguard]
name=Landguard
baseurl=https://nexryai.github.io/landguard/rpm
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=https://nexryai.github.io/landguard/landguard-archive-key.asc
EOF_REPO
sudo dnf install landguard
```

## Application profiles

Create a root-owned YAML file at `/etc/landguard/rules.d/APP_ID.yaml`. Specify the executable and the paths the application can access.

```yaml
version: 1
command: /usr/bin/cat
filesystem:
  - path: /usr/bin/cat
    access: [read, execute]
  - path: /usr/lib
    access: [read, execute]
  - path: /usr/lib64
    access: [read, execute]
    follow-symlinks: true
    missing: skip
  - path: ${HOME}/Documents/share.txt
    access: [read-file]
```

Save this profile as `example.reader.yaml`, then run `landguard example.reader -- "$HOME/Documents/share.txt"`. Landguard denies reads and writes outside the paths allowed by the profile. Child processes inherit the same restrictions.

- `read-file` allows reading files, `list` allows listing directory contents, and `read` allows both.
- Grant individual rights with `write-file`, `truncate`, or `create-file`. Use `read-write` to allow reading, writing, and common file operations within a directory.
- Paths can begin with `${HOME}`, `${XDG_CONFIG_HOME}`, `${XDG_CACHE_HOME}`, `${XDG_DATA_HOME}`, `${XDG_STATE_HOME}`, or `${XDG_RUNTIME_DIR}`. Use `missing: skip` to ignore a missing path or `missing: create-directory` to create the directory before launch.
- Landguard rejects paths with symbolic links by default. To grant access to a trusted link target, set `follow-symlinks: true` on that rule.
- Use `environment-paths` to map environment variable names to paths. Landguard expands the paths before passing them to the application.
- `device-ioctl` grants access to device ioctl operations on Landlock ABI 5 and later. Kernels with ABI 3 or 4 cannot restrict these operations.
- A desktop launcher can use `Exec=landguard APP_ID -- %U`.
- The application inherits standard input, standard output, and standard error.

Other OS policies govern network traffic and filesystem metadata operations outside Landguard's scope.
