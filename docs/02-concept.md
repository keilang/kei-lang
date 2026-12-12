# 02. 言語コンセプト（Kei / 契）

> 「AI が実装を書き、機械が証明し、人間は仕様だけを読む」ためのシステム言語

ステータス: **方針確定**（SMT 主軸 + Lean 逃げ道、PBT も主軸）。実装の進み具合は README のロードマップを参照。

## 1. 設計原則

1. **レビュー対象は仕様だけ**: 人間が読むべきもの（契約・エフェクト・プロトコル・`assume`）がシグネチャ周辺に集まり、本体は機械が保証する。
2. **暗黙ゼロ**: null なし、例外なし、暗黙変換なし、オーバーロードなし、マクロなし、グローバル可変状態なし、隠れた割当・I/O なし。
3. **証明とテストの二本柱**: SMT 自動証明（Dafny 型）と、契約から自動生成するプロパティベーステストの両方を主軸に据える。Lean は難所の逃げ道。
4. **Go 並みの配布性**: `kei build` で静的リンクの単一ネイティブバイナリ。GC なし、VM なし。必要な小さなランタイム（アロケータ・スケジューラ）は静的リンクされる。
5. **言語仕様を小さく**: 仕様書全体を LLM のコンテキストに載せられるサイズ（目標: 文法 + 意味論で 30 ページ以内）。
6. **ツールは機械可読ファースト**: すべての診断は JSON・安定エラーコード・修復案付き。

## 2. 主要機能

### 2.1 型と契約（篩型 + requires/ensures）
```kei
type Port = Int where 1 <= self && self <= 65535

fn binary_search(xs: [Int], key: Int) -> Option<Index>
  requires sorted(xs)
  ensures  match result {
             Some(i) => xs[i] == key,
             None    => forall i in 0..len(xs): xs[i] != key,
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
    if xs[mid] == key { return Some(mid) }
    else if xs[mid] < key { lo = mid + 1 } else { hi = mid }
  }
  None
}
```
- 配列境界・整数オーバーフロー・ゼロ除算・`match` の網羅性は**常に**証明義務（SPARK の「実行時エラー不在」相当が既定）。
- 証明できない契約は**コンパイルエラー**（既定）。`--allow-runtime-checks` 時のみ実行時チェックに降格し、レポートに明記する（v0.1 では `kei build --allow-tested` で PBT 合格を条件に実行時チェック付きビルドを許可し、`--no-verify` で検証自体を省略する）。

### 2.2 保証レベルの明示（SPARK の段階的保証を拡張）
各関数は検証レベルを持ち、`kei verify` は**検証証明書**（JSON）を出す（v0.1 では証明書は `kei cert` が出力し、レベルは `proved+tested` / `proved` / `tested` / `failed` / `unverified` の 5 種。`std/os` などの `extern fn` は `trusted_externs` に記録され、`assumed` は現時点では空配列）:
- `proved` … SMT で証明済み
- `proved(lean)` … Lean 4 にエクスポートして証明済み（難所の逃げ道）
- `tested` … プロパティベーステストのみ（`ensures` から自動生成）
- `assumed` … `assume` / `extern` による信頼境界 → **人間レビュー必須箇所としてリストアップ**

→ 人間は「証明書の `assumed` 一覧」と「公開 API の契約」だけをレビューすればよい。

### 2.2b プロパティベーステスト（証明と並ぶ主軸）
証明と PBT を「二本柱」にする。証明は**モデル（ソース意味論）**の正しさを、PBT は**実際にコンパイルされたバイナリ**の正しさを確かめる。両者は補完関係にある。

- **契約から自動生成**: `requires` と篩型から入力ジェネレータを、`ensures` からオラクルを自動で生成する。`kei test` だけで全関数がテストされ、人間も AI もテストを書かなくてよい。
  - ジェネレータは「型の境界値（0, -1, MIN, MAX, 空配列…）」+「SMT ソルバに `requires` を満たす多様な入力を解かせたシード」+ 乱数。前提を満たす入力を効率よく作れる。
