# Contributing to Kei

Issue・議論・Pull Request を歓迎します。Kei 1.x では、[互換性の約束](docs/07-compatibility.md)を守れる変更だけを受け入れます。

## 開発環境

```bash
pip install z3-solver ziglang        # z3 と zig（zig は `python -m ziglang` でも可）
sh tools/bootstrap.sh                # seed（compiler/seed/keifront.c）から target/kei を作る
target/kei build compiler/testrun -o target/testrun
target/testrun --kei target/kei      # 例題の証明・PBT・ビルド・パッケージ管理・セルフホストの回帰テスト
```

ビルドに必要なのは C コンパイラ（`zig` 推奨、なければ `cc`）だけで、Rust は要りません。テストには、さらに `z3` と `git` が PATH 上に必要です。

## 変更の前に

- CI と同じチェックを通してください。

  ```bash
  target/kei __seed | cmp - compiler/seed/keifront.c   # seed が最新（固定点）
  target/kei __regen --check
  target/kei fmt --check .
  target/testrun --kei target/kei
  ```

- CI の `assurance` ジョブは、`std/` と `compiler/` を `--strict` で検証し、PR では base ブランチとの証明書差分（`kei cert --diff`）を取ります。保証レベルの低下、公開関数・`property`・`example` の削除、逃げ道（証明されていない `property`・`decreases *`・タイムアウト延長）や信頼する `extern` の追加があると失敗します（契約の変更もレビュー対象として一覧に出ます）。意図した変更であれば、PR の説明に理由を明記してレビューを受けてください。base の証明書は、そのコミットが main に push されたときの CI の結果（artifact）を使い、なければその場で作ります（[ADR 0095](docs/adr/0095-faster-assurance-ci.md)）。
- macOS のチェックは、main への push のたびに動きます。PR で動くのは、実行時の C や C の生成のように、macOS と Linux で違いが出うるものを変えたときだけです（対象は `.github/workflows/macos.yml` の `paths`、理由は [ADR 0114](docs/adr/0114-macos-where-it-matters.md)）。
- 言語の振る舞いを変えるときは、`examples/` か `tests/` に回帰テストを追加してください。
  - 新しい診断を追加したら、`compiler/cli/explain.kei` の `explain()` にエラーコードの説明を、`tests/ui/` に最小の再現例を追加します。
  - 証明器の変更では、**通るべきもの**と**落ちるべきもの（反例が出るもの）**の両方をテストしてください。健全性（証明できてはいけないものが証明できてしまう）のバグは最優先で扱います。
  - 言語の機能を足したり変えたりしたら、日本語のリファレンス（`docs/03-language.md`）とモデル向けの英語の仕様（`docs/spec/kei.md`、`kei spec` が出力）の両方を更新します。`tests/cases/spec.json` は、仕様と `AGENTS.md` のコード片がすべて証明されることと、キーワード・診断コード・std パッケージがすべて仕様に出てくることを確かめます。
  - 構文を変えたら、`kei spec` の「Grammar」の EBNF も直します。仕様の参照部分は 30 ページ（80 桁 × 66 行）以内に保ちます（`tests/cases/spec.json`）。
  - 言語や標準ライブラリから関数を削除・改名するときは、[互換性の約束](docs/07-compatibility.md)に従い、`compiler/migrate` の表に 1 行足します。型検査がその行から置き換え先を示す診断を出し、`kei fix` が呼び出しを書き換えます。`tests/fix/` に書き換えの前後のファイルを足して、確かめてください。
  - `docs/*.md` と README の ```` ```kei ```` のコード片は、`tests/cases/docs.json` がすべて `kei check` にかけます。前後の本文の名前を使う片や `...` で省いた片は、意図して不完全なものとして ```` ```kei fragment ```` で囲みます。
- 標準ライブラリ（`std/`）のうち Kei で実装された関数は契約付きで、`kei verify` と `kei test` が通る状態に保ちます（`std/os`・`std/fs`・`std/net`・`std/time`・`std/rand`・`std/crypto` の `extern fn` はランタイムの実装であり、信頼基盤 `trusted_externs` に含まれます）。

## コンパイラについて

新しい言語機能は **Kei 製コンパイラ（`compiler/`）に**実装します。`kei` そのものが `compiler/keifront` で、`keifront` が自分自身から生成した C（`compiler/seed/keifront.c`）から `tools/bootstrap.sh` でビルドします。`compiler/` を変えたら `kei __seed > compiler/seed/keifront.c` で seed を作り直してください。新しい構文を `compiler/` 自身で使うのは、その構文を読める `kei` で seed を作り直した後にします。Rust 実装を削除するまでの経緯は [ADR 0001](docs/adr/0001-kei-compiler-is-primary.md)・[ADR 0070](docs/adr/0070-rust-removal-plan.md)・[ADR 0072](docs/adr/0072-kei-driver.md) を参照してください。

## コードの地図

