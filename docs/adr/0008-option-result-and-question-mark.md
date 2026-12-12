# 0008. `Option`・`Result` は `std/core` に置いて import なしで使えるようにし、`?` は文の値に限定する

## 状態

採用。関連: [ADR 0003](0003-errors-as-values-and-safe-types.md)、[ADR 0007](0007-generics-by-monomorphization.md)

## 背景

[ADR 0003](0003-errors-as-values-and-safe-types.md) で「失敗は列挙型で返す」と決めたが、パッケージごとに `Decoded`・`Fetch` のような専用の列挙型を作ると、AI も人も毎回別の名前を覚えることになる。ジェネリクス（ロードマップ L1）が入ったので、共通の `Option<T>` と `Result<T, E>` を用意できる。失敗を順に受け渡すコードでは、`match` を何段も書くと本題が埋もれるため、早期 return の短い書き方も必要になる。

## 決定

- `std/core` に `enum Option<T> { Some(T), None }` と `enum Result<T, E> { Ok(T), Err(E) }` を置く。この 2 つの型と 4 つのバリアント名は、import なしでどのパッケージからも使える（プレリュード）。同じ名前を自分のパッケージで宣言すれば、そちらが優先される。
- `std/core` は、プレリュードの名前を使うパッケージがあるときだけ読み込む。使わないプログラムの中身は変わらない。
- `std/core` の関数（`unwrap_or`・`ok_or`・`ok`・`some_or`）は暗黙には使えず、`import "std/core"` が必要。関数名がユーザーの関数名とぶつかるのを避けるため。
- `e?` は、`e` が `Ok(v)`/`Some(v)` なら `v` になり、`Err(x)`/`None` なら関数からそれを返す。関数の戻り値は対応する種類（`Result<_, E>` ならエラー型 `E` も同じ）でなければならない。エラー型の自動変換はしない（K0225）。
- `?` を書けるのは、`let`・代入・`return` の値全体と、呼び出し文だけにする。式の途中（`f()? + 1`）には書けない。評価順や早期 return の位置が一目で分かり、AI が読み違えないようにするため。
- 型検査（`compiler/check`）が `?` を確かめ、単相化（`compiler/mono`）が `match` に展開する。後続の文は `Ok`/`Some` の分岐の中に入る。検証器と C 生成は通常の `match` として扱う。

## 結果

- 失敗を返す関数を、`let v = f()?` を並べて書ける。展開後は通常の `match` なので、証明・PBT・C 生成は変わらない。
- `compiler/` が import する標準ライブラリ（`std/os`）は、Rust 版 stage0 でもビルドできる必要があるため、ジェネリクスや `?` をまだ使えない。`ReadResult`・`DirResult` から `Result` への移行は、Rust 版 stage0 に頼らずに `kei` をビルドできるようになってから（ロードマップ R2）行う。
- エラー型を変換したい場合は `match` で書く。変換の仕組み（`From` 相当）は、制約付きジェネリクス（ロードマップ L7）の後に検討する。
