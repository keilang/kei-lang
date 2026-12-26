# 0167. 戻らない関数の型 `Never`

## 状態

採用（ロードマップ L22）

## 背景

コマンドを書くと、入力の誤りを見つけたところで知らせて終わる形が何度も出てくる。

```kei fragment
if len(a) == 0 {
    os.eprint(io, "usage: wc FILE\n")
    os.exit(io, 2)
    return
}
```

`os.exit` は戻らないが、コンパイラも検証器もそれを知らなかった。そのため次の 3 つが要った。

- 使われない `return`。値を返す関数なら、使われない値も書く。
- `return` を忘れたときのための確認。忘れると、検証器は「その先も動く」とみなし、`a[0]` の範囲を証明できないと言う。
- `match` の `Err` の分岐で値を作るための、使われない値。

`ensures false` と書けば検証器には伝わるが、`return` は要るままで、`kei verify --spec-check` は「満たせない契約」として警告する（K0308）。

## 決定

**戻らない関数は、戻り値の型を `Never` と書く。** `os.exit` と `cli.stop` をこの型にする。

```kei fragment
fn fail(io: Io, why: Str) -> Never {
    os.eprint(io, "error: " + why + "\n")
    os.exit(io, 1)
}

let n = match strconv.parse_int(s) {
    Ok(v) => v,
    Err(_) => fail(io, "not a number: " + s),
}
```

- **呼び出しは道筋の終わりになる。** 文として書けば、そのあとに `return` は要らない。`if` 式と `match` 式では、値のない分岐として書ける。`Never` の値はないので、変数に入れたり、引数に渡したりはできない（K0202）。
- **戻らないことは、型検査が確かめる。** `Never` の関数は、どの道筋も `Never` の関数の呼び出しか、`break` のない `while true` で終わらなければならない（K0206）。`return` は書けない。
- **検証器には `ensures false` として伝える。** `compiler/mono` が戻り値をなくし、この契約を足す。検証器はほかの `ensures` と同じように、関数の側で証明し、呼んだ側で使う。新しい規則は要らない。関数の側では、終わりに着く道筋がないことを、型検査とは別に、もう一度確かめることになる。
- **`ensures` は書けない。** 戻らないので、終わったあとのことを約束しても意味がない。`requires` は書ける。
- **書けるのは、ふつうの関数と `extern fn` の戻り値だけである。** `Never` の `extern fn` が実際には戻ると、その先の証明が正しくなくなる。`extern fn` は std にしか書けず、今 `Never` なのは `os.exit` だけである。終了することは、kei 自身のテストが別のプロセスで動かして確かめている（[ADR 0151](0151-externs-of-the-os-are-tested-against-a-model.md)）。

`os.exit` だけを特別に扱う案は採らなかった。`fail` のような関数を自分で書くと、その呼び出しのあとにまた `return` が要る。呼ばれる関数の本体を見て自動で決める案も採らなかった。本体を変えただけで、離れた所の型検査の結果が変わってしまう。

## 結果

- `examples` の `os.exit` のあとの `return` は、要らなくなったので消した。前からあるプログラムの `return` は、残っていてもエラーにならない。
- `kei cert`・`kei review`・`kei spec-lock` は、契約を `-> Never` と書かれたとおりに見せる。`--spec-check` は K0308 を出さない。
- `Never` は型の名前として予約された。同じ名前の型を宣言しているプログラムは、名前を変える必要がある。
