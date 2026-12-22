# 0074. リリースは 2 回ビルドして一致を確かめ、Sigstore の証明と SBOM を付ける

## 状態

採用（ロードマップ R4）

## 背景

R4 の完了条件は、リリースのバイナリに署名（Sigstore など）と SBOM を付けることと、同じタグから 2 回ビルドしてバイトが一致することだった。

配布物（`tools/package.py` が作る `kei-VERSION-TARGET.tar.gz`）は、seed から作った `kei` に、PyPI の wheel から取り出した Z3 と Zig を加えたものである。`kei` そのものは、`zig cc` で seed から作れば、別のディレクトリで作ってもバイト単位で一致することを確かめた。一方、tar.gz は再現できなかった。各エントリの時刻・所有者・作成時のパーミッション、ディレクトリを読む順序、gzip ヘッダの時刻とファイル名が、ビルドごとに変わっていたためである。また、配布物が何を含むかを機械が読める形で示すものもなかった。

## 決定

- `tools/package.py` は、中身とファイルの実行ビットだけで決まるアーカイブを書く。エントリはパス順に並べる。時刻はすべて `SOURCE_DATE_EPOCH`（なければ最後のコミットの時刻）とする。所有者は 0 で名前は空、パーミッションは実行ビットに応じて 755 か 644 とする。形式は GNU tar に固定し、gzip ヘッダには時刻もファイル名も入れない。リンクは入れない。
- 同じスクリプトが、アーカイブの隣に SPDX 2.3 の SBOM（`kei-VERSION-TARGET.spdx.json`）を書く。内容は次のとおり。
  - アーカイブとその SHA-256
  - コミットを記した `kei`（MIT OR Apache-2.0）
  - 取り出し元の wheel の URL と SHA-256 を記した Z3 と Zig
  - 実行される 3 つのファイル（`bin/kei`・`libexec/kei/z3`・`libexec/kei/zig/zig`）の SHA-1 と SHA-256
  - `kei` のランタイムに組み込まれ、`std/crypto` を使うプログラムに入る暗号実装（HACL*、libcrux-ml-kem、mldsa-native）。版はそれぞれのヘッダに書かれたコミットや版から読む

  SBOM の作成時刻もアーカイブと同じ時刻とするので、SBOM も再現できる。
- `tools/reproduce.sh TARGET VERSION DIST` は、同じコミットを別のディレクトリに新しくチェックアウトし、umask と `TMPDIR` を変えて seed から `kei` を作り直し、パッケージし直す。そのうえで、アーカイブと SBOM が 1 回目とバイト単位で一致することを確かめる。ダウンロードしたファイルは `KEI_PACKAGE_CACHE` に取っておき、2 回目はそこから読む。取っておいたものも、そこから読んだものも、SHA-256 で確かめる。
- CI の `install` ジョブ（Linux と macOS）とリリースの各ターゲットで、`tools/reproduce.sh` を実行する。一致しなければ失敗とする。CI のアーカイブは確かめたら捨てるので、gzip の圧縮レベルを 1 にする（`KEI_PACKAGE_LEVEL`）。リリースのレベルは 9 で、違うのは圧縮率だけである。
- 署名には GitHub の成果物の証明（artifact attestations）を使う。リリースの各ターゲットで、`actions/attest` によって 2 つの証明を作る。1 つはビルドの来歴（どのリポジトリの、どのコミットの、どのワークフローで作ったか）、もう 1 つは SBOM である。どちらも Actions の OIDC トークンを使って Sigstore で署名され、リポジトリに保存される。鍵を管理する必要はない。利用者は `gh attestation verify FILE --repo keilang/kei-lang` で確かめられる。SBOM の証明は `--predicate-type https://spdx.dev/Document/v2.3` を付ければ確かめられる。SBOM はリリースにも添付する。

## 結果

- Linux（x86_64）で、別のチェックアウトから 2 回作ったアーカイブと SBOM がバイト単位で一致した。SBOM は SPDX の検証ツール（`pyspdxtools`）で妥当と判定された。
- 一致を確かめる範囲は、同じ種類のランナーで同じ版の Zig と Python を使う 2 回のビルドである。zlib の版が違えば、gzip の圧縮結果が変わることがある。違う OS や違う版のツールを使ったビルドまでは一致を約束しない。
- 2 回目のビルドを加えたので、リリースの各ターゲットにかかる時間が約 1 分半延びる。
- `install.sh` は、これまでどおり SHA-256 だけを確かめる。証明の確認は、`gh` を使える利用者が任意で行う。
