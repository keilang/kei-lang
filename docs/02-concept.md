# 02. 言語コンセプト（Kei / 契）

> 「AI が実装を書き、機械が証明し、人間は仕様だけを読む」ためのシステム言語

ステータス: **方針確定**（SMT 主軸 + Lean 逃げ道、PBT も主軸）。実装の進み具合は README のロードマップを参照。

## 1. 設計原則

1. **レビュー対象は仕様だけ**: 人間が読むべきもの（契約・ケイパビリティ・プロトコル・信頼境界の `extern`）がシグネチャ周辺に集まり、本体は機械が保証する。
2. **暗黙ゼロ**: null なし、例外なし、暗黙変換なし、オーバーロードなし、マクロなし、グローバル可変状態なし、隠れた割当・I/O なし。
3. **証明とテストの二本柱**: SMT 自動証明（Dafny 型）と、契約から自動生成するプロパティベーステストの両方を主軸に据える。Lean は難所の逃げ道。
4. **Go 並みの配布性**: `kei build` で静的リンクの単一ネイティブバイナリ。GC なし、VM なし。必要な小さなランタイム（アロケータ・スケジューラ）は静的リンクされる。
5. **言語仕様を小さく**: 仕様書全体を LLM のコンテキストに載せられるサイズ（目標: 文法 + 意味論で 30 ページ以内）。
6. **ツールは機械可読ファースト**: すべての診断は JSON・安定エラーコード・修復案付き。

## 2. 主要機能

この章のコード片は、すべて現在のコンパイラで型検査が通ります（`tests/cases/docs.json` が確かめます）。言語の正確な定義は [docs/spec/kei.md](spec/kei.md)、日本語の解説は [03-language.md](03-language.md) にあります。

### 2.1 型と契約（篩型 + requires/ensures）
```kei
type Port = Int where 1 <= self && self <= 65535

spec fn sorted(xs: [Int]) -> Bool {
    return forall i in 0..len(xs): forall j in i..len(xs): xs[i] <= xs[j]
}

fn binary_search(xs: [Int], key: Int) -> Option<Int>
    requires sorted(xs)
    ensures match result {
        Some(i) => 0 <= i && i < len(xs) && xs[i] == key,
        None => forall i in 0..len(xs): xs[i] != key,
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
            return Some(mid)
        } else if xs[mid] < key {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    return None
}
```
- 配列境界・整数オーバーフロー・ゼロ除算・`match` の網羅性・ループの停止は**常に**証明義務です（SPARK の「実行時エラー不在」に当たるものが既定）。
- 証明できない関数は `kei build` のエラーになります。`kei build --allow-tested` は PBT に合格した関数に限り実行時チェック付きでビルドし、`--no-verify` は検証を省きます。どちらも証明書の `escapes` に記録されます。

### 2.2 保証レベルの明示（SPARK の段階的保証を拡張）
`kei cert` は関数ごとの保証レベルを JSON の証明書に記録します。レベルは `proved+tested`・`proved`・`proved(lean)+tested`・`proved(lean)`・`tested`・`failed`・`unverified` の 7 つです。

- `proved` は SMT（Z3）で証明済み、`proved(lean)` は SMT が決められなかった義務を Lean 4 で証明して取り込んだもの、`tested` はプロパティベーステストだけで確かめたものです。
- 信頼境界は `trusted_externs`（C で書かれた `extern fn` と、PBT による裏付けの有無）に、検証を弱めた操作は `escapes` に並びます。
- `kei cert --diff` は保証の低下を、`kei review` は「人が読むべき変更」を示します。読むべきなのは、契約・ケイパビリティ・エスケープが変わった関数と、契約が結果を決めていない関数の本体の変更です。
- `kei spec-lock` は公開 API の契約を凍結し、AI が契約を書き換えて証明を通すことを防ぎます。

→ 人間は「契約」と「`kei review` が挙げた箇所」を読めばよい、という分担を目指します。

### 2.2b プロパティベーステスト（証明と並ぶ主軸）
証明と PBT を二本柱にします。証明は**ソースの意味**の正しさを、PBT は**実際にコンパイルされたバイナリ**の正しさを確かめます。両者は補い合います。

