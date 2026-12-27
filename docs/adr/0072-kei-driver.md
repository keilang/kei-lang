# 0072. `keifront` を `kei` にし、Rust の撤去を段階に分ける

## 状態

採用（ロードマップ R6e）

## 背景

R6d で、すべてのコマンドを `keifront`（`compiler/cli`）に移した。Rust の `kei` に残っているのは、引数の読み取り、`--strict` での拒否、`dir/...` のパッケージ列挙、同梱の Z3・Zig の探索、`keifront` のビルドと起動、そして比較のための Rust 版の実装（`KEI_RUST_CLI`・`KEI_RUST_CODEGEN`・`KEI_RUST_VERIFY`）である。R6e では cargo を CI と配布からなくし、`compiler/seed/keifront.c` を C コンパイラで 1 回ビルドしたものをそのまま `kei` にする。

Rust を一度に消すと、等価性を確かめる手段（Rust 版との比較テスト）と、壊れたときに戻る先を同時に失う。そこで ChatGPT の Astra 6.3 にも計画を見てもらい、次の点を取り入れた。`--strict` の拒否判定や、判定が返らなかったときの予備（`kei __verify-rest`）のような、目立たない責務を Rust と一緒に消さないこと。自分自身を子プロセスとして起動するときに、PATH 上の別のバージョンを起動しないこと。最後の PR は削除だけにし、その直前に Rust なしで CI・配布・`assurance` がすべて通る状態を作ること。

## 決定

- `keifront` は、最初の引数が自分の `--` で始まるモード（`--cli`・`--c`・`--serve` など）でなければ `kei` として振る舞う（`compiler/cli/driver.kei`）。フラグの読み取りと既定値、`--strict` での拒否（`K0601`）、`dir/...` のパッケージ列挙、使い方の表示は、Rust の `kei` と同じにする。数値のフラグは Rust の `u64` と同じ規則で読み、範囲外や不正な値は既定値にする。
- 自分自身の場所は `std/os.self_path`（新しい extern）で得る。Linux は `/proc/self/exe`、macOS は `_NSGetExecutablePath`、Windows は `_get_pgmptr` を使い、シンボリックリンクを解決した絶対パスを返す。証明ワーカー・`kei lsp` の解析・`kei review` の作業ツリーで自分を再び起動するときや、同梱の Z3・Zig（`../libexec/kei`）を探すときは、このパスを使う。`KEI_FRONT`・`KEI_Z3` があればそれを優先する。（v1.0.0 までは `KEI_BIN` も優先していたが、`install.sh` では同じ名前がリンクを置くフォルダを表すので、読むのをやめた。）
- 検証キャッシュの鍵に混ぜる指紋は、実行中の `keifront` の SHA-256 にする（これまでは Rust の `kei` の SHA-256 だった）。証明するのは `keifront` なので、こちらが正しい。CPU 数は `getconf _NPROCESSORS_ONLN`（なければ `sysctl -n hw.ncpu`）で得る。
- 判定のない関数（ソルバーを起動できなかったか、2 回続けて答えずに止まったもの）は、Rust の検証器で証明し直さない。`kei build` と同じく、証明されなかったもの（`unknown`、`K0303`）として報告する。`kei __verify-rest` は Kei 版からは呼ばない。
- Rust の `kei` は、比較用の環境変数と内部コマンド（`__vcs`・`__c` など）を除き、全引数を `keifront` に渡すだけにする。`keifront` が `PATH` だけを渡されたときに core を出すモードは、`--core` を付けて呼ぶ形に変える。
- 残りの段階は次の順に進める（[ロードマップ](../06-roadmap.md) の R6e）。生成器（`stdlib.kei`・`specdoc`・seed）と C ランタイムの原本を Rust から独立させる。Rust 版との全件比較を最後に一度実行して結果を記録し、以後は意味のある golden（義務の一覧など）・回帰テスト・負例・base と head の比較に置き換える。テストを JSON の宣言的なケースと Kei の統合テストに移す。seed からのブートストラップ（stage1 と stage2 の C の一致）と配布を cargo なしで行う。最後に Rust を削除する。

## 結果

