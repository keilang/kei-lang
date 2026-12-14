# 0051. 配布物に Z3 と Zig を同梱し、`install.sh` で 1 行でインストールする

## 状態

採用。関連: ロードマップ D5、[ADR 0004](0004-smt-first-with-pbt.md)、[ADR 0012](0012-portable-cpu-by-default.md)

## 背景

`kei` を使うには、本体のほかに SMT ソルバー Z3 と C コンパイラが要る。これまでは利用者が `pip install z3-solver ziglang` などで別々に用意しており、版が合わない、PATH に見つからない、C コンパイラがない、といった、使い始めの段階でのつまずきがあった。リリースの配布物も `kei` のバイナリだけだった。

ロードマップ D5 の完了条件は、素の macOS と Linux のコンテナで 1 コマンドでインストールした後、`kei run examples/hello.kei` と `kei verify examples/verified.kei` が通ることを CI で確かめることである。

決める必要があったのは、次の 4 点である。

- Z3 と C コンパイラをどう配るか。
- `kei` がそれらをどう見つけるか。
- インストールの手順。
- Homebrew の扱い。

## 決定

- 配布物 `kei-VERSION-TARGET.tar.gz` に、`bin/kei`、`libexec/kei/z3`、`libexec/kei/zig/`（`zig` と標準ライブラリの `lib/`）、両者のライセンス（`licenses/`）を入れる。C コンパイラには Zig を使う。Zig は単体で musl の静的リンクとクロスコンパイルができ、`kei` が既定で使う C コンパイラでもあるからである。
- Z3 と Zig は、各プラットフォーム向けにビルドされた PyPI の wheel（`z3-solver`・`ziglang`）から取り出す。版は `tools/package.py` で固定し、ダウンロードは PyPI が公開する SHA-256 と照合する。Z3 の wheel にはライセンスファイルがないので、同じ版のタグの `LICENSE.txt` を固定した SHA-256 で確かめて同梱する。
- `kei` は、`KEI_Z3`・`KEI_CC` が設定されていなければ、自分の実行ファイルの 1 つ上のディレクトリにある `libexec/kei/` の Z3 と Zig を、PATH にあるものより先に使う。リリースは同梱の版で試験済みであり、PATH に別の版があっても結果が変わらないようにするためである。実行ファイルのパスは実体に解決するので、シンボリックリンク経由でも見つかる。証明書の `solver` には同梱の Z3 を `z3 (bundled)` と記録し、インストール先のパス（ホームディレクトリ名を含みうる）を残さない。
- `install.sh` は POSIX sh で書き、`curl` か `wget`、`tar`、`sha256sum` か `shasum` だけを使う。OS と CPU から対象を決め、GitHub の最新のリリース（`KEI_VERSION` で指定可）の配布物と `.sha256` を取得し、照合してから一時ディレクトリに展開する。配布物の対象がこのシステムと合うことを確かめてから `~/.kei/install` に置き換え、`~/.local/bin/kei` にリンクする。管理者権限は使わず、ホームディレクトリの外は変えない。CI のために、`KEI_ARCHIVE` でローカルの配布物を指定できる。
- CI の `install` ジョブは、配布物を作り、Linux では Rust も Z3 も C コンパイラもない `ubuntu:24.04` コンテナで、macOS では PATH を `/usr/bin:/bin` だけにして、`install.sh` でインストールし、`hello.kei` の実行と `verified.kei` の証明を確かめる（`tools/try-install.sh`）。リリースのワークフローも、対象ごとに同じ確認をしてから公開する。
- Homebrew の formula `kei.rb` はリリースのワークフローが作って添付する。formula は配布物全体を `libexec` に置き、`bin/kei` をリンクするので、`kei` は同梱の Z3 と Zig を見つける。`brew install` で使える tap（`kunihiko-t/homebrew-kei` のようなリポジトリ）の作成と更新の自動化は、リポジトリの新設と認証情報の設定が要るので、この ADR の範囲外とする。

## 結果

- 配布物は約 105 MB（Linux x86_64）になる。大半は Zig（標準ライブラリと libc のソース）で、Z3 は約 30 MB である。
- Linux の Z3 は glibc 向けの wheel から取るので、配布物は glibc 2.27 以上（arm64 は 2.38 以上）の Linux で動く。`kei` 自身と、`kei` が作るプログラムは musl で静的にリンクされる。Alpine などの musl 環境では、ソースからビルドして Z3 を別に用意する必要がある。
- 初回の `kei run` は Kei 製のフロントエンドを同梱の Zig でビルドするため、1 分ほどかかる。
- 既存のタグ `v0.1.0` にはリリースがないので、`install.sh` が使えるのは、この形式で次のリリースを作ってからである。