- **契約から自動生成**: `requires` と篩型から入力を、`ensures` から判定を作ります。`kei test` だけで全関数がテストされ、テストを書く必要はありません。
- **明示的な `property` と `example`**: `property` は `assert` で性質を書き、SMT で証明しつつ PBT でも実行します。`example` は要求の具体例を契約の隣に書き、契約だけから導けることを証明します。
  ```kei
  fn abs(x: Int) -> Int
      requires x > -9223372036854775807
      ensures result >= 0 && (result == x || result == -x)
  {
      if x < 0 {
          return -x
      }
      return x
  }

  property abs_idempotent(x: Int)
      requires x > -9223372036854775807
  {
      assert abs(abs(x)) == abs(x)
  }
  ```
- **反例の資産化**: 証明が失敗すると、検証器は反例でハーネスを再実行し、本当に再現するかを診断に添えます。`--save-regressions` で再現した入力を保存し、以後の `kei test` で必ず再実行します。
- **決定的**: シードを固定すれば CI でも再現できます。
- **状態付き PBT**: `protocol` の action をランダムに並べて `actor implements` の実装に流し、ビューがずれないかを確かめます。
- **信頼境界の担保**: 外の世界を変えない `extern fn` は PBT で呼ばれ、C の実装が契約を守ることを確かめます。
- **コンパイラ自身の検証**: 証明済みの関数も PBT にかけ、C 生成とランタイムのバグを検出します（翻訳検証の代わり）。

### 2.3 メモリ: 可変値セマンティクス + 参照カウント
- Hylo 式の値セマンティクス（MVS）: 値はすべて独立しています。参照は一級値ではなく、引数の `inout` だけが呼び出し側の変数を書き換えます。→ **ライフタイム注釈が不要で、エイリアスがありません**。
- 実装は Perceus 方式の参照カウントです（コピーオンライト、一意なら in-place 更新）。GC はなく、解放のタイミングは決定的です。
- エイリアスがないので、SMT へのエンコードにヒープのモデルがほとんど要らず、自動証明が通りやすくなります。

### 2.4 ケイパビリティ（エフェクトは別の構文を持たない）
```kei
import "std/os"
import "std/time"

fn greet(con: Console, name: Str) {
    os.print(con, "hello, " + name + "\n")
}

fn uptime(clk: Clock) -> Int {
    return time.monotonic_millis(clk)
}

fn total(xs: [Int]) -> Int {
    var s = 0
    var i = 0
    while i < len(xs)
        invariant 0 <= i && i <= len(xs)
        decreases len(xs) - i
    {
        s = s + xs[i] % 1000
        i = i + 1
    }
    return s
}

fn main(io: Io) {
    greet(io, "kei")
    let t = uptime(io)
}
```
- 既定は純粋です。I/O は、ケイパビリティ（`Fs`・`Net`・`Clock`・`Rand`・`Env`・`Proc`・`Console`）を**引数で受け取らないと実行できません**。`main` だけが根の `Io` を受け取り、それを狭めて渡します。
- エフェクト行は採用しませんでした。外界への作用は受け取るケイパビリティで、失敗は `Result` と `?` で、停止しない可能性は `decreases *` で表します（[ADR 0029](adr/0029-fine-grained-capabilities.md)）。
- 複数のケイパビリティを使う関数には、`capability Transport = Net + Clock` のように組に名前を付けて渡せます（[ADR 0057](adr/0057-named-capability-sets.md)）。
- 「この関数はネットワークに触れるか」がシグネチャで分かり、`kei cert` は関数ごとの `capabilities` を記録します。サプライチェーン対策にもなります。

### 2.5 並行: 構造化並行 + チャネル
```kei
fn square(x: Int) -> Int
    requires -1000000 <= x && x <= 1000000
{
    return x * x
}

fn sum_of_squares(a: Int, b: Int) -> Int
    requires -1000000 <= a && a <= 1000000 && -1000000 <= b && b <= 1000000
    ensures result == a * a + b * b
{
    scope s {
        let ta = s.spawn(square, a)
        let tb = s.spawn(square, b)
        return ta.await + tb.await
    }
}
```
- **構造化並行**: タスクはスコープより長生きできず、ブロックを抜ける前に必ず終わります。`Err` を返したタスクは同じスコープの未開始のタスクを取り消します（[ADR 0031](adr/0031-structured-concurrency.md)）。
- **データ競合なし**: 引数はタスクに移されるので、共有された可変状態がありません。タスク間のやり取りはチャネル（`Chan<T>`、`Send<T>`・`Recv<T>`）と `select` で行います。検証器は `s.spawn(f, x)` を `f(x)` と同じに扱います。
- **色なし**: 関数に async の印はありません。ケイパビリティを受け取るタスクは、epoll / kqueue を使う小さなスケジューラの上で軽量タスクとして動き、ランタイムは静的リンクされます（[ADR 0048](adr/0048-light-tasks.md)）。

