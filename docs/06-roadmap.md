# 06. ロードマップ：使いやすく堅牢な「AI 時代の言語」へ

対象: v0.1.0 以降 〜 v1.0

この文書は**作業キュー**です。各マイルストーンには ID・依存・完了条件（機械的に確かめられる基準）があり、作業者（人間・AI のどちらでも）は「自分の系統で、依存がすべて完了している、いちばん番号の小さい未着手マイルストーン」を取って進めます。区切りでは報告だけして、止まらずに次へ進みます（運用ルールは §6）。

README の M0〜M5 は v0.1 までの大きな段階です。この文書はそれを系統別に細分化し、v1.0 までを並べ直したものです（対応表は §7）。

---

## 1. 目標（v1.0 の姿）

一言でいうと「**Go の書きやすさと配布性で、Dafny 級の自動証明が既定で効き、AI エージェントが仕様だけ渡されれば実装と証明を自走できる言語**」です。v1.0 を名乗る条件は次の 6 つです。

1. **書ける**: ジェネリクス、`Option`/`Result`、マップ、再帰型、クロージャがあり、Go の `net/http`・`encoding/json`・`time`・`strings`・`crypto`（耐量子暗号を含む）相当の std で、Web サービスと CLI ツールを外部依存なしで書ける。
2. **堅牢**: 実行時エラー不在（境界・オーバーフロー・ゼロ除算・網羅性）が既定で証明される。std の `pub` 関数はすべて `proved` か、信頼基盤として列挙された `extern`（PBT/ファズ必須）。
3. **並行**: 構造化並行とチャネルがあり、データ競合が言語上起こらない。プロトコル（状態機械）をモデル検査でき、実装との一致を検査できる。
4. **速い**: 代表ベンチで Go 同等以上（目安: C の 1.5 倍以内）。コンパイラ自身の再検証は増分で 1 秒以内。
5. **使いやすい**: `kei fmt`・`kei lsp`・`kei doc`、Elm/rustc 級の診断、単一バイナリのインストール（Z3 同梱）。
6. **AI ネイティブ**: `kei mcp` でエージェントが check/verify/test/fix を直接呼べ、反例は具体テストとして返る。仕様を凍結したまま実装だけを AI に任せるワークフローがあり、その成功率をベンチで計測し続けている。

6 つの条件のなかで、v1.0 の要は「AI が書いたコードのうち、人が読まなくてよい部分を安心して任せられること」です。そのために、新しい言語機能より先に、ツールの判定が互いに食い違わないこと、CI が何を保証したかを機械で決めること、人が承認すべき変更を CI が止めることの 3 点を固めます（[ADR 0082](adr/0082-v1-order-by-what-humans-need-not-read.md)）。

### v1.0 のあとの目標

最終目標は、**フロンティアの LLM が Go より Kei で書いたほうが完成度の高いプログラムを作れ、AI にとって書きやすいと言える言語**です。当面は、次の 4 つを目指します。

1. **Go よりも書きやすい**: 出力トークンの比と、答えの行数の比で測ります。今は 3.1 倍と 1.5 倍です。
2. **不具合が起きにくい**: 隠しテストの合格率の差で測ります。前の課題では差がなく、間違いが残りやすい課題（X21）はまだ測っていません。
3. **ビルドも実行も速い**: 実行は、比べた 14 本とも Go と同じか速いです。ビルドは、直したあとなら Go とほぼ同じですが、初回の証明に最大 50 秒かかります（P12）。
4. **セキュア**: 攻撃する側が作った入力を送る隠しテストで測ります（X22）。

次に作る物は、Go に負けている数から選びます。測り方と、数がぶつかったときの決まりは [ADR 0198](adr/0198-measured-against-go.md) と [ADR 0204](adr/0204-goal-in-four-parts.md) にあります。

### 設計の軸

AI が扱いやすく、事故が起こりにくいことを、すべての判断の軸にします。迷ったときの判断の優先順位は [ADR 0005](adr/0005-ai-friendly-accident-resistant.md) にあります。

## 2. リサーチの要点と設計への反映

既存調査は [01-research.md](01-research.md)。その後の動向で、ロードマップに効くものは次のとおりです。

| 動向 | 内容 | Kei への反映 |
|---|---|---|
| 仕様の品質がボトルネック | エージェント型の検証パイプラインでは、誤判定の大半が「前提（requires）の欠落・過剰」から来る。証明が通っても仕様が要件を落としていれば無意味。AWS は初稿要件の約 6 割に問題を見つけている | **V3 仕様品質チェック**（requires の充足可能性、ensures の自明性、変異テスト）を早期に入れる。`kei cert` に仕様の強さを出す |
| 反例は「具体テスト」で返すと効く | 長い手続き間トレースより、トレースから作った具体テストのほうがエージェントは直せる。失敗した証明を即バグ扱いせず、反証（反例の実行確認）と分ける | **X2** 反例を実行可能な回帰テストに変換し、PBT で実際に落ちることを確認してから「バグ」と報告する |
| 仕様の凍結 | 証明を通すためにエージェントがプログラムや仕様を書き換える事故を、成果物の凍結と再検査で防ぐ | **X5** 仕様ハッシュの凍結（`kei spec-lock`）。実装だけを変えさせ、契約の変更は差分として人間レビューに回す |
| エージェントは実装を直さず証明を膨らませがち | リポジトリ規模の検証ベンチ（Lean, 43 課題）で最上位モデルでも 27/43。補助関数の連鎖が 4 段以上になると成功率が大きく落ち、詰まると実装を単純化せず証明テキストを増やす | 診断で「実装の単純化」を提案する（**D2/X6**）。契約を関数ごとに閉じ、補助 spec の連鎖を浅く保つ std 設計 |
| SMT 型が依然 AI に最も通りやすい | Dafny 系で検証 70%・適合率 93%。Lean も `grind` 等の自動化と「なぜ閉じないか」の説明に投資中 | SMT 主軸は維持。Lean は **V6** で逃げ道として。診断は「なぜ証明できないか」を短く具体的に |
| Zig 0.16 `std.Io` | I/O をインターフェース化。`async`（並行してもよい）と `concurrent`（並行必須）を区別し、Future の `cancel` は冪等で defer 前提。Group で寿命を共有。実装は Threaded が完成、Evented/io_uring は実験段階 | **C1** はスレッドプール版から始め、`spawn`（並行してよい）と必須並行を型で区別。キャンセルは冪等・スコープ脱出時に自動 |
| Go 1.26/1.27 | ジェネリックメソッド、`encoding/json/v2`（不正 UTF-8・重複キーを既定で拒否）、`uuid`、goroutine リークプロファイル、`testing/synctest` | std の目標水準。JSON は「既定で厳格」を採用（**S3**）。並行のリーク検出は構造化並行で構文的に不要にする |
| Mojo 1.0 / Gleam | 実用言語の 1.0 は LSP・フォーマッタ・パッケージ公開体験を伴って出ている | DX 系統（D）を言語機能と並行して進める |
| 仕様検証と実装検証の二層（j5ik2o, Zenn） | AI は確率的な生成器なので、仕様を機械検証する層（Quint のシミュレータ・Apalache・TLC・Lean）と実装を検証する層（Aeneas による Lean 証明、Quint トレースを実装に流す MBT、PBT、変異テスト）を重ねて、正しい実装へ決定論的に収束させる。「違反なし」が空虚でないことを変異仕様・action の到達可能性で確かめ、`sorry`・証明回避・タイムアウト緩和を CI でゼロに保つ。重さに応じて保存時・PR・夜間に分ける | Kei は仕様と実装が同じソースにあるので、二層を 1 つのツールチェインで回せる。**V7** に到達可能性と変異仕様を、**V10** に逃げ道ゼロの CI ゲートを、**X7** に受け入れ例（Given-When-Then 相当）の `example` 宣言を入れる。ケイパビリティにより「純粋なコア／I/O の殻」の分離は言語が強制する |
| 検証済み暗号 | F\*/Low\* 由来の HACL\* が検証済み C として Firefox/Linux で稼働。耐量子暗号も libcrux の ML-KEM が形式検証済みで C へ抽出されている。Go 1.27 は `crypto/mldsa`（FIPS 204）を std に入れ、TLS でも ML-DSA に対応 | **S5** 暗号は自作せず HACL\* 系の検証済み C を `extern` で取り込み、信頼基盤に明記。**S6** で耐量子暗号（ML-KEM・ML-DSA・SLH-DSA）とハイブリッド鍵交換を std に入れる |

出典は §9。

## 3. 系統（並行して進められるライン）

| 系統 | 範囲 | 主に触るファイル | 担当の目安 |
|---|---|---|---|
| **L** 言語コア | 型・構文・意味論 | `src/{parser,typeck,codegen}.rs`, `compiler/{parse,check,gen}` | コンパイラのスレッド |
| **V** 検証 | 証明・仕様品質・エフェクト・プロトコル | `src/verify.rs`, `src/typeck.rs` | コンパイラのスレッド |
| **C** 並行 | 構造化並行・チャネル・ランタイム | `src/codegen.rs` の RUNTIME, `std/` | ネットワークのスレッド |
| **S** 標準ライブラリ | std の拡充（Kei で書いて証明） | `std/`, `tests/` | ネットワークのスレッド |
| **D** DX | fmt・LSP・診断・doc・インストール | `src/main.rs`, `src/diag.rs`, 新規 `src/lsp.rs` 等 | 独立に進められる |
| **X** AI 統合 | MCP・反例テスト化・仕様凍結・ベンチ | `src/main.rs`, 新規 `src/mcp.rs`, `bench/ai/` | 独立に進められる |
| **P** 性能 | 実行速度・コンパイル/検証速度 | `src/codegen.rs`, `src/verify.rs`, `bench/` | Gemini Neon（AntiGravity 経由） |
| **R** 基盤・品質 | ブートストラップ方針・ファズ・リリース | `tests/`, `.github/`, `compiler/` | コンパイラのスレッド |

同じファイルを触る系統（L と V、C と S）は、同時に走らせる場合はマイルストーンごとにブランチを分け、マージ順を §6 のとおりにします。

## 4. 状態一覧（作業キュー）

状態: ✅ 完了 ／ 🚧 進行中 ／ ⬜ 未着手 ／ ⛔ 詰まり（理由を §5 の該当項に追記） ／ ❓ 要判断

未着手の項目は、取り組む順に表の末尾に並べている（順番の理由は [ADR 0082](adr/0082-v1-order-by-what-humans-need-not-read.md)）。

| ID | 名前 | 系統 | 依存 | リリース | 状態 |
|---|---|---|---|---|---|
| R1 | Kei 製コンパイラを正にし、Rust 版フロントエンドを凍結 | R | — | v0.2 | ✅ |
| X1 | `kei mcp` とエージェント向け手引き | X | — | v0.2 | ✅ |
| D1 | `kei fmt` | D | — | v0.2 | ✅ |
| P1 | ベンチスイートと性能回帰の CI | P | — | v0.2 | ✅ |
| V2 | 増分検証キャッシュ | V | — | v0.2 | ✅ |
| L1 | ジェネリクス（関数・構造体・列挙型） | L | R1 | v0.2 | ✅ |
| L2 | `Option`/`Result` と `?` | L | L1 | v0.2 | ✅ |
| S1 | std/strings・std/bytes・std/fmt・std/strconv | S | L2 | v0.2 | ✅ |
| N1 | std/net・std/http（PR #2） | S | — | v0.2 | ✅ |
| V1 | 証明の安定性測定 | V | — | v0.3 | ✅ |
| V3 | 仕様品質チェック | V | — | v0.3 | ✅ |
| X2 | 反例 → 回帰テスト | X | — | v0.3 | ✅ |
| D2 | 診断の改善と `kei fix` | D | — | v0.3 | ✅ |
| L3 | 再帰型と再帰 spec fn | L | L1 | v0.3 | ✅ |
| L4 | std/collections（Map・Set） | L | L1, L3 | v0.3 | ✅ |
| L5 | 固定幅整数・`Byte` | L | — | v0.3 | ✅ |
| L5b | `U64` | L | L5 | v0.4 | ✅ |
| L5c | `F64` | L | L5b | v0.4 | ✅ |
| L6 | クロージャ（値捕捉） | L | L1 | v0.3 | ✅ |
| S2 | std/time・std/rand・std/path・std/fs 拡張 | S | L2, V4 | v0.3 | ✅ |
| S3 | std/encoding（json・base64・hex・utf8） | S | L4, L5 | v0.3 | ✅ |
| D3 | `kei lsp` と VS Code 拡張 | D | V2, D2 | v0.3 | ✅ |
| P2 | RC 最適化（借用推論・一意性） | P | P1 | v0.3 | ✅ |
| V4 | エフェクト行と細分化ケイパビリティ | V | L1 | v0.4 | ✅ |
| C1 | 構造化並行 v1（scope/spawn/await/cancel） | C | V4, L6 | v0.4 | ✅ |
| C2 | チャネルと select | C | C1 | v0.4 | ✅ |
| C3 | ネットワーク I/O と並行の統合 | C | C2, N1 | v0.4 | ✅ |
| S4 | std/http の完成（ルータ・クライアント・タイムアウト） | S | C3, S3 | v0.4 | ✅ |
| S5 | std/crypto と TLS | S | L5 | v0.4 | 🚧 |
| S6 | 耐量子暗号（ML-KEM・ML-DSA・SLH-DSA）とハイブリッド TLS | S | S5 | v0.5 | 🚧 |
| S7 | std/encoding 先行分（hex・base64・utf8・percent） | S | — | v0.2 | ✅ |
| S8 | std/http の実用化（URL・クエリ・安全なパス・静的ファイル） | S | S7, N1 | v0.2 | ✅ |
| S9 | HTTP クライアント（平文 HTTP/1.1） | S | N1 | v0.2 | ✅ |
| V5 | モジュラ検証（opaque/reveal・lemma・トリガ） | V | V1 | v0.4 | ✅ |
| X3 | `kei spec`（LLM 用言語仕様）と skills | X | L2 | v0.4 | ✅ |
| C4 | 決定的シミュレーションテスト | C | C2 | v0.5 | ✅ |
| V7 | `protocol` と有界モデル検査 | V | L4, C2 | v0.5 | ✅ |
| V8 | `actor implements` と状態付き PBT | V | V7 | v0.5 | ✅ |
| X4 | Kei 版 vericoding ベンチ | X | X1, X2 | v0.5 | ✅ |
| X5 | 仕様凍結ワークフロー | X | X4, V3 | v0.5 | ✅ |
| X6 | 不変条件・補題の候補提示 | X | X2, V5 | v0.5 | ✅ |
| X7 | `example` 宣言（受け入れ例） | X | L2 | v0.3 | ✅ |
| X8 | `kei review`（人が読むべき変更の提示） | X | V10 | v0.3 | ✅ |
| V6 | Lean 4 エクスポート | V | V5 | v0.5 | ✅ |
| V9 | extern の契約テスト必須化 | V | X2 | v0.5 | ✅ |
| V10 | 逃げ道ゼロの CI ゲートと保証レベルの差分検出 | V | — | v0.2 | ✅ |
| R2 | 検証器の Kei 移植（Rust 不要の単一バイナリ） | R | R1, L3, L4 | v0.6 | ✅ |
| R3 | コンパイラのファズと差分テスト | R | — | v0.6 | ✅ |
| P3 | 生成 C の最適化（アンボクシング・インライン・境界検査除去の拡大） | P | P2 | v0.6 | ✅ |
| P4 | 再帰的な型の箱を小さな専用の表現にする | P | P3 | v1.0 | ✅ |
| D4 | `kei doc` とチュートリアル | D | D3 | v0.6 | ✅ |
| D5 | インストール体験（Z3 同梱・Homebrew・install.sh） | D | — | v0.6 | ✅ |
| L7 | 制約付きジェネリクス（Eq/Ord） | L | L1, L4 | v0.6 | ✅ |
| L7b | `Hash`・`Show` と任意のキー型の `Map<K, V>` | L | L7 | v0.6 | ✅ |
| L8 | 言語仕様の凍結と互換性ポリシー | L | 上記すべての L | v1.0 | ✅ |
| R4 | リリース工学（署名・SBOM・再現ビルド） | R | D5 | v1.0 | ✅ |
| R6 | Rust コードの全撤去（CLI・コード生成・MCP の移植、stage0 の撤去） | R | R2 | v1.0 | ✅ |
| X9 | `kei review` の材料を増やす（受け入れ例と PBT で新旧の本体を比べ、最初の違いを示す） | X | X8 | v0.6 | ✅ |
| V11 | プロトコルの不変条件を帰納的に証明し、できなければ「深さ N までの保証」と示す | V | V7, V8 | v0.6 | ✅ |
| V12 | `ensures` の充足可能性の検査（`decreases *` の関数と `extern` の空虚な契約） | V | V3 | v0.6 | ✅ |
| S10 | std/http・std/tls の `Io` を細分化したケイパビリティに狭める | S | V4 | v0.6 | ✅ |
| L9 | 書き方を 1 つに戻す（`net.now_ms`・`net.unix_time` と std/time、L7 後の `u64_lt`・`u64_le`） | L | L7 | v0.6 | ✅ |
| D6 | ドキュメントと実装のずれを機械で止める（概念文書の更新、文書中のコード例の検査） | D | — | v0.6 | ✅ |
| D7 | 多義の診断コードに安定した `reason` を付ける（K0229・K0208・K0202 など） | D | D2 | v0.6 | ✅ |
| X10 | 配列・構造体・文字列を引数に取る関数の反例も実行して確かめる | X | X2 | v1.0 | ✅ |
| X12 | 試行数の足りない PBT を「通った」と伝えない（表示・証明書・`--allow-tested`・終了コードの判定をそろえる） | X | X2 | v1.0 | ✅ |
| X11 | PBT の生成効率（棄却の表示、小さい配列の網羅、前提に合う入力の生成） | X | X10 | v1.0 | ✅ |
| D8 | 初回の `kei verify` の待ち時間（計測と進捗の表示）と、長い反例の表示 | D | — | v1.0 | ✅ |
| D9 | 反例と診断の質（失敗を該当する行にだけ付ける、ループと再帰で正しい道を案内する、破った `return` と偽の項を示す） | D | X10, D8 | v1.0 | ✅ |
| D10 | 例と文書の穴を埋める（つなげて使える台帳の例、`inout` 2 つの例、篩型と分岐の使い分け、外から来た整数の総和） | D | — | v1.0 | ✅ |
| D11 | 使われていない非公開の型と関数に警告を出す | D | — | v1.0 | ✅ |
| D12 | 組み込みと同じ名前の関数を 1 つのエラーで伝える | D | D2 | v1.0 | ✅ |
| S11 | std/strings の契約に長さを書く、`checked_add`、std の調べ方（`kei doc std`・MCP） | S | S1 | v1.0 | ✅ |
| L10 | `for i in lo..hi`（`while` の糖衣） | L | L8 | v1.0 | ✅ |
| V13 | 証明の判定を機械の速さに依存させない（Z3 の資源上限で打ち切る） | V | V1 | v1.0 | ✅ |
| V15 | 仕様の強さ（`--spec-check`）を CI で追う | V | V3 | v1.0 | ✅ |
| X13 | 人の承認が要る変更を CI で止める（仕様・公開契約・`extern`・権限・検証器・ランタイム・seed・CI） | X | X5, X8 | v1.0 | ✅ |
| V16 | CI の保証範囲を機械で決める（対象パッケージの自動列挙、証明書の欠けで失敗） | V | V10 | v1.0 | ✅ |
| V14 | 「ほかは変わらない」を 1 行で書ける仕様の更新式 | V | L8 | v1.0 | ✅ |
| V20 | 証明の成否を、運に左右されにくくする | V | V13 | v1.0 | ✅ |
| V17 | 分岐のあとの義務を、枝の数だけ増やさない | V | V13 | v1.0 | ✅ |
| V22 | 値の型について証明するのを、`where` が言うことだけにする | V | V13 | v1.0 | ✅ |
| V18 | 証明の問いに、その関数が使う定義と型だけを付ける | V | V13 | v1.0 | ✅ |
| V19 | リストや木の `==` を、証明器の等しさとして扱う | V | L4 | v1.0 | ✅ |
| V21 | ソルバーが決められない関数も動かして、コードの間違いか証明の不足かを示す | V | X2・V20 | v1.0 | ✅ |
| V23 | `spec fn` の結果の型を証明し、使うすべての場所で使えるようにする | V | V19 | v1.0 | ✅ |
| X15 | 人が読むべき箇所を PR 上で要約して示す | X | X8・X13 | v1.0 | ✅ |
| D13 | 試用で残った 3 点（複合エラーでも `main` の fix を当てる、後ろの `ensures` の反例は自分の行を指す、`install.sh` の API 制限に回避策を示す） | D | D2 | v1.0 | ✅ |
| D14 | どんな名前を付けても壊れないようにする（C の予約語・マクロ・コンパイラが作る名前とぶつからない） | D | — | v1.0 | ✅ |
| D15 | `kei test` が、判定できない入力で正しい関数を失敗にしないようにする | D | D14 | v1.0 | ✅ |
| D16 | AI の答えで見つかった小さなつまずき 3 点を直す（`spec fn` の本体に結果の型が伝わらない、2 回目の `_`、反例の `enum` の書き方） | D | X4 | v1.0 | ✅ |
| D17 | ふつうのプログラムを書いてつまずいた道具の使い勝手を直す（`kei run` の引数、`kei verify` の表示、標準ライブラリの関数の呼び方） | D | D16 | v1.0 | ✅ |
| L11 | `break` と `continue` | L | D17 | v1.0 | ✅ |
| L12 | 構造体の `where`（フィールドにまたがる条件を型に書く） | L | L11 | v1.0 | ✅ |
| V24 | F64 の計算が有限であることを、値の大きさから証明する | V | L12 | v1.0 | ✅ |
| S12 | `std/strconv` の `parse_float`（文字列を最も近い `F64` に読む） | S | V24 | v1.0 | ✅ |
| L13 | 自分の型と JSON の相互変換（`struct Config: Json { .. }`） | L | L12, S12 | v1.0 | ✅ |
| L14 | 型から JSON Schema を作る（`json.schema`） | S | L13 | v1.0 | ✅ |
| S13 | コマンドの引数を構造体に読む（`std/cli`） | M | L14 | v1.0 | ✅ |
| S14 | ログ（`std/log`） | S | L13 | v1.0 | ✅ |
| S15 | ファイルを 1 行ずつ読む（`fs.next_line`） | S | L11 | v1.0 | ✅ |
| L15 | 配列を回す `for x in xs`、`match f(&x)?`、`while true` のあとの余分な `return` をなくす | S | L11 | v1.0 | ✅ |
| L16 | 数えるだけのループに、不変条件と `decreases` を書かなくてよいようにする | M | L15 | v1.0 | ✅ |
| L17 | 配列の配列 `[[T]]` をそのまま書けるようにする | M | P6 | v1.0 | ✅ |
| V25 | 子を配列で持つ木の再帰が終わることを証明する | V | L17 | v1.0 | ✅ |
| X16 | レビューの段階を選べるようにする（trust・normal・strict） | X | X15 | v1.0 | ✅ |
| X17 | trust で通る変更の割合を測り、下げている原因を言語と検証器で減らす | X | X16 | v1.0 | ✅ |
| R7 | 信頼基盤を確かめる（多様な C コンパイラでの seed の固定点・検査を消したビルドとの差分テスト） | R | R6 | v1.0 | ✅ |
| P5 | 参照の共有と書き換えが多いコードのベンチ | P | P1 | v1.0 | ✅ |
| P6 | 入れ子の書き換えを、その場で行う | P | P5 | v1.0 | ✅ |
| P7 | 木の変わらない部分を箱ごと共有し、節を小さくする | P | P5 | v1.0 | ✅ |
| X14 | 保守作業の AI ベンチ（既存コードへの機能追加・修正・リファクタリング） | X | X4 | v1.0 | ✅ |
| V26 | 型引数を持つ std の関数が、CI で 1 回は証明されることを確かめる | V | V16 | v1.0 | ✅ |
| V27 | OS を呼ぶ `extern` の契約を、性質テストで確かめる | V | V9 | v1.0 | ✅ |
| V28 | `inout` の引数を持つ関数も、性質テストにかける | V | V9 | v1.0 | ✅ |
| P8 | `maps`・`graph`・`versions` を Go と同じ速さにする | P | P7 | v1.0 | ✅ |
| P9 | コンパイラのどのパッケージも、再検証を 1 秒以内にする | P | V2 | v1.0 | ✅ |
| X18 | リリースのたびに AI ベンチを測り、成功率の移り変わりを残す | X | X14 | v1.0 | ✅ |
| R5 | v1.0 判定 | R | §1 の 6 条件 | v1.0 | ✅ |
| V29 | `forall` を持つ目標と再帰の定義を、ソルバーが証明できる形で伝える | V | V25 | v1.0 | ✅ |
| S16 | `arrays.sort` を速くする（併合ソート） | S | V29 | v1.0 | ✅ |
| L18 | 変数の中の場所を `inout` の引数に渡せるようにする（`&x.a[i]`） | L | V29 | v1.0 | ✅ |
| D18 | `import` を忘れたときと、メソッドの形で呼んだときのエラーを分かりやすくする | D | L18 | v1.0 | ✅ |
| S17 | マップの中身を配列として取り出す関数と、上限で止まる足し算 | S | D18 | v1.0 | ✅ |
| L19 | 式の途中に `?` を、`&x` を渡す呼び出しの引数に `x` を書けるようにする | L | S17 | v1.0 | ✅ |
| L20 | `match` に数・文字・文字列の値を書けるようにする | L | L19 | v1.0 | ✅ |
| P10 | 大きなプログラムは、変わった部分の C だけをコンパイルし直す | P | P9 | v1.0 | ✅ |
| L21 | `&x` を渡す呼び出しを式の途中に書けるようにする | L | L20 | v1.0 | ✅ |
| S18 | v1.0 の前に std の公開関数を見直す | S | L21 | v1.0 | ✅ |
| V30 | `old(p)` を不変条件と `assert` でも使えるようにする | V | S18 | v1.0 | ✅ |
| V31 | `len(xs) + 1` があふれないと分かるようにする | V | V30 | v1.0 | ✅ |
| L22 | プログラムを終わらせる関数のあとに `return` が要らないようにする | L | V31 | v1.0 | ✅ |
| S19 | 配列の最後の要素を速く取り除く | S | L22 | v1.0 | ✅ |
| S20 | エラーを変える関数と、大きすぎると `None` を返す小数の計算 | S | S19 | v1.0 | ✅ |
| V32 | 不変条件が足りないとき、早く終わり、足りない条件を示す | V | S20 | v1.0 | ✅ |
| L23 | 構造体の中身を、作ったパッケージの外から見えなくする | L | V32 | v1.0 | ✅ |
| C5 | タスクを足しても、ほかの `t.await` の型が変わらないようにする | C | L23 | v1.0 | ✅ |
| V33 | 複数の文でできた関数も、`arrays.map` などに渡して証明できるようにする | V | C5 | v1.0 | ✅ |
| D19 | ほかの言語の書き方と似た間違いに、Kei での書き方を示す | D | V33 | v1.0 | ✅ |
| D20 | 公開した版を使ってつまずいたエラーに、直し方を書く | D | D19 | v1.0 | ✅ |
| S21 | v1.0 の前に、std の紛らわしい名前と重複をなくす | S | D20 | v1.0 | ✅ |
| D21 | 全部の整数にわたる `forall` があっても、`kei test` がすぐ終わり、試せない理由を示す | D | S21 | v1.0 | ✅ |
| D22 | ほかの言語の書き方で書いたときのエラーに直し方を書き、`checked_sub`・`checked_mul` を足す | D | D21 | v1.0 | ✅ |
| D23 | `Some(None)` が、どんな値にも当てはまるパターンにならないようにする | D | D22 | v1.0.1 | ✅ |
| V34 | `_` のあとに書いた `match` の腕から、偽の契約が証明されないようにする | V | D23 | v1.0.1 | ✅ |
| L24 | パターンの中にパターンを書けるようにする（`Some(Ok(x))`） | L | V34 | v1.1 | ✅ |
| L25 | 値を返す `match` の分岐に `return` と `?` を書けるようにする | L | L24 | v1.1 | ✅ |
| S22 | 桁数に上限のない整数（`std/bigint`） | S | L25 | v1.1 | ✅ |
| S23 | 10 進数の計算（`std/decimal`） | S | S22 | v1.1 | ✅ |
| V36 | `opaque struct` の中身を使う関数の本体を変えたら、必ず証明し直す | V | S23 | v1.1 | ✅ |
| P11 | 証明だけが読む `let` を、プログラムに残さない | P | S23 | v1.1 | ✅ |
| L30 | 値として渡した関数が、必ず自分のパッケージの関数を指すようにする | L | S23 | v1.1 | ✅ |
| S24 | `std/bigint` と `std/decimal` を速くする | S | P11 | v1.1 | ✅ |
| L27 | 値に名前を付ける（`const`） | L | L25 | v1.1 | ✅ |
| D24 | 業務の決まりを DDD の形で書いた例と、書き方の説明を置く | D | L27 | v1.1 | ✅ |
| L26 | `opaque struct` が `==`・`Hash`・`to_str`・JSON を使えると宣言できるようにする | L | S23, D24 | v1.1 | ✅ |
| L28 | ヴァリアントを関数の値として渡せるようにする（`core.map_err(r, Refused)`） | L | D24 | v1.1 | ✅ |
| L29 | ケイパビリティや `inout` を取る関数を、引数で渡せるようにする | L | L28 | v1.1 | ✅ |
| V37 | 配列の合計についての補題を std に置き、集約ごとに書かなくてよいようにする | V | L29 | v1.1 | ✅ |
| C7 | チャネルが、使うタスクより先に消えないようにし、読むたびに違う値として証明する | C | C5 | v1.1.1 | ✅ |
| C6 | タスクのあいだで値を共有できるようにする（`Shared<T>`） | C | L29 | v1.2 | ✅ |
| S25 | チェックサムと、数を決まったバイト数で読み書きする関数を std に置く | S | S23 | v1.2 | ✅ |
| S26 | ファイルを少しずつ読む・切り詰める・同期する関数を std に置く | S | S25 | v1.2 | ✅ |
| S27 | HTTP クライアントで、本文を少しずつ受け取り、失敗の種類を型で見分けられるようにする | S | S25 | v1.2 | ✅ |
| S28 | 配列の途中に入れる関数と、途中から取る関数を std に置く | S | X21 | v1.2 | ✅ |
| X21 | Go ではテストを通っても間違いが残りやすい課題を、AI ベンチに足す | X | C6 | v1.2 | ✅ |
| L31 | 式の途中の `if`・`match` の分岐でも `?` を使えるようにする | L | X21 | v1.2 | ✅ |
| P12 | 初回の証明を速くする | P | X21 | v1.x | ⬜ |
| X22 | 攻撃する側が作った入力を送る隠しテストを、AI ベンチに足す | X | X21 | v1.x | ⬜ |
| V35 | 積の中で、等しいと分かっている値どうしを入れ替えて証明できるようにする | V | S22 | v1.x | ⬜ |
| R8 | 第二のソルバー（cvc5）での照合 | R | R7 | v1.x | ⬜ |

