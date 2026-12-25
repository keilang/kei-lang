# 0160. マップは中身を配列で渡し、for は配列だけを回す

## 状態

採用（ロードマップ S17）。関連: [ADR 0014](0014-hash-maps-strmap-intmap.md)、[ADR 0139](0139-calls-that-change-a-variable.md)

## 背景

アクセスログを集計するプログラムでは、マップを使う所がいちばん読みにくかった。

```kei fragment
match strmap.get(m, word) {
    Some(n) => {
        if n < 1000000 {
            strmap.put(&m, word, n + 1)
        }
    }
    None => { strmap.put(&m, word, 1) }
}
```

`n < 1000000` に意味はない。`n + 1` があふれないと証明するためだけにある。ループの回数で上限が決まる数なら検証器が自分で見つける（ADR 0140）が、マップに入れた数やサーバーが答えた件数は、回数と結び付かない。

中身を順に見るには、番号で `key_at` と `value_at` を呼ぶ。多い順に並べて表示するには、構造体を宣言し、配列に詰め直してから並べ替える。

## 決定

**マップは、中身を配列にして返す。** `strmap.entries(m)` は `Entry { key, value }` の配列、`strmap.keys(m)` はキーの配列、`strmap.set_items(s)` は要素の配列を、入れた順に返す。`std/intmap` と `std/hashmap` も同じである。

`for k, v in m` という構文は足さない。

- マップは Kei で書いた普通のパッケージで、言語は特別扱いしていない。`for` がマップを知ると、利用者が書いた入れ物では使えない構文になる。
- `for i, x in xs` の `i` は番号である。同じ形で意味が変わると、型を見ないと読めない。
- 並べ替える・絞り込む・番号を付けるといった、次にすることは、どれも配列に対する関数としてすでにある。

中身の数だけの配列を作る費用はかかる。1 件だけを見るときは、これまでどおり `key_at` と `value_at` を使える。

**`strmap.get_or(m, k, d)` は、キーがなければ `d` を返す。**

**`math.saturating_add(a, b)` は、和が `Int` に収まらなければ、`Int` の端の値を返す。** 上限を決められないカウンターに使う。和が正確でないと困るとき（金額など）は、`checked_add` で断る。

## 結果

- 上の 8 行は 2 行になる。

```kei fragment
let n = strmap.get_or(m, word, 0)
strmap.put(&m, word, math.saturating_add(n, 1))
```

- 多い順の表示は `for e in arrays.sort_by_key(strmap.entries(m), ..)` と書ける。
- 契約に、返した配列の `i` 番目がマップの `i` 番目の中身だと書いてあるので、配列について証明したことは、マップについても言える。