```
std/                            同梱の標準ライブラリ（Kei 製。std/os・std/net・std/crypto などはランタイム実装の extern を含む）
compiler/                       Kei で書かれた Kei のコンパイラ（kei そのもの、全関数証明済み。compiler/README.md に各パッケージの説明）
compiler/seed/keifront.c        keifront が自分自身から生成した C（tools/bootstrap.sh がこれから kei をビルドする）
runtime/                        生成するプログラムの C ランタイム
tests/cases/                    宣言的なテストケース（compiler/testrun が実行する）
tests/fuzz/                     コンパイラのファズ（ランダムな証明済みプログラムを作り、出力と証明を確かめる）
tools/                          ブートストラップ・配布物の作成
docs/                           リサーチ・設計・リファレンス
```

デバッグや開発には以下のコマンド・環境変数が便利です。

- `kei --smt <path>`: 生成した SMT スクリプトを表示（`--vcs` で検証条件、`--c` で C）
- `KEI_TRACE=1 kei verify <path>`: 関数ごとの証明時間を表示
- `kei build --emit-c <path>`: 生成した C コードを保存
- `kei __regen`: `std/`・`runtime/`・`VERSION` と、`kei` に埋め込む文書（`AGENTS.md`・`docs/spec/`・`docs/02-concept.md`・`docs/03-language.md`・`docs/04-packages.md`）の変更後に `compiler/stdlib`・`compiler/genrt`・`compiler/specdoc` を再生成（リポジトリのルートで実行。`--check` で確認のみ）。生成物も `compiler/` の一部なので、続けて seed を作り直します
- `kei __seed > compiler/seed/keifront.c`: `compiler/` の変更後に seed を再生成（`kei __seed --check` で確認のみ）。`tools/bootstrap.sh` は seed が古いと、seed から作った `kei` で現在のソースの C を生成してからもう一度ビルドします
- `kei build compiler/testrun -o target/testrun && target/testrun [FILTER]`: `tests/cases/*.json` の宣言的なテストケースを実行。新しいテストはここにケースとして追加してください（書き方は `tests/cases/README.md` を参照）
- `kei build tests/fuzz -o target/fuzz && target/fuzz run --kei target/kei 1 1000 target/fuzz-run`: コンパイラのファズ（種 1〜1000 の 1,000 本。CI と同じ）。問題が見つかったまとまりは `target/fuzz-run/bN` に残ります。`target/fuzz show SEED` でその番号のプログラムを 1 本のファイルとして出し、小さくしてから `tests/fuzz_regressions/` に固定してください（手順は `tests/fuzz_regressions/README.md` を参照）
- `python3 tools/package.py TARGET VERSION target/kei dist && sh tools/reproduce.sh TARGET VERSION dist`: 配布物と SBOM を作り、別のチェックアウトから作り直してバイト単位で一致することを確かめる（CI の `install` ジョブと同じ）。`KEI_PACKAGE_CACHE=DIR` を付けると Z3 と Zig の wheel を取っておき、2 回目はダウンロードしません
- ベンチ（`bench/*.kei`）を足すときは、`bench/bench.py` の `BENCHES` に説明と一緒に加え、同じ計算をして同じ出力を出す Go 版を `bench/ref/` に置いてください（libc だけで書けるなら C 版も）。`bench/README.md` の結果の表は `main` への push で書き直されるので、手で直す必要はありません
- `site/`: GitHub Pages のページ（日本語の `index.html` と英語の `en/index.html`、共通の `style.css`）。`main` にマージされると `.github/workflows/pages.yml` が公開します。速度の数値は `bench/bench.py --refs` の実測なので、更新するときは測定環境の段落も合わせて直してください
- `KEI_REGEN=1 target/testrun golden driver`: `examples/` の義務の一覧（`tests/golden/obligations.txt`）と引数の読み方の記録（`tests/golden/driver.txt`）を再生成。義務の増減は検証器の健全性にかかわるため、意図した変更であることを PR で説明してください

## コミット

- 1 つのコミットは 1 つの論理的な変更にまとめてください。コミットメッセージは英語でも日本語でも構いません。
- 大きな言語機能は、先に Issue で設計を相談してください（`docs/02-concept.md` の方針との整合を確認します）。

## リリース

1. `VERSION` を上げ、`CHANGELOG.md` の `[Unreleased]` をその版の見出しにして、`kei __regen` と `kei __seed` で作り直す。この変更を PR にする。
2. マージしたら `main` の CI が macOS も含めて通るのを待ち、そのコミットに `v` と `VERSION` をつなげたタグを付けて push する。配布物の作成・署名・公開は `.github/workflows/release.yml` が行う。公開したリリースは書き換えられない。
3. 公開した kei で AI ベンチを測り、結果を表に足す（[手順](bench/ai/README.md#measuring-a-release)）。成功率が前の版より下がったら、`run.py errors` で AI がつまずいた所を調べ、直す項目をロードマップに足す。

## ライセンス

あなたの貢献は、明示的に別の意思表示をしない限り、Apache-2.0 ライセンス第 5 条に従い、本プロジェクトと同じ **MIT OR Apache-2.0** のデュアルライセンスで提供されるものとします。