- **明示的な `property`**: 
  ```kei
  property reverse_involutive(xs: [Int]) { reverse(reverse(xs)) == xs }
  ```
  同じ宣言を SMT が証明を試み、同時に PBT でも実行する。証明できなくても PBT が通れば `tested` として残る（v0.1 の構文では本体に `assert` 文を書く：`property name(x: Int) { assert ... }`）。
- **反例の資産化**: SMT の反例・PBT の失敗例は縮小（shrinking）して `tests/regressions/` に自動保存し、以後必ず再実行する。
- **決定的**: シード固定で CI でも再現可能。失敗時は再現コマンドを JSON 診断に含める。
- **状態付き PBT**: `protocol` の action をランダムに並べて `actor implements` の実装に流し込み、不変条件を検査する（Quint のモデルベーステストを言語内で実現）。
- **信頼境界の担保**: `extern`（C/FFI）や `assume` は証明できない代わりに PBT が**必須**。証明書には `proved` / `tested(n=10000, seed=…)` の両方を記録する。
- **コンパイラ自身の検証**: 証明済み関数も PBT にかけることで、C 生成・最適化・ランタイムのバグを検出する（翻訳検証の代わり）。

### 2.3 メモリ: 可変値セマンティクス + コンパイル時参照カウント
- Hylo 式 MVS（Mutable Value Semantics。パッケージ管理の Minimal Version Selection とは別語）: 値はすべて独立。参照は一級値にしない（引数の `inout` / `sink` / `let` 渡しのみ）。→ **ライフタイム注釈不要、エイリアス不在**。
- 実装は Koka/Lean の Perceus 方式 RC（コピーオンライト、一意なら in-place 更新）。GC 不要で決定的。
- エイリアスがないので、SMT へのエンコードが単純（ヒープモデル不要に近い）→ 検証の自動化率が上がる。

### 2.4 エフェクトとケイパビリティ
```kei
fn fetch_user(net: Net, id: UserId) -> Result<User, HttpError> / {async, net}
fn total(xs: [Money]) -> Money          // 純粋（エフェクト行なし）
```
- 既定は純粋。I/O はケイパビリティ値（`Net`, `Fs`, `Clock`, `Rand`）を**引数で受け取らないと実行できない**（Zero の `World`、Zig の `Io` と同系）。
- エフェクト行（Koka 式）で `async`, `fail`, `div`（停止しない可能性）を型に表す。`main` だけが全ケイパビリティを受け取る。
- レビューでは「このモジュールはネットに触るか」がシグネチャで即分かる。サプライチェーン対策にもなる。

### 2.5 並行・非同期: 構造化並行 + 色なし async + 型付きプロトコル
```kei
fn handle_all(net: Net, reqs: [Req]) -> [Resp] / {async, net} {
  scope s {                          // 構造化並行: スコープを抜ける前に全タスクが終了 or キャンセル
    let tasks = reqs.map(|r| s.spawn(|| handle(net, r)))
    tasks.map(|t| t.await)
  }
}
```
- **構造化並行**: タスクはスコープより長生きできない。エラー時は兄弟タスクへキャンセル伝播（Zig 0.16 の cancel、Swift/Kotlin/Trio と同系）。
- **データ競合なし**: MVS により共有可変状態が存在しない。共有はチャネル/アクター経由のみ（値は移動またはコピー）。
- **色なし**: `async` はエフェクトの一種。スケジューラ（M:N グリーンスレッド, epoll/kqueue/io_uring）は小さなランタイムとして静的リンク。