リリースの意味:
- **v0.2「実用最小」**: ジェネリクスと `Result` で std を書き直せる。AI から MCP で使える。
- **v0.3「Go っぽく書ける」**: マップ・再帰型・クロージャ・JSON・LSP。仕様品質を機械が指摘する。
- **v0.4「並行」**: エフェクト行・構造化並行・チャネル。並行 Web サーバーが std だけで書ける。
- **v0.5「仕様と実装の一致」**: protocol とモデル検査、AI ベンチと仕様凍結。
- **v0.6「単一バイナリの自立」**: Rust 不要のコンパイラ、ファズ、インストール体験。
- **v1.0**: 仕様凍結と互換性の約束。
- **v1.x**: v1.0 の後に回す項目。

```mermaid
graph LR
  R1 --> L1 --> L2 --> S1
  L1 --> L3 --> L4 --> S3
  L1 --> L6 --> C1
  L1 --> V4 --> C1 --> C2 --> C3 --> S4
  N1 --> C3
  L5 --> S3 --> S4
  L5 --> S5 --> S6
  V2 --> D3
  D2 --> D3 --> D4
  C2 --> V7 --> V8
  L4 --> V7
  C2 --> C4
  X1 --> X4 --> X5
  X2 --> X4
  V3 --> X5
  V1 --> V5 --> V6
  V5 --> X6
  L3 --> R2
  L4 --> R2
  R2 --> R6
  P1 --> P2 --> P3 --> P4
```

**クリティカルパス**: R1 → L1 → (V4, L6) → C1 → C2 → C3 → S4。ここが v0.4 の時期を決めます。依存のない X1・D1・P1・V2・V1・V3・X2・D2・L5・R3 は、いつでも並行して取れます。

## 5. マイルストーン詳細

各項の「完了条件」をすべて満たし、CI（`tools/bootstrap.sh` で作った `kei` による `tests/cases` の全ケースと `kei fmt --check .`）が通ったら ✅ にします。言語機能は **Kei 製コンパイラ（`compiler/`）にだけ**入れます（R1 の決定）。R1 の切り替えが終わるまでは、L1 などの言語機能は R1 の完了を待ちます。

### R 基盤・品質

**R1 Kei 製コンパイラを正にし、Rust 版フロントエンドを凍結**
- 判断の記録: [ADR 0001](adr/0001-kei-compiler-is-primary.md)。新しい言語機能は `compiler/` にだけ実装する。
- 進め方: (1) 読み込み済みのプログラムをファイル表付きで書き出す `kei core` 形式と、それを読み戻す `src/astparse.rs` を作り、情報が失われないことを確かめる。(2) Kei 製ローダが同じ形式を出力するようにする（`keiload --core`）。(3) `kei` CLI が Kei 製フロントエンドで読み込み・型検査を行い、その出力を検証器とコード生成に渡す（初回に `compiler/` から Kei 製フロントエンドをビルドしてキャッシュする）。(4) Rust 版の parse/check は stage0 としてのみ残す。
- 完了条件: `kei` CLI が既定で Kei 製フロントエンドを使い、Rust 版フロントエンドは `KEI_STAGE0=1` のときだけ動く。全テストが両方のフロントエンドで通る。

**R2 検証器の Kei 移植**
- 内容: `src/verify.rs`（記号実行・VC 生成・SMT-LIB2 出力）を `compiler/verify` に移植し、Z3 は外部プロセスのまま。これで Rust ツールチェインなしに Kei だけで kei をビルドできる。
- 完了条件: `compiler/verify` 自身が全関数 proved。examples/・std/・compiler/ の全関数について Rust 版と同じ判定（proved/failed）。`kei` 単一バイナリが Rust ランタイムを含まない。
- 進め方: Rust 版と一字一句同じ宣言・事実・義務を出すことを `tests/verify_port.rs` で確かめながら、段階ごとに広げる（[ADR 0066](adr/0066-verifier-port-by-identical-obligations.md)）。R2a: `Int`・`Bool` とその篩型、文、関数呼び出し、停止性。R2b: 配列・文字列・構造体・列挙型・`match`。R2c: 量化子・`spec fn`・再帰型・`opaque`・`lemma`。R2d: 固定幅整数・`F64`・`Hash`/`Show`・並行・プロトコル精緻化。R2e: 刈り込み・Z3 の駆動・反例・キャッシュ・probe を移し、判定を比べて既定を切り替える。
- 進捗: R2a 完了（539 関数で一致、違い 0 件）。その後、Rust 版の検証高速化（`if` の併合・含意の簡約・範囲事実のフラグ）を移植し、R2b（文字列・配列・構造体・列挙型・`match`）、R2c（量化子・再帰型・再帰する `spec fn`・`opaque`/`reveal`）、R2d（固定幅整数・`F64`・`Hash`/`Show`・並行・プロトコル精緻化）も完了した。全 4995 関数で一致し（違い 0 件）、未移植の関数はない。R2e ではゴールの簡約と事実の刈り込みを移植済み（同じく全関数で一致）。Kei から外部プログラムに入力を渡して出力を受け取る `std/os.run_io` も加えた（[ADR 0067](adr/0067-run-io.md)）。さらに、SMT スクリプトの組み立て（高速パスのチャンクと厳密パスの問い合わせ）も全関数で Rust 版と一字一句一致し、`compiler/verify` が自分で Z3 を動かして、117 プログラム・3503 関数すべてで Rust 版と同じ判定（証明・失敗・不明と、証明できた義務の数）を出す。反例も移植し、失敗した義務ごとに Z3 のモデルから変数の値を読み、整数・文字列・配列・構造体・列挙型・`F64`（読み戻すと同じ倍精度の値になる最短の 10 進表記）を Kei の表記で示す。表示する変数と値は 119 プログラムすべてで Rust 版と一致する。診断も `kei verify` と同じものを出す（`K0301`・`K0302` のメッセージ・ファイル・位置・ヒント）。Z3 への問い合わせは数関数ずつまとめて 1 つのプロセスに渡し、コア数だけ並列に動かす。`compiler/check` の全関数の判定は 4.2 秒で出る（Rust 版は 1 コアで 11 秒）。ソルバーが決められなかった義務の Lean 4 命題も Kei 版で作る。`kei verify` は既定で Kei 版の検証器を使うようになった（[ADR 0068](adr/0068-kei-verifier-by-default.md)）。検証キャッシュは stage0 を撤去するまで Rust 側に置く。仕様の検査（`--spec-check`）も移植した。契約の問い合わせ 2141 件と本体の変異体 2863 件の義務が Rust 版と一字一句一致し（`kei __vcs --probes`・`--mutants`）、判定も Kei 版で出す。安定性の測定（`--stability`）も移植した。シードと事実の並び順を変えたスクリプトが全関数で Rust 版と一字一句一致する（`kei __vcs --smt --seed N`）。ループ不変条件の候補（X6）も Kei 版で証明するようになり、Rust 版の検証器を使う処理は残っていない。完了条件のうち残るのは、検証キャッシュを Kei に移すことと、Rust ランタイムを含まない単一バイナリにすることで、どちらも stage0 の撤去が前提になるため R6 に移し、R2 は完了とした（[ADR 0070](adr/0070-rust-removal-plan.md)）。

**R6 Rust コードの全撤去**
- 内容: R2 の後に残る Rust のコード（CLI と各コマンド、C コード生成と PBT ハーネス、MCP サーバー、パッケージ管理）を `compiler/` へ移植し、凍結した stage0（Rust 版の parse/check/codegen）を撤去する。ブートストラップは、リポジトリに置いた生成済みの C か、リリース済みの Kei バイナリから行う。
- 完了条件: リポジトリに Rust のソースがなく、Rust ツールチェインなしで `kei` を自分自身からビルドでき、stage1 = stage2 がバイナリまで一致する。既存のテストはすべて Kei 製の `kei` で通る。
- 進め方: R6a で C 生成、R6b で PBT ハーネスとプロトコルの探索器を Kei に移し、R6c でコンパイラを Kei だけでビルドして stage0 を撤去する。R6d で CLI を移し、R6e で Rust のコードとテストを撤去する。どの段階でも、全プログラムで Rust 版と出力を比べ、一致してから既定を切り替える（[ADR 0070](adr/0070-rust-removal-plan.md)）。R2 から移した 2 条件（検証キャッシュを Kei に移すこと、Rust ランタイムを含まない単一バイナリにすること）もここで満たす。
- 進捗: R6a 完了。`kei __c [--trusted] [--kei] PATH` で両者の C を出し、`tests/codegen_port.rs` で全プログラムを比べる。最初の比較で一致したのは 293 件（プログラムとモードの組）。補題の消去・`opaque spec fn`・`F64`・固定幅整数と `U64`・`Hash`/`Show` の組み込み・文字列の大小比較を移して 360 件になった。続けて `scope`・タスク・チャネル・`select`・`Secret` と、並行処理・暗号のランタイムを移し、全 458 件で一致したので `kei build` の既定を Kei 版に切り替えた（`KEI_RUST_CODEGEN=1` で Rust 版に戻せる）。R6b 完了。`kei test` の PBT ハーネス（ソルバーの種とループ先頭の状態の記録を含む）、`kei test --simulate` のプログラム、`kei check-protocol` の探索器も `compiler/gen` が作るようにした。ハーネス 274 件・シミュレーション・全プロトコルを含む 984 件で Rust 版と一字一句一致する（`kei __c --harness`・`--simulate`・`--explore`）。R6c の前半として、`keifront` を stage0 なしでビルドするようにした。`keifront` が自分自身から作った C（`compiler/seed/keifront.c`）を `kei` に埋め込み、そこからビルドする。続けて stage0（Rust の字句解析・構文解析・ローダ・型検査）を撤去し、`compiler/` で言語の全機能を使えるようにした（R6c 完了）。R6d では CLI を移している。移したコマンドは Rust の `kei` が build list を付けて `keifront --cli` に渡し、`tests/cli_port.rs` が Rust 版と出力（標準出力・標準エラー・終了コード）を比べる（[ADR 0071](adr/0071-cli-in-keifront.md)、`KEI_RUST_CLI=1` で Rust 版に戻せる）。R6d1 として `kei check`・`kei explain` と凍結した契約との照合を `compiler/cli` に移し、全ファイル・全パッケージで一致した。R6d2 として、モジュールの解決（`kei.mod`・`kei.sum`・取得）と `kei new`・`kei get`・`kei mod` を移した。R6d3 として、`kei verify` の証明の段取り（検証キャッシュ・共有する関数の重複排除・コア数ぶんの並行実行）を移した。キャッシュの鍵は Rust 版と同じになる。R6d4 として、`kei verify` のコマンドを `keifront` に移した。すべての関数が証明できたパッケージは `keifront` が報告まで出し、反例の再実行などが残るパッケージだけを Rust の `kei` が仕上げる。R6d5 として、`kei test` を `keifront` に移した。ソルバーの種の生成・保存済み回帰入力の読み込み・ハーネス生成・C コンパイラでのビルドと実行・報告まで `keifront` が行う（プロトコルを含むプログラムはまだ Rust の `kei` が扱う）。R6d6 として、`kei verify` の反例の再実行・ループ不変条件の候補探し・Lean の証明の確認も `keifront` に移した。R6d7 として、プロトコルを含むプログラムの `kei test` と `kei check-protocol`（探索・ガードの変異体とアクターの検査・不変条件の帰納法による証明）を移した。R6d8 として、`kei build` と `kei run`（証明・`--allow-tested` の PBT・C 生成・コンパイル・実行）を移した。R6d9 として、`kei fix` と `kei spec-lock` を移した。R6d10 として、`kei test --simulate` と `kei export-lean` を移した。R6d11 として、`kei verify --spec-check` と `kei verify --stability` を移した。R6d12 として、`kei cert` を移した。R6d13 として、`kei cert --diff` を移した。R6d14 として、`kei fmt`・`kei spec`・`kei doc` を移した。R6d15 として、`kei review` を移した。R6d16 として、`kei mcp` と、`kei review` が使う `kei __outputs` を移した。R6d17 として、`kei lsp` を移した。これで Rust に残るコマンドはない。R6e では Rust を撤去する（[ADR 0072](adr/0072-kei-driver.md)）。R6e1 として、`keifront` を `kei` そのものにした。引数の読み取り・`--strict` での拒否・`dir/...` の列挙・同梱ツールの探索を `compiler/cli/driver.kei` に移し、自分自身の場所は新しい `std/os.self_path` で得る。Rust の `kei` は引数を渡すだけになった。R6e2 として、C ランタイムの原本を `runtime/` のファイルに、`compiler/stdlib`・`compiler/specdoc`・`compiler/genrt` の生成を `kei __regen` に移した。R6e3 として、Rust 版との比較テスト（`tests/cli_port.rs`・`codegen_port.rs`・`verify_port.rs`）を最後に全件実行して一致を確かめ、凍結した。代わりに、`examples/` の義務の一覧と引数の読み方を `tests/golden` に記録し、不健全なプログラムが証明されないことを確かめる。R6e4 では、テストを Kei 製の実行器（`compiler/testrun`）が読む宣言的なケース（`tests/cases/*.json`）に移した。Rust のテストファイル 47 個を 722 ケースにし、残る Rust のテストは実行器を呼ぶ `tests/cases.rs` だけになった。R6e5 では、`kei` を C コンパイラだけで seed から作る `tools/bootstrap.sh` を加え、seed の再生成（`kei __seed`）を Kei に移した。seed から作った `kei` が同じ seed を書き出すこと（固定点）を Linux と macOS の CI で確かめる。CI・ベンチマーク・リリースは cargo を使わずに `kei` を作り、版は `VERSION` ファイルにまとめた。R6e6 で Rust のコード（`src/`・`Cargo.toml`）と最後の Rust のテスト（`tests/cases.rs`）を削除し、R6 を完了した。リポジトリに Rust のソースはなく、`kei` は seed から C コンパイラだけでビルドでき、そうして作った `kei` が seed と一字一句同じ C を書き出す。

**R3 コンパイラのファズと差分テスト**
- 内容: ランダムな整形済み Kei プログラム生成器（型付き）を作り、(a) Rust 版と Kei 版の check/gen 結果一致、(b) `--no-verify` ビルドと検証済みビルドの出力一致、(c) proved な関数が PBT で落ちないこと、を確認。
- 完了条件: CI で毎回 1,000 プログラム、夜間で 100,000 プログラムを流す仕組み。見つけたバグは `tests/fuzz_regressions/` に固定。
- 結果: Rust 版は R6 で削除したので、(a) は「生成器が自分で計算した出力との一致」に読み替えた。検証器の健全性は、`ensures` に偽の条件を 1 つ足した変異体が証明されないことで確かめる（[ADR 0073](adr/0073-compiler-fuzzing.md)）。`tests/fuzz` がプログラムを作って確かめ、CI（種 1〜1000）と夜間のワークフロー（`.github/workflows/fuzz.yml`、10,000 本 × 10）で流す。最初の 21,000 本で見つかった問題はなかった。

**R4 リリース工学**
- 完了条件: リリースバイナリに署名（Sigstore 等）と SBOM。同じタグから 2 回ビルドしてバイト一致（stage1=stage2 の拡張）。
- 結果: `tools/package.py` が時刻・所有者・順序を固定したアーカイブと、SPDX 2.3 の SBOM を書く。`tools/reproduce.sh` は、別のチェックアウトから作り直したアーカイブと SBOM が、1 回目とバイト単位で一致することを確かめる。CI とリリースの各ターゲットでこれを実行する。リリースでは、ビルドの来歴と SBOM を GitHub の成果物の証明（Sigstore 署名）として付ける（[ADR 0074](adr/0074-reproducible-signed-releases.md)）。

**R5 v1.0 判定**
- 完了条件: §1 の 6 条件を、それぞれ自動テストかベンチの数値で示した判定表を `docs/` に置き、すべての条件が ✅ になる。
- 結果: 判定表を [docs/08-v1-readiness.md](08-v1-readiness.md) に置いた。最初は、書ける・並行・使いやすいの 3 つだけを満たしていた。堅牢・速い・AI ネイティブの 3 つが足りず、埋めるための V26・V27・P8・P9・X18 を加えた。V26 と V27 が終わり、堅牢も満たした。P9 も終わった。X14 と X18 が終わり、AI ネイティブも満たした。最後に P8 が終わり、すべての条件が ✅ になった。

### L 言語コア

**L1 ジェネリクス**
- 内容: 型パラメータ付きの `fn`・`struct`・`enum`。型引数は引数の型と文脈が期待する型から推論し、単相化してインスタンスごとに検証する（[ADR 0007](adr/0007-generics-by-monomorphization.md)）。型パラメータの値に使える操作は受け渡し・代入・`match` での取り出しだけ（比較などは L7）。未解釈ソートによる 1 回だけの証明は、必要になったら後から加える。
- 完了条件: `Int`・`Str`・構造体の各インスタンスで proved かつ PBT 合格（`tests/cases/generics.json`）。他パッケージのジェネリック宣言を使える。型引数を推論できない・型引数の数が違う・直接の入れ子配列になる・インスタンスが無限に増える場合をそれぞれ診断する。Kei 製 `keic` でもジェネリックなプログラムをビルドできる。

**L2 `Option<T>`/`Result<T, E>` と `?`**
- 内容: `std/core` に `Option`・`Result`（型とバリアントは import なしで使える）。`?` は `Err`/`None` の早期 return で、`let`・代入・`return` の値全体と呼び出し文にだけ書ける（[ADR 0008](adr/0008-option-result-and-question-mark.md)）。`ensures` で `result` に対する `match` が書ける。
- 完了条件: `?` を使ったプログラム（ジェネリック関数の中を含む）が proved かつ PBT 合格し、Kei 製 `keic` でもビルドできる（`tests/cases/try.json`）。`?` の誤用を診断する。`std/os` の `ReadResult`・`DirResult` を `Result` へ移行する作業は、`compiler/` が stage0 に頼らずにビルドできるようになってから（R2）行う。

**L3 再帰型と再帰 spec fn**
- 内容: `enum List<T> { Nil, Cons(T, List<T>) }` のような再帰型（値セマンティクスのまま RC で実装）。SMT では代数的データ型として表現。再帰 `spec fn` は `decreases` 付きで許可。
- 完了条件: 二分探索木の挿入・探索を書き、「挿入後も探索木の性質を保つ」「挿入した値が見つかる」を proved。
- 実装: 再帰するペイロードを長さ 1 の配列に包み、検証器は `define-funs-rec` で型の事実・大きさ・再帰 `spec fn` を定義する。`decreases` に再帰型の値を指定でき、有限の値を作れない型は K0212 で拒否する（[ADR 0010](adr/0010-recursive-types-by-boxing.md)、`tests/cases/recursive.json`）。

**L4 std/collections（Map・Set）**
- 内容: 値セマンティクスの `Map<K, V>`・`Set<T>`（実装はハッシュ表または B 木、RC + COW）。検証用のモデルは SMT の配列（`K -> Option<V>`）で、各操作の契約をモデルで書く。
- 完了条件: `get`/`insert`/`remove`/`len`/走査が契約付きで、実装がモデルに対して proved（または実装部分のみ `extern` として PBT 10 万件）。単語頻度カウントの例題が Go 版の 1.5 倍以内の速度。
- 実装: キーの型ごとに `std/strmap`（`Str` キー）と `std/intmap`（`Int` キー）を用意し、それぞれ `Map<V>` と `Set` を持つ。挿入順の密な配列と開番地法の索引で実装し、索引の不変条件と各操作の契約まで proved。任意のキー型の `Map<K, V>` は L7b で入れる。前提として、仕様の中の構造的 `==`（[ADR 0013](adr/0013-structural-equality-in-contracts.md)）、式としての `if`・`Bool` の `match`・`[]` の型推論（[ADR 0015](adr/0015-if-expressions-and-typed-empty-arrays.md)）を追加した。単語頻度と整数キーのベンチ（`bench/maps.kei`）は Go 版より速い（[ADR 0014](adr/0014-hash-maps-strmap-intmap.md)、`tests/cases/maps.json`）。

**L5 固定幅整数・`Byte`**
- 内容: `I32`・`U32`・`U64`・`Byte`（= U8）、明示変換のみ。ビット演算は SMT のビットベクタで。`F64` は証明対象外の演算（`tested` 扱い）として導入し、`NaN` 比較等の落とし穴を診断で警告。
- 完了条件: SHA-256 の圧縮関数を `U32` で書いて既知ベクタで PBT 合格、オーバーフロー義務が proved。
- 実装: `Byte`・`U16`・`U32`・`I32` を `std/core` の篩型（プレリュード）として入れた。値は `Int` の部分集合なので、広げる方向は常に可能で、狭める方向は証明義務になる。ラップ（`wrap_u32`・`wrapping_add` など）とビット演算（`bit_and`・`shl`・`rotr` など、符号なし型のみ）は組み込み関数で明示し、検証器はビットベクタで表す。SHA-256（`tests/fixed/sha256.kei`）は全義務を約 0.2 秒で証明でき、FIPS 180-4 のベクタに一致した。`U64` は `Int` の部分集合にできないため L5b に、`F64` は L5c に分けた（[ADR 0017](adr/0017-fixed-width-integers.md)、`tests/cases/fixed.json`）。

**L5b `U64`**
- 内容: `U64` は 2^63 以上の値を表せる別の表現で入れる。
- 完了条件: `U64` で SHA-512 の既知ベクタに合格する。
- 実装: `U64` を 64 ビットのビット列（2^63 以上は負の `Int`）として `std/core` に入れ、型検査では `Int` と並ぶ基底型として扱う（`U64` の篩型も書ける）。`Int` との行き来は `u64_from`・`u64_to_int`・`u64_of`・`u64_hi`・`u64_lo` で、比較は `u64_lt`・`u64_le` で書き、演算は L5 のラップとビット演算の組み込み関数を使う。検証器と C 生成は L5 の固定幅整数と同じ処理で扱う（`I32` と同じく 2 の補数のビット列を格納する型として）。SHA-512（`tests/fixed/sha512.kei`）は全義務を約 0.5 秒で証明でき、FIPS 180-4 のベクタに一致した（[ADR 0030](adr/0030-u64-as-bit-pattern.md)、`tests/cases/fixed.json`）。

