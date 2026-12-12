# 01. 現状リサーチ：AI時代の「検証可能で速いシングルバイナリ言語」

調査日: 2026-12-12

## 0. 要約（結論を先に）

1. **AI にとって一番「通る」検証方式は SMT 自動証明（Dafny 型の requires/ensures）**。
   vericoding ベンチマーク（12,504 仕様）で既製 LLM の成功率は Dafny 82.2% / Verus 44.2% / Lean 26.8%。
   対話型証明（Lean）は表現力最強だが、AI が自力で通せる率は低い。→ 主軸は SMT、難所だけ Lean に逃がす二段構えが現実的。
2. **「コードレビュー不要」の正体は「仕様レビューへの置き換え」**。de Moura も「形式的な仕様文がトラストアンカーであり、人間が読める仕様が必要」と強調。
   → 言語は「人間が読むのは仕様・エフェクト・プロトコルだけで済む」構造にすべき。
3. **分散/並行の正しさは Quint / TLA+ / P のような状態機械モデル検査が強い**が、どれも「実装コードとは別物」。仕様と実装の乖離が最大の弱点。
   → 実装言語の中に「プロトコル（状態機械）」を一級市民として持ち、モデル検査と実装を同じソースから得る設計に勝機がある。
4. **AI 向け新言語ブームは 2026 年に本格化**（Vercel Zero, Vera, Kōdo, MoonBit, Mog など）。共通項は「明示的エフェクト/ケイパビリティ」「JSON 構造化診断」「暗黙の振る舞いの排除」。
   ただし **「契約の静的証明 + 構造化並行 + ネイティブ単一バイナリ + 状態機械検査」を全部持つ言語は見当たらない**（ここが空白地帯）。
5. **メモリモデル**は「Rust の借用 + ライフタイム」より「Hylo の可変値セマンティクス（MVS: Mutable Value Semantics。パッケージ管理の Minimal Version Selection とは別語）+ Koka/Lean の Perceus 参照カウント」のほうが、検証器にも AI にも優しい（エイリアスがないため SMT エンコードが単純で、ライフタイム注釈も不要）。
6. **非同期**は Zig 0.16 の `std.Io`（I/O をケイパビリティとして渡し、関数の色分けを回避）と構造化並行（キャンセル伝播）の組み合わせが最新の筋。

---

## 1. 形式検証系言語

| 言語 | 方式 | 実行コード生成 | AI 適性 | 本プロジェクトへの示唆 |
|---|---|---|---|---|
| **Lean 4** | 依存型・対話型証明 + tactic | C 経由でネイティブ（RC ランタイム） | 表現力最強。vericoding 26.8% と自力成功率は低め。数学では AlphaProof / Aristotle 等が実績 | 「最後の砦」の証明バックエンドとして使う（エクスポート先） |
| **Quint** | TLA 論理の型付き実行可能仕様。Apalache（SMT）/ シミュレータ | なし（仕様専用） | LLM Kit・MCP サーバあり。Thoughtworks Radar 掲載 | 状態機械 + 不変条件の書き味はそのまま取り込みたい。実装との接続はモデルベーステスト止まり |
| **TLA+ / PlusCal** | 明示状態モデル検査（TLC）・TLAPS | なし | LLM 生成精度は低い（自然言語→TLA+ の意味的正しさ 8.6% という報告） | 構文が AI / 人間に不親切だと精度が落ちる好例 |
| **P**（AWS） | 通信状態機械 + モデル検査 | C#/C へ部分的 | AWS の S3 等で実績 | 「メッセージ駆動の状態機械」は非同期言語の核にできる |
| **Dafny** | auto-active（requires/ensures/invariant → Boogie → Z3） | C#, Go, Java, JS, Python へトランスパイル | **82.2%** と最も AI 向き。ただし合成的仕様（DafnyComp）では 7% に急落 | 主軸の検証方式として採用。合成性（モジュール間仕様）に工夫が要る |
| **F\*** | 依存型 + エフェクト + SMT | Low\* → C（HACL\* 暗号ライブラリが Firefox/Linux で稼働） | 2026 年のエージェント実績は乏しい | 「エフェクト × 検証 × C 生成」の先行例。Low\* の設計は参考になる |
| **Verus** | Rust 上の SMT 検証（所有権で単純化） | Rust そのもの | 44.2%。AutoVerus / VeruSAGE など MSR が AI 証明生成を研究 | 所有権によってエイリアスが消えると SMT が楽になる、という知見 |
| **Liquid Haskell** | 篩型（refinement types）+ SMT | GHC | 型注釈の延長で書ける | 篩型 `{v:Int | v > 0}` は契約より軽く、AI が書きやすい |
| **SPARK/Ada** | GNATprove（Why3 + SMT）、実行時エラー不在の証明 | ネイティブ、ランタイムなし構成可 | 産業実績（航空・鉄道・NVIDIA ファームウェア） | 「段階的保証レベル（Stone/Bronze/Silver/Gold/Platinum）」は採用したい考え方 |

### 重要な数字（AI × 検証）
- vericoding ベンチマーク（arXiv 2509.22908, POPL 2026 Dafny WS）: Dafny 82.2%, Verus 44.2%, Lean 26.8%（12,504 仕様）。
- Dafny でも「複数関数にまたがる合成的仕様」では成功率が大幅に落ちる → **関数ごとに閉じた小さな契約** を言語が強制すると AI が通しやすい。
- Lean は人手 + AI では数学で圧倒的実績。プログラム検証では「仕様が正しいか」が依然ボトルネック。

## 2. シングルバイナリ／非同期／メモリ安全系

