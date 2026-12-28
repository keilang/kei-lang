# 業務の決まりを Kei で書く

ドメイン駆動設計（DDD）の形のプログラムを Kei で書くときの、部品の対応と、書き方をまとめます。例は [`examples/shop`](../examples/shop) です。注文を JSON ファイルに保存する小さなプログラムで、全部の関数が証明済みです。

## 部品の対応

| DDD の言葉 | Kei での書き方 | 例 |
|---|---|---|
| 値オブジェクト | `where` 付きの `struct` か、篩型 `type`。範囲の外の値は作れない | `money.Money`、`order.Pieces` |
| 識別子 | フィールドが 1 つの `struct`。`OrderId` を `ProductId` の場所に渡すと、型エラーになる | `order.OrderId` |
| 集約 | `pub opaque struct` と、同じパッケージの関数。フィールドはパッケージの外から見えない | `order.Order` |
| 不変条件 | 集約の `where`。作る関数と変える関数のすべてについて証明する | 合計が明細の合計と等しい、注文済みなら明細がある |
| 集約の操作 | `inout` 引数を取り、出来事か断った理由を返す関数。`order.place(&o)` と呼ぶ | `order.add`・`place`・`cancel` |
| ドメインイベント | `enum`。操作の戻り値にする | `order.Event` |
| 業務上の失敗 | `enum` と `Result`。例外はないので、扱い忘れない | `order.Refusal` |
| 状態の移り変わり | 操作の契約。「下書きのときだけ明細を足せる」を `ensures` に書く。複数のものが関わるときは `protocol` | `order.add` の `ensures` |
| アプリケーション層 | 集約と命令を受け取り、新しい集約を返す純粋な関数。読み書きを含む手順は、リポジトリの関数を引数で受け取る | `app.decide`、`app.handle` |
| リポジトリ | 読む関数と書く関数を持つパッケージ。保存用の行の型は、その中に置く | `store.load`・`store.save`、`memory.load`・`memory.save` |
| 層の向き | `import` の向き。循環は K0221 のエラーになる。ケイパビリティを受け取らない関数は、ファイルにも時計にも触れない | `store` は `order` を知り、`order` は `store` を知らない |

## 読む・決める・書く

`examples/shop` の `app.handle` は、注文を読み、決めて、書きます。

```kei fragment
pub fn handle<S, E>(io: Fs, inout orders: S, id: order.OrderId, c: Command,
    load: fn(Fs, S, order.OrderId) -> Result<Option<order.Order>, E>,
    save: fn(Fs, inout S, order.Order) -> Option<E>) -> Result<order.Event, Failure<E>>
```

決める所（`app.decide`）には I/O がないので、モックを作らずに証明と `kei test` ができます。まずこの形を考えてください。

## リポジトリを差し替える

`handle` は、注文がどこにあるかを知りません。読む関数と書く関数を引数で受け取ります。`S` はリポジトリの状態で、ファイルならディレクトリ、メモリなら注文の配列です。

```kei fragment
app.handle(io, &orders, id, c, memory.load, memory.save)
```

`./shop demo` は、ファイルを作らずに注文の一生を動かします。実行時に関数ポインタを使わず、渡した関数ごとに `handle` を作って証明します。どの資源に触れてよいかは、型（`Fs`）に出たままです。

## 保存した値を集約に戻す

ファイルの中身は、プログラムの外で変わることがあります。`order.restore` は、`open` と `add` をもう一度行って注文を作り直し、できなければ `None` を返します。集約の `where` は、ファイルから来た注文についても成り立ちます。

## 値オブジェクトの表示と JSON

金額のように小数を使う値は、`std/decimal` の `Decimal` をフィールドにします。`==`・`to_str`・JSON がそのまま使えます。

```kei fragment
pub struct Money: Show + Json { amount: decimal.Decimal, currency: Currency }
```

自分で作った型は、宣言に関数を指定して、見せ方を決めます。`pub opaque struct Email: Eq + Show(text) + Json(text, read) { .. }` と書くと、JSON では文字列になり、読むときは `read` が検査します。

## 合計を持つ集約

「合計は、明細の金額の和に等しい」は、`std/arrays` の `sum_of` で `where` に書きます。明細を足す関数では、補題 `sum_push` を呼びます。明細を替えるときは `sum_set` を使います。

```kei fragment
pub opaque struct Order { id: OrderId, status: Status, lines: [Line], total: money.Money }
where self.total.yen == arrays.sum_of(self.lines, len(self.lines), cost)

// 明細を足すとき
arrays.sum_push(old(o).lines, line, cost)
```

`cost` は、明細 1 行の金額を返す普通の関数です。

## 契約の書き方

- 集約の契約は、`status(o)`・`lines(o)` のような、値を返す関数で書きます。フィールドはパッケージの外から見えないので、公開する関数の契約には書けません。
- 変わらない部分も書きます（`id(o) == id(old(o))`）。書き忘れると、使う側がそれを証明できません。`example` を 1 つ置くと、多くの書き忘れが見つかります。
- 断ったときは `Err(_) => o == old(o)` と書きます。途中まで変わった集約が残らないことを証明できます。