**L5c `F64`**
- 内容: `F64` は証明対象外の演算（`tested` 扱い）として導入し、`NaN` 比較などの落とし穴を診断で警告する。
- 完了条件: `F64` の四則演算と比較が PBT で IEEE 754 と一致する。
- 実装: 当初の案（証明の対象外）をやめ、`F64` を有限の binary64 だけを持つ組み込みの型として入れた。`+ - * /` の結果が有限であることを `Int` のあふれと同じく証明義務にし、検証器は Z3 の浮動小数点の理論で丸めまで正確に表す。`NaN` がないので `==` は同値関係になる。`Int` との変換と数学関数は `f64_from`・`f64_to_int`・`f64_floor`・`f64_ceil`・`f64_abs`・`f64_sqrt` で、`F64` の篩型も書ける。四則演算・比較・変換の結果は、多数の値で Rust の `f64` と全ビットで一致した（[ADR 0033](adr/0033-f64-finite-values.md)、`tests/cases/float.json`）。

**L6 クロージャ（値捕捉）**
- 内容: 捕捉は値コピーのみ（MVS を保つ）。関数型 `fn(T) -> U` に純粋性/エフェクトを含める（V4 前は「純粋のみ」）。`map`・`filter`・`fold` を std に。
- 完了条件: `std/arrays.map` 等が契約付きで proved。クロージャを含むプログラムの C 生成が Rust 版と Kei 版で一致。
- 実装: 関数値は関数型の引数に渡す実引数としてだけ書け、`mono` の後段が渡された関数ごとに呼び出し先を複製する（脱関数化）。ラムダは本体を 1 つの `return` に限り、トップレベルの関数に持ち上げて捕捉した値を追加引数にする。仕様の中の `pre(f, x)` で `f` の `requires` を表し、検証器は仕様の中の純粋な関数呼び出しを未解釈関数とその `ensures` で表す。`std/arrays` に `map`・`filter`・`fold`・`any`・`all` を加え、すべて proved。クロージャを含むプログラムを Kei 製 `keic` でビルドしても、Rust の CLI でビルドしたものと同じ出力になる（[ADR 0028](adr/0028-function-values-by-defunctionalization.md)、`tests/cases/closures.json`）。

**L7 制約付きジェネリクス**
- 内容: 小さなインターフェース機構（`Eq`・`Ord`・`Hash`・`Show` を中心に、ユーザー定義も可）。オーバーロードはしない（暗黙ゼロの原則）。
- 完了条件: `sort<T: Ord>` が「結果がソート済みで、元の並べ替え（置換）である」ことを proved。
- 実装: 制約は組み込みの `Eq`・`Ord` だけとし、型の構造から決める（ユーザーが実装を書くインターフェースは、オーバーロードになり、順序の法則を Kei の量化子では書けないため入れない）。基底型は両方を満たし、構造体・列挙型は部品がすべて満たせば `Eq`、`struct V: Ord` と宣言すればフィールドの宣言順の `Ord` を持つ。`compiler/mono` が比較を型ごとの補助関数（仕様用の `spec fn` と、それを計算すると証明する実行用の関数）に置き換えるので、順序は再帰のない式になり、推移律と全順序性を Z3 が自分で導く。`Str` の順序は「最初に異なる位置」を表す 2 つの公理で検証器に組み込んだ。置換は要素ごとの出現回数で定義し（`arrays.is_permutation`）、`arrays.sort`（挿入ソート）と `arrays.sort_by_key` を `Int`・`Str`・`F64`・`U64`・`Bool`・構造体・列挙型のインスタンスで proved（[ADR 0052](adr/0052-built-in-constraints-eq-ord.md)、`tests/cases/ord.json`）。`Hash`・`Show` と `Map<K, V>` は L7b。

**L7b `Hash`・`Show` と `Map<K, V>`**
- 内容: 構造から決まる `Hash`（`hash(x) -> U64`）と、宣言で選ぶ `Show`（秘密がログに出ないよう自動にしない）。任意のキー型の `Map<K: Hash, V>`、`Option<T>` の `Ord`。
- 完了条件: `Map<K, V>` の各操作の契約が proved で、`std/strmap`・`std/intmap` と同等の速さ。
- 実装（`Hash` と `Map<K, V>`）: `Hash` は `Eq` と同じく型の構造から決まり（`F64` は持たない）、`hash_of(x)` は値を決めない `Int` とした。証明はハッシュの値に頼れない。`std/hashmap` の `Map<K, V>` と `Set<K>` は全操作の契約が proved で、文字列キーは `std/strmap` より速く、整数キーは `std/intmap` と同じ速さ。`Option<T>` は `Ord` を宣言した（[ADR 0062](adr/0062-hash-and-generic-maps.md)、`tests/cases/hash.json`）。
- 実装（`Show`）: `Show` は `Ord` と同じく構造体・列挙型が宣言したときだけ持ち（基本型は宣言なしで持つ）、`to_str(x)` が値を Kei のリテラルの形で書く。`compiler/mono` が型ごとに契約のない実行用の関数を作る。`to_str` を使えるのはコードの中だけで、契約の中で使えるのは `Int` だけ。`Option` と `Result` は `Show` を宣言した（[ADR 0063](adr/0063-show.md)、`tests/cases/show.json`）。

**L8 言語仕様の凍結**
- 完了条件: `kei spec` の出力（文法 + 意味論）が 30 ページ以内。互換性ポリシー（Go 1 互換の約束に相当）を `docs/` に明記。破壊的変更の移行は `kei fix` で自動化できる。
- 結果: `kei spec` に文法（EBNF）を加えた。リポジトリの `.kei` はすべてこの文法に合う。参照部分（パターン集の前まで）は、1 ページを 80 桁 × 66 行として約 23 ページで、`tests/cases/spec.json` が 30 ページ以内であることを確かめる。互換性の約束は [docs/07-compatibility.md](07-compatibility.md)（[ADR 0075](adr/0075-language-freeze-and-compatibility.md)）。削除した関数は `compiler/migrate` の表に 1 行ずつ書き、型検査はその行から置き換え先を示す `K0201` を出し、`kei fix` は同じ行から呼び出しを書き換えて必要な import を足す（`u64_lt`・`u64_le`・`net.now_ms`・`net.unix_time`）。`kei.mod` の `kei X.Y` 行は対象とする言語の版で、`kei new` は今の版を書き、自分より新しい版は `K0224` で拒む。

### V 検証

**V1 証明の安定性測定**
- 内容: Z3 のランダムシードと宣言順を変えて N 回検証し、結果が揺れる関数を検出する `kei verify --stability N`（Mariposa 型の測定）。
- 完了条件: compiler/・std/ 全体で N=5 の結果が全関数一致。CI に週次ジョブとして追加し、不安定関数は JSON で報告。
- 実装: `kei verify --stability N` は、検証キャッシュを使わずに、Z3 のシード（`smt.random_seed`・`sat.random_seed`）と各クエリの事実の並び順を回ごとに変えて証明し、関数を `stable`・`unstable`・`failed` に分類する。証明対象の std と `compiler/...` の全関数が、N=5・タイムアウト 3000 ms（既定の 1/3）で `stable`（5 回とも一致）になった。週次ジョブは `.github/workflows/stability.yml`（[ADR 0020](adr/0020-proof-stability.md)、`tests/cases/stability.json`）。

**V2 増分検証キャッシュ**
- 内容: 「関数本体 + 参照する契約・型・spec fn + ソルバ版」のハッシュをキーに結果を `~/.kei/cache` へ保存。
- 完了条件: 無変更の `kei verify compiler/...` が 1 秒以内。1 関数だけ変えたときは、その関数と、その関数の契約に依存する関数だけが再検証される（`KEI_TRACE` で確認）。

**V3 仕様品質チェック**
- 内容: (a) `requires` が充足可能か（矛盾した前提で何でも証明できる状態の検出）、(b) `ensures` が `requires` だけから導ける（＝実装に何も要求していない）自明な契約の警告、(c) 仕様の変異テスト：実装に小さな変異（`<`→`<=`、`+1` の除去など）を入れて検証が落ちるかを調べ、落ちない変異を「契約が弱い箇所」として報告。
- 完了条件: `kei verify --spec-check` が上記 3 種を JSON で出す。わざと弱い契約を書いた `tests/spec_quality/` の全ケースを検出。`kei cert` に関数ごとの `spec_strength`（変異の検出率）を出す。
- 実装: `kei verify --spec-check` は、前提の矛盾を `K0304`（エラー）、自明な `ensures` を `K0305`、生き残った変異体を `K0306`（いずれも警告）で報告する。変異体は `killed`・`rejected`（安全性の義務だけが落ちた）・`survived`・`inconclusive` に分け、`spec_strength` は `killed / (killed + survived)`。`kei cert --spec-check` と MCP の `kei_verify`（`spec_check`）からも使える（[ADR 0022](adr/0022-spec-quality-check.md)、`tests/cases/spec_quality.json`）。

**V4 エフェクト行と細分化ケイパビリティ**
- 内容: シグネチャに `/ {div, fail, async}` 等のエフェクト行。`Io` を `Fs`・`Net`・`Clock`・`Rand`・`Env`・`Proc` に分割し、`main` だけが受け取る。`decreases *`（N1 で導入）は `div` エフェクトとして整理。
- 完了条件: std/os・std/net を細分化ケイパビリティへ移行。「ネットに触る関数」がシグネチャだけで列挙できる（`kei cert` にケイパビリティ一覧）。純粋関数から `Net` を使うと K02xx。
- 実装: `Fs`・`Net`・`Clock`・`Rand`・`Env`・`Proc`・`Console` を組み込みの型として加え、`Io` はいずれの引数にも渡せる根のケイパビリティとした（逆向きや別のケイパビリティへの受け渡しは K0209）。エフェクト行の構文は足さず、作用はケイパビリティ引数、失敗は `Result`、`div` は `decreases *` で表す。std/os・std/net・`std/crypto.random` を移行し、`kei cert` に関数ごとの `capabilities`、`kei cert --diff` と `kei review` にケイパビリティ増加の検出を加えた。凍結した Rust 版は新しい型名を `Io` の別名として扱う（[ADR 0029](adr/0029-fine-grained-capabilities.md)、`tests/cases/caps.json`）。

**V5 モジュラ検証**
- 内容: `opaque spec fn` と `reveal`、ゴースト補題 `lemma fn`、量化子のトリガ指定。大きな関数の証明を補題に分けられるようにする。
- 完了条件: compiler/ の最も遅い 5 関数を補題分割して各 1 秒以内。`KEI_TRACE` の合計が現状より短い。
- 実装: `opaque spec fn` と `reveal` 文（以後の適用ごとに定義の等式を事実にする、量化子なし）、`lemma fn`（文として呼ぶ、C 生成の前に消す）を加えた。トリガ指定は、選び方を書き手が判断しにくく証明を不安定にするため見送った。着手時に 1 秒を超えていたのは `parse.primary`（1.76 秒）だけで、式の種類ごとに関数を分けて約 0.25 秒にした。`compiler/` の全関数が 1 秒以内（[ADR 0036](adr/0036-opaque-reveal-and-lemmas.md)、`tests/cases/modular.json`）。

**V6 Lean 4 エクスポート**
- 内容: `kei export-lean f` が証明義務を Lean 4 の定理として出力。Lean で証明したものを取り込むと `proved(lean)` になる。
- 完了条件: SMT がタイムアウトする非線形算術の例 1 つを Lean で証明して取り込み、`kei cert` に `proved(lean)` が出る。Lean 側は `lake build` で再検査できる。
- 実装: ソルバーが決められなかった義務（`K0302`）のうち、整数と真偽値の断片（`+ - *`、0 でないリテラルによる除算と剰余、比較、論理結合子、`if`）で正確に書けるものを、命題のハッシュを名前に含む定理として `lean/`（単一ファイルは `lean-NAME/`）の Lake プロジェクトに書き出す。`kei verify`・`build`・`cert` は、`Proofs.lean` を調べてから（`import KeiObligations` のみ、構文の追加・メタプログラム・`axiom`・属性・`set_option` は不可）、いま Kei が作った命題と一緒に隔離したディレクトリで `lake build` し、`leanchecker` でカーネルに通し直し、定理ごとに命題との一致と標準の公理だけへの依存を確かめる。受け入れなかった定理は理由付きの `K0307`。水準 `proved(lean)`・`proved(lean)+tested` は `proved` の下。`tests/lean/cube.kei`（`n * n * n - n` が 6 で割り切れる）を Lean で証明し、CI は Lean 4.36.0 で毎回検査する（[ADR 0044](adr/0044-lean-export.md)、`tests/cases/lean.json`）。

**V7 `protocol` と有界モデル検査**
- 内容: [02-concept.md §2.6](02-concept.md) の `protocol`。`kei check-protocol` で明示状態探索（有界）。不変条件違反は反例トレース（action の列）で返す。
- 完了条件: 2 相コミットと、わざとバグを入れた版を例題として置き、前者は深さ 10 まで違反なし、後者は最短の反例トレースを出す。すべての action が到達可能であること（空虚な成功でないこと）を報告し、不変条件を 1 つずつ壊した変異仕様がすべて検出される。
- 実装: `protocol P { var x: T = 初期値 ... action a(i in lo..hi, b: Bool) requires ガード { ... } invariant 名前: 式 }`。フロントエンドが状態の構造体 `P`・`P@init`・action ごとの関数 `P@a`（状態変数を `inout` 引数に取り、ガードと全不変条件を `requires` に持つ）・不変条件ごとの `spec fn` に展開するため、action は `kei verify` で証明される。探索器は checked モードの C で、幅優先・状態のバイト列符号化・最短の反例列（K0232）。一度も実行されない action は K0233、ガードを外しても不変条件が破れない action は警告 K0234。`kei check-protocol`・`kei test`・`kei cert`・MCP `kei_check_protocol`。examples/twophase.kei（TLA+ の TwoPhase、288 状態、深さ 11 で全状態）と、不変条件ごとのバグ版（`tests/protocol`）。ガードの変異は 7 つ中 6 つを検出し、残る 1 つ（`rm_prepare`）は履歴の性質で、プロトコル同士の精緻化で扱う（[ADR 0039](adr/0039-protocols-and-bounded-model-checking.md)、`tests/cases/protocol.json`）。

**V8 `actor implements` と状態付き PBT**
- 内容: actor のハンドラがプロトコルの action の精緻化であることを契約として証明し、さらに action 列をランダム生成して実装に流す状態付き PBT。
- 完了条件: V7 の 2 相コミットを actor で実装し、精緻化が proved、状態付き PBT 1 万系列合格。バグ版実装は検出される。
- 実装: `actor A implements P { var ... refines { x: 式, ... } action a(引数) { ... } invariant 名前: 式 }`。`refines` は精緻化写像（ビュー）で、フロントエンドが構造体 `A`・`A@init`（ビューが `P` の初期状態であることを ensures に持つ）・ビューの `spec fn A@abs`・action ごとの関数 `A@a`（actor の不変条件、ビューでの `P` の不変条件、`P` の action を実行できることを requires に持つ）に展開する。検証器は `A@a` の終了点で、古いビューに `P@a` の本体を記号実行した結果と新しいビューが状態変数ごとに構造的に等しいことを証明する。`kei check-protocol`・`kei test`・`kei cert` は既定で最大 20 手の列を 10000 本、`P` と actor に並べて流し、食い違いを縮めた列で報告する（K0236）。actor とプロトコルの不一致は K0235。examples/twophase.kei の `Cluster`（別のデータ表現の実装、全 action が proved、1 万系列が約 1 秒）とバグ版（`tests/protocol/actor_bug.kei`）。プロトコル同士の精緻化と実行時の actor（メッセージ・並行実行）は今後（[ADR 0040](adr/0040-actor-refinement-and-stateful-testing.md)、`tests/cases/protocol.json`）。

**V9 extern の契約テスト必須化**
- 内容: `extern fn` に `ensures` を書いた場合、それを PBT で必ず検査する（信頼基盤を「信じる」から「テストで裏付ける」へ）。
- 完了条件: std の全 `extern` に契約と PBT があり、`kei cert` の `trusted_externs` に `tested(n, seed)` が載る。
- 実装: テストのときだけ、extern ごとに同じ契約で本体が呼び出しだけのラッパー `NAME@extern` を作り、PBT ハーネスで C の実装に対して `ensures` を検査する（import した std の extern も対象、`requires` が固定する `Str` の長さはその長さで生成）。対象は外の世界を変えない extern（ケイパビリティなし、`Rand`・`Clock`）。`trusted_externs` は `{"name", "evidence"}` の列になり、証拠は `tested(n, seed)`・`failed: ...`・`untested: 理由`。導入時に、暗号 extern 8 つの `requires` から C 側が要求する長さが抜けていたのを見つけて補った。`Fs`・`Net`・`Console`・`Proc`・`Env` の extern は理由付きで `untested` のまま残る。一時ディレクトリに閉じ込めた `Fs` のテストは今後の課題（[ADR 0046](adr/0046-tested-externs.md)、`src/main.rs` の単体テスト）。

**V10 逃げ道ゼロの CI ゲートと保証レベルの差分検出**
- 内容: `kei verify --strict` は `assume`・`--allow-tested`・`--no-verify`・既定より長いタイムアウト・`trusted` 指定を 1 つでも含むと失敗する。`kei cert --diff <base>` は 2 つの証明書を比べ、保証レベルの低下（proved → tested など）、逃げ道の追加、契約の変更を JSON で列挙する。リポジトリの CI に両方を入れる。
- 完了条件: `tests/escape/` に逃げ道を 1 つずつ入れた例を置き、`--strict` がすべて検出する。main と PR の証明書の差分が CI のログに出て、保証レベルが下がる PR は失敗する。

### C 並行

**C1 構造化並行 v1**
- 内容: `scope s { let t = s.spawn(...); t.await }`。スコープを抜ける前に全タスクが完了またはキャンセル。エラー時は兄弟へキャンセル伝播、`cancel` は冪等。実装はまずスレッドプール（Zig の `Io.Threaded` 相当）。MVS によりタスク間の共有可変状態はない。
- 完了条件: 並列 map の例題が 8 コアで 6 倍以上速い。タスクがスコープを逃げるプログラムは型エラー。キャンセルの伝播を PBT で検査（ランダムな失敗注入で全タスクが終わる）。
- 実装: `scope s { let t = s.spawn(f, x); t.await }` と `s.cancel()`。タスクは純粋な関数に限り、引数はスポーン時に移す（共有されていれば深く複製する）ので、RC は非原子的なままで、検証器は `spawn` を `f(x)` の呼び出しとして読む。`Scope`・`Task` の逃げ出しは K0229。`Err` を返すタスクと `s.cancel()` は、まだ始まっていないタスクを取り消し、そのスコープの `t.await` は `Option<R>` になる。pthread のスレッドプールで、待つ側がまだ始まっていないタスクを実行するため入れ子でもデッドロックしない。`std/arrays.par_map` は 4 コアで `map` の 3.6 倍（8 コアの計測は今後）。失敗注入は `tests/scope/inject.kei`、競合は生成した C の ThreadSanitizer ビルドで確認（[ADR 0031](adr/0031-structured-concurrency.md)、`tests/cases/scope.json`、`tests/cases/threads.json`）。

**C2 チャネルと select**
- 内容: 有界チャネル（値は移動）、`select`、タイムアウト。送受信は `async` エフェクト。
- 完了条件: 生産者・消費者、パイプライン、ワーカープールの例題。チャネルの FIFO 性と容量の契約を PBT で検査。
- 実装（チャネル）: `let ch: Chan<T> = s.channel(n)` と、タスクの引数 `Send<T>`・`Recv<T>`、`send`（受け手がいなくなると `false`）・`recv`（送り手のタスクがすべて返ると `None`）。送るのはタスクだけで `close` はない。検証器は送る値が `T` を満たすことを証明する。端を持つタスクは専用のスレッドで走り、待ちの循環は実行時に検出して終了状態 105 で止める。例題は `tests/chan/ok.kei`、FIFO 性と容量はランタイムの C のテストで乱数の構成を使って確認（[ADR 0034](adr/0034-channels.md)、`tests/cases/chan.json`、`tests/cases/threads.json`）。送受信を `async` エフェクトとして扱うことは C3 で検討する。
- 実装（select）: `select` の腕は `let v = rx.recv()`・`tx.send(x)`・`after_millis(clock, ms)`。進める腕が複数なら乱数で選び、時間制限のない `select` はデッドロック検出に加わる。検証器は非決定的な分岐として読む。例題は `tests/chan/select.kei`（ファンイン、送信の腕、時間切れ）。

**C3 ネットワーク I/O と並行の統合**
- 内容: N1 のイベントループを C1 のスケジューラに統合し、タスクから std/net をブロッキング風に書ける（色なし）。プリフォーク方式は残す。
- 完了条件: examples/webserver を「1 接続 1 タスク」で書き直し、hey 64 並列で現行（約 96k req/s）以上。
- 実装（言語とランタイム）: タスクがケイパビリティを受け取れるようにし、文として書いた `s.spawn(f, x)` をハンドルのないタスク（スコープの終わりで待つ）にした。I/O をするタスクは専用の OS スレッドで走り、std/net をスレッド安全にした。例は `tests/tasknet` のエコーサーバー（[ADR 0045](adr/0045-tasks-with-capabilities.md)、`tests/cases/net.json`）。std/http には 1 接続 1 タスク用の `listen`・`accept`・`receive`・`send`・`close` を加えた（例は `tests/httptask`、[ADR 0047](adr/0047-http-task-per-connection.md)）。OS スレッドのままでは 1 リクエストあたりの CPU 時間がイベントループの約 2.5 倍あったため、I/O をするタスクを CPU の数だけのスケジューラ上の軽量タスクにし、ソケットはスケジューラの epoll / kqueue で待つようにした。examples/webserver を 1 接続 1 タスクで書き直し、hey 64 並列・ワーカー 4 で現行のイベントループと同等になった（4 コアのマシンに hey も同居、約 7.5〜7.8 万 req/s 対 7.4〜8.0 万 req/s）。スケジューラ 1 本でも、1 ワーカーのイベントループと同等（[ADR 0048](adr/0048-light-tasks.md)）。

**C4 決定的シミュレーションテスト**
- 内容: スケジューラと時刻・ネットワークをシード固定の模擬実装に差し替えて並行プログラムをテストする（FoundationDB/TigerBeetle 型）。ケイパビリティ設計（`Clock`・`Net` を引数で渡す）がそのまま差し替え口になる。
- 完了条件: `kei test --simulate --seed S` で同じシードなら同じインタリーブを再現。わざと競合のあるプロトコル実装のバグを 1 万シード以内で検出。
- 実装: `kei test PATH --simulate [-n N] [--seed S]` は、パッケージの `main` を、すべてのタスクがメインスレッド上のファイバーとして走るスケジューラでビルドし、シードごとに実行する。タスクがチャネル・`select`・タスクの開始と待ち合わせ・ソケット・時計に触れるたびに、シード付きの生成器が次に走るタスクを選ぶ。時刻は仮想で、走れるタスクがなくなると次の期限まで進む。`std/net` はプロセス内のネットワークになり、読み書きはランダムな長さで分かれる。`std/rand` と `std/crypto.random` はシードから作った値を返す。失敗は最小のシードと再現コマンドを添えて `K0402` で報告する。`tests/sim/race`（2 人の客による二重引き出し）はシード 0 で見つかり、修正版の `tests/sim/atomic` は 1 万シードすべてに合格する。std/http のサーバーとクライアントも、1 つのプロセスの中でシミュレーションできる（`tests/sim/http`、[ADR 0059](adr/0059-deterministic-simulation.md)、`tests/cases/sim.json`）。

### S 標準ライブラリ

方針: Kei で書けるものは Kei で書いて証明する。OS 境界だけを `extern` にし、信頼基盤に列挙する。API は Go の同名パッケージを参考に、`Result` で返す。

**N1 std/net・std/http（PR #2）** ✅
- 完了条件: PR #2 のマージ（証明付き HTTP/1.1 パーサ、イベントループ + プリフォーク、tests/cases/net.json）。

**S1 std/strings・std/bytes・std/fmt・std/strconv** ✅
- 内容: `split`・`trim`・`find`・`replace`・`Builder`、バイト列操作、書式化、`parse_int`/`format_int`。
- 完了条件: 全 `pub` 関数が proved（`parse_int(format_int(n)) == Ok(n)` の往復性を含む）。compiler/ の自前実装をこれらに置き換えても全テストが通る。
- 結果: `std/strings`・`std/strconv`・`std/fmt` の全関数を証明した（停止性・範囲安全性に加え、`format_int` の桁数、`quote` の出力に制御文字が含まれないこと、`split` の要素数などの契約を含む）。往復性（`parse_int(format_int(n)) == Ok(n)`、`unquote(quote(s)) == Ok(s)`、`join(split(s, sep), sep) == s`）は `tests/strings/props.kei` の PBT で確認しており、証明はしていない。`Str` はバイト列なので `std/bytes` は作らず `std/strings` に含めた。`Builder` は `s = s + t` がその場で追記されるため不要とした。`compiler/` の自前実装の置き換えは R2 まで保留（`compiler/` はジェネリクスと `Result` をまだ使えないため）。

**S2 std/time・std/rand・std/path・std/fs 拡張** ✅
- 内容: `Clock` ケイパビリティによる時刻・タイマー、`Rand`、パス操作（純粋・証明付き）、`stat`/`mkdir`/`remove`/`rename`。
- 完了条件: path の正規化が冪等であることを proved。fs 操作は extern + PBT。examples/wc 相当のツールで使われている。
- 結果: `std/path`・`std/fs`・`std/time`・`std/rand` を追加した（[ADR 0032](adr/0032-path-fs-time-rand.md)）。`clean` は「結果は常に正規形（`is_clean`）」と「正規形の入力はそのまま返る」を証明しており、冪等性はこの 2 つから導ける。元のパスと同じ場所を指すことは、Go の `path`・`time` との突き合わせ（`tests/stdref`）で確かめている。`std/fs` は種類付きの `fs.Error` を返し、PBT ではなく、実際のディレクトリに対するテスト（`tests/fs`）で確かめた。`examples/du` が `std/fs`・`std/path`・`std/time` を使う。