| 言語 | メモリ | 非同期 | バイナリ | 示唆 |
|---|---|---|---|---|
| **Go** | GC | goroutine + channel（色なし） | 静的単一バイナリ・クロスコンパイル容易 | 開発体験の目標値。ただし GC ランタイム同梱・nil・データ競合は型で防げない |
| **Rust** | 所有権 + 借用 + ライフタイム | async/await（関数の色分け、Pin、ランタイム選択問題） | 単一バイナリ可 | 安全性は最強クラスだがライフタイムと async の複雑さが AI にも人間にも重い |
| **Zig** | 手動（allocator 引数） | 0.16 で `std.Io` 導入。I/O をケイパビリティとして注入、`async`（並行してもよい）と `concurrent`（並行必須）を区別、cancel 対応 | 単一バイナリ・`zig cc` で強力なクロスコンパイル | 「I/O を値として渡す」ことで色分け問題を回避する設計は採用候補。C バックエンドのツールチェインとしても使える |
| **Odin** | 手動 + context allocator | なし（スレッド） | 単一バイナリ | 暗黙の `context` は AI には見えにくい（反面教師） |
| **Vale** | 世代参照 + 領域借用 | — | — | 開発停滞気味。世代参照には実行時チェックのコストがかかる |
| **Roc** | Perceus 系 RC、純粋関数型 | プラットフォームが I/O を提供 | 単一バイナリ | 「アプリはピュア、I/O はプラットフォーム」分離は検証に好都合 |
| **Koka** | Perceus（コンパイル時 RC 最適化、in-place 更新） | エフェクトハンドラで async を表現 | C 経由ネイティブ | 型付きエフェクト行 `<io,exn,div>` は最重要の参考 |
| **Austral** | 線形型 + ケイパビリティ | — | C 経由 | 言語仕様を意図的に小さく保つ思想（AI が全仕様をコンテキストに載せられる） |
| **Hylo** | 可変値セマンティクス（参照を一級値にしない） | — | LLVM | エイリアスなしで Rust 並みの安全性、ライフタイム注釈不要 |

## 3. AI 向け新言語（2026）

| 言語 | 特徴 | 欠けているもの |
|---|---|---|
| **Vercel Zero** | ネイティブ、ヒープ割当が可視、`World` ケイパビリティ、`zero check --json`（安定エラーコード + 修復 ID）、`zero fix --plan`、`zero skills` | 契約検証・モデル検査なし |
| **Vera** | 変数名なし（型付き De Bruijn）、requires/ensures を Z3 で証明し、無理なら実行時チェック、エフェクト行、Wasm 出力 | ネイティブ単一バイナリではない、並行は弱い |
| **Kōdo** | 契約 + Z3、ネイティブ + 「コンパイル証明書」、`@confidence` が低いとビルド停止 | 実態不明（マーケ色が強い） |
| **MoonBit** | AI ネイティブなツールチェイン、トップレベル型注釈必須 | 保証はコンパイル時の型検査まで |
| **BAML / DSPy / LMQL** | LLM 呼び出しの型付け | 汎用言語ではない |

**共通して効いている設計**: (a) 暗黙を消す（エフェクト・割当・I/O を明示）、(b) エラーメッセージを機械可読にし修復案を付ける、(c) 仕様（契約）を書かせてソルバで検証、(d) 言語仕様を小さく保つ。

## 4. 空白地帯（ここを狙う）

既存言語のどれも同時に満たしていない組み合わせ:

1. **SMT による契約の静的証明**（Dafny 級の AI 成功率）
2. **ネイティブ単一バイナリ、GC なし**（Go 級の配布性、C 級の速度）
3. **型付きエフェクト/ケイパビリティ**（何に触るかがシグネチャで分かる）
4. **構造化並行 + データ競合なし**（Go の書きやすさ × Rust の安全性）
5. **プロトコル（状態機械）を実装言語の中で宣言し、モデル検査と実装を同じソースから得る**（Quint/P の強み × 実装の一致）
6. **AI 向けツールチェイン**（JSON 診断、修復案、検証証明書、小さな仕様）

## 出典
- vericoding ベンチマーク: https://arxiv.org/pdf/2509.22908 / https://popl26.sigplan.org/details/dafny-2026-papers/13/A-benchmark-for-vericoding-formally-verified-program-synthesis
- de Moura "Proof assistants in the age of AI": https://leodemoura.github.io/blog/2026-2-18-proof-assistants-in-the-age-of-ai
- Quint: https://github.com/informalsystems/quint / https://www.thoughtworks.com/radar/languages-and-frameworks/quint
- 検証言語・AI 向け言語のランドスケープ: https://github.com/cognitive-fab/poly/blob/main/docs/research/landscape-2026-09.md
- Verus: https://www.microsoft.com/en-us/research/publication/verus-a-practical-foundation-for-systems-verification/
- AutoVerus: https://arxiv.org/abs/2409.13082
- Zig 新 async I/O: https://andrewkelley.me/post/zig-new-async-io-text-version.html
- Koka: https://github.com/koka-lang/koka/
- Hylo（MVS）: https://tamnd.github.io/brain/research/memory-management/ownership/03_hylo_val/
- Vera: https://github.com/aallan/vera
- Vercel Zero: https://www.marktechpost.com/2026/05/17/vercel-labs-introduces-zero-a-systems-programming-language-designed-so-ai-agents-can-read-repair-and-ship-native-programs/
- Kōdo: https://kodo-lang.dev/
- 構造化並行・セッション型によるデッドロックフリー: https://arxiv.org/html/2506.20356v1
