# Contributing to Kei

Kei はまだプロトタイプです。Issue・議論・Pull Request を歓迎します。

## 開発環境

```bash
pip install z3-solver ziglang        # z3 と zig（zig は `python -m ziglang` でも可）
cargo build --release
cargo test --release                 # 例題の証明・PBT・ビルド・パッケージ管理・セルフホストの回帰テスト
```

テストには `z3`、C コンパイラ（`zig` 推奨、なければ `cc`）、`git` が PATH 上に必要です。

## 変更の前に

- CI と同じチェックを通してください。

  ```bash
  cargo fmt --check
  cargo clippy --release -- -D warnings
  cargo test --release
  ```

- CI の `assurance` ジョブは、`std/` と `compiler/` を `--strict` で検証し、PR では base ブランチとの証明書差分（`kei cert --diff`）を取ります。保証レベルの低下、関数の削除、逃げ道（証明されていない `property`・`decreases *`・タイムアウト延長）や信頼する `extern` の追加があると失敗します（契約の変更もレビュー対象として一覧に出ます）。意図した変更であれば、PR の説明に理由を明記してレビューを受けてください。
- 言語の振る舞いを変えるときは、`examples/` か `tests/` に回帰テストを追加してください。
  - 新しい診断を追加したら、`src/diag.rs` の `explain()` にエラーコードの説明を、`tests/ui/` に最小の再現例を追加します。
  - 証明器の変更では、**通るべきもの**と**落ちるべきもの（反例が出るもの）**の両方をテストしてください。健全性（証明できてはいけないものが証明できてしまう）のバグは最優先で扱います。
  - 言語の機能を足したり変えたりしたら、日本語のリファレンス（`docs/03-language.md`）とモデル向けの英語の仕様（`docs/spec/kei.md`、`kei spec` が出力）の両方を更新します。`tests/spec.rs` は、仕様のコード片がすべて証明されることと、キーワード・診断コード・std パッケージがすべて仕様に出てくることを確かめます。
  - `docs/*.md` と README の ```` ```kei ```` のコード片は、`tests/docs.rs` がすべて `kei check` にかけます。前後の本文の名前を使う片や `...` で省いた片は、意図して不完全なものとして ```` ```kei fragment ```` で囲みます。
- 標準ライブラリ（`std/`）のうち Kei で実装された関数（`std/math`・`std/arrays`）は契約付きで、`kei verify` と `kei test` が通る状態に保ちます（`std/os` はランタイム実装の `extern fn` であり、信頼基盤 `trusted_externs` に含まれます）。

## コンパイラの二重実装について

新しい言語機能は **Kei 製コンパイラ（`compiler/`）にだけ**実装します。Rust 版（`src/`）のフロントエンド（`parser.rs`・`typeck.rs`・`codegen.rs`）は、`compiler/` をビルドするための stage0 として凍結します。修正するのは stage0 としてのバグだけです。検証器（`src/verify.rs`）は、Kei への移植（ロードマップ R2）が終わるまで Rust に残ります。判断の背景は [ADR 0001](docs/adr/0001-kei-compiler-is-primary.md) を参照してください。

## コードの地図

```
src/
  front.rs                      フロントエンドの選択（既定は Kei 製の compiler/keifront、KEI_STAGE0=1 で Rust 版）
  astdump.rs  astparse.rs       kei core 形式の書き出しと読み戻し（Kei 製フロントエンドとの境界）
  lexer.rs  parser.rs  ast.rs   Rust 版フロントエンド（stage0、凍結）
  loader.rs                     パッケージの読み込み、import の解決、名前の修飾
  modsys.rs                     kei.mod / kei.sum、git 取得、MVS、標準ライブラリ
  spec.rs                       kei spec（docs/spec/ のモデル向け仕様と証明パターンを埋め込む）
  names.rs                      名前の付け替え（修飾名、C 識別子）
  typeck.rs                     型検査とケイパビリティ規則（stage0、凍結）
  verify.rs                     検証条件の生成と Z3 呼び出し、PBT 用シード生成
  codegen.rs                    C 生成と PBT ハーネス
  diag.rs                       診断とエラーコード
  main.rs                       CLI
std/                            同梱の標準ライブラリ（Kei 製。std/math・std/arrays は証明済み、std/os はランタイム実装の extern）
compiler/                       Kei で書かれたセルフホストコンパイラ（全関数証明済み）
docs/                           リサーチ・設計・リファレンス
```

デバッグや開発には以下のコマンド・環境変数が便利です。

- `KEI_DUMP_SMT=1 kei verify <path>`: 生成した SMT スクリプトを表示
- `KEI_TRACE=1 kei verify <path>`: 関数ごとの証明時間を表示
- `kei build --emit-c <path>`: 生成した C コードを保存
- `KEI_REGEN=1 cargo test --test selfhost`: `std/` や `src/codegen.rs` の変更後に `compiler/stdlib`・`compiler/genrt` を再生成

## コミット

- 1 つのコミットは 1 つの論理的な変更にまとめてください。コミットメッセージは英語でも日本語でも構いません。
- 大きな言語機能は、先に Issue で設計を相談してください（`docs/02-concept.md` の方針との整合を確認します）。

## ライセンス

あなたの貢献は、明示的に別の意思表示をしない限り、Apache-2.0 ライセンス第 5 条に従い、本プロジェクトと同じ **MIT OR Apache-2.0** のデュアルライセンスで提供されるものとします。
