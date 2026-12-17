# 0070. Rust のコードは、Rust 版と同じ出力を全プログラムで確かめながら段階的に Kei に移して撤去する

## 状態

採用（ロードマップ R6 の進め方）

## 背景

R2 で、証明はすべて Kei 製の検証器（`compiler/verify`）が行うようになった。通常の検証に加え、仕様の検査・安定性の測定・ループ不変条件の候補も Kei 版が証明する（ADR 0068）。R2 の完了条件のうち、検証キャッシュを Kei に移すことと、Rust ランタイムを含まない単一バイナリにすることの 2 つが残っている。どちらも、stage0（Rust 版の parse・typeck・codegen）が `keifront` をビルドしている限り実現できない。stage0 は凍結しているので、`compiler/` のコードではジェネリクス・`?`・`U32` やビット演算・`scope` などを使えない。たとえば検証キャッシュのキーに使う SHA-256 は `U32` なしでは書きにくい。

Rust のコードは約 2.9 万行残っている。主なものは、C 生成とランタイム・PBT ハーネス（`src/codegen.rs`）、CLI と各コマンド（`src/main.rs` ほか）、stage0、LSP・MCP・パッケージ管理である。Kei 側には C 生成（`compiler/gen`）と、自分自身をビルドできるドライバ（`keic`）がある。`keic` は `keifront` もビルドでき、そうしてビルドした `keifront` でも `kei verify` の結果と速さは変わらない。ただし `compiler/gen` が Rust 版と同じ C を出すのは、リポジトリの全プログラム（checked・trusted の両モード）のうち 293 件で、並行・固定幅整数・`F64`・`Hash`/`Show`・`lemma` を使うものなどはまだ一致しない。

## 決定

- R6 は次の段階で進める。
  - R6a: C 生成を Kei に移す。`compiler/gen` の対応を広げ、全プログラムで Rust 版と一字一句同じ C を出せるようになったら、`kei build` の既定を `keifront` の C 生成に切り替える。
  - R6b: PBT ハーネス（`kei test`・`kei cert`・反例の実行・`kei review` の新旧比較・不変条件のトレース・`extern` のテスト）と、プロトコルの探索器の C 生成を Kei に移す。
  - R6c: コンパイラを Kei だけでビルドする。`keifront` を `keic` でビルドし、`keic` を作るための生成済み C をリポジトリに置く。stage0 を撤去し、`compiler/` で言語の全機能を使えるようにする。
  - R6d: CLI を Kei に移す。Kei 製のドライバにコマンドを順に移し、移したコマンドは Rust 側から呼ぶだけにする。検証キャッシュ（SHA-256）もここで Kei に移す。
  - R6e: Rust のコードを撤去する。`kei` 本体を Kei 製にし、`tests/*.rs` のテストを Kei 製のテスト実行に移し、CI から cargo をなくす。stage1 = stage2 がバイナリまで一致することを確かめる。
- 各段階は R2（ADR 0066）と同じく、全プログラムで Rust 版と出力を比べるテストを先に作り、一致させてから既定を切り替える。R6a のテストは `tests/codegen_port.rs` で、`kei __c [--trusted] [--kei] PATH` が出す C を、リポジトリのすべてのプログラム（`main` を持つファイルとそのディレクトリ）について checked・trusted の両モードで比べる。
- 速さは Rust 版と同等以上を目標にする。
- R2 の残りの 2 条件（検証キャッシュを Kei に移すこと、Rust ランタイムを含まない単一バイナリにすること）は R6 に移し、R2 は完了とする。

## 結果

- 移植の順序は、後の段階を楽にするものを先にした。C 生成（R6a）とハーネス（R6b）が揃えば、コンパイラを Kei だけでビルドでき（R6c）、`compiler/` で言語の全機能を使えるようになる。CLI の移植（R6d）はその後のほうが書きやすい。
- 最初の比較では、Rust 版と同じ C を出すのは 293 件（プログラムとモードの組）だった。続けて補題の消去・`opaque spec fn`・`F64`・固定幅整数と `U64`・`Hash`/`Show` の組み込み・文字列の大小比較 を移し、360 件になった。
- 続けて `scope`・タスク・チャネル・`select`・`Secret` の C 生成を移し、並行処理と暗号（HACL*・libcrux・mldsa-native）のランタイムを `compiler/genrt` に埋め込んだ。全 458 件（プログラムとモードの組）で一字一句一致したので、`kei build` の既定を `compiler/gen` に切り替えた（R6a 完了）。`KEI_RUST_CODEGEN=1` で Rust 版に戻せる。C を作る時間は Kei 版のほうが短い（`examples/webserver` で 0.28 秒対 0.43 秒、`compiler/keifront` で 0.89 秒対 1.14 秒。どちらも読み込みと型検査を含む）。
- R6b では、`kei test` の PBT ハーネス（`compiler/gen/harness.kei`）、`kei test --simulate` のプログラム、`kei check-protocol` の探索器（`compiler/gen/explore.kei`）を移した。ソルバーの種と保存した回帰入力は 1 行 1 入力の文字列（`NAME V1 V2 ...`）にしてファイルで渡す。`F64` の種はビット列で受け取り、反例の表示と同じ最短の 10 進表記で書く。ハーネス 274 件・シミュレーション・全プロトコルを含む 984 件で一字一句一致したので、3 つとも既定を `compiler/gen` に切り替えた（R6b 完了）。R6a と同じく `KEI_RUST_CODEGEN=1` で Rust 版に戻せる。
- R6c の前半では、`keifront` のビルドから stage0 を外した。`keifront` が自分自身から作った C（`compiler/seed/keifront.c`、約 8.6 MB）を `kei` に埋め込み、初回はこれを `-O2` でコンパイルする（約 35 秒、stage0 を使っていたときと同じ）。seed から作った `keifront` は自分自身と同じ C を出す（固定点）。`compiler/` を変えて seed が古くなった場合は、seed を `-O0` でコンパイルし（約 7 秒）、その `keifront` で現在のソースの C を作ってからビルドする。CI では seed が最新であることを確かめる。生成物なので `.gitattributes` で差分表示から外した。
- R6c の後半で stage0（Rust の字句解析・構文解析・ローダ・型検査、`src/lexer.rs`・`parser.rs`・`typeck.rs`、`loader.rs` の大半）を撤去し、`KEI_STAGE0`・CI の stage0 ジョブ・開発用コマンド `kei tokens`・`kei ast`・`kei core` もなくした。これで `compiler/` はジェネリクスや `?` を含む言語の全機能を使って書ける。ただし新しい構文を `compiler/` 自身で使うのは、その構文を読める `keifront` で seed を作り直した後にする（seed は前の `keifront` でビルドされるため）。Kei 製の各部品（字句解析・構文解析・ローダ・型検査）は Rust 版と出力を比べる代わりに、証明済みであることと、リポジトリの全ファイルを落ちずに読むことを `tests/selfhost.rs` で確かめる。
- 暗号のランタイム（約 2.4 MB の C）も Kei の文字列として `compiler/genrt` に持つ。Rust 版が `include_str!` で埋め込んでいるのと同じく、`kei` を単一バイナリにするためである。`runtime/` の C から `tests/selfhost.rs` が生成し、古ければテストが落ちる。