**S3 std/encoding** ✅
- 内容: `json`（Go の json/v2 と同じく、不正 UTF-8・重複キーは既定で拒否）、`base64`、`hex`、`utf8` 検証。
- 完了条件: JSON パーサが「受理したら整形式」「`encode` → `decode` の往復」を proved。JSONTestSuite の全ケースで期待どおりの受理/拒否。
- 結果: `std/json` を追加した（[ADR 0016](adr/0016-json-values-and-strict-parsing.md)。base64・hex・utf8 は S7 で実装済み）。全関数を `--strict` で証明したが、「受理したら整形式」と往復性は証明ではなく PBT と JSONTestSuite（318 ファイル、受理した文書はすべて往復で一致）で確かめている。配列経由の再帰を `spec fn` で書けるようになったら証明に移す。重複キーは意図して拒否する方針のため、`y_object_duplicated_key*` の 2 件は拒否する。数値はテキストのまま保持するため L5 を待たずに実装した。浮動小数点数への変換（`as_f64`）は L5 の後に追加する。

**S4 std/http の完成**
- 内容: ルーティング、ミドルウェア、keep-alive、chunked、タイムアウト、HTTP クライアント。
- 完了条件: h1spec 等の HTTP/1.1 準拠テストに合格。スローロリス等の負荷試験でワーカーが枯渇しない。JSON API の例題（CRUD）が std だけで書ける。
- 実装: ルーター `route`・`match_route`（`Matched(tag, captures)`・`NoRoute`・`NotAllowed(methods)`。タグはアプリケーションの列挙型で、`match` の網羅性で処理の書き忘れを防ぐ）と、ハンドラの中で呼ぶ補助関数 `security_headers`・`allow_origin`・`access_line`。h1spec は全 33 項目に合格し、同じ考え方による自前の 32 項目と、遅いクライアント 45 本の試験を、イベントループと 1 接続 1 タスクの両方で `tests/cases/net.json` に置いた。`examples/todo` の API をルーターで書き直した（[ADR 0056](adr/0056-http-router.md)）。

**S5 std/crypto と TLS**
- 内容: SHA-2・HMAC・乱数は HACL\* 系の検証済み C を同梱して `extern`。TLS は検証済み実装を選定して同梱（候補比較を本項の最初の成果物にする）。方式は [ADR 0006](adr/0006-tls-and-crypto-policy.md) に従う（TLS 1.3 と AEAD のみ、鍵交換は X25519MLKEM768 を既定とし、SHA-1 は拒否。P-256・RSA PKCS#1 v1.5 は証明書チェーンでは受け入れ、ハンドシェイクの署名では拒否する。[ADR 0019](adr/0019-certificate-chain-signatures.md)）。
- 完了条件: 既知ベクタ（NIST）で全一致。`https://` クライアントとサーバーが動く。TLS 1.2 以下や CBC スイートしか提示しない相手との接続が失敗することをテストで確認する。信頼基盤の一覧に出自（検証済みか否か）を明記。
- 進捗: 暗号プリミティブ（S5a）は完了。`std/crypto` に SHA-2・HMAC・HKDF・ChaCha20-Poly1305・X25519・Ed25519・OS の乱数が入り、HACL\* を同梱した（[ADR 0018](adr/0018-bundled-hacl-crypto.md)）。TLS は、ハンドシェイクとレコード層を Kei で書いて証明し、暗号は検証済み C を同梱する方式で進める。鍵スケジュールとレコード保護（S5b）、クライアントのハンドシェイク（S5c）も `std/tls` に実装済みで（[ADR 0021](adr/0021-tls-protocol-in-kei.md)）、Go の `crypto/tls` と相互接続できる。証明書チェーンの署名検証に使う ECDSA P-256・RSA-PSS・RSA PKCS#1 v1.5 も `std/crypto` に追加し、証明書の解析とチェーン検証は `std/x509` に実装済み（[ADR 0023](adr/0023-x509-validation.md)）。チェーン検証は TLS ハンドシェイクに組み込み済みで、`tls.dial` は信頼するルート（OS のルートストアを読む `system_roots` など）で検証して接続し、公開鍵を固定して信頼する `tls.dial_pinned` も備える。`std/http` の `fetch`・`get` も `https://` に対応した。サーバー側のハンドシェイク（`tls.identity`・`tls.accept`、Ed25519 と 3072 ビット以上の RSA-PSS で署名）も入った（[ADR 0025](adr/0025-tls-server.md)）。`std/http` のサーバーも `http.with_tls` で HTTPS を提供できる。残りの AES-GCM は、可搬な検証済み C 実装が見つからなかったため、出るまで保留する（[ADR 0026](adr/0026-hybrid-key-exchange.md)）。

**S6 耐量子暗号（PQC）とハイブリッド TLS**
- 内容: `std/crypto/mlkem`（FIPS 203、ML-KEM-768/1024）、`std/crypto/mldsa`（FIPS 204）、`std/crypto/slhdsa`（FIPS 205）。実装は形式検証済みのもの（ML-KEM は libcrux、ML-DSA は mldsa-native）を C で同梱して `extern` にし、API 側の契約（鍵・暗号文・署名の長さ、`decaps(encaps(pk)) の共有鍵一致` など）を Kei で書いて PBT で裏付ける。TLS は X25519MLKEM768 のハイブリッド鍵交換を既定で有効にする。秘密データを扱う関数は定数時間であることを要件にし、分岐・添字に秘密値を使うと警告する検査（秘密値の型 `Secret<T>` 案）を本項で設計する。
- 完了条件: NIST ACVP の既知ベクタで ML-KEM・ML-DSA・SLH-DSA の全ケースが一致。encaps/decaps・sign/verify の往復を PBT 10 万件。S5 の TLS で X25519MLKEM768 による接続が Go 1.27 の `crypto/tls` と相互接続できる。信頼基盤の一覧に各実装の出自と検証範囲を明記。
- 進捗: ML-KEM-768 と SHA3-256 を `std/crypto` に追加し、libcrux の検証済み C を同梱した。ML-KEM-768 は NIST の KAT 100 件と一致する。TLS の鍵交換は X25519MLKEM768 を優先する形になり、Go 1.24・1.27 の `crypto/tls` とクライアント・サーバーの両方で相互接続できる（[ADR 0026](adr/0026-hybrid-key-exchange.md)）。ML-KEM-1024 と ML-DSA（mldsa-native の C を同梱、44・65・87）も加え、NIST ACVP のベクタで提供するインターフェースの全ケースが一致する（[ADR 0061](adr/0061-ml-dsa-and-ml-kem-1024.md)）。SLH-DSA は、安定した検証済みの可搬な C 実装が出るまで保留する。秘密値の型 `Secret<T>` も入り、秘密値に依存する分岐・添字・比較・除算と、公開の場所への流出は、型検査で `K0241` になる（警告ではなくエラー）。公開は `declassify` で明示し、`kei cert` と `kei review` に載る。`std/crypto`・`std/tls`・`std/x509` の秘密はこの型に移した（[ADR 0064](adr/0064-secret-values.md)）。

**S7 std/encoding 先行分**（言語コアを待たずに書ける部分。JSON は S3 で）
- 内容: `std/encoding`（今の言語でバイト列は `Str`、1 バイトは 0〜255 の `Int`）に `hex`・`base64`（標準と URL セーフ）・`utf8` 検証・パーセントエンコーディング（RFC 3986）。復号は失敗を列挙型で返し、例外的な入力を黙って通さない（不正な文字・パディング・非最短の UTF-8・サロゲートは拒否）。
- 完了条件: 全 `pub` 関数が proved（符号化結果がアルファベットだけから成る、長さの式、復号が受理したら整形式、など）。`decode(encode(x)) == x` の往復を PBT で、RFC 4648 と RFC 3629 のテストベクタで全一致。S3・L5 の後に `Result`・`Bytes` へ移行する。

**S8 std/http の実用化**
- 内容: リクエストターゲットのパーセント復号、クエリのキー検索（`query_get`）、パスの正規化（`.`・`..`・重複 `/` の除去。ルートの外へ出ないことを証明）、静的ファイル配信（`file_response(root, path)`。正規化済みパスしか受け取らない API にして、ディレクトリトラバーサルを書けなくする。Content-Type の推定、HEAD、`index.html`）、パスのセグメント照合によるルータ補助。
- 完了条件: パス正規化の結果が `..` セグメントを含まず冪等であることを proved。トラバーサル（`/../etc/passwd`、`%2e%2e`、`%2f`、NUL）が tests/cases/net.json の E2E で全て 400/404。examples/webserver に静的ファイル配信を追加。

**S9 HTTP クライアント（平文 HTTP/1.1）**
- 内容: `std/net` の `dial`（タイムアウト付き接続）と、`std/http` の `parse_url`・`fetch`・`get`。1 接続 1 リクエスト（`Connection: close`）で、サイズ上限と全体のタイムアウトを守る。レスポンスはサーバーと同じ証明済みパーサで読む。並行との統合は C3、`https://` は S5。
- 完了条件: `std/http` 全体が proved のまま。`tests/cases/net.json` の E2E で、chunked・close 区切り・1xx 中間応答・204・Content-Length の重複・途中切断・不正なステータス行・タイムアウト・不正な URL・不正なメソッドを確認。

### D 開発体験

**D1 `kei fmt`**
- 内容: 唯一のスタイル。コメント保持（[ADR 0009](adr/0009-kei-fmt-token-layout.md): トークン列の空白だけを整え、改行位置は書き手に任せる）。
- 完了条件: リポジトリ内の全 `.kei` に適用して差分がなく（冪等）、適用前後で AST が一致。CI に `kei fmt --check`。
- 結果: Kei 製の `compiler/fmt` で実装し、全関数を証明済み。整形後に読み直してトークン列が一致しなければ書き換えない（K0120）。`tests/cases/fmt.json` で冪等性・AST の一致・インデントを消したファイルからの復元を全ファイルについて確認した。MCP ツール `kei_fmt` と CI の `kei fmt --check .` も追加した。

**D2 診断の改善と `kei fix`**
- 内容: ソース抜粋・下線・ラベル付きの診断、修正案を JSON の `fix`（パッチ）として出し、`kei fix` で適用。証明失敗時は「どの義務か」「反例の値」「実装を単純化する案」を短く。
- 完了条件: `tests/ui/` の全エラーが新形式。代表 20 エラーで `fix` が付き、適用後にエラーが消えることをテストで確認。
- 結果: 診断にソース行と下線を表示し、他の言語の書き方・綴りの誤り・`Io` の渡し忘れ・`decreases` の付け忘れなどに修正案（JSON の `fix`）を付けた。`kei fix` は修正案を 1 つずつ適用し、誤りが減らなければ元に戻す。綴りの候補が 2 つ以上あるときは修正案を付けない（[ADR 0027](adr/0027-diagnostics-and-kei-fix.md)）。`tests/fix` の 21 件で、適用結果が期待するファイルと完全に一致することを確認した。MCP ツール `kei_fix` も追加した。

**D3 `kei lsp` と VS Code 拡張**
- 内容: 診断、定義ジャンプ、ホバー（契約・保証レベル・反例）、保存時の増分検証（V2）。
- 完了条件: LSP の統合テスト（初期化・診断・ホバー・定義）が CI で通る。compiler/ を開いて保存してから診断が出るまで 1 秒以内。
- 実装: `kei lsp`（`src/lsp.rs`）は、ファイルを開いたときと保存したときに、`kei.mod` の下ならパッケージを、そうでなければファイル単体を、`kei verify` と同じ処理（検証キャッシュと反例の実行確認を含む）で解析し、診断を送る。ホバーは宣言と証明の状態を、定義へ移動は宣言とローカルの束縛を示し、`kei fix` の修正案をクイックフィックスとして出す。`compiler/check` のファイルを保存してから診断が出るまでローカルで約 0.2 秒。VS Code 拡張は `editors/vscode`（[ADR 0035](adr/0035-language-server.md)、`tests/cases/lsp.json`）。

**D4 `kei doc` とチュートリアル**
- 完了条件: std の全 `pub` について契約付きの HTML/Markdown が生成される。「Kei by Example」がすべて CI で検証・実行される。
- 実装: `kei doc [PATH...] [--html] [--private] [-o DIR [--check]]`。ページを作るのは Kei 製の `compiler/doc`（全関数を証明済み、`keifront --doc` から実行）で、宣言を書かれたとおりに示す。関数は本体の手前まで（シグネチャと `requires`・`ensures`・`decreases`）、型・`spec fn`・本体が `return` 1 つの関数・プロトコルは全体を示し、直前のコメントを説明として添える。std の 20 パッケージのページを `docs/api` に置き、`tests/cases/doc.json` が全 `pub` 宣言と契約の各行がページにあること、置いたページが最新であることを確かめる。チュートリアルは `docs/by-example` の 20 本で、同じテストが各プログラムを `--strict` で証明・テスト・ビルドし、出力が末尾の `// Output:` と一致することを確かめる（[ADR 0049](adr/0049-kei-doc.md)）。

**D5 インストール体験**
- 内容: Z3 を同梱（または静的リンク）した単一配布物、`install.sh`、Homebrew。
- 完了条件: 素の macOS / Linux コンテナで 1 コマンドのインストール後、`kei run examples/hello.kei` と `kei verify examples/verified.kei` が通る（CI で確認）。
- 実装: 配布物 `kei-VERSION-TARGET.tar.gz` に `bin/kei`、`libexec/kei/z3`（Z3）、`libexec/kei/zig/`（Zig）とそのライセンスを入れる。Z3 と Zig は PyPI の wheel から取り、版を固定し、PyPI が公開する SHA-256 で確かめる（`tools/package.py`）。`kei` は `KEI_Z3`・`KEI_CC` がなければ自分の隣の Z3 と Zig を PATH のものより先に使う。`install.sh` は OS と CPU を判定し、配布物を取得して SHA-256 を確かめ、`~/.kei/install` に展開して `~/.local/bin/kei` にリンクする。CI の `install` ジョブは、配布物を作って素の `ubuntu:24.04` コンテナと、PATH を `/usr/bin:/bin` だけにした macOS でインストールし、`kei run examples/hello.kei` と `kei verify examples/verified.kei` を実行する（`tools/try-install.sh`）。リリースのワークフローは対象ごとに同じ確認をし、Homebrew の formula `kei.rb` を添付する。Homebrew の tap リポジトリは未作成（[ADR 0051](adr/0051-release-archives.md)）。

### X AI 統合

**X1 `kei mcp` とエージェント向け手引き**
- 内容: MCP サーバ（stdio）で `check`・`verify`・`test`・`explain`・`cert`・`build` をツールとして公開。応答は既存の `--json` と同じ構造。リポジトリに `AGENTS.md`（Kei を書くエージェント向けの短い手引き）。
- 完了条件: MCP の統合テスト（initialize → tools/list → verify の呼び出し → 反例付き応答）が CI で通る。README に Claude Code 等からの設定例。

**X2 反例 → 回帰テスト**
- 内容: SMT の反例を具体的な入力として実行し、実際に契約違反が起きることを確認してから「バグ」と報告する。確認できた反例は縮小して `tests/regressions/` に自動保存し、以後 `kei test` で必ず再実行。実行で再現しないもの（ループ不変条件の弱さ等による偽反例）は「証明できないだけ」と区別して報告。
- 完了条件: `examples/bugs.kei` の全バグで反例が実行確認付きで出る。偽反例の例（不変条件不足）では区別された診断が出る。
- 実装: `kei verify` は `K0301` の出た関数を実行時検査付きで動かし（反例の入口での引数 `inputs` を単独で実行してから PBT を行う）、診断の `replay` に `reproduced`（`by: counterexample` / `testing`）・`not_reproduced`・`not_run` を記録する。`--save-regressions` で再現した入力を `kei.regressions.json`（単一ファイルは `NAME.regressions.json`）に追記し、`kei test` が最初に実行する。既定で書き込まないのは、検証のたびにリポジトリを変えないため（[ADR 0024](adr/0024-replay-counterexamples.md)、`tests/cases/replay.json`）。

**X3 `kei spec` と skills**
- 内容: 言語仕様全文を LLM のコンテキストに載る形で出力。よくある証明パターン（ループ不変条件、オーバーフロー回避等）を短い例集として同梱。
- 完了条件: `kei spec` の出力が 30k トークン以内で、全コード片が `kei check` を通る（CI）。
- 実装: 英語の仕様 `docs/spec/kei.md` と証明パターン集 `docs/spec/patterns/*.kei`（11 個）を `kei` に埋め込み、`kei spec` で出力する。MCP リソース `kei://spec`、エージェント用 skill（`kei spec --skill`）も加えた。`tests/cases/spec.json` は、コード片 31 個がすべて `kei verify --strict` で証明されること（完了条件より強い）、キーワード・診断コード・std パッケージがすべて本文にあること、多めに数えた見積もりで 3 万トークン以下（現在約 2 万）であることを確かめる（[ADR 0037](adr/0037-kei-spec-for-models.md)）。

**X4 Kei 版 vericoding ベンチ**
- 内容: 仕様（契約）だけを与えて実装と証明を AI に書かせる課題 50 問（配列・文字列・構造体・再帰・並行を含む）。採点は `kei verify` + `kei test`。
- 完了条件: `bench/ai/` に課題と採点スクリプト。少なくとも 1 つのモデルで成功率を記録し、診断改善（D2・X2）の前後比較に使う。
- 実装: 参照解つきの課題 50 問を `bench/ai/tasks/` に置き、すべて `kei verify --strict` で証明済み。`bench/ai/score.py` が参照解からプロンプト（本体・補助関数・補題を消したもの）を作り、答えを `kei cert --strict` の証明書で採点する。契約を弱めた答え、与えた定義を変えた答え、証明が通らない答えは落ちる。Claude Sonnet 5.5 による 10 問のパイロットは 10 問すべて合格（8 問は最初の検証で合格）で、結果は `bench/ai/results/` にある。その後、モデルを動かす `bench/ai/run.py` を加え、50 問すべてを Claude Opus 5.5 と 5.6 で計測した。どちらも全問合格し（49 問は最初の検証で合格）、易しすぎて差が測れなかったので、証明の長い 32 問を `bench/ai/hard/` に足した（[ADR 0119](adr/0119-running-models-on-the-benchmark.md)）。診断改善の前後比較は今後の課題（[ADR 0041](adr/0041-vericoding-benchmark.md)）。

**X5 仕様凍結ワークフロー**
- 内容: `kei spec-lock` が公開 API の契約・型・エフェクトのハッシュを `kei.spec` に記録。以後 `kei verify` は契約の変更を検出して「人間レビューが必要な差分」として出す。エージェントは実装だけを変えられる。
- 完了条件: 契約を弱めた変更が CI で必ず検出される。X4 のベンチを凍結モードで走らせ、契約改変による「見かけの成功」が 0 件。
- 実装: `kei spec-lock` が公開関数の契約（引数の名前を含む）・公開の `spec fn` と型・`property`・`example`・プロトコルと、それらが名指す定義と型を推移的に `kei.spec` に記録する。記録がある間は、パッケージを読み込むすべてのコマンドと LSP が食い違いで止まる（`K0604`）。`decreases`・private な補助関数・補題は自由に変えられる。凍結の更新は人が `kei spec-lock` を実行し直すことで行い、MCP には提供しない。`kei review` は記録の変更を常に「Read these」に挙げ、`kei cert --diff` は記録の削除で失敗する。ベンチの凍結モード（`score.py --frozen`）では、契約を弱める・定義を変える・非公開にする答えがすべて `K0604` で落ち、参照解 50 問とパイロットの答え 10 問はすべて合格する（[ADR 0042](adr/0042-frozen-contracts.md)）。

**X6 不変条件・補題の候補提示**
- 内容: PBT の実行トレースから不変条件の候補を推論（Daikon 型）し、Z3 で確かめてから提示する。証明が通らないとき、診断に候補を添える。
- 完了条件: ループ不変条件を外した examples/ の 10 関数のうち 7 つ以上で、正しい候補が提示される。
- 実装: `kei verify` が、ループを含む関数の証明に失敗すると候補を探す。ひな型（上下関係・定数倍・配列の先頭と末尾・書き込んだ部分・上限をカウンタに置き換えた `ensures`）から候補を作り、別のハーネスで集めたループ先頭の状態に反するものを捨て、Houdini 方式で検証器が成り立つと示したものだけを最小化して示す。関数が証明できるようになるときは `invariant` 行を挿入する `fix` を付ける。10 関数すべてで証明を取り戻す候補が出る（[ADR 0043](adr/0043-invariant-candidates.md)、`tests/cases/infer.json`）。補題の候補は今後の課題。

**X8 `kei review`（人が読むべき変更の提示）**
- 内容: base との差分を、人が読むべき変更（インタフェースの契約の変更・追加・削除、契約が参照する `spec fn` の定義変更、保証の低下、逃げ道・`extern` の追加、証明されていない変更）と、機械が保証した変更（契約が変わっていない証明済みの実装変更、証明済みの補助関数）に分けて示す。AI が出す PR で、人の注意を仕様に集中させる。
- 完了条件: `kei review --markdown` が PR にそのまま貼れる形で出力され、CI が PR ごとにコメントを更新する。定義の変更は、文面が変わっていない契約にも影響として表示される（`tests/cases/review.json`、[ADR 0011](adr/0011-kei-review-what-humans-read.md)）。

**X7 `example` 宣言（受け入れ例）**
- 内容: `example withdraw_rejects_overdraft { given ... when ... then ... }` のように、要求の具体例を契約の隣に書く。`kei verify` は例が契約と矛盾しないこと（例が `requires` を満たし、`ensures` から結果が導けること）を証明し、`kei test` は例を実行する。例は「仕様が要求を表しているか」を人間が読んで確かめる入口になる。
- 完了条件: examples/bank.kei に例を 5 つ書き、契約と矛盾する例はエラー（反例付き）になる。`kei cert` に関数ごとの例の数が出る。
- 実装: 構文は given/when/then の語を足さず、`example 名前 { 文... }` とした（入力を作る文、呼び出し、`assert`）。呼び出しと `assert` のない例は K0230。検証は通常の呼び出し側と同じモジュラー検証で、失敗した `assert` については、契約が許すどの結果も満たさない（矛盾）か、別の結果も許す（契約が決めていない）かを追加の問い合わせで区別し、例を実行した結果（コードが例と一致するか）を添える。`kei test` は各例を 1 回実行し、`kei cert` に関数ごとの `examples` を加えた。examples/bank.kei に `withdraw`・`transfer` と例 5 つを加え、`credit` の契約を例が決まるところまで強めた（[ADR 0038](adr/0038-acceptance-examples.md)、`tests/cases/example.json`）。

### 見直しで見つけた項目（コンセプト点検）

設計の軸（ADR 0005）に照らして全体を見直したときに見つけた項目。`kei review` の判定は ADR 0053 で直した。残りの項目をここに挙げる。

- **X9**: ADR 0053 で、契約が結果を決めない本体変更は人が読む側に入るようになった。次に、変更した関数を呼ぶ `example` を新旧の本体で実行し、PBT の入力でも新旧を比べて、最初に違いが出る入力（`fee(500): 5 → 10`）を添える。違いが見つからないことは保証ではないため、読む側からは外さない。
  - 実装: 契約が結果を決めていない関数（`behavior_open`・`helper_open`）について、`kei review` が新旧のツリーでテストハーネスを出力モード（`--outputs`）で動かす。補助関数では、そこに届く関数も比べる。入力は、新しい `example` の中で全引数がスカラーリテラルの呼び出し、次に固定した種の乱数 500 件で、新旧とも同じ入力を使う。最初に違った入力（違いがなければ同じだった入力の数）を注記と JSON の `outputs` に示す（[ADR 0065](adr/0065-review-runs-old-and-new-bodies.md)、`tests/cases/review.json`）。
- **V11**: action と actor の証明は、プロトコルの不変条件を前提にしている。しかしその前提は、有界の探索（既定の深さ 10）でしか確かめていない。そこで `P@init` と各 action の `ensures` に不変条件を入れて帰納的な証明を試み、通れば proved とする。通らなければ、証明書と `kei review` に「深さ N までの保証」（`complete` かどうかも）として示す。`--depth`・`--sequences` を既定より下げることは逃げ道として `escapes` に記録し、`--strict` で拒否する。
- **V12**: `decreases *` の関数は `ensures false` を証明でき、呼び出しより後のコードが空虚に証明される。K0305 は自明な `ensures` しか見ないので、`kei verify --spec-check` に「`requires` と `ensures` を同時に満たす値があるか」の検査を加え、満たせなければエラーにする。信頼する `extern` の契約にも同じ検査をかける。
- **S10**: std/http の公開関数 12 個と std/tls の 8 個が `Io` を受け取る。そのため http を使う関数は全権限を持ち、「どの外界に触るかがシグネチャで分かる」が崩れている。`Net`・`Clock`・`Proc` を複数の引数として受け取る形に狭める。あわせて、`main` 以外で `Io` を受け取る関数を `kei review` の対象にする。
- **L9**: 同じことを書く方法が 2 つある。`net.now_ms`・`net.unix_time` を std/time に寄せ、L7 で `U64` に `<` が使えるようになった後は `u64_lt`・`u64_le` を廃止する。移行は `kei fix` のパッチで行う。
- **D6**: `docs/02-concept.md` が、廃止したエフェクト行 `/ {async, net}`、`|r|` 形式のラムダ、メソッド呼び出しの `.map` などを使い、ADR 0028・0029・0031 と食い違っている。ADR 0048 と CHANGELOG は存在しない `time.sleep_ms` を参照している。概念文書を今の言語に合わせ、文書中の Kei のコード例を `kei check` にかけるテストを加える。
- **D7**: `K0229` 1 つで、スコープ・タスク・チャネルの 6 種類ほどの誤用を表している。機械可読の原則に合わせ、番号は変えずに、診断の JSON に安定した `reason` の列挙を加える。

### 外部レビューで見つけた項目

別の AI に Kei を評価してもらったときの指摘（契約の記述負担、ソルバーの揺れ、信頼基盤、ベンチの偏り）を、今のコードと CI に照らして項目にした。紹介ページの数値が古く、ベンチの一部しか載せていなかった点は、ベンチの CI がページのグラフも書き直すようにして直した。