- `keifront` 単体を `kei` として起動し、`version`・使い方・不正なフラグ・`--strict` の拒否・`check`・`verify`（`--json`・`dir/...`・`--stability`・`--spec-check`）・`test`（`--simulate` を含む）・`check-protocol`・`cert`・`build`・`run`・`export-lean`・`spec-lock`・`fix`・`fmt`・`explain` の 26 通りで、Rust の `kei` と同じ出力・終了コードになった（違いは時間の数値だけ）。
- R6e2 では、C ランタイムの原本を `src/codegen.rs` の文字列から `runtime/` のファイル（`core.c`・`os.c`・`net.c`・`harness_prelude.c`・`harness_scalars.c`）に移した。Rust の `kei` はこれらを読み込み（`include_str!`）、`compiler/genrt` は `runtime/` から生成する。`compiler/stdlib`・`compiler/specdoc`・`compiler/genrt` の生成は `kei __regen`（`compiler/cli/regen.kei`）が行う。リポジトリのルートで実行すると 3 つのファイルを書き直し、`--check` を付けると書き直さずに古いものを挙げる。生成した中身は、先頭のコメント以外は Rust のテストが作っていたものと一字一句同じで、`cargo test` が両者の一致を確かめる。seed（`compiler/seed/keifront.c`）の再生成は、ブートストラップと合わせて R6e5 で移す。
- R6e3 では、Rust 版との比較テストを最後に main で全件実行し、すべて一致したことを確かめてから外した。一致したのは、C 生成が 986 件（プログラムとモードの組）、検証器が 5097 関数の義務・Z3 スクリプト・種を変えたスクリプト、2142 件の仕様の検査、2863 件の変異体、および判定と診断である。CLI は 23 のテスト（全コマンドの出力・終了コード・書き出したファイル）が一致した。以後は Rust 版との比較をやめ、次で確かめる。1 つ目は `examples/` のプログラムの義務の種類と位置の記録（`tests/golden/obligations.txt`）、2 つ目は引数の読み方の記録（`tests/golden/driver.txt`）、3 つ目は `tests/sound`・`tests/sound_opaque` の不健全なプログラム（以前の検証器が見逃した誤り）のどれも、すべての関数が証明済みにはならないことである。義務が黙って消えると検証器が不健全になるので、義務の数と位置の変化は PR で説明する。巨大な生成物（C や Z3 スクリプトそのもの）は記録しない。
- R6e4 では、テストを Kei 製の実行器 `compiler/testrun` が読む宣言的なケース（`tests/cases/*.json`）に移した。ケースは `kei` の引数か短いシェルスクリプト（一時ディレクトリ付き）と、期待する終了コード・標準出力・標準エラー・JSON 出力の組である。JSON は部分一致のパターン（`$each`・`$some`・`$has`・`$all`・`$any`・`$not`・`$len`）で比べる。実行器そのものも証明する（`kei verify compiler/testrun`）。移したテストと移さなかったテストは `tests/cases/README.md` の対応表に記録する。最初の PR で、`tests/examples.rs` をはじめ 18 のテストファイル（265 ケース）を移した。2 つ目の PR で残りの 29 ファイルを移し、全部で 722 ケースになった。生のソケットで HTTP・TLS の通信を行うテストは、送受信を台本で指示する証明済みのツール `tests/tcp` を使う。並行に動くクライアントは別々のプロセスにし、ファイルの数で待ち合わせる。seed と生成パッケージの再生成は `KEI_REGEN=1 target/testrun selfhost` で行う。残る Rust のテストは、実行器をビルドして全ケースを実行する `tests/cases.rs` だけである。
- R6e5 では、`kei` を cargo なしで作れるようにした。`tools/bootstrap.sh` は、seed（`compiler/seed/keifront.c`）を C コンパイラ（`KEI_CC`、なければ Zig、なければ `cc`）でコンパイルして `kei` を作る。フラグは Rust の `kei` が `keifront` を作るときと同じである。seed の再生成は `kei __seed`（`compiler/cli/seedcmd.kei`）が行う。seed の先頭には `compiler/` のソースのハッシュが入り、`kei __seed --check` で古いかどうかがわかる。seed が古いとき、`tools/bootstrap.sh` は seed から作った `kei` で今のソースの C を書き出し、それからもう一度ビルドする。CI は Linux と macOS で、seed から作った `kei` が seed と一字一句同じ C を書き出すこと（固定点）を確かめる。そのうえで、その `kei` で `tests/cases` の全ケースを実行する。`assurance`・ベンチマーク・証明の安定性・配布物の各ジョブとリリースも、この方法で `kei` を作る。base が R6e5 より前のときは、base の `kei` だけを cargo で作る。版は `VERSION` ファイルにまとめた。`kei __regen` が `compiler/specdoc` に埋め込み、リリースはタグと `VERSION` の一致を確かめる。Rust の `kei` は R6e6 で削除するまで、CI で `cargo fmt` と `cargo clippy` だけを通す。
- R6e6 では、Rust のコード（`src/`・`Cargo.toml`・`Cargo.lock`・`rustfmt.toml`）と、最後に残った Rust のテスト `tests/cases.rs` を削除した。Rust の `kei` にだけあった内部コマンド（`kei __vcs`・`kei __c` など比較用のもの）もなくなった。同じ出力は `kei --vcs`・`kei --smt`・`kei --c` など `keifront` の `--` で始まるモードで得られる。効果のなくなった環境変数 `KEI_DUMP_SMT`（Rust 版の検証器だけが SMT スクリプトを表示した）と `KEI_RUST_*` も外した。`compiler/` のコメントに残っていた Rust のファイルへの参照も消した。
- `std/os.self_path` は Linux で、シンボリックリンク経由でも PATH 経由でも実体の絶対パスを返した。Windows（`x86_64-windows-gnu`）と macOS（`aarch64-macos`）へのクロスビルドも通る。
