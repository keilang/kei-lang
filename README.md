<div align="center">

# Kei（契）

**AI が書き、機械が証明し、人間は仕様だけを読む。**<br>
*A verifiable, single-binary systems language for the AI era.*

`status: v1.0` · `compiler: Kei (self-hosted)` · `prover: Z3` · `backend: C → zig cc` · `license: MIT OR Apache-2.0`

[English](README.en.md) · 日本語 · [サイト](https://keilang.github.io/kei-lang/)

</div>

---

AI がコードを書く時代、ボトルネックは「書くこと」から「正しいと信じること」に移りました。
Kei は、コードレビューを **仕様レビュー** に置き換えるための言語です。

- 関数の契約（`requires` / `ensures`）とループ不変条件を **SMT ソルバで静的に証明** します
- 同じ契約から **プロパティベーステストを自動生成** し、実際のバイナリも検証します
- 証明済みであれば実行時チェックを消去し、**GC も VM もない静的単一バイナリ** を生成します

人間が読むのは、関数のシグネチャと契約、そして証明書に残った「証明できなかった部分」だけです。

## 30 秒で分かる Kei

```kei
fn midpoint(lo: Int, hi: Int) -> Int
    requires 0 <= lo && lo <= hi
    ensures  lo <= result && result <= hi
{
    return lo + (hi - lo) / 2
}
```

よくある `(lo + hi) / 2` と書くと、**ビルドが通りません**。反例は実際に実行して確かめ、本当に失敗する入力だけを「confirmed」と表示します。

```console
$ kei verify examples/bugs.kei
examples/bugs.kei:16:16: error[K0301]: in `midpoint`: cannot prove integer overflow
     |
  16 |     return (lo + hi) / 2 // overflows for large lo, hi
     |                ^
  counterexample: lo = 1, hi = 9223372036854775807
  confirmed by running it: `midpoint(lo = 1, hi = 9223372036854775807)` fails at line 16: integer overflow
  hint: add a `requires` bounding the inputs, or restructure the arithmetic (e.g. `lo + (hi - lo) / 2`)
```

テストを一行も書かなくても、契約からテストが生成されます。

```console
$ kei test examples/bugs.kei
examples/bugs.kei:20: error[K0401]: property-based test failed for `average`: division by zero
  minimal input: {"total":0,"count":0}
  reproduce: kei test examples/bugs.kei --seed 42
```

全部証明できれば、実行時チェックを消した小さな静的バイナリを任意のターゲット向けに生成できます。

```console
$ kei build examples/verified.kei
built verified (5936 bytes, fully verified: runtime checks erased)
$ kei build examples/verified.kei --target aarch64-macos
```

## 特徴

| | |
|---|---|
| 🔒 **証明が既定** | オーバーフロー・ゼロ除算・添字範囲は書かなくても自動で証明義務になり、篩型・事前/事後条件・ループ不変条件・ループと再帰の停止性も静的に証明します |
| 🧪 **証明とテストの二本柱** | 証明はソースの意味を、PBT はコンパイル後のバイナリを検査します。PBT の入力は境界値 + SMT が解いた値 + 乱数で、失敗時は最小の入力まで縮小します |
| 📜 **検証証明書とレビュー** | `kei cert` で関数ごとに `proved+tested` / `proved` / `proved(lean)` / `tested` / `failed` / `unverified` を JSON で出力します。`kei review` は PR の差分を「人が読むべき変更」と「機械が保証した変更」に分けて示します |
| 🔁 **状態機械の検査** | `protocol` で状態機械を書くと、`kei check-protocol` が到達できる状態を探索し、不変条件の違反を最短の操作列で示します。不変条件を帰納法で証明することも試みます。一度も実行されない操作や、どの不変条件も必要としないガードも報告します。各操作は通常の関数として証明されます。`actor ... implements` で書いた実装は、各操作がプロトコルの操作と同じことをすると証明され、ランダムな操作列でもプロトコルと突き合わされます |
| 🔍 **仕様そのものの検査** | 証明が通っても仕様が弱ければ意味がありません。`--spec-check` は矛盾した前提・自明な事後条件・変異しても証明が通る箇所を報告し、`--stability` はソルバーのシード次第で揺れる証明を見つけます |
| 🤖 **AI ファーストの診断** | 安定したエラーコード（複数の種類を含むコードには種類を表す `reason` も）、該当するソース行、反例（引数とローカル変数の値）とその実行結果、修正ヒントを `--json` で返します。他の言語の書き方や綴りの誤りには機械可読な修正案が付き、`kei fix` で適用できます。`kei mcp` でエージェントから直接呼べます |
| 🔌 **ケイパビリティ** | I/O はケイパビリティを受け取った関数だけが行えます。`Io` は `Fs`・`Net`・`Clock`・`Rand`・`Env`・`Proc`・`Console` に細分化でき、`Console` しか受け取らない関数はファイルにもネットワークにも触れません。`capability Transport = Net + Clock` のように組に名前を付けることもできます。シグネチャを見れば何に触れるかが分かり、`kei cert` が関数ごとに一覧にします |
| 🧱 **データ型** | 文字列・配列・構造体・列挙型（代数的データ型）・再帰型・`match`・篩型・ジェネリクス・`Option`/`Result` と `?`・固定幅整数・関数値（ラムダ）・構造化並行（`scope`）を備えます。参照カウントで GC なしにメモリを解放し、反例も `Account { id: 0, balance: 8855 }` のように Kei の値で表示します |
| 📚 **パッケージ管理を内蔵** | Go modules 流の `kei.mod` / `kei.sum`、`kei get` / `kei mod tidy`、Minimal Version Selection、git からの直接取得に対応します。未使用 import はエラー、使われていない非公開の型と関数は警告になります |
| 🌐 **Web と TLS** | `std/net` と `std/http` で、証明済みの HTTP/1.1 パーサ、上限・タイムアウト、プリフォークのワーカーを備えたサーバーを書けます。TLS 1.3（クライアント・サーバー、証明書チェーンの検証、耐量子ハイブリッド鍵交換）も Kei で書いて証明しており、HTTPS を使えます |
| 📦 **単一バイナリ** | GC なし・VM なし。`zig cc` で Linux / macOS / Windows / arm64 へクロスコンパイルできます |

## しくみ

```mermaid
flowchart LR
    src[".kei"] --> parse["構文解析・型検査"]
    parse --> vcgen["検証条件の生成<br/>(記号実行)"]
    vcgen --> z3["Z3<br/>(SMT-LIB2)"]
    z3 -- "反例" --> diag["JSON 診断"]
    parse --> pbt["PBT 生成<br/>(契約 → ジェネレータ/オラクル)"]
    z3 -- "シード入力" --> pbt
    z3 -- "全部 unsat" --> cg["C 生成<br/>(実行時チェック消去)"]
    cg --> cc["zig cc / cc -static"] --> bin["静的単一バイナリ"]
    pbt --> cert["検証証明書"]
    z3 --> cert
```

## インストールと使い方

リリースの配布物には、`kei` が使うソルバー Z3 と C コンパイラ Zig が同梱されています。Linux（x86_64・arm64、glibc）と macOS（arm64・x86_64）では、次の 1 行でインストールできます。ほかに必要なのは、依存を取得するときの git だけです。

```bash
curl -fsSL https://raw.githubusercontent.com/keilang/kei-lang/main/install.sh | sh
```

`install.sh` は OS と CPU に合った配布物を [Releases](https://github.com/keilang/kei-lang/releases) から取得し、SHA-256 を確かめてから `~/.kei/install` に展開し、`~/.local/bin/kei` にリンクします（`KEI_INSTALL`・`KEI_BIN`・`KEI_VERSION` で変更できます）。Homebrew 用の formula `kei.rb` もリリースに添付しています。`kei` は自分の隣にある Z3 と Zig を、PATH にあるものより先に使います（`KEI_Z3`・`KEI_CC` で上書きできます）。

Zig は、対象と CPU の水準ごとに、初めてコンパイルするときに C ライブラリ（Linux では musl）をビルドしてキャッシュに置きます。`kei build` と `kei test` は同じものを使います。Linux のカーネルを更新しても、作り直しは起きません。4 コアの Linux で測ると、新しい環境での最初の `kei verify`（反例の実行を含む）は約 22 秒で、そのほぼすべてがこの準備でした。2 回目以降は 0.4 秒です。`install.sh` は最後にこの準備を済ませます（`KEI_NO_WARM=1` で省けます）。準備が要るときは、`kei` が標準エラーに `note: zig is building the C library ...` と表示します。

`std/crypto` を使うプログラムでは、暗号の C ライブラリも 1 回だけコンパイルし、次からは使い回します。4 コアの Linux で、TLS のサーバー `examples/webserver` の C のコンパイルは、初回が約 5 秒、2 回目からは約 2 秒です（[ADR 0109](docs/adr/0109-c-libraries-apart.md)）。

配布物は再現可能です。同じタグから 2 回ビルドすると、バイト単位で同じアーカイブができます（リリースのたびに確かめています）。各配布物には、中身を記した SBOM（`kei-VERSION-TARGET.spdx.json`、SPDX 2.3）を添付し、ビルドの来歴と SBOM を Sigstore で署名した証明を付けています（ロードマップ R4、[ADR 0074](docs/adr/0074-reproducible-signed-releases.md)。v0.4.0 から）。GitHub CLI があれば、ダウンロードした配布物がこのリポジトリのリリース用ワークフローで作られたものかを確かめられます。

```bash
gh attestation verify kei-VERSION-aarch64-apple-darwin.tar.gz --repo keilang/kei-lang
gh attestation verify kei-VERSION-aarch64-apple-darwin.tar.gz --repo keilang/kei-lang \
  --predicate-type https://spdx.dev/Document/v2.3   # SBOM の証明
```

ソースからビルドする場合は、Z3 と C コンパイラ（Zig 推奨）を用意します。Rust は要りません。`kei` は、Kei 製のコンパイラが自分自身から生成した C の seed（`compiler/seed/keifront.c`）から作ります。C を 4 つに分けて同時にコンパイルするので、4 コアのマシンなら 30 秒ほどです（[ADR 0108](docs/adr/0108-programs-in-parts.md)）。

```bash
pip install z3-solver ziglang      # z3 と zig を用意（zig は `python -m ziglang` でも可）
sh tools/bootstrap.sh              # seed から target/kei を作る（target を PATH に）

kei new hello && cd hello && kei run   # 新しいモジュールを作って実行

kei verify examples/verified.kei   # 証明
kei test   examples/verified.kei   # 契約から生成したプロパティテスト
kei build  examples/verified.kei   # 証明できたら静的バイナリを生成
kei cert   examples/tested.kei     # 検証証明書（JSON）
kei fmt                            # ソースを唯一のスタイルに整形（--check で確認のみ）
kei review --markdown              # main との差分のうち、人が読むべき変更だけを抜き出す
kei fix                            # 診断に付いた修正案を適用する（--dry-run で一覧のみ）
kei explain K0301                  # エラーコードの説明
kei spec                           # AI 向けの言語仕様（英語）と証明パターン集
kei doc std -o api                 # 標準ライブラリの API ページ（契約付き）を api/ に生成（--html で HTML）
kei export-lean lib                # ソルバーが決められなかった義務を lib/lean/ に Lean 4 の定理として書き出す
kei spec-lock lib                  # 公開の契約を lib/kei.spec に凍結（以後、食い違いはエラー）
```

| コマンド | 内容 |
|---|---|
| `kei check` | 構文・型検査 |
| `kei verify` | SMT で証明。失敗時は反例とヒントを示し、反例を実行して本当に失敗するかを確かめる。`--save-regressions` で再現した入力を回帰テストとして保存し、`--spec-check` で仕様の品質、`--stability N` で証明の安定性を調べる |
| `kei test` | PBT の実行（`-n` で件数指定、`--seed` で再現）。`--erased` は、実行時の検査を消したコードの結果とも比べる。`--simulate` は `main` を決定的なスケジューラでシードごとに実行する |
| `kei build` | 証明できなければビルド拒否。既定では別のマシンでも動く CPU 水準向けに生成（`--cpu native` でビルドしたマシン向けに最適化）。`--allow-tested` で PBT 合格を条件に許可（実行時チェックは残す）、`--no-verify` で検証なし |
| `kei run` | ビルドして実行。`kei run app -- a.csv` のように、`--` の後ろに書いたものがプログラムの引数になる |
| `kei cert` | 関数ごとの保証レベルを JSON で出力 |
| `kei export-lean` | ソルバーが決められなかった義務を Lean 4 の定理として書き出す。Lean（`KEI_LEAN` か PATH の `lake`）があれば、`verify`・`build`・`cert` が証明を検査して `proved(lean)` として取り込む |
| `kei fix` | 診断に付いた修正案（`let mut` → `var`、`x += 1`、綴りの誤り、`Io` の渡し忘れなど）を適用。直すはずの誤りが残る修正は元に戻す。`--dry-run` は修正案の一覧を表示するのみ |
| `kei fmt` | 空白とインデントだけを整形（コメントと改行位置は保持）。`--check` は整形が必要なファイルを列挙するのみ |
| `kei doc` | パッケージの API ページを Markdown か HTML（`--html`）で生成。各宣言を契約も含めて書かれたとおりに示し、直前のコメントを説明として添える。`std` で標準ライブラリ、`--private` で `pub` でない宣言も含める。`-o DIR --check` は生成済みのページが最新かを確かめる |
| `kei review` | main とのマージベースと比べ、人が読むべき変更（公開の契約・型・定義の変更、保証の低下、逃げ道）と、機械が保証済みの変更（契約が結果を決めている関数の、契約が変わっていない証明済みの実装変更）を分けて表示。何が変わったかはソースの宣言ごとに調べ、変わった宣言を漏らさず 1 項目ずつ示す（[ADR 0098](docs/adr/0098-review-reads-the-sources.md)）。契約が結果を決めていない関数と、ケイパビリティを受け取る関数の本体変更は、人が読む側に入る（[ADR 0053](docs/adr/0053-review-reads-what-contracts-leave-open.md)）。契約が結果を決めていない関数は、`example` の呼び出しと乱数の入力で新旧の本体を実行し、最初に結果が違った入力を添える（[ADR 0065](docs/adr/0065-review-runs-old-and-new-bodies.md)）。`--markdown` で PR に貼れる形式で出力 |
| `kei new` / `kei mod init` | モジュールの作成 |
| `kei get <module>[@version]` | 依存の追加・アップグレード/ダウングレード |
| `kei mod tidy` / `download` / `verify` / `graph` | 依存の整理・取得・チェックサム検証・グラフ表示 |

`path` は `.kei` ファイルかパッケージのディレクトリです。`check`・`verify`・`test`・`cert` にはいくつでも渡せ、`./...` で配下の全パッケージを対象にできます。すべてのコマンドが `--json` に対応しています。

## AI エージェントから使う（MCP）

`kei mcp` は標準入出力（stdio）で動く MCP サーバーです。エージェントは `kei_check`・`kei_verify`・`kei_test`・`kei_check_protocol`・`kei_cert`・`kei_build`・`kei_fmt`・`kei_fix`・`kei_review`・`kei_explain`・`kei_doc` をツールとして呼び出せ、結果は `--json` と同じ構造（反例付き）で返ります。事故を防ぐため、パスは起動ディレクトリ内に限定され、すべてのツールが厳格モード（`--strict`）で動くので、検証を弱めることはできません。`kei_review` は、エージェント自身や PR のレビュー担当者に向けて、人が読むべき変更を示します。エージェント向けの手引きは [AGENTS.md](AGENTS.md) を参照してください。

```bash
claude mcp add kei -- kei mcp       # Claude Code の例。プロジェクトのディレクトリで実行
```

`kei spec` は、モデルが一度に読める英語の言語仕様（約 2 万トークン）と、証明が通る書き方のパターン集を出力します。MCP ではリソース `kei://spec` として読めます。仕様のコード片はすべて CI で証明しているので、モデルが例を真似ても通らないコードにはなりません。`kei spec --skill` はエージェント用の skill を出力します（例: `mkdir -p .claude/skills/kei && kei spec --skill > .claude/skills/kei/SKILL.md`）。skill は `kei spec` を読むよう指示するだけなので、コンパイラを更新しても内容がずれません（[ADR 0037](docs/adr/0037-kei-spec-for-models.md)）。

[bench/ai](bench/ai) は、契約だけを渡して実装と証明を書かせる課題（基本の 50 問と、証明が長くなる 32 問）と、モデルに解かせて採点するスクリプトです。採点は `kei cert --strict` の証明書で行い、契約を弱めた答えや、契約が使う定義を書き換えた答えは落とします。動いているファイルを直す保守の課題（13 問）では、前の契約が約束していたことを新しいファイルも約束しているかを、証明して確かめます（[ADR 0146](docs/adr/0146-ai-benchmark-for-upkeep.md)）。仕様だけを渡してアプリを丸ごと書かせる課題（5 問。並行処理・非同期の通信・壊れない保存・画像の描画・十進の数値計算）は、できた実行ファイルを外から試して採点し、同じ問題を Go と Rust でも解けます（[ADR 0188](docs/adr/0188-ai-benchmark-for-whole-programs.md)）。Claude Opus 5.5 と 5.6 は基本の 50 問すべてに合格し、うち 49 問は最初の検証で通りました（[結果](bench/ai/results/README.md)、[ADR 0041](docs/adr/0041-vericoding-benchmark.md)、[ADR 0119](docs/adr/0119-running-models-on-the-benchmark.md)）。

`kei verify` がループを含む関数を証明できないときは、足りないループ不変条件の候補を探して診断に添えます。変数の上下関係や配列の先頭部分についての性質などのひな型から候補を作り、テスト実行で観察したループ先頭の状態に反するものを捨て、残りを検証器で確かめます。示すのは成り立つことが証明できた不変条件だけで、それで関数が証明できるときは、不変条件を挿入する `fix` も付きます。examples/ の 10 関数で不変条件を外して試すと、10 関数すべてで元の証明を取り戻せる候補が出ます（[ADR 0043](docs/adr/0043-invariant-candidates.md)）。

ソルバーが決められなかった義務（`K0302`）のうち、整数と真偽値で書けるもの（非線形の算術など）は、`kei export-lean` で Lean 4 の定理として書き出せます。`lean/`（単一ファイルでは `lean-NAME/`）の `Proofs.lean` に証明を書くと、`kei verify`・`kei build`・`kei cert` が Lean で検査して取り込み、証明書の水準は `proved(lean)` になります。検査は Kei がいま作った命題に対して隔離したディレクトリで行い、カーネルで宣言を検査し直し、`sorry` や独自の公理、構文の追加を拒否します（[ADR 0044](docs/adr/0044-lean-export.md)）。

`extern fn`（C で書かれた暗号や OS の実装）の契約は、検証器が信じる前提です。`kei test` と `kei cert` は、外の世界を変えない extern（ケイパビリティを受け取らないものと、乱数や時刻を読むだけのもの）を PBT で呼び、C の実装が契約を守ることを確かめます。証明書の `trusted_externs` には、extern ごとに `tested(1000, 42)` のような証拠が載ります。ファイル・通信・プロセスを扱う extern は、証明書を作る機械では呼びません。kei 自身のテストが、無作為な操作の結果を模型と比べて確かめ、`tested(20000, 1) by tests/externs/files of kei` のように、そのテストの名前が載ります（[ADR 0151](docs/adr/0151-externs-of-the-os-are-tested-against-a-model.md)）。導入時には、C 側では鍵などの長さを要求しているのに契約に書かれていなかった暗号 extern 8 つを見つけ、その条件を契約に加えました（[ADR 0046](docs/adr/0046-tested-externs.md)）。

`kei spec-lock` は、人がレビューした契約を `kei.spec` に凍結します。対象は公開関数の契約、公開の `spec fn` と型、`property`・`example`・プロトコル、そしてそれらが使う定義と型です。凍結した後は、契約を弱めたり定義を書き換えたりすると、`kei check`・`kei verify`・`kei build` などすべてのコマンドが `K0604` で止まります。エージェントが変えられるのは実装と証明だけです。凍結を更新するのは人の役目で、このコマンドは MCP からは実行できません。`kei.spec` の変更は `kei review` が必ず「Read these」に挙げます（[ADR 0042](docs/adr/0042-frozen-contracts.md)）。

## エディタ（LSP）

`kei lsp` は標準入出力で動く言語サーバーです。ファイルを開いたときと保存したときにパッケージを検証し、コマンドラインと同じ診断（反例と、その実行で失敗を再現したかどうかを含む）を表示します。関数にホバーすると契約と証明の状態が、「定義へ移動」で関数・型・ローカル変数の宣言が分かり、`kei fix` の修正案はクイックフィックスとして選べます。証明はキャッシュされるので、`compiler/check` のような大きなパッケージでも、保存してから 1 秒以内に診断が出ます。VS Code 拡張は [editors/vscode](editors/vscode) にあります（[ADR 0035](docs/adr/0035-language-server.md)）。

## パッケージと import

```kei fragment
import "std/arrays"                        // 標準ライブラリ（同梱）
import "example.com/shapes/geom"           // 同じモジュールのパッケージ
import m "github.com/alice/mathx"          // 外部モジュール（git から取得）

fn main(io: Io) {
    let p = geom.Point { x: 1, y: 2 }
    let q = geom.Point { x: 4, y: -2 }
    println(io, arrays.fill(3, m.triple(geom.manhattan(p, q))))
}
```

```console
$ kei get github.com/alice/mathx     # 最新の semver タグを kei.mod に記録し、kei.sum に SHA-256 を固定
$ kei mod tidy                       # import から依存を整理
$ kei run
```

`pub` を付けた宣言だけが公開され、依存先の契約もすべて証明されます。ビルドはネットワークにアクセスせず、`kei.sum` と一致しない依存は使いません。
詳しくは [パッケージとモジュール](docs/04-packages.md) を参照してください。

## 言語の雰囲気

```kei
spec fn sorted(xs: [Int]) -> Bool {
    return forall i in 0..len(xs): forall j in i..len(xs): xs[i] <= xs[j]
}

enum Found { At(Int), Missing }

fn binary_search(xs: [Int], key: Int) -> Found
    requires sorted(xs)
    ensures match result {
        At(i) => 0 <= i && i < len(xs) && xs[i] == key,
        Missing => forall i in 0..len(xs): xs[i] != key,
    }
{
    var lo = 0
    var hi = len(xs)
    while lo < hi
        invariant 0 <= lo && lo <= hi && hi <= len(xs)
        invariant forall i in 0..lo: xs[i] < key
        invariant forall i in hi..len(xs): xs[i] > key
        decreases hi - lo
    {
        let mid = lo + (hi - lo) / 2
        if xs[mid] == key {
            return At(mid)
        } else if xs[mid] < key {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    return Missing
}
```

```kei fragment
type Percent = Int where 0 <= self && self <= 100

fn triangle(n: Int) -> Int
    requires 0 <= n && n <= 1000000
    ensures  result == n * (n - 1) / 2
{
    var i = 0
    var s = 0
    while i < n
        invariant 0 <= i && i <= n
        invariant s == i * (i - 1) / 2
        decreases n - i
    {
        s = s + i
        i = i + 1
    }
    return s
}

property abs_idempotent(x: Int)
    requires x != -9223372036854775808
{
    assert abs(abs(x)) == abs(x)
}

fn main(io: Io) {
    println(io, triangle(100))
}
```

例題は [`examples/`](examples) にあります（`search.kei` 二分探索、`ledger.kei` 構造体と列挙型、`bank.kei` 入れ子の更新、`recursion.kei` 再帰と停止性、`strings.kei` 文字列、`wc/` ファイルと引数、`du/` ディレクトリの走査と日時、`modules/` パッケージ構成、`todo/`・`webserver/` Web サーバー）。
Kei を順を追って学ぶには、証明と実行を CI で確かめている 21 本の短いプログラム [Kei by Example](docs/by-example/README.md) から始めてください。詳しくは [言語リファレンス](docs/03-language.md) を参照してください。

もう少し大きなプログラムの組み立て方は、注文を扱う例 [`examples/shop`](examples/shop) と、その説明 [業務の決まりを Kei で書く](docs/09-domain-models.md) にあります。値オブジェクト・集約・不変条件・リポジトリを、Kei のどの仕組みで書くかをまとめています。

## 標準ライブラリ

標準ライブラリ（[`std/`](std)）も Kei で書かれており、`std/os`・`std/net`・`std/fs`・`std/time`・`std/rand` の OS 呼び出しと同梱の検証済み暗号コードを除いて全関数が証明済みです。`Option`・`Result` と固定幅整数は import なしで使えます。全パッケージの API（各関数の契約付き）は [docs/api](docs/api/README.md) にあり、`kei doc std -o docs/api` で生成しています（[ADR 0049](docs/adr/0049-kei-doc.md)）。

- **文字列と数値**: `std/strings`（`split`・`cut`・`trim_space`・`replace_all` など）、`std/strconv`（`Result` を返す厳格な `parse_int`・`parse_float` や、制御文字を必ずエスケープしてログ注入を防ぐ `quote`）、`std/fmt`（パディングと列揃え）。書式文字列はあえて持ちません。`std/bigint` は桁数に上限のない整数で、結果が数学の整数の計算と等しいことを証明しています。`std/decimal` は金額のための 10 進数で、足し算・引き算・かけ算は正確です。丸めるときは、桁数と丸め方を必ず書きます。
- **固定幅整数**: `Byte`・`U16`・`U32`・`I32` は範囲付きの `Int` で、import なしで使えます。黙ってラップしたり切り捨てたりすることはなく、狭い型に入れるときは値が収まることを証明します。ラップは `wrap_u32(x)` や `wrapping_add(a, b)` と名前で明示し、ビット演算は `bit_xor`・`shl`・`rotr` などの関数で書きます（演算子の優先順位を取り違える余地がありません）。`U32` で書いた SHA-256 は全義務を証明済みです。`U64` は 64 ビットのビット列で `Int` とは混ぜられず、変換は `u64_from`・`u64_to_int` で明示します。`U64` で書いた SHA-512 も全義務を証明済みです。
- **浮動小数点数**: `F64` は有限の IEEE 754 倍精度で、`NaN` と無限大を値に含みません。演算の結果が有限であることを証明するので、0 による除算やあふれは `Int` のオーバーフローと同じく反例付きで見つかり、`==` は同値関係のまま使えます。`Int` とは混ぜず、`f64_from`・`f64_to_int` で明示的に変換します（[ADR 0033](docs/adr/0033-f64-finite-values.md)）。
- **配列と関数値**: `std/arrays` の `map`・`filter`・`fold`・`any`・`all` に、名前付きの関数やラムダ（`fn(x: Int) -> Bool { return x > k }`）を渡せます。コンパイラは渡された関数ごとに呼び出し先を複製するため、実行時に関数ポインタはなく、`map` の結果が各要素に関数を適用したものであることまでインスタンスごとに証明されます（[ADR 0028](docs/adr/0028-function-values-by-defunctionalization.md)）。
- **整列と比較の制約**: 型パラメータに `fn larger<T: Ord>(a: T, b: T) -> T` のように `Eq`・`Ord` を書くと、その値を `==`・`<` で比べられます。配列も、要素を比べられれば `==` で比べられます（[ADR 0225](docs/adr/0225-arrays-compared-in-code.md)）。制約はユーザーが実装するものではなく型の構造から決まり、構造体・列挙型は `struct Version: Ord { .. }` と宣言するとフィールドの宣言順に並びます。`std/arrays` の `sort` と `sort_by_key` は、結果が整列済みで元の配列の並べ替え（各要素の出現回数が同じ）であることを、`Int`・`Str`・`F64`・構造体などのインスタンスごとに証明します（[ADR 0052](docs/adr/0052-built-in-constraints-eq-ord.md)）。`Hash` も同じく構造から決まり、`hash_of(x)` でハッシュを取れます（[ADR 0062](docs/adr/0062-hash-and-generic-maps.md)）。`Show` は `struct Point: Show { .. }` と宣言した型だけが持ち、`to_str(x)` で `Point { x: 1, y: 2 }` のような Kei のリテラルの形の文字列になります。宣言しない型は文字列にできないので、秘密がうっかりログに出ません（[ADR 0063](docs/adr/0063-show.md)）。
- **構造化並行**: `scope s { let t = s.spawn(f, x) ... t.await }` で純粋な関数をスレッドプールで並列に実行します。タスクは `scope` の外に出られず、ブロックを抜ける前に必ず終わります。引数は渡す時点でタスクに移される（共有されていれば複製される）ので、タスク間でデータ競合は起きず、検証器は `s.spawn(f, x)` を `f(x)` と同じに扱うため、逐次版と同じ契約が証明できます。`scope s cancels { ... }` と書くと、`s.cancel()` か、`Err` を返したタスクが、未開始のタスクを取り消します。そこでは `await` が `Option` を返します（[ADR 0182](docs/adr/0182-scopes-that-cancel.md)）。`std/arrays.par_map(xs, f, grain)` は 4 コアで `map` の約 3.6 倍の速さです（[ADR 0031](docs/adr/0031-structured-concurrency.md)）。タスクは `Net` などのケイパビリティを受け取って I/O もでき、`s.spawn(serve, io, c)` と文で書くと、ハンドルのない（スコープの終わりで待たれる）タスクになります。1 接続 1 タスクのサーバーはこの形で書けます（[ADR 0045](docs/adr/0045-tasks-with-capabilities.md)）。
- **チャネル**: `let ch: Chan<T> = s.channel(n)` で、スコープのタスク同士を容量 `n` のチャネルでつなぎます。タスクは端を `Send<T>`・`Recv<T>` 型の引数で受け取り、送れるのはタスクだけです。送り手のタスクがすべて返るとチャネルは閉じて `recv()` が `None` を返し、受け手がいなくなると `send` が `false` を返すため、`close` の書き忘れや相手の消失で永遠に待つことはありません。検証器は送る値が `T` を満たすことを証明します。`select` は複数の送受信のうち先に進めるものを実行し、`after_millis(clock, ms)` で時間を区切れます。タスクが互いを待って先に進めなくなったときは、固まらずに `kei: deadlock` を表示して止まります（[ADR 0034](docs/adr/0034-channels.md)）。
- **共有する値**: 在庫や口座のように、接続ごとのタスクが 1 つの状態を使うときは、`let bank: Shared<Bank> = s.shared(v)` と置き、`bank.apply(transfer, from, to, amount)` で関数を当てます。関数は 1 つずつ動くので、途中の状態はほかのタスクから見えません。解き忘れるロックはなく、関数の中からほかのタスクを待つこともできないので、`Shared<T>` だけではデッドロックになりません。いつでも成り立つこと（残高は負にならない、など）は型の `where` に書くと、変えるすべての関数について証明されます（[ADR 0197](docs/adr/0197-shared-values-behind-a-lock.md)）。
- **決定的シミュレーション**: `kei test PATH --simulate -n 10000` は、`main` を 1 スレッドのスケジューラでシードごとに実行します。タスクがチャネル・`select`・ソケット・時計などで他と関わるたびに、シードで決まる順番でタスクを切り替えます。時刻は仮想で（何時間の待ちも一瞬で、計った時間は毎回同じ）、`std/net` はプロセス内のネットワークになり、読み書きはランダムな長さで分かれます。失敗した実行は、最小のシードと再現コマンド `kei test PATH --simulate --seed S -n 1` を添えて報告され、同じシードなら同じインタリーブを再現します（[ADR 0059](docs/adr/0059-deterministic-simulation.md)）。
- **Map と Set**: `std/hashmap` の `Map<K, V>` と `Set<K>` は、`Hash` を持つどの型（文字列・整数・構造体・列挙型）もキーにできます。`std/strmap`（文字列キー）と `std/intmap`（整数キー）にも `Map<V>` と `Set` があります。挿入順を保ち、`get` は `Option<V>` を返します。キーが重複しないことや探索の正しさといった内部の不変条件と、`put`・`get`・`remove` の契約まで証明済みです。単語頻度のベンチでは Go の `map` より速く動きます。
- **JSON**: `std/json` の `parse` は不正な UTF-8・重複キー・深すぎる入れ子を位置付きで拒否し、`encode` の出力は必ず同じ値に解析し直せます。数値はテキストのまま保持するので丸め誤差がありません。
- **暗号**: `std/crypto` は SHA-2・HMAC・HKDF・ChaCha20-Poly1305・X25519・Ed25519・OS の乱数を提供します。プリミティブは形式検証済みの HACL\* を同梱し、HMAC と HKDF は Kei で書いて証明しています。鍵や nonce の長さを誤ると証明に失敗し、改ざんされた暗号文は `None` になるため、認証前の平文を使ってしまうことはありません。MD5・SHA-1・CBC などの古い方式はあえて入れていません。証明書検証用として、ECDSA P-256・RSA-PSS・RSA PKCS#1 v1.5 の署名検証も備えています（2048 ビット未満の RSA 鍵は拒否し、PKCS#1 v1.5 のパディングは Kei で組み立て直して全体を比較します）。これらは証明書チェーンの検証専用で、TLS ハンドシェイクの署名には使いません（[ADR 0019](docs/adr/0019-certificate-chain-signatures.md)）。TLS サーバーのハンドシェイク署名用に、RSA-PSS 署名（`rsa_pss_sign`）も備えています。耐量子暗号として、ML-KEM-768・1024（FIPS 203、`mlkem768_keygen`・`mlkem768_encaps`・`mlkem768_decaps` と `mlkem1024_*`）と SHA3-256 も提供しています。こちらは形式検証済みの libcrux を同梱しており、使うプログラムにだけ組み込まれます（[ADR 0026](docs/adr/0026-hybrid-key-exchange.md)）。耐量子署名の ML-DSA（FIPS 204、`mldsa_keygen`・`mldsa_sign`・`mldsa_sign_random`・`mldsa_verify`、ML-DSA-44・65・87）も、CBMC で未定義動作がないことを証明済みの mldsa-native を同梱して提供します。ML-KEM と ML-DSA は、NIST ACVP のベクタと一致することを確認しています（[ADR 0061](docs/adr/0061-ml-dsa-and-ml-kem-1024.md)）。鍵・共有秘密・平文・乱数は秘密値の型 `Secret<Str>` で表します。秘密値で分岐する、添字にする、`==` で比べる、表示する、といったコードは型検査で `K0241` になります。公開してよい値には `declassify` を書き、その箇所は `kei cert` と `kei review` で人が読む対象になります（[ADR 0064](docs/adr/0064-secret-values.md)）。
- **エンコーディング**: `std/encoding` は hex・base64・UTF-8 検証・パーセントエンコーディングを提供します。復号や検証は非正規形を拒否し、不正な入力では最初の不正バイト位置を返します。
- **パス・ファイル・時刻・乱数**: `std/path` は `/` 区切りのパスを OS に触れずに扱います。`clean` は結果が常に正規形で、正規形のパスはそのまま返ることを証明しているので、何度かけても結果は変わりません。外から来たパスは、`local` が `..` で外に出ない場合だけ `LocalPath` として返します。`std/fs` の操作（`read`・`write`・`stat`・`mkdir_all`・`remove`・`rename`・`list` など）はすべて `Result` を返し、失敗は操作・パス・種類（`NotFound`・`NotEmpty` など）を持つ `fs.Error` になります。NUL を含むパスは OS に渡す前に拒否し、再帰的な削除はあえて用意していません。`std/time` は単位を名前に含め（`unix_seconds`・`monotonic_millis`・`sleep_millis`）、RFC 3339 を厳格に解析します。`std/rand` は OS の暗号論的乱数だけを使い、偏りのない整数とシャッフルを提供します（[ADR 0032](docs/adr/0032-path-fs-time-rand.md)）。

契約の強さ: 証明済みの std と `compiler/...` の各関数に `kei verify --spec-check` をかけ、本体を少し変えた変異体のうち証明に失敗する割合（`spec_strength`）を週次で測っています。分布は次のとおりで、関数ごとの結果と生き残った変異体は [docs/spec-strength.md](docs/spec-strength.md) にあります。わざと誤らせた std の実装（[tests/wrong](tests/wrong)）がどれも証明に失敗することも CI で確かめています（[ADR 0089](docs/adr/0089-tracking-contract-strength.md)）。

<!-- spec-strength:begin -->
| package | functions | 1.0 | 0.75-0.99 | 0.5-0.74 | 0-0.49 | undecided | no mutants |
|---|---:|---:|---:|---:|---:|---:|---:|
| `std/arrays` | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| `std/cli` | 36 | 2 | 0 | 0 | 0 | 0 | 34 |
| `std/encoding` | 28 | 8 | 3 | 1 | 3 | 0 | 13 |
| `std/fmt` | 4 | 0 | 1 | 1 | 0 | 0 | 2 |
| `std/hashmap` | 5 | 4 | 0 | 0 | 0 | 0 | 1 |
| `std/http` | 156 | 8 | 4 | 6 | 46 | 0 | 92 |
| `std/intmap` | 30 | 6 | 2 | 1 | 7 | 3 | 11 |
| `std/json` | 73 | 2 | 1 | 1 | 12 | 0 | 57 |
| `std/log` | 25 | 0 | 0 | 0 | 1 | 0 | 24 |
| `std/math` | 13 | 2 | 1 | 3 | 4 | 0 | 3 |
| `std/path` | 18 | 7 | 3 | 1 | 1 | 0 | 6 |
| `std/strconv` | 22 | 2 | 1 | 3 | 3 | 0 | 13 |
| `std/strings` | 25 | 12 | 1 | 2 | 0 | 3 | 7 |
| `std/strmap` | 33 | 6 | 0 | 1 | 7 | 5 | 14 |
| `std/tls` | 113 | 5 | 3 | 3 | 46 | 1 | 55 |
| `std/x509` | 53 | 1 | 0 | 4 | 4 | 0 | 44 |
| `compiler/check` | 320 | 0 | 2 | 3 | 5 | 1 | 309 |
| `compiler/cli` | 1210 | 1 | 5 | 18 | 70 | 0 | 1116 |
| `compiler/decls` | 33 | 2 | 2 | 2 | 5 | 3 | 19 |
| `compiler/doc` | 50 | 0 | 1 | 0 | 1 | 0 | 48 |
| `compiler/fmt` | 22 | 0 | 0 | 1 | 6 | 0 | 15 |
| `compiler/gen` | 361 | 1 | 1 | 5 | 26 | 0 | 328 |
| `compiler/lex` | 19 | 1 | 0 | 1 | 8 | 0 | 9 |
| `compiler/load` | 65 | 0 | 1 | 3 | 4 | 0 | 57 |
| `compiler/migrate` | 18 | 0 | 0 | 1 | 0 | 0 | 17 |
| `compiler/mono` | 228 | 0 | 2 | 4 | 24 | 0 | 198 |
| `compiler/parse` | 159 | 8 | 1 | 23 | 65 | 0 | 62 |
| `compiler/verify` | 651 | 3 | 2 | 9 | 25 | 0 | 612 |
| `compiler/testrun` | 35 | 0 | 1 | 5 | 4 | 0 | 25 |
| all | 3805 | 81 | 38 | 102 | 377 | 16 | 3191 |
<!-- spec-strength:end -->

## Web サーバー

`std/net`（ノンブロッキング TCP、epoll/kqueue、ワーカープロセス）と `std/http`（HTTP/1.1）で、堅牢な Web サーバーを書けます。リクエストパーサとサーバーの状態遷移は Kei で書かれ、全関数が証明済みです（std/http 全体の証明は約 1.5 秒）。アプリケーションは「リクエストを受け取りレスポンスを返す純粋関数」なので、ほかのコードと同じように証明やプロパティテストができます。

```kei
import "std/http"

fn route(req: http.Request) -> http.Response {
    if req.path == "/health" {
        return http.json(200, "{\"ok\":true}")
    }
    return http.text(404, "not found\n")
}

fn main(io: Io) {
    var cfg = http.defaults("0.0.0.0", 8080)
    cfg.workers = 4                       // プリフォークするワーカー数
    var srv = http.serve(io, cfg)
    while http.running(srv)
        decreases *                       // 停止しないループ（ケイパビリティを受け取る関数のみ）
    {
        let ev = http.next(io, &srv)
        match ev {
            http.Incoming(t, req) => { http.reply(io, &srv, t, route(req)) },
            http.Idle => {},
        }
    }
}
```

- **堅牢性**: ヘッダ・本文サイズ、ヘッダ数、同時接続数の上限、ヘッダ読み取り・アイドル・書き込みのタイムアウト、keep-alive、chunked、`Expect: 100-continue`、`HEAD` に対応。Content-Length と Transfer-Encoding の矛盾などリクエストスマグリングにつながる入力は 400 で拒否します。
- **証明済みの性質**: パーサは任意の入力で停止し、受理したメソッドはトークン、ヘッダは RFC 9110 の文字だけ、本文は上限以内であることを証明しています。レスポンスのシリアライズは不正なヘッダ（CR/LF の注入）を出力しません。
- **事故の起きにくい API**: 静的ファイルは正規化済みのパスを表す篩型 `SafePath` を通じてしか配信できず、`/../` や `%2e%2e` によるディレクトリトラバーサルは書けません。`query_get` は `Found`・`Missing`・`Malformed` を、`route_match`（`/users/:id` など）は `Option` を返すため、`match` の網羅性により、欠落や不正な入力、不一致の見落としを防げます。ルーター（`route`・`match_route`）は一致したルートのタグ（アプリケーションの列挙型）・404・405（Allow ヘッダ用のメソッド一覧）を返すので、ルートの処理の書き忘れも網羅性の検査で見つかります（[ADR 0056](docs/adr/0056-http-router.md)）。
- **HTTP クライアント**: `http.get(io, url)` と `http.fetch(io, method, url, headers, body, opts)`。レスポンスはサーバーと同じ証明済みパーサで解析し、サイズ上限と全体のタイムアウトを守ります。`Result` を返し、失敗時は `Err(理由)` になります。`https://` にも対応し、既定ではサーバーの証明書を OS のルートストアで検証します（呼び出し元のプロセスをブロックします）。
- **プロセスモデル**: 1 プロセス 1 イベントループ、`workers` 個のプロセスが listen ソケットを共有します。監督プロセスがクラッシュしたワーカーを再起動し、SIGTERM で処理中のリクエストを終えてから停止します。
- **1 接続 1 タスク**: `http.serve` の代わりに `http.listen` を使うと、`http.accept` で受け付けた接続ごとに `s.spawn(session, io, conn)` でタスクを始め、タスクの中で `http.receive` と `http.send` をブロッキング風に呼べます。上限・タイムアウト・HTTPS は同じ証明済みの状態遷移で処理し、`receive` は接続が終わると `None` を返して接続を閉じます（[ADR 0047](docs/adr/0047-http-task-per-connection.md)）。I/O をするタスクは、CPU の数ほどの OS スレッドの上で軽量タスクとして動き、ソケットを待つ間は epoll / kqueue に登録して止まります。同じ並列度ならイベントループと同等の性能です（[ADR 0048](docs/adr/0048-light-tasks.md)）。長く計算するタスクがあっても、ほかのタスクは手の空いたスレッドに移って進みます（[ADR 0224](docs/adr/0224-light-tasks-move-between-threads.md)）。`examples/webserver` はこの形で書いています。
- **性能**: 手元の計測（hey、64 並列）で 1 ワーカー約 96k req/s（同条件の Go net/http は約 77k、どちらもクライアント律速）。

例は 2 つあります。

- [`examples/todo`](examples/todo): JSON API（作成・一覧・取得・更新・削除）と、それを使う小さな Web ページ。`/api/todos/:id` のルーティング、未知のフィールドや型の誤りを 400 で知らせる厳格な JSON 入力、`json.encode` で組み立てる JSON 出力、静的ファイルの配信、アクセスログを含みます。API は I/O を持たないパッケージとして切り出しているため全関数が証明済みで、プロパティテスト（どんな入力にも 2xx か 4xx を返し本文は正しい JSON になる、作成した項目を読み戻せる、など）でも確かめています。`kei build examples/todo -o todo && ./todo 8080` で起動し、http://localhost:8080/ を開きます。
- [`examples/webserver`](examples/webserver/main.kei): ルーティング・クエリ・静的ファイルだけの最小のサーバー例です（1 接続 1 タスク）。

設計は [docs/05-net.md](docs/05-net.md) にあります。

### TLS と HTTPS

TLS 1.3 は Kei で書いて証明しながら実装しており、鍵スケジュール・レコード保護・クライアントとサーバーのハンドシェイクが `std/tls` に入っています。暗号プリミティブは `std/crypto`（同梱の検証済み C）を使います。

- **クライアント**: `tls.dial(io, host, port, roots, timeout_ms)` は、サーバーの証明書チェーン（ホスト名・有効期間・CA の制約）を `std/x509` で検証してから接続し（[ADR 0023](docs/adr/0023-x509-validation.md)）、ハンドシェイクの署名は Ed25519 と 3072 ビット以上の RSA-PSS だけを受け入れます（[ADR 0019](docs/adr/0019-certificate-chain-signatures.md)）。信頼するルートは `tls.system_roots(io)` で OS のルートストアから読み込めます。サーバーの Ed25519 公開鍵を固定して信頼する `tls.dial_pinned` もあり、検証を省くモードは用意しません（[ADR 0021](docs/adr/0021-tls-protocol-in-kei.md)）。HTTP クライアント（`http.get`・`http.fetch`）は `https://` でこれを使います。
- **サーバー**: `tls.identity(cert_pem, key_pem)` で証明書チェーンと秘密鍵を読み込み、`tls.accept(io, tcp, identity, timeout_ms)` でハンドシェイクします。署名は Ed25519 と 3072 ビット以上の RSA-PSS のみです（[ADR 0025](docs/adr/0025-tls-server.md)）。`std/http` のサーバーは、`http.with_tls(cfg, identity)` で設定すると同じイベントループのまま HTTPS で待ち受けます（`examples/webserver` は証明書と鍵のファイルを引数に渡すと HTTPS で動きます）。
- **方式**: TLS 1.3 と AEAD 暗号スイートのみを実装します（[ADR 0006](docs/adr/0006-tls-and-crypto-policy.md)）。鍵交換は相手が対応していれば耐量子ハイブリッドの X25519MLKEM768 を使い、対応していなければ X25519 にフォールバックします（[ADR 0026](docs/adr/0026-hybrid-key-exchange.md)）。使われた鍵交換は `tls.key_exchange(session)` で確かめられます。
- **相互接続**: Go の `crypto/tls` や OpenSSL とは、クライアント・サーバーの両方で相互接続を確認しています。

## セルフホスト

[`compiler/`](compiler) には Kei で書いた Kei のコンパイラ（字句解析・構文解析・パッケージローダ・型検査・C 生成）があります。全関数が `kei verify` で証明済みで、`kei` 自身もこのコンパイラで読み込み・型検査・C 生成をします。コンパイラドライバ `keic` は `kei` でビルドしたあと自分自身をビルドでき、1 段目と 2 段目で生成される C コードは完全に一致します。各部品がリポジトリの全ファイルを読めることと、この固定点の性質は `tests/cases/selfhost.json` で確認しています。

```console
$ kei build compiler/keic -o keic0           # kei が keic をビルド（全証明済み）
$ ./keic0 --trusted -o keic1 compiler/keic   # keic が自分自身をビルド
$ ./keic1 --trusted -o keic2 compiler/keic   # keic1.c と keic2.c は同一
$ ./keic2 -o hello examples/hello.kei && ./hello
```

`kei` は Kei だけで書かれています。`kei` そのものが Kei 製の `compiler/keifront` で、引数の読み取りから、読み込み・型検査・ジェネリクスの単相化、検証条件の生成と Z3 による証明、検証キャッシュ、C 生成、PBT ハーネス、プロトコルの探索器、`kei review`・`kei lsp`・`kei mcp` まで、すべてのコマンドを `compiler/` が実行します（[ADR 0001](docs/adr/0001-kei-compiler-is-primary.md)、[ADR 0071](docs/adr/0071-cli-in-keifront.md)）。新しい言語機能は `compiler/` に実装し、`compiler/` 自身もすべての言語機能を使って書けます。`keifront` が自分自身から生成した C の seed（`compiler/seed/keifront.c`）を C コンパイラでビルドすれば `kei` ができます（`tools/bootstrap.sh`）。以前の Rust 実装からは、検証器の義務と Z3 スクリプト、生成する C、全コマンドの出力が一字一句同じになることを確かめながら段階的に移し、最後に Rust のコードを削除しました（ロードマップ R6、[ADR 0070](docs/adr/0070-rust-removal-plan.md)、[ADR 0072](docs/adr/0072-kei-driver.md)）。今は、`examples/` の義務の一覧と引数の読み方の記録（`tests/golden`）、`tests/cases` の回帰テスト、証明されてはいけない不健全なプログラム、ランダムに作ったプログラムのファズ（`tests/fuzz`、ロードマップ R3、[ADR 0073](docs/adr/0073-compiler-fuzzing.md)）で確かめています。

## 現時点の制限

Kei 1.0 は、[互換性を約束する](docs/07-compatibility.md)最初の版です。本番のサービスで使われた例は、まだ確かめていません。使う前に、次の制限を確かめてください。

- 制約は `Eq`・`Ord`・`Hash`・`Show`・`Json` だけで、ユーザー定義の制約は未対応です
- I/O をするタスクは、1 つのタスクに 1 つの OS スレッドを使います。数万の同時接続には、イベントループの `http.serve` を使ってください
- 証明の信頼基盤は、Kei コンパイラ・Z3・C コンパイラ・小さな C ランタイムです（`kei cert` の `trusted_base` に明記）。`std/crypto` を使うプログラムでは、同梱の HACL\*（ML-KEM や SHA-3 を使う場合は libcrux、ML-DSA を使う場合は mldsa-native も）がここに加わります

詳細は [言語リファレンスの「既知の制限」](docs/03-language.md#既知の制限) を参照してください。

## なぜ新しい言語なのか

既存の言語を調べた結果は [リサーチ](docs/01-research.md) にまとめています。要点は次の 3 つです。

- AI が自力で証明を通せる率は、SMT 方式（Dafny 約 82%）のほうが対話型証明（Lean 約 27%）よりずっと高いため、SMT を主軸にし、Lean は難所の逃げ道にします。
- Quint や TLA+ の状態機械検査は強力ですが、仕様と実装が別物になります。Kei では両者を同じソースに置きます（M4）。
- 「契約の静的証明 + 単一ネイティブバイナリ + ケイパビリティ + 構造化並行 + AI 向け診断」をすべて持つ言語は、まだありません。

設計の全体像は [言語コンセプト](docs/02-concept.md) にあります。

## ロードマップ

詳しい作業計画（系統・依存・完了条件）は [docs/06-roadmap.md](docs/06-roadmap.md) にあります。v1.0 からの互換性の約束は [docs/07-compatibility.md](docs/07-compatibility.md) にあります。v1.0 の条件をいまどこまで満たしているかは [docs/08-v1-readiness.md](docs/08-v1-readiness.md) にまとめています。

- [x] **M0** 構文解析・型検査・C 生成・静的単一バイナリ
- [x] **M1** SMT による契約証明、反例付き診断、契約からの PBT 自動生成、検証証明書
- [x] **M2a** 配列・構造体・列挙型・`match`・`spec fn`、再帰と停止性の証明、複合型の PBT（生成・縮小）
- [x] **M2b** パッケージ管理（`kei.mod` / `kei.sum` / MVS / git 取得）、`pub` と import、標準ライブラリ
- [x] **M2c** 文字列 `Str`、`std/os`（ファイル・引数・終了コード）、参照カウントによるメモリ解放
- [x] **M2d** `push`・`inout` 引数、Kei で書いたコンパイラ（字句解析・構文解析・ローダ・C 生成、全関数を証明済み）によるセルフビルド（[compiler/](compiler)）
- [x] **N1–N4** ネットワーク: `std/net`（TCP・epoll/kqueue・ワーカープロセス）、`std/http`（証明済みの HTTP/1.1 パーサとサーバー、制限・タイムアウト・グレースフルシャットダウン）、`decreases *`（[docs/05-net.md](docs/05-net.md)）
- [x] **M2e** 型検査の Kei への移植、ジェネリクス（単相化してインスタンスごとに検証）
- [x] **L3** 再帰型（`enum Tree { Leaf, Node(Tree, Int, Tree) }`）と再帰 `spec fn`、値の大きさによる停止性の証明
- [x] **L4** ハッシュマップと集合（`std/strmap`・`std/intmap`、索引の不変条件まで証明済み）、仕様の中の構造的 `==`、式としての `if`、文脈から型が決まる `[]`
- [x] **L5・L5b** 固定幅整数（`Byte`・`U16`・`U32`・`I32`・`U64`）、明示的なラップとビット演算（SHA-256・SHA-512 を証明済み）
- [x] **L5c** 浮動小数点数 `F64`（有限値のみ、演算の結果が有限であることを証明）
- [x] **L6** 関数値とラムダ（値の捕捉、渡された関数ごとに特殊化）、`std/arrays` の `map`・`filter`・`fold`
- [x] **S2** `std/path`（正規化の冪等性を証明済み）・`std/fs`・`std/time`・`std/rand`
- [x] **C1** 構造化並行（`scope`・`spawn`・`await`・取り消し、スレッドプール、`std/arrays.par_map`）
- [x] **C2** チャネル（`Chan`・`Send`・`Recv`、自動で閉じる、デッドロックの検出）と `select`（時間制限つき）
- [x] **V4** 細分化ケイパビリティ（`Fs`・`Net`・`Clock`・`Rand`・`Env`・`Proc`・`Console`）、`kei cert` の関数ごとのケイパビリティ一覧
- [x] **V1–V3・X2・X8** 証明の安定性測定、検証キャッシュ、仕様品質チェック、反例の実行確認と回帰テスト、`kei review`
- [x] **V5** モジュラ検証（定義を隠す `opaque spec fn` と `reveal`、ゴーストの補題 `lemma fn`）
- [x] **X3** `kei spec`（AI 向けの言語仕様と証明パターン集、全コード片を証明済み）とエージェント用 skill
- [x] **X4** AI 向けベンチ `bench/ai`（契約だけを渡す課題 50 問と、証明書で採点するスクリプト）
- [x] **X5** 仕様の凍結 `kei spec-lock`（契約・定義・型を `kei.spec` に記録し、食い違いはすべてのコマンドでエラー）
- [x] **X6** ループ不変条件の候補提示（ひな型とテスト実行の状態から候補を作り、検証器で確かめてから `fix` 付きで示す）
- [x] **V6** Lean 4 エクスポート（`kei export-lean`、Lean で証明した義務を `proved(lean)` として取り込む）
- [x] **V9** extern の契約テスト（C の実装を PBT で呼び、証明書の `trusted_externs` に `tested(n, seed)` を記録）
- [x] **X7** 受け入れ例 `example`（契約から結果が導けることを証明し、矛盾と「契約が決めていない」を区別、`kei test` で実行）
- [x] **V7** `protocol` と有界モデル検査（`kei check-protocol`、最短の反例列、実行されない action とどの不変条件も必要としないガードの検出）
- [x] **V8** `actor implements`（実装がプロトコルの精緻化であることの証明と、ランダムな操作列による状態付きテスト）
- [x] **D1・D2・D3** `kei fmt`、ソース行付きの診断と `kei fix`、`kei lsp` と VS Code 拡張
- [x] **D4** `kei doc`（契約付きの API ページ、std は [docs/api](docs/api/README.md)）とチュートリアル [Kei by Example](docs/by-example/README.md) 21 本
- [x] **D5** Z3 と Zig を同梱した配布物と `install.sh`（素の Linux コンテナと macOS でのインストールを CI で確認）、Homebrew の formula
- [x] **L8** 文法（EBNF）を含む言語仕様 `kei spec`（参照部分が 30 ページ以内であることを CI で確認）、互換性の約束（[docs/07-compatibility.md](docs/07-compatibility.md)）、削除した関数の表（`compiler/migrate`）による診断と `kei fix` での自動移行、`kei.mod` の言語の版
- [x] **P1** ベンチ 10 本（数値・文字列・配列・構造体・再帰的なデータ・ハッシュ表・JSON・HTTP）と C・Go 版、10% 以上の悪化を CI で警告、[結果の表](bench/README.md#results)を `main` への push で自動更新
- [x] **P2** 参照カウント操作の削減（`match` の束縛の借用、最後の使用での移動、フィールドの取り出しと書き戻し、要素がコンパイル時に決まる配列リテラルの静的化）と、RC 操作の計測カウンタ（`-DKEI_RC_STATS`）
- [x] **P3** 小さなバッファを要素の大きさによらず空きリストで使い回す（`trees` が 24% 速くなり、C 版のあるベンチの幾何平均は C の約 0.9 倍）
- [x] **P4** 再帰的な型の箱を参照カウントと値だけの表現にする（`trees` が C の約 1.4 倍に）
- [x] **P5** 値を共有しながら書き換えるベンチ 4 本（版を残す編集・グラフの探索・版を残す木・入れ子の構造体）。コピーの数も[結果の表](bench/README.md#results)に載せる
- [x] **P6** 入れ子の代入（`c.teams[t].people[p].pay = v`）を、途中の配列を共有していなければその場で行う（`nested` が 0.55 秒から 0.01 秒になり、Go と同じ速さに）
- [x] **P7** 木を速くする: 変わらない部分木を箱ごと共有し、節を小さく詰めて並べる（`versions` が Go の約 1.1 倍、`trees` が C より速く）
- [x] **X12** 求めた件数を試せなかった PBT を「通った」と表示せず、`kei cert` と `--allow-tested` の証拠にも数えない
- [x] **X13** 仕様・公開契約・`extern`・ケイパビリティ・検証器・ランタイム・seed・CI の変更は、人がラベル `human-approved` を付けるまで CI のステータスを失敗にする
- [x] **X16** レビューの段階を `kei.review` で選べる: trust（すべて証明済みで人が読む項目がなければ自動）、normal（確認カードで承認）、strict（差分を読んで承認）
- [x] **X15** `kei review` の項目を AI が要約し、人は確認カードで承認するだけで済む（要約がすべての項目を引いているかは `kei review --summary` が確かめる）
- [x] **V20** 証明できるかどうかが運に左右されにくいよう、決まらない義務は探し方を変えて問い直す（AI が書いた 264 本のプログラムの証明時間は、合計で 7 分の 1 に）
- [x] **V17** `if` や `match` が並んでも、証明の義務が枝の数だけ増えない（3 つの腕の `match` が 7 つ続く例で、8,747 個から 17 個に）
- [x] **V22** 値の型について証明するのは、`where` が言うことだけにした（JSON のような再帰する値を渡すたびに付いていた、いつも成り立つ義務がなくなり、`compiler/cli` の証明の義務は半分に）
- [x] **V18** ソルバーには、証明したいことに出てくる定義と型だけを渡す（木やリストの型が同じパッケージにあっても、間違った契約の反例が 1 秒以内に出る）
- [x] **V19** リストや木の `==` を、証明器の等しさとして扱う（`a == b` から `b == a` や `size(a) == size(b)` が言えることに、補題が要らない）
- [x] **V23** `spec fn` の結果の型を証明して、使うすべての場所で使えるようにした（木の大きさや深さを `Nat` で返せば、「0 以上」を言うための補題が要らない）
- [x] **V21** ソルバーが決められない関数も動かして、コードの間違いか証明の不足かを示す（正しいプログラムを 1 か所ずつ壊した 101 本のうち 100 本で、契約を破る入力が出る）
- [x] **V16** CI が証明するパッケージを `std/` と `compiler/` から自動で列挙し、証明書が 1 つでも欠けたら失敗にする（外すものは理由付きで明示）
- [x] **V14** 値の一部を置き換える更新式 `b with { accounts[i].balance = v }`（契約でもコードでも使え、「ほかは変わらない」を 1 本の `ensures` で書ける）
- [x] **V13** 証明の打ち切りを Z3 の資源上限で決め、同じ版の Z3 ならどの機械でも同じ判定にする
- [x] **V15** 仕様の強さ（`--spec-check`）を週次で測り、わざと誤らせた実装が証明に失敗することを CI で確かめる
- [x] **L10** `for i in lo..hi`: 範囲の不変条件と `decreases` を書かずに済む `while` の糖衣
- [x] **S11** `std/strings` の `split`・`fields`・`cut`・`index` の契約を強め、`std/math.checked_add` と MCP の `kei_doc` を足す
- [x] **D14** どんな名前を付けても壊れない（変数 `result` やフィールド `int` があってもビルドでき、コンパイラが作る名前とぶつからない）
- [x] **D15** `kei test` は、判定できない入力（契約の計算が 64 ビットを超える、型の `where` を満たさない、終わらない）で正しい関数を失敗にせず、理由ごとの数を出して続ける
- [x] **D16** `spec fn` で `return None` や `[]` をそのまま書け、使わない値は何度でも `_` で受けられ、反例の `enum` の値は `Some(3)` のようにプログラムと同じ形で表示する
- [x] **D17** `kei run app -- a.csv` でプログラムに引数を渡せ、`kei verify` は自分のパッケージの関数だけを並べ、`min(..)` のように標準ライブラリの関数をそのまま呼ぶと、`import` を足す修正案が出る
- [x] **L11** `break` と `continue` を使える。`break` で抜けた場合も、ループの後に成り立つことを証明する
- [x] **L12** `struct Span { lo: Int, hi: Int } where self.lo <= self.hi` のように、フィールドにまたがる条件を型に書ける。標準ライブラリのマップを使うループに、不変条件 `strmap.ok(m)` を書かなくてよくなった
- [x] **V24** 平均・割合・距離のような `F64` の計算が有限であることを、値の大きさから数秒以内に証明する
- [x] **V25** JSON や構文木のように子を配列で持つ木を、`for x in xs` の中の再帰で処理できる。`decreases t` と書くだけで、終わることが証明される
- [x] **V26** `std` のジェネリックな関数は、すべて CI で 1 回は証明される。引数にも結果にも出てこない型引数は、呼べない関数になるので、宣言した所で誤りにする
- [x] **P9** コンパイラのどのパッケージも、`kei verify` のやり直しが 1 秒以内に終わる（いちばん大きい `compiler/cli` で 2.0 秒から 0.85 秒に）。読むだけの値の参照の数を増減させず、キャッシュの鍵はプログラムから直接作る
- [x] **V27** ファイル・通信・プロセスを扱う `extern` 49 個も、kei 自身のテストで模型と比べて確かめる。証明書には、確かめたテストの名前が載る
- [x] **V28** `inout` の引数を持つ関数も `kei test` が動かし、契約を破る入力を最小の形で示す。`kei verify` は、その反例を実際に動かして確かめる
- [x] **V29** 契約の `forall` の中で関数を使っても、文字列や配列を持つ構造体を並べ替えても、証明が通る
- [x] **S12** `strconv.parse_float` は文字列を最も近い `F64` に読む。C のライブラリは使わず、Kei だけで書いてある
- [x] **L13** `struct Config: Json { name: Str, port: Port }` と宣言した型は、JSON と相互に変換できる。読んだ値は型の `where` を満たし、エラーは `db.pool: expected an integer, found a string` のように場所を言う
- [x] **L14** `json.schema()` で、型から JSON Schema を作れる。コメントが説明に、`where` が範囲になるので、AI のモデルに渡す道具の定義を手で書かなくてよい
- [x] **S13** `std/cli`: 引数を表す構造体を書くと、`cli.parse` がその値を返す。`--help` の文は型とコメントから作り、返した値は型の `where` を満たす
- [x] **S14** `std/log`: 名前つきの値を持つログ（logfmt か JSON）。どんな値でも 1 つの出来事が 1 行になることを証明し、`Secret` の値は渡せない
- [x] **S15** `fs.next_line`: 大きなファイルを、1 行分のメモリーで読む。ファイルを開いたままにしないので、閉じ忘れが起きない
- [x] **S16** `arrays.sort` は 100 万個の整数を約 0.1 秒で並べる。並んでいることと、要素が増えも減りもしないことは、証明してある
- [x] **S17** `for e in strmap.entries(m)` でマップを回し、そのまま並べ替えられる。`strmap.get_or` と `math.saturating_add` で、数えるだけのループは 2 行になる
- [x] **L15** `for x in xs`・`for i, x in xs` で配列を回す。`match f(&x)? { .. }` のように、変数を変える呼び出しを値が要る所に書ける
- [x] **L16** 数えるだけのループに、不変条件も `decreases` も要らない。変数が 1 周で変わる量と、条件が止める値を、検証器が本体から読み取って使う
- [x] **L17** 配列の配列 `[[Int]]` を、そのまま書ける。`g[y][x] = v` は 1 マスだけをその場で書き換え、`[[Nat]]` のような篩型はどの段でも効く
- [x] **L18** `count(&r.paths, p)` のように、構造体や配列の中の場所を `inout` の引数に渡せる。ほかと共有していなければ、何もコピーせずにその場で書き換える
- [x] **L19** `Ok(Point { x: read(a)?, y: read(b)? })` のように、`?` を式の途中に書ける。`put(&m, k, size(m))` のように、変える変数をほかの引数で読める
- [x] **L20** `match op { '+' | '-' => 1, _ => 0 }` のように、数・文字・文字列で分けられる。同じ値を 2 回書くと、誤りとして示す
- [x] **L21** `Ok(Neg(expr(&p)?))` のように、変数を変える呼び出しも式の途中に書ける。計算の順番は左から右で、証明もそのとおりに行う
- [x] **S18** v1.0 の前に std の公開関数を見直した。`arrays.index_of` は、比べられる型ならどれでも最初の場所を `Option<Int>` で返し、`tls.write` は `Result` を返し、`fs.read_at` は頼んだより多く読まない
- [x] **V30** 入ったときの値 `old(p)` を、ループの不変条件・`assert`・lemma の引数でも使える。証明のためだけの写しが要らないので、書き換えはその場で済む
- [x] **V31** 配列と文字列の長さは 2^48 以下と決めた。`len(xs) + 1` や `2 * i + 1` は、条件を足さなくても、あふれないと証明できる
- [x] **L22** プログラムを終わらせる関数の型 `Never`。`os.exit(io, 1)` のあとに `return` は要らず、検証器も「ここから先は動かない」と扱う
- [x] **S19** `arrays.pop(&xs)` と `arrays.truncate(&xs, n)`。配列の最後から、残りをコピーせずに取り除く。スタックやヒープを普通の配列で書ける
- [x] **S20** `core.map_err` で `Result` のエラーを変えて `?` に渡せる。`math.checked_mul_f64` などは、大きさの分からない小数を計算し、結果が大きすぎれば `None` を返す
- [x] **V32** 証明できない関数では、長く探す義務を 1 つだけにした。不変条件を書き忘れたループの検証が、例では 55 秒から 6 秒になり、足りない `i < len(xs)` も候補に出る
- [x] **L23** `opaque struct`。構造体の中身を、作ったパッケージの外から見えなくする。コードだけでなく証明からも隠すので、中身を作り替えても、使う側のコードも証明もそのまま通る。std のマップや接続の型に使った
- [x] **C5** 取り消しのある `scope` を書き方で区別する（`scope s cancels { ... }`）。`Result` を返すタスクを足しても、ほかの `t.await` の型は変わらない
- [x] **V33** 途中で `return` する関数も、`arrays.map(xs, f)` や `core.map_err(r, f)` に渡して証明できる。コードで呼んだ結果と、契約の中の同じ呼び出しを、同じ値として扱う
- [x] **D19** 間違えやすい書き方のエラーに、直し方を書く（`to_f64(n)` は `f64_from(n)`、`Dir` は `fs.Dir`、`cli.parse<Args>(..)` は `let` に型を書く）
- [x] **D20** 公開した版でつまずいたエラーに、直し方を書く（`match` の腕の間の `,`、`with { a: v }`、`io.fs` など）。使っている `capability` に「使われていない」と警告しない
- [x] **S21** v1.0 の前に、std の紛らわしい名前と重複をなくした。`core.ok_or` は `Option` を `Result` に変え、`os.env` は `Option<Str>` を返し、ファイルは `std/fs` だけで扱う。古い名前は、エラーが新しい書き方を示す
- [x] **D21** 全部の整数にわたる `forall` があっても、`kei test` がすぐに終わり、試せない理由を示す
- [x] **D22** `let Some(x) = ..`・`if let`・配列の `+` など、ほかの言語の書き方のエラーに直し方を書く。`std/math` に `checked_sub`・`checked_mul` を足す
- [x] **D23** `Some(None)` のように、フィールドの型のヴァリアントと同じ名前を付けたパターンをエラーにする（どんな値にも当てはまっていた）
- [x] **V34** `match` で `_` のあとに書いた腕から、偽の契約が証明されることがあったのを直す
- [x] **L24** パターンの中にパターンを書ける（`Some(Ok(x))`、`Some(None)`）。足りない腕はパターンの形で示す
- [x] **L25** 値を返す `match` の分岐に `return` と `?` を書ける（`let v = match r { Ok(v) => v, Err(_) => return 0 }`）
- [x] **S22** 桁数に上限のない整数 `std/bigint`（四則・べき乗・比較・文字列との変換。結果が数学の整数の計算と等しいことを証明済み）
- [x] **S23** 10 進数の計算 `std/decimal`（桁があふれず、丸め方をその場で書く。[ADR 0190](docs/adr/0190-decimal-numbers.md)）
- [x] **V36** `opaque struct` の中身を使う関数の本体を変えたとき、覚えていた前の証明を使って「証明済み」と表示することがあったのを直す
- [x] **P11** 証明だけが読む `let` を、プログラムに残さない（`let before = xs` と書いても、配列のコピーが起きない。[ADR 0192](docs/adr/0192-locals-that-only-proofs-read.md)）
- [x] **L30** 使っているパッケージが値として渡す関数の代わりに、自分のプログラムの同じ名前の関数が呼ばれることがあったのを直す
- [x] **S24** 18 桁までの `BigInt` と `Decimal` を、配列を使わずに計算する
- [x] **L27** 値に名前を付ける `const`（`const MAX_BODY: Int = 8 * 1024`）。コードと契約の両方で使える（[ADR 0191](docs/adr/0191-constants.md)）
- [x] **D24** 業務の決まりをドメイン駆動設計の形で書いた例 [`examples/shop`](examples/shop) と、[その説明](docs/09-domain-models.md)
- [x] **L26** 中身を隠した型（`opaque struct`）を、`==` で比べ、`to_str` で表示し、JSON にできるようにする。使う関数も指定できる（`Show(text)`）
- [x] **L28** ヴァリアントを、関数の値として渡せるようにする（`core.map_err(r, Refused)`）
- [x] **L29** ケイパビリティや `inout` を取る関数を、引数で渡せるようにする（`load: fn(Fs, S, Id) -> ..`）
- [x] **V37** 補題に関数を渡せるようにし、配列の合計とその補題を `std/arrays` に置く（`sum_of`・`sum_push`・`sum_set`）
- [x] **C6** タスクのあいだで値を共有する（`Shared<T>`・`apply`）。ロックの解き忘れも、取り合いによるデッドロックも書けない
- [x] **S25** ファイルや通信の形式を扱うための、チェックサム（`std/hash` の `crc32`・`adler32`）と、数を決まったバイト数で読み書きする関数（`std/encoding` の `be_bytes`・`le_int` など）
- [x] **S26** ファイルを少しずつ読む・切り詰める・ディスクに届くまで待つ関数（`std/fs` の `reader`・`truncate`・`sync`）
- [x] **S27** HTTP の本文を少しずつ受け取り、失敗の理由を型で見分ける（`std/http` の `open`・`read`）
- [x] **S28** 配列の途中に入れる関数と、途中から取る関数（`std/arrays` の `insert`・`remove`）
- [x] **S29** 外から来た名前でも、決めたディレクトリの外に出ない関数（`std/fs` の `read_beneath` など）と、開いたまま読むファイル
- [x] **S30** HTTP サーバーで、本文を少しずつ受け取り、少しずつ送る（`std/http` の `receive_part`・`send_part`）
- [x] **X22** 攻撃する側の入力を送る隠しテスト（AI ベンチの `08-share` と、`@hostile` の印）
- [x] **D25** ループの不変条件をテストで判定できなくても、契約を試した結果を数える。`kei test --json` は、件数が足りない理由と直し方も示す
- [x] **L32** `&&`・`||` の右側の `?` と `f(&x)`、パターンでのパッケージ名の省略、`type Table = [U32]`
- [x] **V38** ループが触らない構造体のフィールドは、不変条件に書かなくてもループの前と同じだと分かる
- [x] **V39** `F64` の計算の結果の範囲を、型や契約に書いた数から求める
- [x] **L33** 文としての `match` の分岐では波かっこを省け（`None => return,`）、`is` の結果はかっこなしで比べられる
- [x] **V40** 再帰する `spec fn` を使う証明では、問いに出てくる呼び出しについてだけ定義を開いて問い、補題を足さなくても通りやすくする
- [x] **D26** パッケージ・構造体・列挙型にない名前を書いたときのエラーに、ある名前を並べる。`spec fn` をコードから呼んだときは、それを計算する関数を示す
- [x] **L34** 1 つの変数の 2 か所を、違うフィールドに分かれる所なら、同じ呼び出しに渡せる（`pay(&s.bank, &s.clients[i], 5)`）
- [x] **L35** `println(io, x)` が、`Show` を持つ構造体・列挙型・配列・`Option` をそのまま表示する。配列も、要素が `Show` を持てば `to_str` で文字列にできる
- [x] **L36** 値を返す `match` と `if` の分岐に、`return` と同じように `break` と `continue` も書ける: `let line = match os.read_line(io) { os.Line(l) => l, os.EndOfInput => break }`
- [x] **L31** 式の途中の `if`・`match` の分岐でも `?` を使える（`return Ok(match a { Some(s) => Some(num(s)?), None => None })`）
- [x] **P12** 初回のビルドを速くする: もう確かめたことをソルバーに聞き直さず、暗号のライブラリは使う関数だけをコンパイルする（AI ベンチのレイトレーサーで 50 秒から 6.8 秒）
- [x] **P13** チャネルの受け渡しを速くする: 起こされたタスクは起こしたスレッドで続き、手の空いたスレッドは仕事を引き取る（値を 1 つずつ 30 万個渡す時間が、4 コアで 11.4 秒から 0.18 秒。[ADR 0224](docs/adr/0224-light-tasks-move-between-threads.md)）
- [x] **L39** コードの中でも、配列を `==` で比べられる
- [x] **S32** 配列の最大・最小・逆順・二分探索と、マップの値の配列
- [x] **V43** 証明できなかった条件の、どの部分が成り立たないかをメッセージに書く
- [x] **D27** 使わない結果（`push(xs, 3)` だけの文や、見ていない `Result`）と、読まれない変数に警告を出す
- [x] **D28** ほかの言語の書き方（`Color.Red`、`range(3)`、`0..=n`、タプル、メソッドなど）をしたときのエラーが、Kei の書き方を答える
- [x] **D29** `kei build` と `kei run` でも警告を出す。`kei doc` は、契約が使う定義を、同じ名前のフィールドが `opaque struct` にあっても見せる
- [x] **L40** 整数を `0xFF`・`0o644`・`0b1010` と書ける
- [x] **D30** `kei fix` が、`out.push(x)`・`strings.trim(s)`・`Entry { key, value }` のように習慣で書いた所を、意味の合う Kei に直す
- [x] **L41** `match` の腕を 1 行ずつ書いたとき、終わりの `,` を省ける
- [x] **V44** `t[i][j] = e` のように要素の中だけを変えるとき、行の長さなど要素の残りが変わらないと分かる
- [x] **L42** `while i < n || j < m` のような条件のループでも、`decreases` を省ける
- [x] **V45** `0..3` のように回数の決まった内側のループで数えるとき、上限の不変条件を省ける
- [x] **R7** 証明の外にある部分を確かめる: `kei test --erased` は、実行時の検査を消したコードも同じ入力で動かして結果を比べる。CI は、gcc・clang・zig で作った 3 つの `kei` が同じ seed を書き出すことを確かめる
- [x] **D13** 試用で残った 3 点: `kei fix` が `main` の結果型と `con.println(x)` も直す、後ろの `ensures` の反例を実行して前の `ensures` で止まったら、そう示す、`install.sh` が最新版を調べられないときに `KEI_VERSION` の指定を案内する
- [x] **D18** `import` を忘れると、足りないパッケージの名前を言い、`kei fix` が足す。`xs.len()` のような呼び出しも `len(xs)` に直す
- [x] **D12** 組み込みと同じ名前の関数（`push` など）には、その旨を伝えるエラーを 1 つだけ出す
- [x] **D11** 使われていない非公開の型と関数に警告（`K0242`）を出す
- [x] **D10** 台帳の例で関数をつなげて使えるようにし、`inout` を 2 つ取る例と、篩型と `if` の使い分けを仕様に足す
- [x] **D9** 別の行で落ちた実行を反例の再現とせず、`ensures` の失敗は偽の項と `return` の行を示し、ループ内と再帰関数の失敗にはそれぞれに合う手当てを案内する
- [x] **D8** 長い反例の文字列と配列に先頭と末尾を示し、Zig が C ライブラリをビルドする初回の待ち時間を計測して表示し、`install.sh` で事前に済ませる
- [x] **X11** PBT が乱数の前に小さい入力を総当たりし、`requires` で捨てた入力をケースと分けて表示する
- [ ] **S5・S6**（進行中）`std/crypto`（HACL\* 同梱）、`std/x509`、TLS 1.3 のクライアントとサーバー、HTTPS、耐量子ハイブリッド鍵交換 X25519MLKEM768、ML-KEM-768・1024（libcrux 同梱）、ML-DSA（mldsa-native 同梱）、秘密値の型 `Secret<T>` は実装済み。AES-GCM と SLH-DSA は検証済みの可搬な C 実装が出るまで保留
- [x] **C3** タスク内の I/O と 1 接続 1 タスク（軽量タスク、`examples/webserver`）
- [x] **C4** 決定的シミュレーション（`kei test --simulate`、仮想時計、プロセス内ネットワーク）
- [x] **M4** `protocol`（状態機械）のモデル検査と `actor implements` による実装との一致検査（ロードマップ V7・V8・V11）
- [x] **M5** MCP サーバー（`kei mcp`）、Lean 4 への証明義務エクスポート、「仕様 → AI 実装 → 検証」ループを測る AI ベンチ（`bench/ai`、ロードマップ X4）

## 開発

Kei は主に AI（Claude）が開発しています。コード・証明・テスト・ドキュメントの大半は AI が書き、人が確認するのは、設計判断と、証明の前提に触れる変更に絞っています。凍結した仕様、公開契約、`extern`、ケイパビリティ、検証器、ランタイム、seed（CI が base の seed から作り直せたものを除く）、CI のいずれかを変える PR は、人がラベル `human-approved` を付けるまで CI が通りません（[ADR 0090](docs/adr/0090-changes-that-need-approval.md)）。人は、AI が `kei review` の項目をまとめた要約を確認カードで読んで承認します（[ADR 0093](docs/adr/0093-review-summary-card.md)）。どこまで人が見るかは `kei.review` で 3 段階から選べます。すべて証明済みで人が読む項目がない変更は人の確認なしで通し（trust）、そのことをラベル `human-review-skipped` とマージコミットに記録します。普通の変更はカードで承認し（normal）、大事な変更は差分を読んで承認します（strict）（[ADR 0094](docs/adr/0094-review-levels.md)）。

マージ済み PR のうち `trust` で通せる割合と、条件から外れた理由を週次で集計しています。段階の記録がない PR は、承認要否と「Read these」の有無から推定しています。PR ごとの内訳は [docs/trust-rate.md](docs/trust-rate.md) にあります。証明以外の根拠で確かめられる変更は、人が読む項目に入れません。これに当たるのは、`kei __regen` が std・文書・ランタイムから作り直したパッケージの変更、CI が承認済みの base の seed から 1 バイトも違わずに作り直せた seed、承認済みの std の `extern` を新しく使うことです（[ADR 0097](docs/adr/0097-settled-without-a-reader.md)）。

<!-- trust-rate:begin -->
| Merged PRs with a CI review | Trust eligible |
|---|---:|
| Recorded (review-level) | 2/107 (1.9%) |
| Estimated (no review-level) | 26/138 (18.8%) |

| Blocker (PRs, may overlap) | Recorded level | Estimated level |
|---|---:|---:|
| `contract_added` | 80 | 91 |
| `helper_open` | 84 | 43 |
| `uncovered_file` | 100 | 0 |
| `behavior_open` | 50 | 47 |
| `read_item` | 24 | 37 |
| `trusted_base` | 57 | 4 |
| `io_changed` | 34 | 25 |
| `unproved_obligation` | 53 | 1 |
| `contract_changed` | 34 | 17 |
| `extern` | 12 | 31 |
| `ci` | 27 | 2 |
| `capability_added` | 1 | 0 |
<!-- trust-rate:end -->

```bash
kei build compiler/testrun -o target/testrun && target/testrun   # tests/cases/*.json の全ケース（例題の証明・PBT・ビルド・エラーコード・セルフホスト）
kei --smt examples/verified.kei                    # 生成された SMT スクリプトを見る
KEI_TRACE=1 kei build examples/hello.kei           # ビルドの段階ごとの時間を見る
KEI_NO_CACHE=1 kei verify compiler/...            # 検証キャッシュを使わずにすべて証明し直す
kei verify std/strmap --stability 5 --timeout 3000 # シードと事実の並び順を変えて 5 回証明し、結果が揺れる関数を報告する（パッケージはいくつでも渡せる。--shard 1/2 と 2/2 で、関数を 2 つの実行に分けられる）
kei verify examples/bugs.kei --save-regressions    # 反例を実行して確かめ、再現した入力を回帰テストとして保存する
kei verify examples/search.kei --spec-check        # 矛盾した requires・自明な ensures・変異しても証明が通る箇所を報告する
kei build tests/fuzz -o target/fuzz && target/fuzz run --kei kei 1 1000 target/fuzz-run  # ランダムなプログラム 1,000 本でコンパイラと検証器を確かめる（ファズ）
```

```
std/                            同梱の標準ライブラリ（Kei 製。std/core・std/math・std/arrays・std/strings・std/strconv・std/bigint・std/decimal・std/hash・std/fmt・std/strmap・std/intmap・std/hashmap・std/json・std/cli・std/log・std/encoding・std/http・std/tls・std/x509 は証明済み、std/os・std/net・std/crypto は信頼基盤の extern を含む）
compiler/                       Kei で書いた Kei のコンパイラ（すべて証明済み）
compiler/seed/keifront.c        keifront が自分自身から生成した C（tools/bootstrap.sh がこれから kei をビルドする）
runtime/                        生成するプログラムの C ランタイム
tests/cases/                    宣言的なテストケース（compiler/testrun が実行する）
tests/fuzz/                     コンパイラのファズ（ランダムな証明済みプログラムで出力と証明を確かめる）
tools/                          ブートストラップ・配布物の作成（再現可能なアーカイブと SBOM）
```

## 貢献

貢献の手順は [CONTRIBUTING.md](CONTRIBUTING.md) を参照してください。Issue や議論は日本語・英語のどちらでも歓迎します。

## ライセンス

[MIT](LICENSE-MIT) または [Apache License 2.0](LICENSE-APACHE) のいずれかを選んで利用できます（デュアルライセンス）。