**V13 証明の判定を機械の速さに依存させない**
- 背景: 義務の打ち切りは実時間のタイムアウト（Z3 の `:timeout`）で、速い機械で証明できた関数が、遅い CI ランナーでは `unknown` になりうる。実際に、CI ランナーはローカルの 2〜3 倍遅く、文字列の量化子を含む事後条件が CI でだけ `unknown` になったことがある。V1 の週次ジョブは揺れを測るが、PR ごとの CI では測っていない。
- 内容: CI で使う Z3 の版を固定し、証明書に版を記録する。打ち切りを Z3 の資源上限（`rlimit`）で決め、同じ版の Z3 ならどの機械でも同じ判定になるようにする。`rlimit` の既定値は、今の義務が使っている資源を計測してから決める。実時間のタイムアウトは暴走を止める上限としてだけ残す。PR の CI では、変更した関数だけに `--stability 3` をかける（週次は今の 5 のまま）。
- 完了条件: `compiler/...` と証明対象の std を、ローカルと CI ランナーで検証して、全関数の判定と証明できた義務の数が一致する。既定の上限の決め方と、上限を上げることを逃げ道として `escapes` に記録する扱いを ADR に書く。
- 結果: まず、義務ごとに Z3 が使う資源量を std と `compiler/...` の全パッケージで計測した（最大は約 67 万）。tests・examples・ベンチの課題も含めると、最大は非線形の整数演算で約 620 万、浮動小数点で約 1 億 600 万だった（浮動小数点は Z3 がビットに展開して解くため、資源の 1 単位が軽い）。そのうえで、すべての問い合わせを資源上限（`rlimit`）で打ち切るようにした。上限は `--timeout` の 1 ミリ秒あたり 1000 で、既定は 1000 万になる。浮動小数点の項を含む問い合わせはその 30 倍（既定 3 億）とする。実時間の上限は `--timeout` の 10 倍で、暴走を止めるためだけに使う。std と `compiler/...` の 26 パッケージで、判定と証明できた義務の数が従来と一致し、1 コアに絞って負荷をかけた遅い環境でも同じ結果になった。CI の Z3 は 5.5.0 に固定し、証明書に Z3 の版（`solver_version`）と上限（`solver_rlimit`）を記録する。PR の CI では、変更したパッケージに `--stability 3` をかける。上限を上げる `--timeout` は、これまでどおり逃げ道 `timeout_raised` として記録する（[ADR 0088](adr/0088-solver-resource-limit.md)）。

**V14 「ほかは変わらない」を 1 行で書ける仕様の更新式**
- 背景: `examples/bank.kei` の `credit` は `ensures` が 5 本あり、そのうち 4 本は「対象の口座以外は変わらない」という枠条件である。人が読む量が増えるうえ、書き忘れると弱い契約のまま証明が通る。
- 内容: 仕様の中で、値の一部だけを変えた新しい値を表す更新式を加え、`ensures result == b with { accounts[i].balance = b.accounts[i].balance + amt }` のように 1 本で書けるようにする。構文は追加だけにとどめ（[互換性ポリシー](07-compatibility.md)）、書き方を 1 つに保つため、既存の書き方との使い分けとコードでも使えるかどうかを ADR で決める。
- 完了条件: `examples/bank.kei` の `credit` と `withdraw` の `ensures` がそれぞれ 2 本以内になり、`--spec-check` の変異の検出率が下がらない。
- 着手の条件: V15 で std の枠条件がどれだけ弱いかを計測し、更新式で書き忘れが減る見込みがあれば取る。
- 方針（Astra 6.3 への相談の結論）: 更新式は、仕様とコードの両方で使える式にする。仕様から複数文の関数を呼べない `K0208` は維持し、理由を「本体が式でない」と「副作用がある」で分けて示す。配列の総和を保つ証明で毎回書いている補題（1 要素を変えたときの総和）は、`[Int]` 用の仕様関数と補題として std に置く。
- 結果: `b with { accounts[i].balance = v, ... }` を加えた。`b` のうち並べた場所だけを左から順に置き換えた新しい値で、仕様とコードの両方で使える。変数を書き換えるときは代入を、新しい値が要るときは `with` を使う。`with` は予約語にしない。証明では構造体の構築子と配列の `store` の項になり、添字は範囲の義務、置き換える値は型の義務になる。`examples/bank.kei` の `ensures` は `credit` が 5 本から 1 本、`withdraw` が 6 本から 2 本になり、変異体は引き続きすべて検出される。`K0208` に理由 `not_expression_body` を加え、`std/arrays` に総和の仕様関数 `sum_to` と補題 `sum_to_with` を置いた（[ADR 0092](adr/0092-update-expressions.md)）。

**V15 仕様の強さを CI で追う**
- 背景: `--spec-check` はあるが、CI では動かしていない。弱い契約のまま証明が通る関数がどれだけあるかを、std についても数値で示せていない（ADR 0022 では `std/strmap` に生き残る変異体が見つかったまま）。
- 内容: 週次のジョブで、証明対象の std と `compiler/...` に `--spec-check` をかけ、関数ごとの `spec_strength` と生き残った変異体の数を記録する。生き残った変異体の数は変異の作り方でも増減するので、増えただけでは失敗にせず、差分を `kei review` と同じく人が読む材料にする。失敗にするのは、満たせない契約（K0304・V12）と、わざと誤らせた既知の実装が証明できてしまう場合にする。`keilang/template` の CI にも入れる。`std/strmap` の弱い契約を強める。引数に関係なく `ensures` だけから従う `assert` しか持たない `example` を、契約を言い直しているだけとみなして警告する（実行するだけの例を加えるかもここで決める）。
- 完了条件: 週次ジョブが動き、std の `spec_strength` の分布を README に載せる。既知の誤った実装の一覧（`tests/` に置く）がすべて証明に失敗することを CI で確かめる。
- 結果: std を測ると、変異体の約 3 分の 2 が高速パスで決まらず、強さの判定として意味をなさなかった。そこで、決まらなかった契約の義務を厳密パスで問い直すようにした。週次ジョブ `spec-strength.yml` が証明済みの std と `compiler/...` を測り、関数ごとの結果を `docs/spec-strength.md` に、分布を README に書く。生き残った変異体は失敗にせず、報告の差分として人が読む。`tests/wrong/` にわざと誤らせた std の実装 9 件を置き、どれも証明に失敗することを通常の CI で確かめる。そのために `index`・`last_index`・`count`・`split`・`gcd`・`clamp` の契約を強めた。`std/strmap` で生き残った変異体は、どれも性能のための定数などで元と同じ動作をするため、契約は変えていない。`ensures` から引数によらず従う `assert` しかない `example` は `K0309` で警告する。実行するだけの例（証明しない例）は加えない。`keilang/template` への組み込みは別のリポジトリの変更として行う（[ADR 0089](adr/0089-tracking-contract-strength.md)）。

**X15 人が読むべき箇所を PR 上で要約して示す**
- 背景: `kei review` は人が読むべき箇所を挙げるが、PR によっては数十件になり、差分と機械の判定をそのまま並べるだけでは読む人の負担が大きい。X13 で、検証器・seed・CI などの変更は人のラベル `human-approved` を待つようになったので、その人が短時間で正しく判断できる材料が要る。
- 内容: リポジトリにエージェント向けのスキル（`kei review --json` を読んで要約する手順書）を置く。要約は PR ごとに「何が変わり、どこを読めばよく、何は機械が確かめたか」を短くまとめ、各文は元の項目（関数名・契約の差分）を指す。項目のない主張は書かない。要約は判断の材料で、承認の代わりにしない。スキルは要約を確認カードとして人に示し、人が確認ボタンを押したときだけ、承認の記録として X13 のラベル `human-approved` を付ける。AI が自分の判断でラベルを付けることはない。新しい push でラベルが外れたら、要約を作り直して確認し直す。同じ要約を PR の `kei review` コメントの先頭にも置く。
- 完了条件: 人の承認を求める PR で、スキルが要約と確認カードを出し、押すとラベルが付き、push で外れる。要約が元の項目をすべて参照していることを機械で確かめる。
- 結果: `kei review` の項目に ID（`A1`…・`R1`…）を付け、`kei review --summary FILE` が要約を先頭に置いて、すべての ID を引いているかを示すようにした（`--require-summary` を付ければ、引き漏れで終了コード 4 になる）。CI は PR の説明にある要約をコメントの先頭に置く。要約の中の `<!--` は崩し、CI の読む行を足せないようにした。スキル `.claude/skills/kei-review-summary` が要約を書いて確認カードで示し、人が承認を選んだときだけラベルを付ける。スキルの変更は種類 `ci` として人の承認が要る（[ADR 0093](adr/0093-review-summary-card.md)）。

**D13 試用で残った 3 点を直す**
- 背景: 外部の試用（Muse の 2 回目）で、前回の指摘はほぼ直っていたが、次の 3 点が残った。
- 内容: (a) `main` のシグネチャの誤り（`K0211`）に fix が付いても、同じ関数にほかの誤りがあると `kei fix` は「誤りが減らない」として当てない。fix が対象とする診断が消え、誤りの総数が増えなければ当てる。(b) 反例が後ろの `ensures` を破るときも、失敗箇所が最初の `ensures` の行を指してしまう。破った `ensures` の行を示す。(c) `install.sh` は `KEI_VERSION` がないと GitHub API で最新版を調べるが、API が 403 を返すと手がかりなく止まる。そのときは `KEI_VERSION` を指定して再実行する方法を示す。
- 完了条件: 3 点それぞれを再現するテストが通る。
- 結果: (a) `main` の fix は結果型も取り除き、`con.println(x)` には `println(con, x)` への fix を付けた。試用の例では 2 つの fix が当たり、残るのは `return 0` の誤り 1 つになる。(b) 反例が実行で前の `ensures` に先に当たるときは、状態は `reproduced` のまま、止まった行と、直した後に検証し直す行を示す。(c) `install.sh` は最新版を releases のフィード（`releases.atom`）から調べ、取れなければ API を試し、どちらも失敗したら `KEI_VERSION` を指定する方法を示す。テストは `tests/cases/d13.json`。

**D14 どんな名前を付けても壊れないようにする**
- 背景: `result` という変数や `int` というフィールドを使うと、検査と証明は通るのに、ビルドで失敗した（K0501）。`std/arrays` を使うプログラムは、`f` という関数を宣言しただけでエラーになった。`__place` で始まる変数では、証明済みの契約が実行時に成り立たないことがあった。どれも書き手には理由が分からず、名前を自由に選ぶ AI ではいつでも起こりうる。
- 内容: コンパイラが作る名前を、利用者が書けない名前にする。生成する C の名前を種類ごとに分け、C の予約語やマクロとぶつからないようにする。インポートしたパッケージの中の名前が、プログラムの宣言に影響されないようにする。
- 完了条件: C・システムのヘッダー・コンパイラのどれかで意味を持つ名前を、すべての役割（変数・引数・フィールド・関数・型・バリアント・スコープ）で使うプログラムが、検査・証明・実行・シミュレーション・性質テストを通る。
- 結果: コンパイラが作る変数と型の名前には `$` を入れ、C の名前は最初の `_` までで種類を表すようにした。C の名前から元の名前を読み戻せるので、反例や実行時エラーの文にはいつも Kei の名前が出る。`Option<Int>` などを受け取る関数の反例も、実行して確かめられるようになった。`tests/names/` のプログラムで、すべての役割を確かめる（[ADR 0103](adr/0103-names-of-the-compiler.md)）。

**D15 `kei test` が、判定できない入力で正しい関数を失敗にしないようにする**
- 背景: 証明済みの正しい関数が、`kei test` では失敗することがあった。契約の計算が 64 ビットを超える入力や、型の `where` を満たさない入力を、失敗と数えていたためである。終わらない入力が 1 つあると、その関数のそれまでの結果も失われた。
- 内容: 契約が正しいかどうかを判定できない入力は、失敗にも成功にも数えない。理由ごとに数を表示して、次の入力へ進む。`kei verify` が反例を動かすときも、同じ規則を使う。
- 完了条件: std と `compiler/` で、途中で打ち切られる関数がない。正しい関数が、判定できない入力のために失敗しない。
- 結果: 完了条件を満たした。打ち切られる関数は 24 個から 0 になり、44 パッケージの `kei test` にかかる時間は約 3 割減った（[ADR 0120](adr/0120-inputs-that-say-nothing.md)）。

**D16 AI の答えで見つかった小さなつまずきを直す**
- 背景: AI ベンチの答えを調べると、コードの考え方は正しいのに、書き方の細かい違いで止まっているものがあった。(a) `spec fn` の本体に結果の型が伝わらず、`return None` や、最初の腕が `None` や `[]` の `match` が「型が決まらない」（`K0219`・`K0202`）になる。ふつうの関数なら同じ書き方が通る。(b) `_` が普通の名前なので、`let _` や `Node(_, v, _)` のように 2 回書くと名前の重複（`K0205`）になり、`for _` を入れ子にすると外側のループの変数に代入したと言われる（`K0203`）。(c) 反例の `enum` の値が `std/core.Some<Int>(3)` のように、プログラムには書けない形で表示される。
- 内容: (a) `spec fn` の本体を、結果の型を期待して検査する。(b) 変数の `_` は名前ではなく、使わない値の印とする（[ADR 0127](adr/0127-underscore-is-no-name.md)）。何度でも書け、値は読めない。(c) 反例の構造体と `enum` の値を、プログラムに書くとおりの名前で表示する。
- 完了条件: 3 点それぞれのテスト（`tests/d16/`）が通る。
- 結果: 完了条件を満たした。`_` の値を読むコードは、これまで通っていたが、エラーになる。

**D17 道具の使い勝手を直す**
- 背景: CSV の集計、JSON の設定ファイル、HTTP クライアントを Kei で書いてみると、言語より先に道具でつまずいた。(a) `kei run` でプログラムに引数を渡せない。(b) `kei verify` が、使った標準ライブラリの証明済みの関数まで毎回 1 行ずつ並べ、数行のプログラムでも 150 行近い表示になる。(c) `min(a, b)` と書くと「`main` の間違いではないか」という修正案が出る。
- 内容: (a) `kei run PATH -- 引数` で渡す（[ADR 0129](adr/0129-arguments-after-two-dashes.md)）。(b) 証明できた関数のうち、読み込んだパッケージのものは数だけを出す。証明できなかった関数はすべて出し、`--json` は変えない。(c) 標準ライブラリの 1 つのパッケージだけにある関数なら、`import` を足してパッケージ名を付ける修正案を出す。2 つ以上にあるときは、どれを使うかを書き手に選んでもらうため、候補をヒントに並べる。
- 完了条件: 3 点それぞれのテスト（`tests/d17/`、`tests/fix/stdfn.*`）が通る。
- 結果: 完了条件を満たした。

**L11 `break` と `continue`**
- 背景: ループの途中で抜ける方法が `return` しかない。ループのあとにも続きがあると、関数を分けるか、終わったことを表す変数を条件と不変条件に足すことになる。
- 内容: `break` と `continue` を入れる（[ADR 0130](adr/0130-break-and-continue.md)）。ループの後の状態は、条件が偽になった場合と、`break` で抜けた場合の両方で証明する。`continue` の場所では、不変条件と `decreases` を証明する。ループの外に書くと `K0243`、後に続くコードがあると構文エラーになる。
- 完了条件: `break`・`continue` を含む関数が証明でき、値の解放漏れなしに動く。間違った主張が証明されない（`tests/l11/`）。使わないプログラムの証明と C は変わらない。
- 結果: 完了条件を満たした。

**L12 構造体の `where`**
- 背景: 2 つ以上のフィールドにまたがる条件を型に書けない。標準ライブラリのマップは、正しく動くための条件 `ok(m)` をすべての関数の `requires` と `ensures` に持ち、マップを使う側も、引数の `requires` とループの `invariant` に同じ 1 行を書いていた。リポジトリの中だけで 82 か所ある。
- 内容: `struct S { .. } where P` と書けるようにする（[ADR 0131](adr/0131-where-on-structs.md)）。値が `S` として使われる所で `P` を証明し、受け取った側では事実として使う。変数のフィールドを続けて変える間は崩れていてよい。`P` が自分自身を前提にする書き方は `K0244` になる。標準ライブラリのマップの `requires ok(m)` を消し、条件を型に移す。
- 完了条件: マップを使うプログラムが、マップについての契約を 1 つも書かずに証明できる。間違った主張が証明されない（`tests/sound/struct_where.kei`、`tests/l12/`）。`ok(m)` を書いた今までのプログラムも証明できる。証明の時間は延びない。
- 結果: 完了条件を満たした。

**L13 自分の型と JSON の相互変換**
- 背景: JSON を構造体に読むには、1 フィールドずつ取り出して種類を確かめる関数を手で書く。同じ設定ファイルを読むプログラムが、Go では 29 行、Kei では 81 行になる。キーのつづりの間違いや、範囲の確認漏れも見つけられない。
- 内容: 構造体と列挙型に `Json` を宣言できるようにする（[ADR 0133](adr/0133-json-of-your-own-types.md)）。`let c: Config = json.decode(text)?` で読み、`json.encode(c)` で書く。変換の関数はコンパイラが Kei のソースとして書くので、手で書いた関数と同じように証明とテストの対象になる。
- 完了条件: 読んだ値が型の `where` を満たすことを証明する。書いて読むと元の値に戻る。エラーは、JSON の中の場所を示す。変換できない型は、宣言した所で誤りになる（`tests/l13/`）。
- 結果: 完了条件を満たした。設定ファイルを読むプログラムは 16 行になった。

**L14 型から JSON Schema を作る**
- 背景: コマンドの引数の解釈、AI のモデルに渡す道具の定義、OpenAPI 文書は、どれも型の形を必要とする。手で書くと、型を変えたときにずれる。
- 内容: `Json` を宣言した型から、JSON Schema を作る `json.schema` を加える（[ADR 0134](adr/0134-schema-of-a-type.md)）。説明は宣言の前のコメントから、範囲は型の `where` から取る。
- 完了条件: 型が読む値は、必ずスキーマに合う。スキーマは標準の検証ライブラリで使える（`tests/l14/`）。
- 結果: 完了条件を満たした。

**S13 コマンドの引数を構造体に読む**
- 背景: Go の利用者がいちばん多く作るのはコマンドである。Kei では、引数を 1 つずつ調べて数に直し、範囲を確かめ、使い方の文を書く必要があった。
- 内容: `std/cli` を加える（[ADR 0135](adr/0135-arguments-as-a-struct.md)）。引数を表す構造体を書くと、`cli.parse` がその値を返す。渡し方は型で決まり、`--help` の文は型とコメントから作る。`todo add` のようなコマンドは列挙型で書く。
- 完了条件: 返した値が型の `where` を満たすことを証明する。間違いは、直す所を 1 行で言う。`--help` の文を手で書かない（`tests/s13/`）。
- 結果: 完了条件を満たした。

**S14 ログ**
- 背景: 動き続けるプログラムは、起きたことを記録する。文字列をつなげて書くと、あとから値で探せず、外から来た値に改行が混ざると偽の記録を作られる。
- 内容: `std/log` を加える（[ADR 0136](adr/0136-one-line-for-each-event.md)）。`log.info(io, l, "listening", [log.field("port", p)])` のように、名前つきの値を渡す。
- 完了条件: どんな値を渡しても、1 つの出来事が 1 行になることを証明する。`Secret` の値は渡せない（`tests/s14/`）。
- 結果: 完了条件を満たした。

**S15 ファイルを 1 行ずつ読む**
- 背景: `fs.read` はファイル全体をメモリーに読む。ログやデータのような大きなファイルを、少しずつ読む方法がなかった。
- 内容: `fs.lines(path)` と `fs.next_line(io, &ls)`、位置を指定して読む `fs.read_at` を加える（[ADR 0137](adr/0137-reading-a-file-by-lines.md)）。
- 完了条件: メモリーは 1 行分だけ使う。閉じ忘れが起きない。パイプも読める（`tests/s15/`）。
- 結果: 完了条件を満たした。88 MB・300 万行のファイルを約 0.22 秒で読む（Go の `bufio.Scanner` は約 0.17 秒）。

**L15 書く手間の多かった繰り返しと呼び出し**
- 背景: `std/cli` や `std/log` を書くと、同じ手間が何度も出た。配列は番号で回すしかなく、`f(&x)` の結果は、いったん `let` で受けてからでないと `?` も `match` も書けない。`while true` のあとには、動くことのない `return` が要る。
- 内容: `for x in xs` と `for i, x in xs`（[ADR 0138](adr/0138-loops-over-arrays.md)）、`return`・`if`・`match` の値と `?` の前に書ける `f(&x)`（[ADR 0139](adr/0139-calls-that-change-a-variable.md)）を加える。`break` のない `while true` は、`return` と同じく、ブロックの終わりとして認める。
- 完了条件: どの書き方も、これまでの書き方に展開する。検証器の規則は変えない（`tests/l15/`）。
- 結果: 完了条件を満たした。

**L16 何も書かなくてよいループ**
- 背景: 個数を数えるだけのループにも、変数の範囲を述べる不変条件と `decreases` が要った。どれも本体を見れば分かることで、忘れると、関係のなさそうなオーバーフローの誤りになる。
- 内容: 変数が定数ずつ変わること、配列の長さ、条件が止める値を、検証器が本体から読み取る。`decreases` がなければ、条件の比較から作って証明する（[ADR 0140](adr/0140-what-a-loop-shows.md)）。
- 完了条件: 数える・合計する・`push` で配列を作る・両端から寄せるループが、何も書かずに証明できる（`tests/l16/`）。間違った主張は 1 つも証明されない（`tests/sound/shown_loops.kei`）。大きなパッケージの証明が遅くならない。
- 結果: 完了条件を満たした。

**L17 配列の配列**
- 背景: `[[Int]]` は「構造体に包め」という誤りになった。格子や表を書くたびに意味のない構造体が要り、`arrays.map` のような総称関数も、配列の配列には使えなかった。
- 内容: `[T]` の `T` に、配列も含めて値を持つどの型も置けるようにする（[ADR 0147](adr/0147-arrays-of-arrays.md)）。
- 完了条件: 作る・その場で書き換える・タスクやチャネルに渡す・JSON にする・`kei test` が入力を作る・`kei check-protocol` が状態に持つ、のすべてが動く（`tests/l17/`）。間違った主張は 1 つも証明されない（`tests/sound/nested_arrays.kei`）。
- 結果: 完了条件を満たした。

**V25 子を配列で持つ木の再帰**
- 背景: JSON・HTML・構文木は、子を配列で持つ。値の大きさに配列が入っていなかったので、子を渡す再帰が終わることを証明できず、深さの上限を引数で渡すしかなかった。`spec fn` の `forall` の中で自分を呼ぶ定義も書けなかった。
- 内容: 配列の要素は配列より小さいという事実を、要素を読んだ所で停止性の証明に渡す（[ADR 0148](adr/0148-an-element-is-smaller-than-its-array.md)）。
- 完了条件: 子を配列・配列の配列・構造体の配列で持つ木を、深さの上限なしで処理する関数が証明できる（`tests/v25/`）。終わらない再帰は 1 つも証明されず、反例が出る（`tests/sound/parts_in_arrays.kei`）。
- 結果: 完了条件を満たした。

**X16 レビューの段階を選べるようにする**
- 背景: X15 で、人は要約カードを読んで確認ボタンを押せば済むようになる。ただ、機械がすべて確かめた変更にまで人の確認を求めると手間に見合わず、逆に重要な変更ではカードの要約だけでは足りない。Kei は機械が確かめた範囲が分かるので、変更の中身に応じて人の関わり方を変えられる。
- 内容: レビューの段階を 3 つ用意する。trust では人の確認なしでマージしてよい。normal では X15 の確認カードで承認する。strict では人が差分そのものを読んで承認する。段階はリポジトリに置いた設定ファイルが正で、パスごとに最低の段階を決められる。個人の設定は厳しくする方向（normal を strict に）にだけ効き、ゆるくする方向には効かない。trust で通るのは、公開契約（`requires`/`ensures`）が変わらず、すべて証明済みで、`kei review` の挙動の差分もない変更だけとする。検証器・seed・CI・ランタイムなど X13 で人の承認が要る変更は、設定にかかわらず normal 以上になる。人の確認を省いた変更には、マージコミットのトレーラー `Human-Review: skipped (trust mode)` と PR のラベルの両方で記録を残す。
- 完了条件: 3 つの段階とパスごとの最低段階が CI で効き、trust の条件を満たさない変更が trust で通らないことをテストで確かめる。省いた変更の記録がコミット履歴から一覧できる。README（日英）と紹介ページで 3 つの段階を説明する（X15 の確認カードも合わせて）。
- 結果: リポジトリ直下の `kei.review`（`level L` と `path PREFIX L`）を `kei review` が読み、変更に要る段階と理由を出す。承認が要る変更、人が読む項目、`path` の行が段階を書いていないパッケージ外のファイルがあれば `normal` 以上になる。個人の設定 `KEI_REVIEW_LEVEL` は上げる方向にだけ効く。CI は `trust` の PR にラベル `human-review-skipped` を付け、マージするときはコミットにトレーラー `Human-Review: skipped (trust mode)` を書く。このリポジトリは `level trust` とし、パッケージ外のファイルでは文書だけを `path` で `trust` に置いた。`kei.review` と承認の判定に関わるファイルの変更は人の承認が要る（[ADR 0094](adr/0094-review-levels.md)）。

**X17 trust で通る変更の割合を上げる**
- 進捗: マージ済み PR の[週次計測](trust-rate.md)を実装した（[ADR 0096](adr/0096-trust-rate.md)）。続いて、証明以外の根拠で確かめられる変更を、人が読む項目から外した（[ADR 0097](adr/0097-settled-without-a-reader.md)）。`extern` の宣言を字句で判定するようにし、base で宣言済みの `extern` を新しく使うこと、`kei __regen` の生成物、CI が base の seed から作り直せた seed を、機械が保証した変更に移した。調べた 140 件の PR に当てはめると、`trust` で通せる割合は 18.6% から 21.4% に上がり、理由ごとの PR 数は `extern` が 33 から 8 に、`behavior_open` が 49 から 28 に、`trusted_base` が 6 から 1 に減る。さらに、`kei review` に出ない変更（型の定義、インスタンスのない総称関数、公開関数の引数の並びなど）をなくした（[ADR 0098](adr/0098-review-reads-the-sources.md)）。何が変わったかを証明書からではなくソースから調べ、変わった宣言を漏らさないことを証明している。`kei cert --diff` は、内部の関数が消えただけでは失敗しなくなった（[ADR 0101](adr/0101-functions-that-are-gone.md)）。残りは、X14 のベンチでの計測、テスト用プログラムの契約（`tests/` の `contract_added`）をどう扱うかの判断。
- 背景: Kei は AI が安全に開発できる言語を目指す。人の確認を省けるのは機械が確かめた範囲だけなので、trust で通る変更が多いほど、AI の開発は人の手を待たずに進む。どの変更が trust の条件から外れるかは、言語と検証器の弱点を映している。
- 内容: PR ごとに、trust の条件から外れた理由（証明できない義務・契約の変更・ケイパビリティの追加・`extern`・検証器の変更など）を `kei review --json` に出し、リポジトリの履歴と X14 の保守作業ベンチで trust 適格率を集計する。外れた理由の多いものから、言語・検証器・std の側で減らす（例: よく unknown になる型の証明、契約を変えずに書ける書き方、std の補題）。減らせない理由は ADR に書く。
- 完了条件: trust 適格率と外れた理由の内訳が週次で README の表に出る。上位の理由のうち 3 つ以上を言語・検証器の変更で減らし、その効果を率で示す。
- 結果: 割合と内訳は週次で README の表に出る。3 つの理由を減らし、適格率は 18.6% から 21.4% になった（[ADR 0097](adr/0097-settled-without-a-reader.md)）。減らしたのは `kei review` の判定で、言語と検証器の変更ではない。残りの理由は、人が読むべきものとして [ADR 0149](adr/0149-what-a-person-has-to-read.md) に書いた。

