# 0134. 型から JSON Schema を作る

## 状態

採用（ロードマップ L14）。関連: [ADR 0133](0133-json-of-your-own-types.md)

## 背景

`Json` を宣言した型は、JSON と相互に変換できる（ADR 0133）。しかし、その JSON がどんな形かを、プログラムの外に伝える方法がない。形を知らせる相手は多い。

- コマンドの引数を構造体に読むには、フィールドの名前・種類・省けるかどうかと、`--help` に出す説明が要る。
- AI のモデルに道具を渡すには、引数の形を JSON Schema で書く。
- Web API の OpenAPI 文書や、設定ファイルを書くときのエディタの補完も、JSON Schema を使う。

手で書くと、型を変えたときに直し忘れ、書いてある形と読める形がずれる。

## 決定

- **`json.schema()` が、型の JSON Schema を返す。** `Json` を宣言した型と、その部品になれる型のすべてで使える。

  ```kei
  let s: json.Schema<Config> = json.schema()
  let text = json.encode(s.value)?
  ```

- **型の形を表す独自の値は作らず、JSON Schema をそのまま使う。** 広く使われている決まった書き方があり、ほとんどの使い道がそれを求めるからである。`std/cli` も、これを読んで引数を解釈する。
- どの型のスキーマかは、結果の型 `Schema<T>` で決める。Kei では、式の中に型引数を書かない。
- **説明には、宣言の前のコメントを使う。** 型・フィールド・バリアントのすぐ上のコメントが `description` になる。同じことを 2 か所に書かないためである。コメントを変えると出力が変わるので、証明書ではその型の関数が変わったことになる。
- **`type Port = Int where 0 < self && self < 65536` のような範囲も載せる。** `self` と数の比較は `minimum`・`exclusiveMaximum` など、文字列の長さは `minLength`・`maxLength` になる。JSON Schema で書けない条件は載せない。スキーマに合っていても `Err` になる値はあるが、`Ok` になる値がスキーマに合わないことはない。

  | Kei | JSON Schema |
  |---|---|
  | `Int`・`F64`・`Bool`・`Str` | `{"type": "integer"}`・`"number"`・`"boolean"`・`"string"` |
  | `[T]`・`strmap.Map<T>` | `items`・`additionalProperties` に `T` のスキーマ |
  | `Option<T>` | フィールドなら `required` に入れない。ほかの場所では `null` も認める |
  | 構造体 | `properties` と `required` |
  | 値のない列挙型 | `{"type": "string", "enum": ["debug", "info"]}` |
  | ほかの列挙型 | バリアントごとのスキーマを `oneOf` に並べる |
  | `json.Json` | `{}`（何でもよい） |

### 選ばなかったもの

- **属性や別の構文で説明を書く。** `kei doc` もコメントを読む。書く場所を増やさない。
- **スキーマから型を作る。** 型の宣言が正で、スキーマはそこから導く。

## 実装

`compiler/derive` が、`Config$json` と `Config$of_json` に続けて `Config$schema` を書く。ふつうの Kei の関数なので、検証器に加える規則はない。`type .. where ..` のスキーマは、`compiler/mono/json.kei` が元の型のスキーマに名前と範囲を足して作る。

## 結果

- できたスキーマを、JSON Schema（2020-12）の検証ライブラリで調べた。スキーマは正しい書き方で、型に合う値を通し、範囲を外れた値やキーの足りない値を断る。
- `Json` を宣言した型ごとに関数が 1 つ増える。証明することがほとんどないので、証明の時間は変わらない。使わなければ、プログラムには入らない。
