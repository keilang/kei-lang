# 業務の決まりを Kei で書く

ドメイン駆動設計（DDD）の形のプログラムを Kei で書くときの、部品の対応と、今できないことをまとめます。例は [`examples/shop`](../examples/shop) です。注文を JSON ファイルに保存する小さなプログラムで、全部の関数が証明済みです。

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
| アプリケーション層 | 集約と命令を受け取り、新しい集約を返す純粋な関数 | `app.decide` |
| リポジトリ | ケイパビリティを受け取るパッケージ。保存用の行の型は、その中に置く | `store.load`・`store.save` |
| 層の向き | `import` の向き。循環は K0221 のエラーになる。ケイパビリティを受け取らない関数は、ファイルにも時計にも触れない | `store` は `order` を知り、`order` は `store` を知らない |

## 読む・決める・書く

`examples/shop` は、外の世界に触れる所を `main.kei` と `store` だけに置いています。

```kei fragment
let found = core.map_err(store.load(io, id), ...)?
let o = core.unwrap_or(found, order.open(id))
let done = core.map_err(app.decide(o, command), ...)?
let written = core.map_err(store.save(io, done.order), ...)?
return Ok(done.event)
```

決める所（`app.decide`）には I/O がないので、モックを作らずに証明と `kei test` ができます。リポジトリのインターフェースをアプリケーション層に置く代わりに、読むことと書くことを外に出す形です。

## 保存した値を集約に戻す

ファイルの中身は、プログラムの外で変わることがあります。`order.restore` は、`open` と `add` をもう一度行って注文を作り直し、できなければ `None` を返します。集約の `where` は、ファイルから来た注文についても成り立ちます。

## 値オブジェクトの表示と JSON

金額のように小数を使う値は、`std/decimal` の `Decimal` をフィールドにします。`==`・`to_str`・JSON がそのまま使えます。

```kei fragment
pub struct Money: Show + Json { amount: decimal.Decimal, currency: Currency }
```

自分で作った型は、宣言に関数を指定して、見せ方を決めます。`pub opaque struct Email: Eq + Show(text) + Json(text, read) { .. }` と書くと、JSON では文字列になり、読むときは `read` が検査します。

## 契約の書き方

- 集約の契約は、`status(o)`・`lines(o)` のような、値を返す関数で書きます。フィールドはパッケージの外から見えないので、公開する関数の契約には書けません。
- 変わらない部分も書きます（`id(o) == id(old(o))`）。書き忘れると、使う側がそれを証明できません。`example` を 1 つ置くと、多くの書き忘れが見つかります。
- 断ったときは `Err(_) => o == old(o)` と書きます。途中まで変わった集約が残らないことを証明できます。

## 今は書きにくい所

書いてみて分かった点です。どれも [ロードマップ](06-roadmap.md) にあります。

- **エラーを包むのに関数が要る（L28）**: `core.map_err(r, Refused)` と書けず、`fn(e: order.Refusal) -> Failure { return Refused(e) }` を渡します。
- **リポジトリを引数で差し替えられない（L29）**: 関数の値は、ケイパビリティや `inout` を取れません。1 つの操作の途中で何度も読むときも、読む所を外に出す必要があります。
- **明細の合計のたびに、補題を書く（V37）**: 「明細を足すと合計がその分だけ増える」ことを、集約ごとに証明しています。