**R7 信頼基盤を確かめる**
- 背景: 証明が保証するのは、検証器が理解したとおりのプログラムの性質である。Z3、C コンパイラ、C ランタイム、seed から作ったコンパイラは証明の外にあり、`kei cert` の `trusted_base` に列挙している。証明済みでも、生成した C とそれをコンパイルした結果が正しいかは別の問題である。
- 内容: (a) seed を gcc・clang・`zig cc` でそれぞれビルドし、3 つの `kei` が一字一句同じ seed を書き出すことを CI で確かめる（多様な二重コンパイル）。(b) 実行時検査を消したビルドと残したビルドで同じ PBT とファズを動かし、出力が一致することを確かめる。第二のソルバーでの照合は R8 として v1.x に回す。
- 完了条件: (a)・(b) が CI で動き、食い違いが 0 件。
- 実装: (a) は main の CI の `compilers`（`tools/compilers.sh`）。(b) は `kei test --erased` で、入力ごとに検査を消したコードも動かして結果を比べる。週に 1 度、`std` と `compiler/` の全関数で 10,000 件ずつ動かす。ファズは PR ごとに両方のビルドの出力を比べている（R3）。設計は [ADR 0128](adr/0128-erased-code-gives-the-same-results.md)。

**R8 第二のソルバーでの照合（v1.x）**
- 背景: R7 のうち、Z3 の判定そのものを疑う照合は、検証条件の方言や量化子の扱いの違いをソルバーごとに吸収する作業が大きく、v1.0 の約束には要らない。
- 内容: 同じ検証条件を cvc5 でも解き、Z3 と判定が食い違う義務を報告する照合モード（週次）。
- 完了条件: 週次ジョブが動き、食い違いが 0 件か、ある場合はその原因を ADR に書く。

**X10 配列・構造体・文字列を引数に取る関数の反例も実行して確かめる**
- 背景: `kei verify` は反例をテストハーネスで実行し、コードの誤りか証明の不足かを区別する。しかし実行できるのは `Int`・`Bool`・`F64` だけを引数に取る関数で、配列や構造体を受け取る関数の反例は実行していない。以前はこの場合も「生成した入力では壊れなかった、証明に事実が足りないかもしれない」と案内しており、コードの誤りなのに、不変条件を足すほうへ誘導していた（外部の AI が台帳を書いて見つけた）。今は「実行できなかった」（`not_run`）と示している。
- 内容: Z3 のモデルから読んだ値（反例の表示ではすでに配列・構造体・列挙型・文字列を Kei の表記で出せている）を、型の付いた入力としてハーネスに渡す。複合値は C の静的初期化子では作れないので、入力ごとに値を組み立てる関数を生成する。`--save-regressions` で保存する回帰入力も同じ形にする。
- 完了条件: `tests/replay/arrayarg.kei` の反例が `reproduced`（`by: counterexample`）になる。
- 結果: 検証器が反例の値をハーネスの入力と同じ JSON で出し、ハーネスが型ごとの読み取り関数で読んで実行する。`arrayarg.kei` と、文字列・構造体・列挙型・構造体の配列を受け取る `tests/replay/composite.kei` の反例は、すべて `by: counterexample` で再現する。保存した回帰入力も `kei test` が最初に実行する（[ADR 0080](adr/0080-replay-composite-counterexamples.md)）。

**X11 PBT の生成効率**
- 背景: `clamp(lo, hi, x)`（`requires lo <= hi`）で 1,000 件中 992 件を前提に合わないとして捨てていた（ソルバーが選んだ種があるので実際には試せている）。小さい配列関数の誤りを既定の 1,000 件では見逃し、20,000 件で見つかった例もある。
- 内容: 生成した件数・前提に合った件数・捨てた件数を結果に出す。小さい配列（長さ 0〜3、値は境界値）を網羅してから乱数に移る。前提に合う入力の生成は、計測してから必要な範囲で（前提の区間を生成に反映するなど）加える。汎用の制約ソルバーは作らない。
- 完了条件: 上の 2 例で、捨てる割合と見逃しが減ったことを `tests/cases` で示す。
- 結果: 乱数の前に、小さい入力（長さ 0〜3 の配列、`0`・`1`・`-1`・`2` などの値）をケースの半分まで総当たりする。生成器が選択をするたびに乱数の代わりに番号の次の桁を使うので、生成器を書き直さずに各入力を 1 回ずつ試せる。配列の先頭に連続する 3 つの数があるときだけ誤る関数は、従来の 1,000 件では種を変えても 5 回とも見逃したが、今は `[-1, 0, 1]` で見つかる。`clamp` は実際には作った入力の約半分が前提に合っており、「1,000 件中 992 件を捨てた」は表示の誤読だった。そこで表示を ``(1000 cases: 40 small inputs in order, 10 SMT seeds; 988 more inputs did not meet `requires`)`` に改めた。前提に合う入力を直接作る生成は入れていない（[ADR 0083](adr/0083-small-inputs-in-order.md)、`tests/cases/pbtgen.json`）。

**X12 試行数の足りない PBT を「通った」と伝えない**
- 背景: `kei test` は求めた件数に届かなかった結果（`weak`）を `pass` と表示し、`kei cert` と `kei build --allow-tested` はそれを試した証拠に数えていた。`-n 0` では 1 件も試さずに通った。証明に成功してテストに失敗した関数を、`kei cert` は `proved` としていた。外部のレビューで指摘された。
- 内容: `weak` は `weak` と表示し、証拠には `pass` だけを数える。`-n 0` を拒否する。テストに失敗した関数は `failed` にする。`kei cert` の終了コードを証明書の `ok` とそろえる（[ADR 0081](adr/0081-one-verdict-for-short-test-runs.md)）。
- 完了条件: `tests/cases/verdicts.json` で、表示・証明書の水準・`-n 0` の拒否を確かめる。
- 結果: 達成。既存のテストはそのまま通った。

**D8 初回の `kei verify` の待ち時間と、長い反例の表示**
- 背景: インストール直後の最初の `kei verify` が約 2 分かかり、2 回目以降は 0.5 秒以下だった。反例を実行するためにハーネスを初めて C コンパイラにかけるとき、Zig が C ライブラリをキャッシュに作るためと見ている。反例に長い文字列が出ると `<string of length 28881>` とだけ表示され、中身が読めない。
- 内容: 時間がどこにかかっているかを計測し、初回の準備中はその旨を表示する（キャッシュを配布物に入れるかは計測の結果で決める）。長い文字列と配列は先頭と末尾を表示する。
- 完了条件: 新しい環境での最初の `kei verify` の内訳を計測して README に書き、待ち時間に表示が出る。長い文字列の反例に先頭と末尾が出る。
- 結果: 4 コアの Linux で、新しい環境での最初の `kei verify` は約 22 秒かかり、そのほぼすべては、Zig が musl の C ライブラリをビルドする時間だった（`zig cc` で空のプログラムをコンパイルしても約 21 秒）。2 回目以降は 0.4 秒である。C ライブラリはフラグの組ごとに作られ、`kei build`（`-O2`）と反例・PBT のハーネス（`-O1`）では別になる。`kei` は、Zig の版・対象・フラグの組ごとに印のファイルを置き、初めての組では準備中であることを標準エラーに出す。`install.sh` は最後に小さなプログラムをビルドしてテストし、この準備を済ませる。キャッシュを配布物に入れるのは、対象と Zig の版ごとに約 70 MB 要るので見送った。長い文字列は先頭 16 バイトと末尾 8 バイト、長い配列は先頭 8 要素と末尾 4 要素を示す（[ADR 0084](adr/0084-first-run-and-long-counterexamples.md)、`tests/cases/firstrun.json`）。

### 実地のフィードバックで見つけた項目

別の AI に Kei で小さなプログラム（台帳、文字列の解析、外から来た整数の集計）を書きながら詰まった点を記録してもらった。言語の問題ではなく、診断が誤った方向へ案内した点、例と文書が足りなかった点、std の契約が弱かった点が多い。

**D9 反例と診断の質**
- 背景: 関数の 1 か所でテストが失敗すると、その関数のすべての診断に「再現した」と付いていた。反例の値が `Int` の範囲外のこともあった。`Io` を取る関数では反例を実行しないのに、その旨が出ていなかった。ループの中で事前条件が破れたときや、ループ内のカウンタの `+1` があふれるときに、足すべき不変条件（`x <= i` など）へ案内していなかった。ループのない再帰関数でループのヒントを出し、結論が偽で結果が自由なだけの義務に Lean を勧めていた。事後条件の失敗で、どの `return` のどの項が偽かを示していなかった。`"a" + (n + 1)` のように括弧で囲んだ数には `to_str` を使う fix がなかった。
- 内容: 上の各点を直す。テストの失敗は、失敗した行の診断にだけ付ける。`Io` を取る関数にも `replay: not_run` と理由を付ける。ループの中では、関数の形を問わず不変条件の候補を出す。再帰関数には `lemma fn` や `requires` で上限を付ける案内を出す。結論が偽なら Lean を勧めない。
- 完了条件: 記録された各事例を `tests/cases` に置き、診断が正しい行と正しい手当てを示す。
- 結果: 反例や生成した入力の実行が診断と別の行で失敗したときは、`reproduced` ではなく `fails_elsewhere` とし、先にそちらを直すよう案内する。テストとして実行できない関数（ケイパビリティ・チャネル・`inout` を受け取るもの）の反例には `not_run` と理由を付ける。`ensures` は `&&` の項ごとに検査し（前の項は後の項の仮定にする）、偽の項を指して「`return` on line N」を示す。ループ内の桁あふれ・事前条件・添字のヒントは不変条件を、再帰関数のヒントは自身の `ensures`・`requires`・`lemma fn` を案内する。再帰関数には Lean の案内を出さず、ループのない関数の判定不能（`K0302`）のヒントからループの話を外した。ループの不変条件の候補は、`Io` を受け取る関数にも以前から出ていた。`Int` の範囲を超える反例の値は再現できず、今回は直していない（[ADR 0085](adr/0085-diagnostics-point-at-the-cause.md)、`tests/cases/d9.json`）。

**D10 例と文書の穴を埋める**
- 背景: `examples/ledger.kei` は関数をつなげて使う形になっておらず、`Balance` 型が使われていなかった。`inout` の引数を 2 つ取る例、篩型と分岐のどちらで書くかの指針、`Io` を取る部分と純粋な部分を分ける書き方、外から来た整数を足し合わせるときの証明の書き方がなかった。`Str` に `to_str` を使うと引用符が付くことも書いていなかった。
- 内容: 上の例と説明を `docs/spec/kei.md` と `docs/spec/patterns/` に足し、`examples/ledger.kei` を直す。
- 完了条件: 足した例がすべて `--strict` で証明できる（`tests/spec.rs` 相当の検査が通る）。
- 結果: `examples/ledger.kei` は残高を `Balance` 型にし、`apply` の結果をそのまま次の `apply` に渡せるようにした（範囲を超える入金は断る）。`total` の `ensures` に上限を書いた。`inout` を 2 つ取る `transfer` を `docs/spec/patterns/04-inout.kei` に足した。篩型と `if` の使い分けと、外から来た値は桁あふれの前に `if` で断ることを `docs/spec/kei.md` に 1 文で書いた。モデル向け仕様は 3 万トークンの上限に近いため、総和の独立した証明パターンは置かず、S11 で std に `checked_add` を足すときに例を添える。`Str` に `to_str` を使うと引用符が付くことと、`Io` を取る部分を分ける書き方は、すでに仕様（Constraints の節と core-and-shell のパターン）に書かれていた。

**D11 使われていない非公開の型と関数に警告を出す**
- 背景: 未使用の型が残っていても何も言われず、書き手が使ったつもりの型を使い忘れたことに気づけなかった。
- 内容: `pub` でない型と関数が、パッケージの中のどこからも参照されていなければ警告を出す（`example` と `lemma fn` からの参照も数える）。
- 完了条件: 警告のコードを足し、`compiler/...` と std に誤検出がない。
- 結果: `pub` でない関数と型が、パッケージの中のどこからも参照されていなければ、警告 `K0242` を出す。`kei check`・`kei verify`（`--json` を含む）・`kei lsp` で表示され、終了コードは変えない。列挙型は、バリアントが使われていれば使用済みとみなす。`main` のない単独のファイルは対象にしない。導入時に見つかった、コンパイラと `std/http` の使われていない関数 20 個は削除した（[ADR 0086](adr/0086-unused-private-declarations.md)）。

**D12 組み込みと同じ名前の関数を 1 つのエラーで伝える**
- 背景: `push` という名前の関数を書くと、K0205 に加えて、再帰と誤認した K0215 と K0217 が出て、`kei fix` が `decreases` を足そうとした。
- 内容: 組み込みと同じ名前の宣言は「組み込みの名前」というエラー 1 つにし、その関数を再帰として扱わない。fix は名前の変更だけを示す。
- 完了条件: `tests/cases` で、エラーが 1 つだけ出て、`kei fix` が `decreases` を足さないことを確かめる。
- 結果: 組み込みと同じ名前の関数には「`push` は組み込み関数の名前」といった `K0205` を 1 つだけ出し、名前を変えるよう案内する。組み込みの名前での呼び出しは常に組み込みを指すので、呼び出しの関係からは外して再帰とみなさない。その関数の本体と、その名前での呼び出しは検査しない（書き手はその関数のつもりで書いているため、組み込みとして検査すると誤りが連なる）。新しい名前は書き手が選ぶものなので、`kei fix` は名前を変えない。

**S11 std/strings の契約と std の調べ方**
- 背景: `strings.split`・`strings.fields` に結果の長さの `ensures` がなく、呼び出し側が長さを証明できないため、書き手は結果を切り詰めて先へ進んだ（誤りを黙って捨てるコードになった）。std の表から各関数の契約を調べる方法も案内していなかった。外から来た整数を安全に足す関数もない。
- 内容: `split` に `len(result) <= len(s) + 1`、`fields` に `len(result) <= len(s)` を加え、std/strings のほかの関数も見直す。`std/math` に `checked_add(a, b) -> Option<Int>` を足す。std の表から `kei doc std` へ案内し、MCP に `kei_doc` を足す。長さを証明できないときのヒントを「切り詰めずに検査して誤りとして扱う」にする。
- 完了条件: 上の契約が証明され、`kei doc` と MCP で std の契約を引ける。
- 結果: `split` に `len(result) <= len(s) + 1`、`fields` に `len(result) <= len(s)`、`cut` に「前、区切り、後ろの長さの和が `len(s)` に等しい」ことを加えた。std/strings 全体を見直し、`index`・`last_index` が `None` を返すときは「どの位置にも現れない」ことも契約に書いた（これまでは何も約束していなかった）。`std/math` に、和が `Int` に収まらなければ `None` を返す `checked_add` を足した。仕様の std の表から `kei doc std/NAME` へ案内し、MCP に `kei_doc`（std のパッケージ名か、起動ディレクトリ内のパス）を足した。添字を証明できないときのヒントには、長さが入力で決まる場合は `if` で確かめ、短ければ切り詰めずに誤りとして扱うよう案内を足した。

**S12 `std/strconv` の `parse_float`**
- 背景: 文字列を `F64` に読む関数が標準ライブラリになかった。JSON の小数、CSV の集計、コマンドの引数のどれにも要る。
- 内容: JSON の数の書き方（`2`・`-0.5`・`1.5e-9`）を読み、最も近い `F64` を返す。C の `strtod` は使わず、すべて Kei で書いて証明する。
- 完了条件: 桁数や指数がどれだけ大きくても、いちばん近い値に丸める。`to_str` が書いた文字列を読むと、元の値に戻る。
- 結果: 完了条件を満たした。無作為な文字列と境目の値を合わせた約 3 万件で、Python の `float` と結果がすべて一致した。証明したのは、範囲の外を読まないこと、オーバーフローしないこと、必ず終わることである。丸めの正しさは、テストで確かめている。`1234.5` のような短い数は約 0.2 マイクロ秒、17 桁の数は約 4 マイクロ秒で読む。

**L10 `for i in lo..hi`**
- 背景: 範囲を回すループを毎回 `while` とカウンタと不変条件 `lo <= i && i <= hi` で書いており、不変条件の書き忘れが診断の多くを占めた。
- 内容: `for i in lo..hi { ... }` を、`i` を書き換えられない `while` に展開する糖衣として加え、範囲の不変条件は自動で付ける。構文は追加だけにとどめる（[互換性ポリシー](07-compatibility.md)）。
- 完了条件: 既存の `while` と同じ証明が、不変条件を書かずに通る。
- 結果: パーサーが `for i in lo..hi invariant ... { ... }` を、境界を一度だけ評価する 2 つの `let`、`var i`、`while` に展開する。`while` には範囲の不変条件と `decreases` が付き、本体の最後で `i` を 1 増やす。全体を `if true { ... }` で包み、`i` のスコープをループの中に限る。本体での `i` への代入と `&i` は `K0203`、`decreases` は構文エラーにした。反例には展開で生まれた境界の変数を出さない。仕様の例と証明パターンのうち、範囲を回すループを `for` に書き換えた（[ADR 0087](adr/0087-for-loops.md)）。

**X13 人の承認が要る変更を CI で止める**
- 背景: X5 の `kei spec-lock` と X8 の `kei review` で、契約の変更は人が読む側に出る。しかし、AI が PR を自分でマージする運用では、表示されるだけで止まらない。信頼の根になるファイル（検証器・ランタイム・seed・CI の設定）の変更も、今は契約の変更と同じ扱いになっていない。
- 内容: 次の変更を含む PR を、人の承認があるまで CI で失敗にする。対象は、凍結した仕様（`kei.spec`）、公開関数の契約、`extern` とその契約、ケイパビリティの追加、検証器・ランタイム・seed、CI の設定である。どの変更が該当したかを `kei review` の先頭と JSON に出す。承認の方法（ラベルかレビューか）と、AI の自動マージから外す範囲を ADR で決める。
- 完了条件: 上の各種類の変更を 1 つずつ含む PR を模したテストで、該当したものだけが承認待ちになる。
- 結果: `kei review` が承認の要る変更を 6 種類（`frozen_spec`・`public_contract`・`extern`・`capability`・`trusted_base`・`ci`）に分けて先頭の節と JSON の `needs_approval` に出し、`--require-approval` で終了コード 3 を返す。承認はラベル `human-approved` で示す。CI は、承認が要る変更があるのにラベルがなければステータス `human-approval` を失敗にし、push のたびにラベルを外す。AI はラベルを付けず、このステータスが成功するまでマージしない。AI の操作も人のアカウントで行われるため、ラベルを付けたのが人かどうかは運用の約束に頼る（[ADR 0090](adr/0090-changes-that-need-approval.md)）。

**V16 CI の保証範囲を機械で決める**
- 背景: CI の assurance ジョブは、検証するパッケージを手書きの一覧で持っている。新しいパッケージを足して一覧に書き忘れると、そのパッケージは証明されないまま CI が通る。
- 内容: 証明の対象を `std/` と `compiler/` の下から自動で列挙し、対象から外すパッケージは理由付きで明示する。各パッケージの証明書を作り、作られなかったものがあれば失敗にする。CI が何を保証したか（対象・水準・外したもの）をジョブの要約に出す。
- 完了条件: パッケージを足すと自動で対象に入り、証明書が 1 つでも欠けると CI が失敗することをテストで確かめる。
- 結果: `tools/assurance.py` が `std/` と `compiler/` の下のパッケージを列挙し、それぞれに `kei cert --strict` をかける。証明書が作られない、`ok` が偽、証明されていない関数がある、のいずれかに当たれば失敗する。`extern fn` を持つ 6 つのパッケージは、import 先の証明書で証明されることを確かめる（`tools/assurance-scope.txt`）。CI が証明する std のパッケージは 7 から 15 になった。これまで見逃していた `compiler/check`・`compiler/gen` の PBT の異常終了と、キャッシュなしでは決まらなかった `std/strings.index` の証明を見つけて直した。インスタンスのないジェネリック関数は、どの証明書にも出てこないものとして要約に挙げる（[ADR 0091](adr/0091-assurance-scope.md)）。

**V20 証明の成否を、運に左右されにくくする**
- 背景: ソルバーが証明を見つけられるかどうかは、探す順番に左右される。関係のない行を 1 つ足しただけで、通っていた証明が「決められない」になることがある。書き手には、運が悪かったのか、事実が足りないのかを区別できない。AI は、正しい証明を書き直し始める。
- 内容: 解けない義務を、探し方・渡す事実・乱数の種を変えて、短い回から順に問い直す。`forall` のゴールでは、その値について前提の `forall` が言うことも書き出す。
- 完了条件: AI が書いて証明できた 264 本のプログラムを証明し直しても、運で落ちるものがほぼない。証明にかかる時間は増えない。std・`compiler/`・例の判定は変わらない。
- 結果: 264 本のうち証明できるものは 259 本から 262 本になり、証明時間の合計は 1,399 秒から 196 秒になった。AI が証明できなかった 57 本のうち 14 本も、書き直さずに証明できた（前の版では 6 本）。`std/` と `compiler/` の 44 パッケージの判定と時間は変わらない。テストと例の 373 ファイルでも、証明できなくなった関数はない。

**V17 分岐のあとの義務を、枝の数だけ増やさない**
- 背景: 検証器が枝の状態を 1 つにまとめられないと、分岐のあとの文を枝ごとに調べる。`if` が 7 つ続くと、あとの義務は 128 倍、3 つの腕の `match` が 7 つ続くと 2,187 倍になる。`compiler/cli` では関数を分けて避けたが（ADR 0095）、利用者の書くコードでも同じことが起きる。
- 内容: `if`・`match`・`select` のあとの状態を 1 つにまとめる。枝の中で分かった事実には、枝の条件を付けて残す。
- 完了条件: 分岐が 7 つ続く例の義務の数が、分岐の数に比例する範囲に収まる。std・`compiler/...`・例の判定は変わらない。証明できてはいけないプログラムは、すべて証明に失敗する。
- 結果: `if` の例の義務は約 900 個から 7〜14 個に、`match` の例は 8,747 個から 17 個になった。`forall` を知った枝だけは、状態が 8 個になるまで分けたままにする（証明しやすいため）。判定は変わらず、`compiler/cli` の証明は 36 秒から 28 秒になった。無作為に作った関数を実行した結果とも一致する（[ADR 0102](adr/0102-one-state-after-branches.md)）。

**V22 値の型について証明するのを、`where` が言うことだけにする**
- 背景: 再帰する型の値を渡したり返したりするたびに、「値は型を満たす」という義務が付いていた。型に `where` がなければいつも成り立つのに、ソルバーは再帰する述語を開いて示さなければならない。`compiler/cli` では、義務の半分がこの種類だった。
- 内容: 型の部品を 1 つずつ調べて、`where` がどこかにあるときだけ、この義務を付ける。
- 完了条件: `where` のない再帰型の値を作るだけの関数に、義務がなくなる。std・`compiler/`・例の判定は変わらない。型を満たさない値を作る関数は、どれも証明されない。
- 結果: `compiler/cli` の義務は 72,964 個から 35,399 個に、証明の時間は 28 秒から 14 秒になった。判定は変わらない（[ADR 0124](adr/0124-only-a-where-is-to-prove.md)）。

**V18 証明の問いに、その関数が使う定義と型だけを付ける**
- 背景: 検証器は、パッケージにある再帰型と再帰する `spec fn` の定義を、どの関数の問いにもすべて付けていた。型の宣言も同じである。それを使わない関数でも、間違った契約の証明に何秒もかかり、反例も出ない。大きなパッケージでは、ソルバーに渡す文字のほとんどが、使わない定義と型になる。
- 内容: 関数の義務に名前が出てくる定義と型を順にたどり、それだけを付ける。
- 完了条件: 使わない再帰型があるパッケージでも、間違った契約に反例が 1 秒以内に出る。std・`compiler/`・例の判定は変わらない。
- 結果: 使わない木やリストの型が隣にあるだけの関数では、間違った契約に 約 0.1 秒で反例が出る（前は 9 秒ほどかかって「決められない」）。44 パッケージと 373 ファイルで、証明できなくなった関数はない。`compiler/cli` の証明は 48 秒から 36 秒になった（[ADR 0111](adr/0111-only-what-an-obligation-names.md)）。

**V19 リストや木の `==` を、証明器の等しさとして扱う**
- 背景: `a == b` なら `b == a`、`a == b` なら `size(a) == size(b)` といった当たり前の事実が、リストや木では証明できず、最長で 200 秒待たされる。AI に Kei の問題を解かせるベンチでは、難しい 32 問のうち、不合格が出たのは、リストや木の等しさを証明する 3 問だけだった。
- 内容: 検証器は、再帰型の値を、実行時の箱を外した形でソルバーに渡す。整数・真偽値・構造体・列挙型だけでできた型の `==` は、ソルバーの `=` で表す。それ以外の再帰型には、`==` の対称律と推移律を公理として渡す。
- 完了条件: 上の事実が、補題を書かずに 1 秒以内に証明できる。std・`compiler/`・例の判定は変わらない。
- 結果: `Int`・`Bool`・構造体・列挙型だけでできた型では、上の事実を、補題なしで合わせて 0.14 秒で証明できる。文字列・配列・`F64` を含む型では、`==` の左右の入れ替えと、2 つの `==` をつなぐことが補題なしでできる。等しい値に関数を使った結果が同じであることには補題が要り、証明できないときのヒントが書き方を示す。44 パッケージと 364 ファイルの判定は変わらない（[ADR 0121](adr/0121-equality-of-recursive-values.md)）。

**V21 ソルバーが決められない関数も動かして、コードの間違いか証明の不足かを示す**
- 背景: 反例が見つかった関数（`K0301`）は実行して確かめるのに、ソルバーが決められない関数（`K0302`）は実行していなかった。書き手には、コードを直すのか、証明の事実を足すのかが分からない。AI は、正しいコードを書き直し始めることがある。
- 内容: `K0302` の関数も、生成した入力と、ソルバーが疑わしいと答えた値で実行する。義務が実際に破れたら、その入力を反例として示す。1 つも破れなければ、コードはおそらく正しく、証明の事実が足りないと伝える。
- 完了条件: 間違ったコードが「決められない」だけで終わることがほぼない。証明できるプログラムの検証時間は増えない。
- 結果: AI が書いて証明できていたプログラムのコードを 1 か所ずつ書き換えると、101 本が証明できなくなった。具体的な入力を示せたものは、そのうち 90 本から 100 本に増えた。増える時間は、「決められない」になったときに 0.3 秒ほどである（[ADR 0125](adr/0125-run-what-the-solver-leaves-open.md)）。

