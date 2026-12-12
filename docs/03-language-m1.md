# 03. 言語リファレンス（M1 時点で実装済みの範囲）

## 型
| 型 | 意味 |
|---|---|
| `Int` | 64bit 符号付き整数。実行コードの算術はオーバーフローしないことが**証明義務** |
| `Bool` | 真偽値 |
| `Io` | I/O ケイパビリティ。`main` の引数としてのみ得られ、作成・変数への格納は不可 |
| `type T = Int where <式>` | 篩型。`self` で値を参照。引数・戻り値・代入時に証明義務になる |

文字列はいまのところ `println` のリテラルのみ。

## 関数と契約
```kei
fn name(a: Int, b: Bool) -> Int
    requires <Bool式>      // 呼び出し側の証明義務
    ensures  <Bool式>      // `result` で戻り値を参照。本体の証明義務
{ ... }
```
- 仕様式（requires / ensures / invariant / assert）では `==>`、`forall i in lo..hi: e`、`exists` が使える。仕様の算術は数学的整数（上限なし）。
- requires / ensures からユーザー関数は呼べない（M2 以降）。`assert` からは純粋関数を呼べる（モジュラー検証：呼び出し先の契約だけを使う）。

## 文
`let x = e` / `var x = e` / `x = e` / `if c { } else if c { } else { }` / `return e` / `assert e` / 関数呼び出し

```kei
while cond
    invariant <Bool式>    // 0個以上
    decreases <Int式>     // 必須（停止性の証明）
{ ... }
```
- 変数のシャドーイングは禁止。戻り値のある関数は全経路で `return` が必要。

## property
```kei
property name(x: Int) requires <式> { assert <式> }
```
SMT で証明を試み、同時に `kei test` で PBT される。証明できなくてもビルドエラーにはならず、証明書では `tested` になる。

## 自動で付く証明義務
整数オーバーフロー（`+ - *`、単項 `-`）、ゼロ除算、`MIN / -1`、篩型、呼び出し先の requires、ensures、ループ不変条件（入口・保存）、decreases（非負・減少）、assert。

## コマンド
| コマンド | 内容 |
|---|---|
| `kei check f.kei [--json]` | 構文・型検査 |
| `kei verify f.kei [--json]` | Z3 で証明。失敗時は反例（引数とローカル変数の値）と修正ヒント |
| `kei test f.kei [-n N] [--seed S] [--json]` | 契約から PBT を自動生成。境界値＋SMT が解いた入力＋乱数、失敗時は縮小 |
| `kei build f.kei [-o out] [--target T]` | 全関数が証明済みなら実行時チェックを消した静的バイナリを生成。未証明ならビルド拒否 |
| `kei build ... --allow-tested` | 証明できない関数も PBT が通れば許可（実行時チェックは残す） |
| `kei build ... --no-verify` | 証明せず実行時チェック付きでビルド |
| `kei cert f.kei` | 関数ごとの保証レベル（proved+tested / proved / tested / failed）を JSON で出力 |
| `kei explain K0301` | エラーコードの説明 |

## 実装メモ
- コンパイラ: Rust（`src/`）。lexer → parser → typeck → verify（記号実行で検証条件を生成し SMT-LIB2 で Z3 へ）→ codegen（C）→ `zig cc`（静的 musl、クロスコンパイル）または `cc -static`。
- 環境変数: `KEI_Z3`（ソルバのパス）、`KEI_CC`（C コンパイラ）、`KEI_DUMP_SMT`（SMT スクリプトを表示）。