### 2.6 プロトコル（状態機械）を一級市民に — Quint を実装言語に内蔵
```kei
protocol TwoPhaseCommit(n: Nat) {
  state  coord: Phase, votes: Map<Rm, Vote>
  init   { coord = Init; votes = {} }
  action vote(r: Rm, v: Vote) requires coord == Collecting { votes[r] = v }
  action decide() requires len(votes) == n { coord = if all(votes, Yes) { Commit } else { Abort } }

  invariant agreement: coord == Commit => forall r: votes[r] == Yes
  temporal  eventually_decides: eventually (coord == Commit || coord == Abort)
}

actor Coordinator implements TwoPhaseCommit { ... }  // 実装がプロトコルの遷移に従うことを型＋契約で検査
```
- `kei check-protocol` で有界モデル検査（初期は明示状態探索、後に SMT/Apalache 的手法）。
- `actor ... implements` により、実装のメッセージハンドラがプロトコルの `action` の精緻化であることを検証 → **仕様と実装の乖離を構造的に防ぐ**（Quint/TLA+ 最大の弱点を解消）。
- チャネルにはセッション型風のプロトコル型を付け、送受信順序の誤りとデッドロックの一部を型で排除。

### 2.7 AI 向けツールチェイン
- `kei check --json` / `kei verify --json`: 安定コード（例 `K0213`）、位置、原因、**反例（SMT モデル）**、修復案パッチ。
  - 反例を具体値で返すのが重要（AI は反例を見ると直せる）。
- `kei explain K0213`, `kei spec`（言語仕様全文を出力: プロンプトに貼れる）。
- 公式フォーマッタ 1 つ・スタイル選択肢なし。トップレベル型注釈必須。
- MCP サーバ（`kei mcp`）で check / verify / explain をエージェントから直接呼べる。
- 決定的ビルド（同じ入力 → 同じバイナリ・同じ証明書ハッシュ）。

## 3. 実装方針（プロトタイプ）

| 項目 | 方針 | 理由 |
|---|---|---|
| コンパイラ実装言語 | **Rust** | 速度・安全性・パーサ/SMT 連携のエコシステム。将来セルフホストは検討（v0.1 では字句解析・構文解析・ローダ・C 生成のセルフホストを `compiler/` で先行実装済み） |
| バックエンド | **C 生成 → `zig cc` / clang で静的リンク** | 最短でネイティブ単一バイナリとクロスコンパイルを実現。Lean・Koka・Nim と同じ実績ある経路。後で LLVM/Cranelift も可 |
| 検証 | 検証条件（VC）の生成 → **SMT-LIB2 テキスト → Z3 / cvc5**（外部プロセス） | ソルバを差し替え可能、コンパイル時のみ必要（実行バイナリには不要） |
| 難所の証明 | Lean 4 へ証明義務をエクスポート | 表現力が要るときの逃げ道 |
| モデル検査 | 自前の明示状態探索（有界）から開始 | 小さく始めて後で強化 |

### マイルストーン
> 以下は設計当初の計画。v0.1 時点の実際の進捗と細分化（検証証明書は M1 で先行実装、M2 を M2a〜M2e に分割し M2d でセルフホストを実施）は [README.md](../README.md#ロードマップ) を参照。

- **M0**（土台）: 字句・構文解析、型検査、C 生成。`fn`/`let`/`var`/`if`/`while`/構造体/列挙型/`match`。`hello`・`fib` がネイティブ単一バイナリになる。
- **M1**（検証の核）: `requires`/`ensures`/`invariant`/`decreases`、篩型、境界・オーバーフロー検査を SMT で証明。反例付き JSON 診断。契約から PBT を自動生成する `kei test`。
- **M2**: エフェクト行とケイパビリティ、`Result`、MVS + RC。
- **M3**: 構造化並行ランタイム（スケジューラ、チャネル、キャンセル）。
- **M4**: `protocol` とモデル検査、`actor implements`。
- **M5**: 検証証明書、MCP サーバ、AI による「仕様だけ書いて実装は生成→検証」ループのデモ。

## 4. 未決事項（議論歓迎）
1. **Lean 連携の形**: 証明義務を Lean 4 の定理としてエクスポートし、証明を取り込む具体的な形式。
2. **並行モデル**: 構造化並行のスケジューラを M:N にするか、まずはスレッドプール + スコープ付きタスクで始めるか。
3. **バックエンド**: C 生成のまま進めるか、どこかで LLVM / Cranelift に移るか。
4. **最初の大きなデモ題材**: 検証済みの HTTP/JSON マイクロサービス、分散合意の小さなプロトコルなど。