**V23 `spec fn` の結果の型を証明し、使うすべての場所で使えるようにする**
- 背景: 木の大きさや深さを表す `spec fn` の結果を `Nat`（0 以上の整数）と書いても、検証器はそれを確かめず、使う側にも伝えなかった。「0 以上」を言うだけの補題を書いて、必要な場所で呼ぶことになる。AI の答え 600 件のうち 63 件にこの補題があり、書き忘れや呼び忘れで証明できない答えも多かった。
- 内容: 結果の型が `where` 付きの型である `spec fn` では、定義がその型の値を返すことを、帰納法で証明する。証明した型は、その関数を使うすべての証明で使えるようにする。
- 完了条件: 「0 以上」を言う補題なしに、木の深さを求める関数を証明できる。定義に合わない型は、互いに頼り合うものも含めて、どれも証明されない。std・`compiler/`・例の判定は変わらない。
- 結果: 完了条件を満たした。証明に失敗していた AI の答え 57 件のうち、いまの検証器で証明できるのは 38 件で、結果の型を `Nat` に書き換えるだけで 46 件になる（[ADR 0126](adr/0126-what-the-type-of-a-definition-promises.md)）。

**V24 F64 の計算が有限であることを、値の大きさから証明する**
- 背景: `F64` の計算の結果が有限であることは証明の義務である。割合（`f64_from(a) / f64_from(b) * 100.0`）・平均・2 点の距離のような、どのプログラムにもある式で、この証明が何分たっても終わらなかった。Z3 が掛け算や割り算を 1 ビットずつの回路に直してから探すためである。
- 内容: 有限であると言える十分な条件（割る数の絶対値が 1 以上など）と、結果の大きさ・符号についての事実を、検証器が Z3 に渡す。`F64` の義務は、最初に、計算の正確な定義を抜いて問う。
- 完了条件: 平均・割合・距離を求める関数を、補題も `assert` も書かずに 3 秒以内で証明できる。大きさや符号についての偽の契約は 1 つも証明されない。
- 結果: 完了条件を満たした。時間切れだった割合の計算は 0.6 秒、平均は 2 秒で証明できる（[ADR 0132](adr/0132-floats-by-their-size.md)）。

**X14 保守作業の AI ベンチ**
- 背景: X4 のベンチは、仕様から新しい関数を書く課題が中心である。実際の開発で多いのは、既存のコードへの機能追加・不具合の修正・リファクタリングだが、仕様を壊さずに直せるかは測っていない。
- 内容: 既存のパッケージに対する保守の課題（契約を変えずに直す、契約を強めて実装を合わせる、内部を分割する）を加え、成功率、契約を弱めて通した件数、人の承認が要る変更（X13）を出した件数を採点する。
- 完了条件: 保守の課題が 10 問以上あり、結果を `bench/ai` の表に載せる。R5 の判定表でこの数値を使う。
- 結果: 課題 13 問と採点を `bench/ai/upkeep/` に置いた（[ADR 0146](adr/0146-ai-benchmark-for-upkeep.md)）。Claude Opus 5.6 は 13 問すべてに合格し、10 問は最初の検査で通った。前の契約を弱めた解答はなかった。人が読む必要のある変更は 12 問で、参照解と同じ数だった（[結果](../bench/ai/results/README.md)）。

**P5 参照の共有と書き換えが多いコードのベンチ**
- 背景: 今のベンチは配列のループや文字列の組み立てなど、値の意味論と参照カウントが得意な形が多い。同じ値を複数の場所から参照したまま書き換えるコード（コピーオンライトでコピーが起きる形）での性能は測っていない。
- 内容: 古い版を残しながら更新する履歴（undo）、グラフの探索、入れ子の構造体の更新など、共有と書き換えが混ざるベンチを 3 本以上加え、Go 版と比べる。`KEI_RC_STATS` で数えたコピーの回数も表に出す。
- 完了条件: 新しいベンチが Go の 1.5 倍以内か、超えるものは原因と対策を ADR に書く。v1.0 までは計測と記録までとし、最適化そのものは結果を見て P 系統に別の項目として足す。
- 結果: `undo`・`graph`・`versions`・`nested` の 4 本を加え、コピーの数も表に出した。`undo` は Go より速く、`graph` は Go の約 1.1 倍だった。`versions`（約 2.3 倍）と `nested`（約 40 倍）の原因と対策は [ADR 0141](adr/0141-benchmarks-that-share-and-update.md) に書き、P6 と P7 を加えた。

**P6 入れ子の書き換えを、その場で行う**
- 背景: `c.teams[t].people[p].pay = v` は、1 か所を変えるたびに `people` の配列を丸ごとコピーする（[ADR 0141](adr/0141-benchmarks-that-share-and-update.md)）。避けるには、配列を取り出して、空にして、書き換えて、戻す、という 4 行を手で書くしかない。
- 内容: 生成する C で、道の途中の配列が共有されていなければ、その場で書き換える。共有されていれば、これまでどおりコピーする。言語の意味と証明は変えない。
- 完了条件: `bench/nested` のコピーが数十回以内（最初に共有しているチームの数だけ）になり、Go の 1.5 倍以内。配列を取り出して戻す書き方の説明を、`kei spec` から消せる。
- 結果: 完了条件を満たした。`bench/nested` は 0.55 秒から 0.01 秒になり、Go と並んだ。コピーは 200 万回から 49 回に減った。設計は [ADR 0142](adr/0142-write-nested-places-where-they-are.md)。

**P7 木の変わらない部分を箱ごと共有し、節を小さくする**
- 背景: `Node(l, x, r)` を分解して `Node(insert(l, v), x, r)` を作るとき、変わらない `r` も新しい箱に入れ直している（[ADR 0141](adr/0141-benchmarks-that-share-and-update.md)）。
- 内容: 生成する C で、箱から取り出した値をそのまま入れ直すときは、元の箱を共有する。
- 完了条件: `bench/versions` の確保の数が半分になり、Go の 1.5 倍以内。
- 結果: 完了条件を満たした。確保は半分になったが、それだけでは Go の約 1.7 倍で、残りは節の大きさと置き方が原因だった。箱を隙間なく切り出し（[ADR 0144](adr/0144-cut-boxes-from-chunks.md)）、`Tree` のような型から目印をなくして（[ADR 0145](adr/0145-a-null-pointer-instead-of-a-tag.md)）、`versions` は 0.58 秒から 0.25 秒（Go は 0.22 秒）、`trees` は 0.15 秒から 0.09 秒（C は 0.10 秒）になった。


### v1.0 の判定で見つけた項目

[v1.0 の判定表](08-v1-readiness.md)で、条件を満たしていなかった点を埋める項目です。

**V26 型引数を持つ std の関数の証明を CI で確かめる**
- 背景: ジェネリックな関数は、使う側が決めた型ごとに証明する。だれも使わない関数は `kei cert` が注記を出すだけで、CI は通ってしまう。`std/hashmap` の 4 個は、どのテストでも例でも使われていなかった。`std/cli` の `help` は、型引数を決める手がかりがなく、呼ぶことすらできなかった。
- 内容: `tools/assurance.py` が、`std` の型引数を持つ関数をすべて挙げ、どれかの証明書で証明されていることを確かめる。型引数を引数からも結果からも決められない関数は、宣言した所で誤りにする。`cli.help` は呼べる形に直す。
- 完了条件: 使われない関数を `std` に足すと、CI が失敗する。呼べない関数は `kei check` が誤りにする。
- 結果: 完了条件を満たした（[ADR 0150](adr/0150-every-generic-function-of-std-is-proved.md)）。

**V27 OS を呼ぶ extern の性質テスト**
- 背景: 性質テストは、外の世界を変えない `extern` だけを対象にしている（[ADR 0046](adr/0046-tested-externs.md)）。`std/fs`・`std/net`・`std/os` の 48 個と `time_sleep_ms` は、証明書に `untested` と載る。証明は、これらの契約が正しいことを前提にしている。
- 内容: 一時ディレクトリ・自分自身との通信・自分が起動した子プロセスに閉じ込めて、契約を無作為な入力で確かめる。
- 完了条件: `std` のどの `extern` も `tested(n, seed)` になる。プロセスを終わらせる `os.exit` のように性質テストで確かめられないものは、理由と、代わりに確かめたテストの名前が証明書に載る。
- 結果: 完了条件を満たした（[ADR 0151](adr/0151-externs-of-the-os-are-tested-against-a-model.md)）。模型と比べて、NUL バイトを含む名前・`os.exchange` の入力・`net.workers` の停止の 3 つの不具合を見つけて直した。

**V28 inout の引数を持つ関数の性質テスト**
- 背景: `kei test` は、`inout` の引数を持つ関数を対象から外している。値を返す関数を、その場で書き換える関数に直すと、証明書から `+tested` が消えて CI が失敗する。P9 でコンパイラを速くすると、これが起きる。
- 内容: 引数の写しを渡して動かし、返り値と書き換えた値を合わせて結果とする。`kei verify` の反例の実行と、`kei review` の新旧の比較にも使う。
- 完了条件: ケイパビリティもチャネルも取らない関数は、すべてテストの対象になる。テストの時間は大きく延びない。
- 結果: 完了条件を満たした。457 個の関数が `proved+tested` に上がった（[ADR 0154](adr/0154-functions-with-inout-parameters-are-tested.md)）。

**P8 maps・graph・versions を Go と同じ速さにする**
- 背景: ベンチ 14 本のうち、この 3 本だけが Go より遅い（`graph` は約 1.6 倍、ほかの 2 本は約 1.1 倍）。
- 完了条件: `bench/README.md` の表で、14 本すべてが Go の 1.05 倍以内。ほかのベンチを遅くしない。
- 結果: 完了条件を満たした。`versions` と `maps` は P9 の貸し借り（[ADR 0152](adr/0152-lend-what-is-only-read.md)）で速くなった。`graph` には 2 つの原因があった。1 つは、内側のループの `0 <= v && v < n` が 2 回の比較になっていたことで、長さが負にならないことを C コンパイラに伝えて 1 回にした。もう 1 つは、小さな配列がキャッシュの 2 つの行にまたがっていたことで、管理情報を 24 バイトに縮めて 1 行に収めた（[ADR 0155](adr/0155-an-array-of-five-words-fills-a-cache-line.md)）。CI の機械で測った表で、14 本すべてが完了条件を満たした。

