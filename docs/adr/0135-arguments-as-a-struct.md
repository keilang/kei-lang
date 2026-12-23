# 0135. コマンドの引数を構造体に読む

## 状態

採用（ロードマップ S13）。関連: [ADR 0133](0133-json-of-your-own-types.md)、[ADR 0134](0134-schema-of-a-type.md)

## 背景

コマンドを作るたびに、引数を 1 つずつ調べ、数に直し、範囲を確かめ、使い方の文を書く必要があった。使い方の文は引数を足したときに直し忘れやすく、範囲の確認漏れは、動かすまで分からない。Go の `flag` はこの手間を減らすが、値はポインタで渡り、範囲は自分で確かめる。

## 決定

`std/cli` を加える。引数の名前・型・省けるかどうか・説明を 1 つの構造体に書くと、`cli.parse` がその値を返す。

```kei
// Shows the largest rows of a CSV file.
struct Args: Json {
    // The file to read
    file: Str,
    // Rows to show (10 if left out)
    rows: Option<Count>,
    // Print every column
    all_columns: Bool,
}

let args: Result<Args, cli.Stop> = cli.parse("top", os.args(io))
```

- **`Json` を宣言した型を使い、新しい宣言は足さない。** 形は `json.schema`（ADR 0134）から、値の検査は `json.from_json`（ADR 0133）から得る。だから、`parse` が返した値は型の `where` をすべて満たす。
- **どう渡すかは、型で決まる。**

  | フィールドの型 | 渡し方 |
  |---|---|
  | `T` | 位置で渡す: `top sales.csv` |
  | `Option<T>` | `--rows 5`、`--rows=5` |
  | `Bool` | `--all-columns`（なければ `false`） |
  | `[T]` | 位置で渡す最後のフィールドなら、残り全部。ほかは `--hide a --hide b` |
  | 値を持つ列挙型 | コマンド: `todo add --due 3 milk`。バリアントが 1 つのコマンドになる |
  | ほか | JSON のテキスト |

- 名前の `_` は `-` と書く。`--` のあとはすべて位置で渡す値になる。`-5` は数であり、オプションとはみなさない。
- **`--help` の文は、型とコメントから作る。** 2 か所に書かないので、ずれない。
- **`parse` は何も表示せず、プログラムも終えない。** やめる理由を `cli.Stop`（`Help` か `Wrong`）として返す。`cli.stop(io, s)` に渡すと、使い方は標準出力に出して 0 で、間違いは標準エラーに出して 2 で終わる。`Io` が要らないので、テストで引数の配列を渡して確かめられる。
- 間違いは 1 行で、直す所を言う。

  ```
  top: --rows: the value is not a valid `Count` (at least 1 and at most 1000)
  Try `top --help`.
  ```

型の推論も 2 か所直した。既定の値を書く `core.unwrap_or(a.rows, 10)` と、`array(n, None)` が、余分な型の注釈なしで書ける。

- 結果の型が型パラメータそのもの（`T`）の関数では、`Int` が求められる所に `Option<Count>` を渡しても、`T` を `Count` とする。`Count` は `Int` でもあるからである。これまでは型の誤りだった。
- `array(n, x)` の `x` は、求められる配列の型から、要素の型を知る。

### 選ばなかったもの

- **1 文字の別名（`-v`）。** 構造体のどこに書くかを決める文法が要る。長い名前だけなら、読む人が意味を調べなくて済む。
- **既定の値を型に書く。** `Option` と `unwrap_or` で足りる。渡されなかったことを区別したいプログラムもある。
- **環境変数や設定ファイルから補う。** `json.decode` で読んだ値と、自分で組み合わせられる。

## 結果

- `examples/du` は、`--depth` と `--help` が増えて、引数を調べるコードがなくなった。
- `std/cli` の関数はすべて証明した。使うプログラムを初めて証明するときは、`std/json` を含めて 1.5 秒ほど長くなる。2 回目からはキャッシュが効き、0.6 秒で終わる。