### 2.6 プロトコル（状態機械）を一級市民に
```kei
protocol Lock {
    var held: [Bool] = [false, false]

    action take(i in 0..2)
        requires !held[0] && !held[1]
    {
        held[i] = true
    }

    action release(i in 0..2)
        requires held[i]
    {
        held[i] = false
    }

    invariant at_most_one: !(held[0] && held[1])
}
```
- `kei check-protocol` は初期状態から状態を幅優先で探索し、不変条件の違反を最短の反例の手順付きで報告します（[ADR 0039](adr/0039-protocols-and-bounded-model-checking.md)）。不変条件は帰納法でも証明し、証明できなければ探索した範囲までの保証として示します（[ADR 0054](adr/0054-inductive-protocol-invariants.md)）。
- `actor A implements P` は、別のデータ表現で書いた実装が、プロトコルの各 action の精緻化であることを証明します。状態付き PBT も実装とプロトコルを並べて流します（[ADR 0040](adr/0040-actor-refinement-and-stateful-testing.md)）。→ **仕様と実装の乖離を構造的に防ぎます**（TLA+ や Quint では仕様と実装が別物になりがちです）。
- 時相の性質（「いつか必ず決まる」など）はまだ書けません。

### 2.7 AI 向けツールチェイン
- `kei check --json`・`kei verify --json`: 安定した診断コード（例 `K0213`）、位置、原因、**反例の具体値**、修復案を返します。反例を具体値で返すことが重要です（AI は反例を見ると直せます）。
- `kei fix` は修復案を適用し、誤りが減らなければ元に戻します。`kei explain K0213` は診断の説明を、`kei spec` はプロンプトに貼れる言語仕様全文と証明パターンを出力します。
- 公式フォーマッタ `kei fmt` は 1 つで、スタイルの選択肢はありません。
- MCP サーバ（`kei mcp`）から check・verify・fix・explain などをエージェントが直接呼べます。
- 同じ入力からは同じバイナリと同じ証明書ハッシュができます（決定的ビルド）。

## 3. 実装方針

| 項目 | 方針 | 理由 |
|---|---|---|
| コンパイラ | 読み込み・型検査・ジェネリクスの単相化・検証条件の生成と証明・C 生成は Kei 製の `compiler/` が行う。CLI と検証キャッシュは Rust（`src/`）で、いずれ Kei に移す（ロードマップ R6） | セルフホストで言語自身を鍛える。Rust のパーサ・型検査（stage0）は撤去した（[ADR 0001](adr/0001-kei-compiler-is-primary.md)、[ADR 0070](adr/0070-rust-removal-plan.md)） |
| バックエンド | **C 生成 → `zig cc` で静的リンク** | 最短でネイティブ単一バイナリとクロスコンパイルを実現できる。リリースには Z3 と Zig を同梱する |
| 検証 | 検証条件 → **SMT-LIB2 テキスト → Z3**（外部プロセス） | ソルバを差し替えられ、必要なのはコンパイル時だけ（実行バイナリには不要） |
| 難所の証明 | Lean 4 へ義務を書き出し、証明を検査して取り込む（`kei export-lean`） | 表現力が要るときの逃げ道 |
| モデル検査 | 自前の明示状態探索（有界、C で生成した探索器）と、不変条件の帰納的証明 | 小さく始め、探索の深さに依存しない保証へ強める |

進み具合と今後の計画は [06-roadmap.md](06-roadmap.md) にあります。

## 4. 未決事項（議論歓迎）
1. **時相の性質**: プロトコルに「いつか必ず」を書けるようにするか、書くならどう検査するか。
2. **バックエンド**: C 生成のまま進めるか、どこかで LLVM / Cranelift に移るか。
3. **Rust の撤去**: 検証器と C 生成を Kei に移し、ブートストラップを生成済みの C か Kei のバイナリにする手順（ロードマップ R6）。
