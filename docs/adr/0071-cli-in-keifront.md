# 0071. `kei` のコマンドは `keifront` が実行し、Rust の `kei` は build list を付けて渡すだけにする

## 状態

採用（ロードマップ R6d）

## 背景

R6c で stage0 がなくなり、`compiler/` で言語の全機能を使えるようになった。残っている Rust のコードの大半は CLI（`src/main.rs` と各コマンドのモジュール）である。最終的には `kei` そのものを Kei 製にする（R6e）が、コマンドを一度に移すと、どこで出力が変わったのかを確かめられない。R2（ADR 0066）と R6a・R6b（ADR 0070）では、移した部分の出力を全プログラムで Rust 版と比べてから既定を切り替えた。CLI も同じ方法で移す。

コマンドの出力は、人よりも AI のエージェントやスクリプトが読むことが多い。診断の文面・`--json` の書式・終了コードが移植で少しでも変わると、それを読む側が壊れる。

## 決定

- `keifront` に `--cli CMD [--json] [--resolved] [--dep MODULE DIR]... PATH` を足す。移したコマンドは、Rust の `kei` が build list（`--resolved`・`--dep`）を付けて `keifront` を呼び、標準出力・標準エラー・終了コードをそのまま返す。`kei explain CODE` は `--cli explain CODE` で、build list は付けない。
- `KEI_RUST_CLI=1` で Rust 版のコマンドを使う。Rust 版は R6e で消す。
- コマンドの実装は新しいパッケージ `compiler/cli` に置き、他の `compiler/` のパッケージと同じく全関数を証明する。
- 移したコマンドごとに、`tests/cli_port.rs` で Rust 版と Kei 版の標準出力・標準エラー・終了コードが一字一句一致することを確かめる。対象はリポジトリの全ファイル・全パッケージと、誤りを含むプログラム（`tests/ui`・`tests/fix`）である。`--json` の書式は `serde_json::to_string_pretty` と同じにする。
- 最初に移すのは `kei check` と `kei explain`、凍結した契約（`kei.spec`、ADR 0042）との照合である（R6d1）。照合は `kei core` の形式を S 式として読み直して行う。各宣言のダンプは core のテキストの部分文字列になるので、Rust 版と同じハッシュが得られる。SHA-256 は `std/crypto.sha256`（同梱の HACL*）を使う。
- 凍結記録を書く処理（`kei spec-lock`）はまだ Rust に残すが、隠しコマンド `kei __spec-record [--kei] PATH` で、書く内容を Rust 版と Kei 版の両方で出せるようにする。`tests/cli_port.rs` はこれを全パッケージで比べる。
- 契約の表示に出る文字列リテラルは、両方の版で Kei の書き方にそろえる。`"`・`\`・改行・復帰・タブ・NUL はエスケープし、そのほかの ASCII 制御文字は `\u{..}` で書き、それ以外の文字はそのまま書く。これまでの Rust 版は Rust の `{:?}` で書いていたので、結合文字などが `\u{302}` のように Kei のソースにない書き方で表示されていた。

## 結果

- `kei check`（テキスト・`--json`）は 258 件のファイルとパッケージで、`kei explain` は K0000〜K0999 のすべてのコードで、Rust 版と一字一句一致した。凍結記録はリポジトリの全パッケージで同じ内容になり、凍結したパッケージに契約の変更・削除・追加や壊れた記録があるときの診断も一致した。違いは、記録が JSON として読めないときの理由の文面だけである（JSON パーサの言い回しが違う）。
- 速さは Rust 版と同等である（`compiler/verify` の `kei check` は 0.58 秒対 0.60 秒、`std/strmap` は 0.04 秒対 0.05 秒）。数 MB の文字列リテラルを含む `compiler/genrt` の凍結記録も 0.5 秒で作れる。
- `declassify(x)` は Rust 版が core を読むときに `x` に置き換えるので、Kei 版も照合の前に同じ置き換えをする。秘密をどこで公開するかは、関数が約束することには含めない。
