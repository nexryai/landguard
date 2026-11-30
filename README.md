# Landguard

Landguard は、Linux の Landlock でアプリが開けるファイルや書き込めるディレクトリを制限するランチャーです。Linux 6.2 以降の Landlock ABI 3 が必要です。カーネルがルールを適用できない場合、アプリは起動しません。

## Debian・Ubuntu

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

## アプリのプロファイル

`/etc/landguard/rules.d/APP_ID.yaml` に、root が所有する YAML ファイルを置きます。アプリごとに実行ファイルとアクセスできるパスを記述します。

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

この例を `example.reader.yaml` として保存し、`landguard example.reader -- "$HOME/Documents/share.txt"` で起動します。指定したパス以外へのファイルの読み書きは拒否され、子プロセスにも同じ制限が適用されます。

- `read-file` はファイルの読み取り、`list` はディレクトリの一覧表示、`read` は両方を許可します。
- 書き込みは `write-file`、切り詰めは `truncate`、ファイル作成は `create-file` のように個別に指定できます。`read-write` はそのディレクトリ内の読み書きと通常のファイル管理を許可します。
- パスの先頭で `${HOME}` や `${XDG_CONFIG_HOME}`、`${XDG_CACHE_HOME}`、`${XDG_DATA_HOME}`、`${XDG_STATE_HOME}`、`${XDG_RUNTIME_DIR}` を使えます。`missing: skip` は存在しないパスを飛ばし、`missing: create-directory` はアプリ起動前にディレクトリを作ります。
- パスにシンボリックリンクが含まれる場合は既定で起動を中止します。信頼できるリンクの参照先に権限を与えるには、そのルールに `follow-symlinks: true` を設定します。
- `environment-paths` に変数名とパスのマッピングを記述すると、起動するアプリに展開済みのパスを渡せます。
- `device-ioctl` は Landlock ABI 5 以降でデバイスへの ioctl を許可します。ABI 3・4 ではカーネルがこの操作を制御できません。
- デスクトップランチャーでは `Exec=landguard APP_ID -- %U` と指定できます。
- 起動先に引き継ぐファイル記述子は、標準入力、標準出力、標準エラー出力です。

Landguard はファイルの読み書きなどを制限します。Landlock が制御対象としないメタデータの参照や、このツールの対象外であるネットワーク通信は、ほかの OS ポリシーに従います。
