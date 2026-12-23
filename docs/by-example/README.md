# Kei by Example

Kei の機能を一つずつ、短く完結したプログラムで紹介する 21 本です。どれも `kei verify --strict` で証明され、末尾の `// Output:` コメントどおりに出力することを CI（`tests/cases/doc.json`）で確かめています。説明はプログラムの先頭のコメントにあります（英語）。

```bash
kei run docs/by-example/01-hello            # 証明してから実行
kei verify --strict docs/by-example/12-spec-functions
kei test docs/by-example/18-tests           # 契約から作った性質テスト
```

| # | 内容 | プログラム |
|---|---|---|
| 1 | Hello: `main` と `Io` ケイパビリティ | [01-hello](01-hello/main.kei) |
| 2 | 値: `let`・`var`・基本の型・暗黙の変換がないこと | [02-values](02-values/main.kei) |
| 3 | 契約: `requires` と `ensures` | [03-contracts](03-contracts/main.kei) |
| 4 | ループ: `for`・`while` と `invariant` | [04-loops](04-loops/main.kei) |
| 5 | 配列: 値としての配列・`push`・`forall`/`exists` | [05-arrays](05-arrays/main.kei) |
| 6 | 文字列: バイト列・`substr`・`std/strings` | [06-strings](06-strings/main.kei) |
| 7 | 構造体と `inout` | [07-structs](07-structs/main.kei) |
| 8 | 列挙型と `match` | [08-enums](08-enums/main.kei) |
| 9 | `Option`・`Result`・`?` | [09-errors](09-errors/main.kei) |
| 10 | 篩型（`type T = B where P`） | [10-refinement-types](10-refinement-types/main.kei) |
| 11 | 再帰と再帰型 | [11-recursion](11-recursion/main.kei) |
| 12 | 仕様関数（`spec fn`）と二分探索 | [12-spec-functions](12-spec-functions/main.kei) |
| 13 | 補題（`lemma fn`）と帰納法 | [13-lemmas](13-lemmas/main.kei) |
| 14 | ジェネリクス | [14-generics](14-generics/main.kei) |
| 15 | 関数値とラムダ | [15-function-values](15-function-values/main.kei) |
| 16 | マップ（`std/strmap`） | [16-maps](16-maps/main.kei) |
| 17 | ケイパビリティ: 純粋な中心と薄い I/O | [17-capabilities](17-capabilities/main.kei) |
| 18 | `property` と `example` | [18-tests](18-tests/main.kei) |
| 19 | 構造化並行（`scope`・`spawn`・`await`） | [19-concurrency](19-concurrency/main.kei) |
| 20 | プロトコル（状態機械の検査） | [20-protocols](20-protocols/main.kei) |
| 21 | JSON: 自分の型を読み書きする | [21-json](21-json/main.kei) |
| 22 | コマンドの引数を構造体に読む（`std/cli`） | [22-cli](22-cli/main.kei) |

標準ライブラリの API は [docs/api](../api/README.md)（`kei doc std -o docs/api` で生成）、言語の全体は [docs/spec/kei.md](../spec/kei.md) にあります。