**P9 コンパイラの再検証を 1 秒以内にする**
- 背景: `compiler/cli` は、何も変えなくても再検証に約 2 秒かかる。`compiler/verify` は、関数を 1 つ足すと約 1.3 秒かかる。
- 内容: まず、読み込み・型検査・式の組み立て・キャッシュの照合のどれに時間がかかるかを測る。
- 完了条件: 4 コアの Linux で、`compiler/` のどのパッケージも、変更なしでも関数を 1 つ変えたときでも 1 秒以内。CI の Bench で時間を記録する。
- 結果: 完了条件を満たした。いちばん大きい `compiler/cli` が、変更なしで 0.85 秒、関数を 1 つ足して 0.9 秒になった（機械が混んでいるときは 1.1 秒）。時間がかかっていたのは、名前を先頭から順に探していた所、構文木のコピーと参照の数の増減（[ADR 0152](adr/0152-lend-what-is-only-read.md)）、キャッシュの鍵を作るためにプログラムをテキストに書き出して読み直していた所（[ADR 0153](adr/0153-cache-keys-from-the-program.md)）である。鍵を作り直して、証明が頼る事実が 1 つ鍵に入っていなかった不具合も直した。時間は [bench/README.md](../bench/README.md#results) に載る。

**X18 AI ベンチを続けて測る**
- 背景: 成功率は 1 度しか測っていない。言語や診断を変えて良くなったか悪くなったかが分からない。
- 内容: リリースの手順に `bench/ai` の計測を入れ、版・モデル・成功率・最初の検査で通った割合を 1 つの表に足していく。
- 完了条件: 2 つ以上の版の結果が同じ表に並び、リリースの手順に書いてある。
- 結果: `bench/ai/run.py` が、測った kei の版を 1 回ごとの記録に残す。`run.py history` は、`bench/ai/results/` にある記録から[版ごとの表](../bench/ai/results/README.md)を作る。リリースの手順は [CONTRIBUTING.md](../CONTRIBUTING.md#リリース) に書いた。v0.3.0 のあとの 2 つの版を同じモデルで測ると、難しい 32 問で書いたトークンが 0.65 倍になった。

### v0.4.0 でプログラムを書いて見つけた項目

v0.4.0 で、アクセスログの集計・Markdown の変換・キーと値を保存する HTTP サーバーを書いた。v1.0 からは互換性を約束するので、書き方を変える直しはその前に済ませる。

**V29 forall を持つ目標と定義**
- 背景: v0.4.0 で実際のプログラムを書くと、正しいのに証明できない形が 2 つ見つかった。`forall` の中で関数を使う `assert` と、配列を持つ構造体を `arrays.sort_by_key` で並べる呼び出しである。
- 完了条件: 2 つの形が証明できる。間違った契約は 1 件も証明されない。これまで証明できた関数は、すべてこれまでどおり証明でき、時間も延びない。
- 結果: 完了条件を満たした（[ADR 0156](adr/0156-quantifiers-in-goals-and-definitions.md)）。

**V30 本体の中の `old(p)`**
- 背景: `inout` の引数を変えるループを証明するには、入ったときの値を `let` で写し、不変条件ではその名前を使うしかなかった。写しは実行時にも残り、配列なら丸ごとコピーになる。
- 完了条件: `ensures` と同じ `old(p)` を、不変条件・`assert`・lemma の引数に書ける。証明が通ったプログラムには何も残らない。
- 結果: 完了条件を満たした（[ADR 0165](adr/0165-entry-values-inside-a-body.md)）。

**V31 長さの上限**
- 背景: `len(xs) + 1` や、木を配列で表すときの `2 * i + 1` が、あふれないと証明できなかった。長さが 2^63 - 1 の配列がありうるとみなしていたためで、関係のない `requires` を足すしかなかった。
- 完了条件: 条件を足さずに証明できる。仮定した上限を、ランタイムがいつも守る。間違った契約は 1 件も証明されない。
- 結果: 完了条件を満たした（[ADR 0166](adr/0166-length-of-arrays-and-strings.md)）。

**S16 並べ替えを速くする**
- 背景: `arrays.sort` は挿入ソートで、30 万件に 100 秒以上かかる。
- 完了条件: 100 万個の整数を 1 秒以内に並べる。契約を弱めない。どの型の配列でも証明が通り、証明の時間は延びない。
- 結果: 完了条件を満たした。100 万個の整数を約 0.11 秒で並べる（Go の `slices.Sort` は約 0.12 秒、キーの等しい要素の順序を保つ `slices.SortStableFunc` は約 0.39 秒）（[ADR 0157](adr/0157-sort-by-merging.md)）。

**L18 変数の中の場所を inout の引数に渡す**
- 背景: `inout` の引数に渡せるのは変数だけで、`count(&r.paths, p)` と書けない。変数に取り出して渡し、書き戻すと、気づかないうちに毎回コピーしていた。
- 完了条件: `&x.a`・`&x.a[i]`・`&x.a[i].b` を渡せる。ほかと共有していなければ何もコピーしない。証明の規則は増やさない。
- 結果: 完了条件を満たした（[ADR 0158](adr/0158-places-as-inout-arguments.md)）。

**D18 import を忘れたときのエラー**
- 背景: `import` のない `strmap.Map<Int>` は「expected `)`, found `.`」、`fs.read(io, p)` は「expected `)`, found `,`」になり、足りないのが `import` だとは分からなかった。`xs.len()` のような呼び出しは、`(` の前で文が切れて、別のエラーが 2 つ出ていた。
- 完了条件: どちらも 1 つのエラーで、足りない物を言う。std のパッケージなら `kei fix` が `import` を足す。
- 結果: 完了条件を満たした（[ADR 0159](adr/0159-a-package-without-an-import.md)）。

**S17 数える・マップを回す**
- 背景: 単語を数えるだけで、`get` の `match` と、あふれないことを示す `if` が要り、本題の 1 行が 8 行になった。マップを回すには、番号で `key_at` と `value_at` を呼ぶしかなかった。並べ替えて表示するには、自分で配列に詰め直していた。
- 完了条件: 数えるループが 2 行で書け、`for` でマップを回せて、そのまま並べ替えられる。
- 結果: 完了条件を満たした（[ADR 0160](adr/0160-maps-give-their-entries-as-an-array.md)）。

**L19 式の途中の ? と、変える変数を読む引数**
- 背景: `Ok(Point { x: read()?, y: read()? })` と書けず、値ごとに `let` が要った。`strmap.put(&m, k, strmap.size(m))` も、`m` が 2 回出てくるので書けなかった。どちらも、書き手には理由が分かりにくい制限である。
- 完了条件: 文がいつも計算する所に `?` を書ける。`&x` を渡す呼び出しのほかの引数で `x` を読める。計算の順番は左から右のままで、証明の規則は増やさない。
- 結果: 完了条件を満たした（[ADR 0161](adr/0161-question-marks-inside-expressions.md)）。

**L20 値で分ける match**
- 背景: v0.4.0 で計算機とコマンドを書くと、文字や文字列で分ける所がすべて `if x == .. || x == ..` の並びになった。式にもならないので、`return` や変数が要った。
- 完了条件: `Int` と `Str` の `match` に値を書ける。`|` で並べられる。同じ値を 2 回書くとエラーになる。
- 結果: 完了条件を満たした（[ADR 0162](adr/0162-values-in-patterns.md)）。

**L21 式の途中で変数を変える**
- 背景: 構文解析を書くと、`Ok(Neg(expr(&p)?))` や `push(args, expr(&p)?)` が何度も出てくる。`?` は式の途中に書けるようになったのに、`&p` を渡す呼び出しは書けなかった。
- 完了条件: `?` を書ける所には、`&x` を渡す呼び出しも書ける。計算の順番は左から右で、証明も実行もそのとおりになる。
- 結果: 完了条件を満たした（[ADR 0163](adr/0163-calls-that-change-a-variable-inside-expressions.md)）。

**L22 戻らない関数**
- 背景: `os.exit(io, 1)` のあとにも `return` が要り、値を返す関数では、使われない値を書くしかなかった。検証器も先へ進むとみなすので、調べ終わった条件をもう一度書くことがあった。
- 完了条件: 自分で書いた関数も含めて、戻らない関数のあとに何も書かなくてよい。戻ってしまう関数を、戻らないと宣言できない。
- 結果: 完了条件を満たした（[ADR 0167](adr/0167-functions-that-never-return.md)）。

**S19 配列の最後から取り除く**
- 背景: 配列を短くするには `arrays.slice(xs, 0, n)` で写しを作るしかなかった。スタックやヒープから 1 つ取り出すたびに、残りの全部をコピーする。使わなくなった要素を残して自分で数を持つ書き方は速いが、契約が長くなる。
- 完了条件: 最後の要素を取り除く時間が、配列の長さによらない。写しを持っている側の値は変わらない。
- 結果: 完了条件を満たした（[ADR 0168](adr/0168-taking-from-the-end-of-an-array.md)）。

**S20 エラーを変える・小数の計算を確かめる**
- 背景: `?` はエラーの型が同じ関数でしか使えず、型を変えるには `match` を 4 行書く。小数の計算は、結果が有限だと証明できないと通らない。入力から来た 2 つの数の積では証明できず、先に大きさを調べる方法もなかった。
- 完了条件: どちらも 1 つの式で書ける。`import "std/math"` をするプログラムの証明は、ほとんど遅くならない。
- 結果: 完了条件を満たした（[ADR 0169](adr/0169-changing-errors-and-large-floats.md)）。

**V32 不変条件が足りないときの検証を速くする**
- 背景: 二分ヒープで要素を上へ動かすループを、不変条件を書かずに検証すると 55 秒かかった。同じ理由で証明できない 6 つの義務を、1 つずつ上限まで探していたからである。足りない `i < len(xs)` も候補に出なかった。
- 完了条件: 同じ例が 10 秒以内に終わり、足りない不変条件を示す。証明できる関数の判定は変わらない。
- 結果: 完了条件を満たした（[ADR 0180](adr/0180-one-hard-obligation-at-a-time.md)）。55 秒が 6 秒になった。

**L23 `opaque struct`**
- 背景: std のマップの契約は `m.n` や `m.keys` のように内部の配列をそのまま書いていて、使う側のコードも証明もそれに頼れた。v1.0 のあとは、探し方や最初の容量も変えられなくなる。
- 完了条件: 中身を作り替えても、使う側のコードと証明がそのまま通る。約束したことが変わったときは検出される。std のマップ・接続・証明書の型の中身を隠す。
- 結果: 完了条件を満たした（[ADR 0181](adr/0181-opaque-struct.md)）。使う側の証明は、やり直しにもならない。`std/os` の `Child` は、コンパイラ自身が中を読んでいたので、次の変更で隠した。

**C5 取り消しのある `scope`**
- 背景: `t.await` の型は `scope` の中身で決まっていた。`Result` を返すタスクを 1 つ足すと、関係のない `t.await` の型まで `R` から `Option<R>` に変わり、断る方法もなかった。
- 完了条件: `t.await` の型が、スコープの頭だけで決まる。書き忘れはコンパイルのエラーになり、直し方を示す。
- 結果: 完了条件を満たした（[ADR 0182](adr/0182-scopes-that-cancel.md)）。`scope s cancels { .. }` と書いたスコープだけがタスクを取り消す。

**V33 複数の文でできた関数を値として渡す**
- 背景: `arrays.map(xs, f)` や `core.map_err(r, f)` に、途中で `return` する関数を渡すと、「`f` を呼んだ結果は `f` の値である」ことを証明できずに失敗した。書き手には直しようがなかった。
- 完了条件: 引数だけで結果が決まる関数なら、本体の書き方によらずに渡せる。関係のない証明の問いは変わらない。
- 結果: 完了条件を満たした（[ADR 0183](adr/0183-the-same-call-in-code-and-contracts.md)）。`f()??` と続けて書いた式も証明できるようにした。

**D19 書き方が分からないときのエラー**
- 背景: 試しに書いたプログラムで、整数から `F64` を作る関数の名前（`f64_from`）を 4 回間違え、どのエラーにも案内がなかった。`cli.parse<Args>(..)` は「比較は続けて書けない」と言われ、`Dir` は `fs.Dir` と書けばよいことが分からなかった。反例を実行しなかった理由も、違うことを書いている場合があった。
- 完了条件: 4 つとも、エラーを読めば次に書くことが分かる。
- 結果: 完了条件を満たした。`to_f64`・`float`・`str` などは `kei fix` が直す。

**D20 公開した版でつまずいたエラー**
- 背景: v0.5.0 で新しいプログラムを 5 本書くと、`match` の腕の間の `,` を忘れたときのように、エラーを読んでも直し方が分からない所が 6 つあった。使っている `capability` の宣言には、「使われていない」と警告していた。
- 完了条件: 6 つとも、エラーを読めば次に書くことが分かる。使っている `capability` には警告しない。
- 結果: 完了条件を満たした。直し方が 1 つに決まる 2 つ（`with` の `:` と、パッケージ名を付けていないヴァリアント）は、`kei fix` が直す。

**S21 std の名前と重複**
- 背景: v1.0 からは、公開した関数の名前と型を変えられない。公開した版で書いてみると、`core.ok_or` は Rust の同じ名前の関数と意味が違い、`json.JsonError` はパッケージ名を 2 回書き、`os.read_file` などは `fs` の関数と重なり、`os.env` は変数がないことを `""` で表していた。
- 完了条件: 4 つとも直す。古い名前を使ったプログラムはコンパイルエラーになり、書き換え方が分かる。
- 結果: 完了条件を満たした（[ADR 0184](adr/0184-names-of-std-before-v1.md)）。`kei fix` は、`some_or`・`JsonError` と、`os` のファイルの関数の呼び出しを書き換える。`os.env` は `os.environ` の配列から探すので、環境変数を読む外部関数は 1 つだけになった。

**D21 広すぎる範囲の `forall`**
- 背景: v0.5.0 の AI ベンチで、証明できた答えのうち 1 つだけ、`kei test` が時間内に終わらなかった。並べ替えの前後で同じ値が同じ数だけあることを `forall v in -9223372036854775807..9223372036854775807: ..` と書くと、テストのプログラムが整数を 1 つずつ数え続けていた。表示は「入力を小さくしてください」で、原因が分からなかった。
- 完了条件: 同じ契約の `kei test` がすぐに終わり、試せなかった理由が分かる。調べた数の中に違反があれば、失敗として見つける。
- 結果: 完了条件を満たした（[ADR 0185](adr/0185-quantifiers-over-every-int.md)）。

**D22 ほかの言語の書き方**
- 背景: 新しいプログラムを 3 本書くと、Rust や Python の書き方（`let Some(x) = ..`、`if let`、`{ }` のない `match` の腕、配列の `+`）のエラーに直し方がなかった。`spec fn` をコードで呼んだときの直し方もなく、`kei fix` が足す `decreases` は、再帰で変わらない引数を選ぶことがあった。整数の掛け算があふれないことを確かめる関数は、自分で書く必要があった。
- 完了条件: 5 つとも、エラーを読めば次に書くことが分かる。`kei fix` は、再帰で小さくなる引数を選ぶ。
- 結果: 完了条件を満たした。`std/math` に、あふれたら `None` を返す `checked_sub`・`checked_mul` を加えた。

**D23 ヴァリアントに見える名前**
- 背景: パターンのかっこの中には、フィールドの名前だけを書ける。`Some(None)` と書くと、`None` という名前が付き、どんな値にも当てはまった。エラーも警告も出ないので、読む人は間違いに気づかない。
- 完了条件: フィールドの型のヴァリアントと同じ名前を付けるとエラーになり、正しい書き方が分かる。手元のプログラムに、この変更で通らなくなる物がない。
- 結果: 完了条件を満たした（[ADR 0186](adr/0186-a-field-is-not-named-like-a-variant.md)）。

**V34 `_` のあとの腕**
- 背景: `match` の腕は、書いた順に調べる。`_` はどんな値にも当てはまるので、そのあとの腕は決して実行されない。検証器は、そのあとの腕にも「値がこのパターンに当てはまれば実行される」という条件を付けていた。その腕の中に、戻らない関数や `ensures false` の関数の呼び出しがあると、「値はこのパターンに当てはまらない」と証明でき、偽の契約が通った。
- 完了条件: `_` のあとの腕で分かることを、`match` のあとの証明に使わない。文の `match`・値を返す `match`・仕様の中の `match` のどれでも、偽の契約が 1 つも証明されない。
- 結果: 完了条件を満たした（[ADR 0102](adr/0102-one-state-after-branches.md)）。偽の契約 8 個を `tests/sound/after_every_value.kei` に置いた。

**L24 入れ子のパターン**
- 背景: `Option<Result<T, E>>` のような値を見分けるには、`match` の中に `match` を書く必要があった。「それ以外」の腕を 2 回書くことになり、`Some(Ok(x))` と書くと構文エラーになった。
- 完了条件: フィールドの場所に、腕と同じパターンを書ける。足りない腕と、決して当てはまらないパターンがエラーになる。内側にパターンのない `match` は、エラーも証明も変わらない。無作為に作った `match` で、腕の選び方と証明の結果が手本と一致する。
- 結果: 完了条件を満たした（[ADR 0187](adr/0187-patterns-inside-patterns.md)）。

**L25 途中で抜ける分岐**
- 背景: `Ok` の値だけを取り出して先へ進み、`Err` なら別の値を返して終わる、という形を書くには、残りの文をすべて `match` 文の `Ok` の腕に入れるか、使わない値で変数を作っておく必要があった。
- 完了条件: `let v = match r { Ok(v) => v, Err(_) => return 0 }` と書ける。腕には `?` と、`return`・`break`・`continue` で終わるブロックも書ける。無作為に作ったプログラムで、動きと証明の結果が手本と一致する。
- 結果: 完了条件を満たした（[ADR 0189](adr/0189-arms-that-leave.md)）。

**S22 桁数に上限のない整数**
- 背景: 金額や税率の計算で、`Int` はかけ算の途中であふれやすく、`F64` は `0.1` を正確に表せない。10 進数の計算（S23）の土台にもなる。
- 完了条件: 四則・べき乗・比較・文字列との変換の契約が、数学の整数の計算と等しいと書かれていて、すべて proved である。無作為な値で、Python の整数と結果が一致する。
- 結果: 完了条件を満たした（[ADR 0190](adr/0190-decimal-numbers.md)）。

**S23 10 進数の計算**
- 背景: S22 と同じ。Go の標準ライブラリにもない型なので、外のパッケージを選ばなくても、金額の計算を正しく書けるようにする。
- 完了条件: 四則・丸め・比較・文字列との変換の契約が、すべて proved である。使う側の関数で「税込みの金額の範囲」「分けた金額を足すと元に戻る」「明細の合計」を証明できる。無作為な値で、Python の `decimal` と結果が一致する。
- 結果: 完了条件を満たした（[ADR 0190](adr/0190-decimal-numbers.md)）。`round` と `div` の契約は、値の小数点より下の桁数を知らなくても使える形にした。

**V36 本体を変えたら証明し直す**
- 背景: `kei` は、通った証明を `~/.kei/cache/verify` に覚えておき、同じ証明を繰り返さない。同じかどうかは、証明が読むもの全部から作った鍵で決める。`pub opaque struct` を持つパッケージで `kei verify` を動かすと、その鍵に、構造体の中身を使う関数の本体が入らないことがあった。本体を間違った形に変えても、前の証明のまま「証明済み」と表示され、`kei build` も通っていた。
- 原因: 鍵を作るときは、「どのパッケージの構造体の中身が見えないか」ごとに、プログラムの見え方を 1 つずつ用意する。`kei` に渡したパッケージの名前は空文字列なので、「このパッケージの中身だけが見えない」と「全部見える」が同じ見え方として扱われていた。
- 完了条件: その 2 つを区別する。本体を変えた関数の、前の証明を使わない。
- 結果: 完了条件を満たした。証明そのものの誤りではないので、何も覚えていない環境（CI など）で通った証明は正しい。
**P11 証明だけが読む `let`**
- 背景: `std/bigint` のかけ算が、Go の `math/big` の約 180 倍の時間を使っていた。証明のために `let before = out` と書いた 1 行が配列を共有させ、次の書き込みのたびに全体のコピーが起きていた。
- 完了条件: 証明が通ったプログラムの C に、`lemma` の呼び出し・`assert`・不変条件だけが読む `let` が残らない。プログラムが読む `let` の値は変わらない。
- 結果: 完了条件を満たした（[ADR 0192](adr/0192-locals-that-only-proofs-read.md)）。

**C7 チャネルの寿命と、読んだ値**
- 背景: `Shared<T>` を足すときの点検で、チャネルの不具合が 2 つ見つかった。どちらも v1.1.0 までの版にある。
  - `scope` の本体で `let v = f()?` のあとにチャネルを作ると、タスクを待つ前にチャネルが消えた。`?` のうしろの文を `match` の腕の中へ移していたので、チャネルも腕の終わりで消えていた。
  - `fn a(rx: Recv<Int>) -> Int { return b(rx) }` のように包んだ関数は、`a(rx) == a(rx)` が証明された。1 つの式だけの関数は、定義を等式として証明に使う。その式が引数だけで決まるかを、チャネルの端については調べていなかった。
- 完了条件: `scope` の本体の文は、`?` があっても 1 つのブロックに残る。チャネルの端を受け取る関数の値は、呼ぶたびに別の値として読む。
- 結果: 完了条件を満たした。直す前の版で失敗する例を `tests/chan/after_try.kei` と `tests/sound/channel_reads.kei` に置いた。

**L30 値として渡した関数の名前**
- 背景: パッケージが自分の関数 `half` を `twice(half, n)` のように値として渡すとき、`kei` に渡したパッケージにも `half` があると、そちらが呼ばれていた。型が合えばエラーにならず、結果だけが変わる。関数の値を入れた L6 のときからある。
- 完了条件: 名前は、書いた場所のパッケージの関数を指す。同じ名前の関数がほかにあっても、結果が変わらない。
- 結果: 完了条件を満たした。証明は、実際に呼ばれる関数について行っていたので、証明された契約に誤りはなかった。
**S24 `std/bigint` と `std/decimal` を速くする**
- 背景: 金額の計算に出てくる数は、ほとんどが 18 桁までで収まる。それでも 1 回の足し算ごとに配列を作っていた。割る数の一番上の桁（10 億進）が小さいと、割り算の見積もりが外れて、引き算を何度も繰り返していた。
- 完了条件: 18 桁までの数は配列なしで計算する。関数も契約も変えない。無作為な値で、結果が Python と一致する。
- 結果: 完了条件を満たした（[ADR 0190](adr/0190-decimal-numbers.md)）。30 万回の足し算は 50 ミリ秒から 22 ミリ秒、小数点以下 2 桁への丸めは 120 ミリ秒から 55 ミリ秒になった（この環境で測った値。P11 の分を含む）。

**L27 定数**
- 背景: 上限や区切り文字のような値に名前を付ける書き方がなく、`fn max_body() -> Int { return 8192 }` のような関数を書いて `max_body()` と呼んでいた。
- 完了条件: `const NAME: T = 値` と書け、コードと契約の両方で値が分かる。型の `where` とあふれを、使っていない定数でも証明する。同じ名前の変数やパターンが、定数の意味を黙って変えることがない。v1.0 で通るプログラムの意味は変わらない。
- 結果: 完了条件を満たした（[ADR 0191](adr/0191-constants.md)）。

**D24 業務の決まりを DDD の形で書く**
- 背景: 値オブジェクト・集約・リポジトリのような形のプログラムが、Kei でどこまで無理なく書けるかを確かめていなかった。
- 内容: 注文を扱う小さなプログラムを書く。書けた所は例と説明にし、書きにくい所は項目にする。DDD のための構文を足すことは目的にしない。
- 完了条件: 例のすべての関数が証明され、動きを CI で確かめる。部品の対応と、今できないことが 1 つの文書で分かる。
- 結果: 完了条件を満たした（[`examples/shop`](../examples/shop)、[業務の決まりを Kei で書く](09-domain-models.md)）。値オブジェクト・集約・不変条件・ドメインイベントは、今ある仕組みで足りた。足りない点は L26・L28・L29・V37 にした。取り組む順番もこのとおりとする。

**L26 `opaque struct` の `==`・`Hash`・`to_str`・JSON**
- 背景: `opaque struct` は中身を隠すので、これらをどれも持たない（[ADR 0181](adr/0181-opaque-struct.md)）。そのため、`Decimal` をフィールドに持つ金額の型も、`==` で比べられず、`to_str` で表示できず、JSON に書けない。
- 完了条件: 作ったパッケージが、見せてよいものを宣言できる。`std/decimal` の `Decimal` をフィールドに持つ `struct` を、`==` で比べ、表示し、JSON で読み書きできる。宣言していないものは、今までどおりエラーになる。
- 結果: 完了条件を満たした（[ADR 0193](adr/0193-functions-for-constraints.md)）。宣言に、同じパッケージの関数を指定できる（`Show(format)`、`Json(format, of_text)`、`Eq(same)`）。`struct` と `enum` でも使える。

**L28 ヴァリアントを関数の値として渡す**
- 背景: 層をまたぐたびに、下の層のエラーを上の層のエラーで包む。`core.map_err(r, Refused)` と書けないので、包むだけの関数を層の数だけ書いている。
- 完了条件: フィールドのあるヴァリアントを、関数型の引数に渡せる。型引数も決まる。
- 結果: 完了条件を満たした（[ADR 0194](adr/0194-variants-as-function-values.md)）。

**L29 外の世界に触れる関数を引数で渡す**
- 背景: 関数の値は、ケイパビリティや `inout` を取れない（[ADR 0028](adr/0028-function-values-by-defunctionalization.md)）。そのため、リポジトリを引数で受け取り、テストのときだけメモリの上の物に差し替える書き方ができない。
- 内容: 関数の値は、渡した関数ごとに呼び出し先が決まるので、証明では普通の呼び出しと同じに扱えるはずである。外の世界に触れることは、型（`fn(Fs, OrderId) -> ..`）に出る。
- 完了条件: `examples/shop` の「読む・決める・書く」を、ファイルの上の注文とメモリの上の注文の両方で動かせる。契約の中では、そのような関数を使えない。
- 結果: 完了条件を満たした（[ADR 0195](adr/0195-functions-with-effects-as-arguments.md)）。`app.handle` が、`store` と `memory` の両方で動く。

**V37 配列の合計についての補題**
- 背景: 「合計は、明細の金額の和に等しい」は、集約の不変条件としてよく出てくる。今は、和の `spec fn` と、要素を足したとき・変えたときの補題を、集約ごとに書いている。補題は関数の値を受け取れないので、std に 1 つ置くこともできない。
- 完了条件: `examples/shop` の `order` から、和についての `spec fn` と補題がなくなる。
- 結果: 完了条件を満たした（[ADR 0196](adr/0196-sums-of-arrays.md)）。補題が関数を受け取れるようになり、`std/arrays` に `sum_of` と 4 つの補題を置いた。

**C6 タスクのあいだで値を共有する**
- 背景: AI ベンチの口座サーバーを書くと、接続ごとのタスクが 1 つの状態を使う形が書けず、1 つのループで全部の接続を扱うしかなかった。Go の 173 行に対して 493 行あった。
- 完了条件: 口座サーバーを、接続ごとに 1 つのタスクで書ける。ロックの解き忘れとデッドロックは書けない。中の値が型の `where` を満たすことは、証明される。毎秒の要求の数が Go と同じくらいである。
- 結果: 完了条件を満たした（[ADR 0197](adr/0197-shared-values-behind-a-lock.md)）。口座サーバーは 323 行になった。毎秒の要求の数は、1 件ずつ送ると Go の 1.1〜5 倍、100 件ずつ送ると 0.7〜1.2 倍である。

**S25 チェックサムと、数とバイト列の変換**
- 背景: AI ベンチの 5 本のうち 2 本が、CRC-32 の表と、「4 バイトの長さ」のような数の読み書きを自分で書いていた。Go には標準ライブラリにある。
- 完了条件: 2 本の答えから、表と変換の関数がなくなる。関数はすべて証明済みで、書いた数を読むと元に戻ること、2 つに分けて計算しても同じチェックサムになることを、契約と補題から示せる。
- 結果: 完了条件を満たした（[ADR 0199](adr/0199-checksums-and-numbers-in-bytes.md)）。`std/decimal` も使って 3 本を書き直し、キーバリューストアは 400 行から 311 行、レイトレーサーは 417 行から 380 行、請求書は 528 行から 238 行になった（空行を除く。Go は 215 行・278 行・245 行）。

**S26 ファイルを少しずつ扱う**
- 背景: 大きなファイルの先頭から決まった長さずつ読むには、読んだ部分を持つ仕組みを自分で書く。壊れた末尾を消すには、ファイル全体を写して名前を変えるしかない。書いた内容をディスクまで届けたことを確かめる方法もない。
- 完了条件: キーバリューストアの答えから、読んだ部分を持つ型と、ファイルを写す関数がなくなる。停電のあとにも残る保存が書ける。
- 結果: 完了条件を満たした（[ADR 0200](adr/0200-files-in-pieces-and-on-the-disk.md)）。答えは 275 行になった（Go は 215 行）。

**S27 HTTP の本文を少しずつ受け取る**
- 背景: `http.fetch` は本文を全部メモリに持ち、失敗を文字列で返す。大きな本文と、時間切れの見分けが要るプログラムは、HTTP の応答の読み取りを自分で書いている（AI ベンチの一括取得で約 110 行）。
- 完了条件: 一括取得の答えが、応答の読み取りを自分で書かずに全テストを通る。
- 結果: 完了条件を満たした（[ADR 0201](adr/0201-http-bodies-in-pieces.md)）。答えは 368 行から 233 行になった（Go は 154 行）。

**S28 配列の途中に入れる・途中から取る**
- 背景: 並び順のある列（注文の待ち行列など）を持つプログラムは、要素をずらすループと、その不変条件を自分で書いていた。Go には `slices.Insert` と `slices.Delete` がある。
- 完了条件: `06-market` と `07-market-change` の答えから、要素をずらすループがなくなる。
- 結果: 完了条件を満たした。`arrays.insert(&xs, i, x)` と `arrays.remove(&xs, i)` の契約は、どの要素がどこへ動くかを全部言うので、「整列した配列に入れても整列している」ことがそのまま証明できる。

**L31 式の途中の分岐に書く `?`**
- 背景: `return Ok(match a { Some(s) => Some(num(s)?), None => None })` のように、値を `Ok(..)` で包むと、分岐の中の `?` がエラー（K0225）になった。先に `let` へ取り出せば通るが、意味は変わらない。
- 完了条件: いつも計算する所にある `if`・`match` の分岐に `?` と `&x` を渡す呼び出しを書けて、計算の順番が左から右になる。今までのプログラムの証明と C が変わらない。
- 結果: 完了条件を満たした（[ADR 0203](adr/0203-question-marks-in-branches.md)）。無作為に作った 1,200 個の式の結果が、左から右に計算する模型と一致した。

**P12 初回の証明を速くする**
- 背景: 直したあとのビルドは Go とほぼ同じ時間だが、キャッシュのない初回は証明がすべて走る。AI ベンチのレイトレーサーの答えは 50 秒かかり、Go は 3.9 秒である。
- 完了条件: AI ベンチの答え 7 本の初回のビルドが、どれも 10 秒以内になる。証明する契約は減らさない。

**X22 攻撃する側の入力を送る隠しテスト**
- 背景: セキュアさを、言語の仕組みの説明でしか示せていない。書いたプログラムが攻撃に耐えるかは測っていない。
- 内容: 長すぎる行、大きさを偽った長さ、終わらない接続、パスやヘッダーへの埋め込みなどを、サーバーとファイルを読む課題の隠しテストに足す。Kei と Go に同じ入力を送る。
- 完了条件: 攻撃ごとに間違った答えの見本があり、隠しテストが見分ける。Kei と Go の答えは全部合格する。

**X21 完成度の差が見える課題**
- 背景: 今の 5 本は、Go でも Kei でも全部合格する。どちらの言語で書いた物のほうが完成度が高いのかが分からない。
- 内容: データの競合・桁あふれ・途中で止まったあとの復旧・動いているコードへの仕様変更のように、見えているテストを通っても間違いが残りやすい課題を作る。どちらの言語にも同じ説明を渡し、Go に不利な書き方をしない。
- 完了条件: Go と Kei の答えと、間違った答えの見本があり、隠しテストが間違いを見分ける。
- 結果: 完了条件を満たした（[ADR 0202](adr/0202-tasks-that-hide-mistakes.md)）。課題は `06-market`（株の売買）と `07-market-change`（そのプログラムへの機能の追加）の 2 つで、間違いの見本は 17 個ある。データの競合は `01-bank`、復旧は `03-kv` が調べる。モデルではまだ測っていない。

**S18 std の公開関数の見直し**
- 背景: v1.0 からは、公開した関数の形を変えられない。読み直すと、型や説明からは分からない動きが 6 つあった。`http.serialize` は渡した文字列をそのまま書き出し、`fs.read_at` はパイプだと指定より多く読み、`tls.write` は成功を `""` で表していた。
- 完了条件: 6 つとも、契約どおりに動くか、`Result`・`Option` で失敗を返す。形を変えなかったものは、理由を書く。
- 結果: 完了条件を満たした（[ADR 0164](adr/0164-public-functions-of-std-before-v1.md)）。

### P 性能（Gemini Neon 担当を想定）

**P1 ベンチスイートと回帰 CI**
- 完了条件: bench/ に 10 本以上（数値・文字列・配列・構造体・HTTP・JSON）と C/Go の対応版。CI でベンチを走らせ、前回比 10% 以上の悪化で警告。結果を README の表に自動反映。
- 結果: `bench/` は 10 本になった（`trees`・`msort`・`collatz`・`json`・`http` を追加）。Go 版はすべてに、C 版は libc だけで書ける 6 本にあり、出力が一致することを毎回確かめる。`Bench` ワークフローは、実行時間がベースより 10% 以上遅いと警告を出し、20% 以上で失敗する。`main` への push では [bench/README.md](../bench/README.md) の表を書き直してコミットする（[ADR 0076](adr/0076-benchmark-suite-and-regression-warnings.md)）。測定中に、F64 の掛け算と足し算が C コンパイラで融合積和にまとめられていた不具合を見つけて直した。`trees` は C の約 5 倍遅く、P2 で改善する。

**P2 RC 最適化**
- 内容: 借用推論で inc/dec を削減（Perceus の borrow 推論）、一意性解析で COW のコピーを除去。
- 完了条件: bench/records.kei・strings.kei で RC 操作数が半減（計測カウンタで確認）、実行時間 20% 以上短縮。全テスト通過。
- 結果: 計測カウンタ（ランタイムを `-DKEI_RC_STATS` でコンパイル）で測ると、`records` と `strings` のループには RC 操作がすでに残っていなかった（inc は 0）。そこで、RC 操作の多い `trees`・`maps`・`json`・`http` を対象にした。`match` の束縛の借用、最後の使用での移動、フィールドの取り出しと書き戻し、要素がコンパイル時に決まる配列リテラルの静的化により、inc は `trees` で 1,485 万から 0、`maps` で 3,096 万から 696 万、`json` で 8,660 万から 2,500 万になった。命令数は `trees` で 51%、`json` で 17% 減った（[ADR 0077](adr/0077-ownership-moves-and-borrows.md)）。

**P3 生成 C の最適化**
- 内容: 小さな構造体のアンボクシング、インライン化のヒント、証明済み事実による境界検査除去の拡大。
- 完了条件: bench/ の幾何平均で C 版の 1.5 倍以内。
- 結果: P2 のあとで、C 版のある 6 本の幾何平均はすでに C の約 0.9 倍だった。平均は `strings`（C より 7 倍速い）に引っぱられるので、各ベンチも確かめた。1.5 倍を超えていたのは `trees`（2.6 倍）だけだった。原因は、24 バイトのような 2 のべき乗を割り切らない要素のバッファが空きリストを通らず、musl の遅い malloc と free を呼んでいたことである。空きリストを要素の大きさによらず使えるようにし、1 クラスあたり 8 MiB まで持てるようにした。`trees` は 24% 速くなった（[ADR 0078](adr/0078-pool-buffers-of-any-element-size.md)）。実行時検査は完全に証明されたビルドではすでに消えており、ほかのベンチは C の 1.2 倍以内だったので、インライン化と境界検査の除去には手を付けていない。

**P4 再帰的な型の箱を小さくする**
- 内容: 再帰的な型の箱（ADR 0010）は 1 要素の配列で、32 バイトのヘッダを持つ。これを参照カウントと値だけの専用の表現にする。共有と解放、等値、PBT のハーネス、タスク間のコピーで、箱を配列と区別して扱う。
- 完了条件: `bench/trees` が C 版の 1.5 倍以内（P3 のあとで約 2 倍。手で書き換えた C では約 1.4 倍になった）。全テスト通過。
- 結果: 生成する C で、箱を配列と分けて `kei_box`（参照カウントと値だけ）で表すようにした。`Tree` の箱は 64 バイトから 32 バイトになり、`trees` は C の約 2 倍から約 1.4 倍になった。実装中に、値渡しの構造体と末尾再帰の除去が重なると clang が誤った結果を出すことを見つけ、検査付きのビルドでは避けた（[ADR 0079](adr/0079-compact-boxes-for-recursive-types.md)）。

**P10 変わった部分の C だけをコンパイルし直す**
- 背景: 証明は変わった関数だけをやり直すのに、C は全部コンパイルし直している。Go（パッケージごとに結果を取っておく）と Zig（変わった関数だけを作り直す）のコンパイラを調べて見つけた差である。
- 完了条件: `examples/todo` の関数を 1 つ直したあとの `kei build` が 0.7 秒以内。ベンチの 14 本は、速さも大きさも変わらない。
- 結果: 完了条件を満たした。`examples/todo` は 1.4 秒から 0.5 秒に、`kei` 自身は 16 秒から 2.7 秒になった（[ADR 0170](adr/0170-compile-only-what-changed.md)）。

## 6. 運用ルール（止まらずに進めるために）

1. **取り方**: 自分の系統で、依存がすべて ✅ の、表の上から最初の ⬜ を取る。取ったら §4 の状態を 🚧 にして（1 行の変更だけをすぐ main へ入れてよい）、ブランチを切る。
2. **1 マイルストーン = 1 ブランチ = 1 PR**。完了条件をすべて満たし CI が通ったら自分でマージしてよい。マージ時に状態を ✅ にし、CHANGELOG に 1 行足す。
3. **区切りでは止まらない**: マージしたら 3 行で報告（何ができたか・PR・次に取る ID）して、すぐ次の ⬜ を取る。
4. **止まってよいのは次の場合だけ**: (a) 取り消せない操作（リリースタグ、リポジトリ設定、外部への公開）、(b) ❓ の項目、(c) 同じ完了条件で 3 回失敗。(c) のときは ⛔ にして理由を §5 の該当項に追記し、依存しない別の ⬜ へ移る。
5. **衝突の回避**: L と V は `src/typeck.rs`・`src/verify.rs` を、C と S は RUNTIME と `std/` を共有する。同時に進めるときは小さく刻んで早くマージし、std を変えたら `kei __regen` で `compiler/stdlib`・`compiler/genrt` を、`KEI_REGEN=1 target/testrun selfhost` で seed を再生成してからマージする。
6. **性能系の依頼（P）**: Neon に渡すときは「完了条件」と「触ってよいファイル」をそのまま渡し、結果は通常どおり PR で受ける。
7. **追加・変更**: 新しいマイルストーンは系統の末尾に ID を足し、依存と完了条件を書いてから着手する。完了条件のないマイルストーンは作らない。
8. **設計判断**: 後から理由を確かめたくなる判断は [docs/adr/](adr/README.md) に ADR として残し、ロードマップからは参照だけにする。ドキュメントに日付は書かない（CHANGELOG のリリース日を除く）。

## 7. README の M0〜M5 との対応

| README | この文書 |
|---|---|
| M0・M1・M2a〜M2d | 完了済み（v0.1.0） |
| M2e 型検査の移植・ジェネリクス | 完了済み（型検査の移植は S10、ジェネリクスは L1） |
| M3 構造化並行 | V4・C1〜C4 |
| M4 protocol | V7・V8 |
| M5 MCP・Lean・AI ループ | X1〜X6・V6 |

## 8. やらないこと（v1.0 まで）

- LLVM/Cranelift バックエンド（C 生成 + `zig cc` で性能目標を満たす限り）。
- GC、例外、マクロ、オーバーロード、暗黙変換（02-concept の「暗黙ゼロ」）。
- 中央パッケージレジストリ（Go と同じく git ＋ チェックサムで十分。必要になったら proxy/sumdb 相当を検討）。
- Wasm ターゲット（要望が出たら P 系統に追加）。
- C のコードやライブラリを Kei のプログラムやパッケージから呼ぶ仕組み（Go の cgo に当たるもの）。証明の及ばないコードが混ざり、1 つのファイルで動く実行ファイルも作れなくなる。足りない機能は Kei で書く。ランタイムにも、C の標準ライブラリと OS のほかの依存は足さない。

## 9. 出典

- Verify0: AI エージェントは検証済みリポジトリを作れるか（NeurIPS 2026）: https://atlas.scime.ai/paper/91319/verify0-can-ai-agents-build-formally-verified-software-repositories
- Neuro-Formal Verification（エージェント型の言語非依存検証）: https://arxiv.org/html/2608.21516v1
- AxDafny: https://www.alphaxiv.org/abs/2606.32007
- AI と形式検証の現状（2026）: https://stepto.net/blog/ai-formal-verification-vericoding-specifications-2026
- vericoding ベンチマーク: https://arxiv.org/pdf/2509.22908
- Lean FRO Year 4 ロードマップ: https://lean-lang.org/fro/roadmap/y4-1
- Rust → Lean 検証パイプラインと AI 証明器: https://arxiv.org/abs/2605.30106
- Zig 0.16.0 リリースノート（`std.Io`）: https://ziglang.org/download/0.16.0/release-notes.html
- Go 1.27 リリースノート: https://go.dev/doc/go1.27
- Mojo 1.0.0: https://mojolang.org/releases/v1.0.0/
- Gleam ロードマップ: https://gleam.run/roadmap
- Verus: https://verus-lang.github.io/verus/guide/toc.html
- j5ik2o「AI エージェント時代の仕様検証と実装検証」（Zenn）: https://zenn.dev/j5ik2o/articles/42b724a8f7b533
- libcrux ML-KEM の検証: https://cryspen.com/post/ml-kem-verification/
- 形式検証の強みと限界（Cryspen）: https://cryspen.com/post/strengths-and-limitations/
