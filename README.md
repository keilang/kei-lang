# Kei（仮称・契）

AI が実装を書き、機械が証明し、人間は仕様だけを読むための、検証可能なシステムプログラミング言語（試作）。

- 契約（requires / ensures / invariant）と篩型を **SMT ソルバ（Z3）で静的証明**
- 契約から**プロパティベーステストを自動生成**（証明と並ぶもう一本の柱）
- GC なし・VM なしの**静的リンク単一バイナリ**（約 20KB〜、`zig cc` でクロスコンパイル）
- I/O はケイパビリティ（`Io`）を受け取った関数だけが行える
- AI エージェント向けの JSON 診断・反例・検証証明書

## 例
```kei
fn midpoint(lo: Int, hi: Int) -> Int
    requires 0 <= lo && lo <= hi
    ensures lo <= result && result <= hi
{
    return lo + (hi - lo) / 2
}
```
`(lo + hi) / 2` と書くとビルドが拒否され、反例 `lo = 1, hi = 9223372036854775807` が返る。

```
$ kei verify examples/bugs.kei
examples/bugs.kei:16:16: error[K0301]: in `midpoint`: cannot prove integer overflow
  counterexample: lo = 1, hi = 9223372036854775807
  hint: add a `requires` bounding the inputs, or restructure the arithmetic (e.g. `lo + (hi - lo) / 2`)
$ kei test examples/bugs.kei
examples/bugs.kei:20: error[K0401]: property-based test failed for `average`: division by zero
  minimal input: {"total":0,"count":0}
$ kei build examples/verified.kei && ./verified
built verified (19624 bytes, fully verified: runtime checks erased)
```

## 使い方
必要なもの: Rust、Z3、C コンパイラ（推奨は Zig: `pip install z3-solver ziglang`）。
```
cargo build --release
./target/release/kei verify examples/verified.kei
./target/release/kei test   examples/verified.kei
./target/release/kei build  examples/verified.kei --target aarch64-linux-musl
./target/release/kei cert   examples/tested.kei
cargo test --release
```

## ドキュメント
- [01. 現状リサーチ](docs/01-research.md)
- [02. 言語コンセプト](docs/02-concept.md)
- [03. 言語リファレンス（M1 実装範囲）](docs/03-language-m1.md)

## ステータス
- [x] M0: 構文解析・型検査・C 生成・静的単一バイナリ
- [x] M1: SMT による契約証明、反例付き診断、契約からの PBT 自動生成、検証証明書
- [ ] M2: 構造体・列挙型・配列、エフェクト行、可変値セマンティクス＋参照カウント
- [ ] M3: 構造化並行ランタイム
- [ ] M4: protocol（状態機械）とモデル検査
- [ ] M5: MCP サーバ、AI による「仕様→実装→検証」ループのデモ
