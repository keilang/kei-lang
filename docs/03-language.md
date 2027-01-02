# 03. 言語リファレンス

実装済みの範囲をまとめます。設計全体は [02-concept.md](02-concept.md)、パッケージとモジュールは [04-packages.md](04-packages.md) を参照してください。

## ソースファイルとパッケージ

- 1 つのディレクトリの `*.kei` ファイル全体が 1 つの**パッケージ**です。単一ファイルを渡すとそのファイルだけがパッケージになります。
- ファイル先頭に `import` を並べ、その後に宣言を書きます。
- `pub` を付けた宣言だけが他のパッケージから見えます。

```kei
import "std/math"              // 末尾の要素 `math` が別名になる
import arr "std/arrays"        // 別名を付ける

pub fn has_abs(xs: [Int], x: Int) -> Bool { return arr.contains(xs, math.abs(x)) }
```

### 定数

```kei
const KIB: Int = 1024
pub const MAX_BODY: Int = 8 * KIB       // ほかのパッケージからは `alias.MAX_BODY`

pub fn fits(n: Int) -> Bool
    ensures result ==> n <= MAX_BODY
{
    return 0 <= n && n <= MAX_BODY
}
```

- `const 名前: 型 = 値` は、値に名前を付けます。コードでも契約でも、値をそのまま書いたのと同じように使えます。証明でも値が分かります。
- 型は `Int`・`Bool`・`Str`・`F64`、それらの篩型、フィールドのないヴァリアントの列挙型です（`const NONE: Option<Int> = None` も書けます）。値は、リテラル・演算子・ほかの定数だけで作ります。型の `where` を満たすこと、途中であふれないことは、使っていなくても証明します。
- 配列や構造体は定数にできません。使うたびに作り直すことになるからです。`fn primes() -> [Int] { return [2, 3, 5] }` のような関数にして、結果を `let` で受け取ってください。
- 定数と同じ名前は、引数・変数・パターンの中の名前に使えません（`K0205`）。`match n { LIMIT => ... }` は、`LIMIT` と比べるように見えて、どんな値にも当てはまってしまうからです。比べるときは `==` を使います。
- `const` は、この場所でだけ意味を持つ語です。`const` という名前の変数を使うプログラムは、そのまま動きます（[ADR 0191](adr/0191-constants.md)）。

## 型

| 型 | 意味 |
|---|---|
| `Int` | 64 ビット符号付き整数。実行コードの算術はオーバーフローしないことが**証明義務**。`0xFF`・`0o644`・`0b1010` とも書ける（[ADR 0230](adr/0230-integers-in-other-bases.md)） |
| `Bool` | 真偽値 |
| `Str` | 不変のバイト列 |
| `[T]` | 配列（値セマンティクス。参照カウント + コピーオンライト）。要素には、配列も含めて、値を持つどの型も置ける。`[[Int]]` は行の配列で、行ごとに長さが違ってよい。`g[y][x] = v` で 1 マスを書き換える |
| `struct S { f: T, ... }` | 構造体（値型）。`where` で、フィールドにまたがる条件を付けられる |
| `enum E { A(T, ...), B }` | 列挙型（代数的データ型） |
| `type T = <型> where <式>` | 篩型（`Int` / `Bool` / `Str` / `F64` / `U64` または別の篩型を制約）。`self` で値を参照。引数・戻り値・代入・フィールド初期化時に証明義務になる |
| `type T = <型>` | 型に付ける名前（`type Table = [U32]`）。`T` と書いても `<型>` と書いても同じで、別の型にはならない。取り違えを防ぐには、フィールドが 1 つの構造体を使う（[ADR 0210](adr/0210-forms-that-models-write.md)） |
| `Byte`・`U16`・`U32`・`I32` | 固定幅整数。`std/core` の篩型（`Byte` は `0 <= self && self < 256` の `Int`）で、import なしで使える。広げる方向は常に可能で、狭める方向は値が範囲に収まることが証明義務になる。`+ - *` の結果は `Int`（[ADR 0017](adr/0017-fixed-width-integers.md)） |
| `U64` | 64 ビットの符号なし整数。ビット列として持ち（2^63 以上は負の `Int`）、`Int` と並ぶ別の基底型として扱う。`Int` との変換・大小の比較・表示は下の関数で書く。`==`・`!=` 以外の演算子は使えない。`U64` の篩型も書ける（[ADR 0030](adr/0030-u64-as-bit-pattern.md)） |
| `F64` | 有限の IEEE 754 倍精度浮動小数点数（`NaN`・`±Infinity` は値に含まない）。リテラルは `2.0`・`1.0e-9` のように小数点の両側に数字を書く。`+ - * /` の結果が有限であることが証明義務（0 による除算とあふれを捕まえる）。範囲を数で書いておくと（`where`・`requires` など）、計算の結果の範囲は検証器が求める（[ADR 0212](adr/0212-ranges-of-floats.md)）。`%` は使えない。`==` は IEEE 754 の等しさ（`-0.0 == 0.0`）で、同値関係になる。`Int` とは混ぜられず、変換は下の関数で書く（[ADR 0033](adr/0033-f64-finite-values.md)） |
| `Io` | すべての作用を含む根のケイパビリティ。`main` の引数としてのみ得られ、作成・変数への格納は不可 |
| `Fs`・`Net`・`Clock`・`Rand`・`Env`・`Proc`・`Console` | 細分化したケイパビリティ（ファイル・ネットワーク・時刻・OS の乱数・引数と環境変数・プロセス・標準入出力）。`Io` の値はどのケイパビリティの引数にも渡せるが、逆向きや別のケイパビリティへの受け渡しは不可（K0209）。扱いは `Io` と同じ（[ADR 0029](adr/0029-fine-grained-capabilities.md)） |

固定幅整数のラップとビット演算は、組み込み関数で書きます。

| 関数 | 意味 |
|---|---|
| `wrap_byte(x)`・`wrap_u16(x)`・`wrap_u32(x)`・`wrap_i32(x)` | 任意の整数を、その型の範囲に剰余で畳む |
| `wrapping_add(a, b)`・`wrapping_sub(a, b)`・`wrapping_mul(a, b)` | 同じ固定幅型の値どうしを演算し、その型にラップする（`I32` も可） |
| `bit_and(a, b)`・`bit_or(a, b)`・`bit_xor(a, b)`、`bit_not(a)` | ビットごとの演算（符号なしの `Byte`・`U16`・`U32`・`U64` のみ、2 つの値は同じ型） |
| `shl(x, n)`・`shr(x, n)`・`rotl(x, n)`・`rotr(x, n)` | シフトと回転（符号なしの `Byte`・`U16`・`U32`・`U64` のみ。`shl` は幅を超えたビットを捨てる）。`0 <= n < 幅` が証明義務 |
| `u64_from(n)`・`u64_to_int(x)` | `Int` と `U64` の変換。`u64_from` は `0 <= n`、`u64_to_int` は `x` が 2^63 未満であることが証明義務 |
| `u64_of(hi, lo)`・`u64_hi(x)`・`u64_lo(x)` | 上位・下位の 32 ビット（`U32`）から `U64` を作る、または取り出す。2^63 以上の定数は `u64_of` で書く |
| `<`・`<=`・`>`・`>=`・`==`・`!=` | `U64` どうしの比較は符号なしとして行う（`u64_lt`・`u64_le` は廃止し、`kei fix` が演算子に書き換える） |

```kei
fn big0(x: U32) -> U32 {
    return bit_xor(bit_xor(rotr(x, 2), rotr(x, 13)), rotr(x, 22))
}

fn add_k(x: U64) -> U64 {
    return wrapping_add(x, u64_of(1116352408, 3609767458))
}
```

`F64` の変換と数学関数も組み込み関数です。

| 関数 | 意味 |
|---|---|
| `f64_from(n)` | `Int` を最も近い `F64` に丸める |
| `f64_to_int(x)` | 0 の方向に切り捨てて `Int` にする。結果が `Int` に収まることが証明義務 |
| `f64_floor(x)`・`f64_ceil(x)`・`f64_abs(x)` | 切り下げ・切り上げ・絶対値 |
| `f64_sqrt(x)` | 平方根。`0.0 <= x` が証明義務 |

```kei
type Unit = F64 where 0.0 <= self && self <= 1.0

fn lerp(a: F64, b: F64, t: Unit) -> F64
    requires -1.0e300 <= a && a <= 1.0e300 && -1.0e300 <= b && b <= 1.0e300
    ensures t == 0.0 ==> result == a
{
    return a + (b - a) * t
}
```

`println` は、読み直すと同じ値になる最短の桁で `F64` を表示します（`0.30000000000000004`・`-40.0`・`1.0e308`）。

再帰的な型も書けます。再帰は列挙型のバリアントを経由する必要があり、有限の値を作れない型（`struct Dir { kids: [Dir] }`、`enum Loop { More(Loop) }`）は K0212 になります。空の配列は再帰の終端とはみなされないため、`Option` や再帰しないバリアントで終端させます。

```kei
enum Tree { Leaf, Node(Tree, Int, Tree) }
struct Node { v: Int, next: Option<Node> }
enum List<T> { Nil, Cons(T, List<T>) }
```

再帰するペイロードは、コンパイラが長さ 1 の配列（参照カウント + コピーオンライト）に包みます。値セマンティクスはそのままです（[ADR 0010](adr/0010-recursive-types-by-boxing.md)）。

仕様の中では、リストや木も `==` で比べられます。比べるのは中身です。

- `Int`・`Bool`・構造体・列挙型だけでできた型では、`a == b` なら `f(a) == f(b)` であることを、検証器がどの `f` についても使えます。
- 文字列・配列・`F64` を含む型では、検証器が知っているのは、`a == b` なら `b == a` であることと、`a == b && b == c` なら `a == c` であることだけです。`f(a) == f(b)` を使うには、帰納法で証明した補題が要ります（[ADR 0121](adr/0121-equality-of-recursive-values.md)）。

```kei
enum Doc { Text(Str), Both(Doc, Doc) }

spec fn size(d: Doc) -> Int
    decreases d
{
    return match d {
        Text(s) => len(s),
        Both(l, r) => size(l) + size(r),
    }
}

lemma fn same_size(a: Doc, b: Doc)
    requires a == b
    ensures size(a) == size(b)
    decreases a
{
    match a {
        Text(s) => {}
        Both(l, r) => {
            match b {
                Text(s2) => {}
                Both(l2, r2) => {
                    same_size(l, l2)
                    same_size(r, r2)
                }
            }
        }
    }
}
```

### 文字列

`Str` は不変のバイト列です。`s[i]` は `i` バイト目（`Int`）、`'a'` は文字リテラル（`Int` の 97）です。文字列と文字のリテラルで使えるエスケープは `\n`・`\t`・`\r`・`\0`・`\\`・`\'`・`\"` だけで、それ以外（`\x00`・`\e` など）は K0101 になります。

```kei fragment
let s = "hello, " + name          // 連結
let n = len(s)                    // バイト数
let c = s[0]                      // 添字は範囲内であることが証明義務
let w = substr(s, 0, 5)           // [0, 5) の部分文字列（範囲は証明義務）
let t = to_str(42) + from_byte('!')
if w == "hello" { ... }           // 内容の比較
```

`type Name = Str where 0 < len(self)` のように篩型にもできます。

### 配列

```kei fragment
let xs = [3, 1, 4]          // リテラル（`[]` は使う場所から型が決まる: `var ws: [Int] = []`）
let ys = array(10, 0)       // 長さ 10、要素 0
var zs = xs                 // コピー（実体は共有され、書き込み時に複製）
zs[0] = 9                   // 添字は範囲内であることが証明義務
println(io, len(zs))
```

### 構造体と列挙型

```kei fragment
struct Account { id: Int, balance: Int }
enum Tx { Deposit(Int), Withdraw(Int), Freeze }

var a = Account { id: 1, balance: 100 }
a.balance = a.balance + 1

let msg = match t {
    Deposit(x) => x,
    Withdraw(x) => -x,
    Freeze => 0,
}
if t is Freeze { ... }
```

構造体には、値がいつも満たす条件を `where` で付けられます。`self` がその値です。

```kei
struct Span { lo: Int, hi: Int } where self.lo <= self.hi

fn shift(s: Span, d: Int) -> Span
    requires 0 <= d && d <= 1000 && s.hi <= 1000000 && -1000000 <= s.lo
{
    var t = s
    t.lo = t.lo + d
    t.hi = t.hi + d
    return t
}
```

- 条件が証明義務になるのは、値を `Span` として使う所です。`Span { .. }` と書く所、引数に渡す所、返す所、ほかの値に入れる所で証明します。受け取った側では、`s.lo <= s.hi` を書かなくても使えます。
- 変数のフィールドを変えた直後は、条件が崩れていてもかまいません。上の `shift` では、`t.lo` を変えてから `t.hi` を変えるまでの間、`t` は条件を満たさないことがあります。その変数を次に `Span` として使う所で証明します。
- `inout` の引数は関数が終わる所で、ループが変える変数はループに入る所と次の回に進む所で証明します。ループの `invariant` に条件を書く必要はありません。
- `t.span.lo = 5` や `xs[0].lo = 5` のように、別の値の中にある構造体を変えるときは、その場で条件を満たす必要があります。まとめて変えるには `t.span = Span { .. }` か `with` を使います。
- 条件には `spec fn` を使えます。`spec fn` は条件を満たさない値についても定義されるので、引数が `Span` でも `s.lo <= s.hi` を使えません。条件を、その構造体自身を中に持つものについて書くと K0244 です。
- `kei test` が作る入力も、条件を満たす値だけです。`std/strmap` などのマップは、この仕組みで内部の条件を持っています（[ADR 0131](adr/0131-where-on-structs.md)）。

### opaque struct

`pub opaque struct` のフィールドは、その型を作ったパッケージだけのものです。ほかのパッケージは、公開された関数を通して使います。

```kei
// 0 から数える数。
pub opaque struct Counter {
    n: Int,
} where 0 <= self.n

pub fn start() -> Counter
    ensures count(result) == 0
{
    return Counter { n: 0 }
}

pub fn count(c: Counter) -> Int
    ensures 0 <= result
{
    return c.n
}

pub fn step(inout c: Counter)
    requires count(c) < 1000
    ensures count(c) == count(old(c)) + 1
{
    c.n = c.n + 1
}
```

- ほかのパッケージがフィールドを読む・変える、フィールドから値を作ると K0245 です。契約の中でも同じです。
- 作ったパッケージの中でも、`pub` な関数の契約と、ほかの型の `where` には、フィールドを書けません（K0245）。`count` のように、公開の `spec fn` か、本体が 1 つの `return` の関数で書きます。
- ほかのパッケージの証明は、契約に書いてあることだけを使います。`count` の本体が `c.n` を返すことも、`where` の中身も使いません。中身を作り替えても契約が同じなら、使う側のコードも証明もそのまま通ります。`where` は、受け取った値を渡すだけなら証明する必要がありません。
- `Eq`・`Hash`・`Show`・`Json` は、宣言したときだけ持ちます（`pub opaque struct Email: Eq + Show(text) { .. }`）。`Ord` は持てません。宣言しなければ、`==` は契約の中でだけ使えます。反例には `box.Box { .. }` のように出ます。
- 中身を使う `opaque spec fn` を `reveal` できるのも、作ったパッケージだけです。その関数から言えることは、`lemma fn` にして公開します。
- `std` のマップ、接続、証明書などの型は `opaque struct` です（[ADR 0181](adr/0181-opaque-struct.md)）。

`match` は網羅的でなければなりません（K0214）。`_` で残りをまとめて受けられます。

パターンの中には、パターンを書けます（[ADR 0187](adr/0187-patterns-inside-patterns.md)）。

```kei
fn count_of(r: Option<Result<Int, Str>>) -> Int {
    return match r {
        Some(Ok(n)) => n,
        Some(Err("empty")) => 0,
        Some(Err(_)) | None => -1,
    }
}
```

フィールドの場所に書いた名前が、そのフィールドの型のヴァリアントなら、ヴァリアントを表します（`Some(None)`）。ほかの名前は、フィールドの値に付ける名前です。ほかのパッケージのヴァリアントは、パターンでは `shapes.Red` とも `Red` とも書けます。どの列挙型かは、調べる値の型で決まるからです（[ADR 0210](adr/0210-forms-that-models-write.md)）。足りない腕は `Some(Err(_))` のようにパターンの形で示し、前の腕に取り尽くされて当てはまる値がないパターンもエラーにします。

`Int` と `Str` の `match` には、整数・文字・文字列のリテラルを書けます。`_` は必ず要り、同じ値を 2 回書くと K0214 です。`|` で、同じ分岐に進むパターンを並べられます。`|` は列挙型にも使えますが、フィールドに名前は付けられません（`Num(_) | Neg(_)`）。小数、変数の名前、範囲は書けないので、`if` で比べます（[ADR 0162](adr/0162-values-in-patterns.md)）。

```kei
fn precedence(op: Int) -> Int {
    return match op {
        '+' | '-' => 1,
        '*' | '/' => 2,
        _ => 0,
    }
}
```

`b with { accounts[i].balance = v, fees = [] }` は、`b` のうち並べた場所（フィールドと添字をたどった先）だけを、左から順に置き換えた新しい値です。`b` 自身は変わりません。添字は `a[i]` と同じく範囲内であることが証明義務になり、置き換える値は場所の型（篩型を含む）を満たす必要があります。仕様でもコードでも使え、`ensures result == b with { ... }` と書けば、何が変わり、ほかは何も変わらないことを 1 本の `ensures` で表せます。変数そのものを書き換えるときは代入（`b.fees = []`）を使い、新しい値が要るとき（契約、`return`、別の変数の初期値）に `with` を使います。`with` は値の後ろに `{` が続くときだけ特別な意味を持つ語で、予約語ではありません（[ADR 0092](adr/0092-update-expressions.md)）。
コードの中の `==` と `!=` は `Eq` を満たす型（`Int`・`F64`・`Bool`・`Str`・`U64`、それらからなる構造体・列挙型・配列。下の「制約」を参照）に使えます。仕様の中（`requires`・`ensures`・`invariant`・`assert`・`spec fn`）では、構造体・列挙型・配列・型パラメータの値を含むすべての型で使え、フィールドごと・要素ごとの構造的等価を意味します（[ADR 0013](adr/0013-structural-equality-in-contracts.md)）。

### ジェネリクス

`fn`・`struct`・`enum` は型パラメータを取れます。型パラメータは宣言名の直後に `<T, U>` のように書きます。

```kei fragment
struct Pair<A, B> { a: A, b: B }
enum Option<T> { None, Some(T) }

fn unwrap_or<T>(o: Option<T>, d: T) -> T {
    return match o {
        Some(x) => x,
        None => d,
    }
}

let p = Pair { a: 1, b: "x" }            // Pair<Int, Str>
let n = unwrap_or(Some(5), 0)            // T = Int
let e: Option<Str> = None                // None だけでは T が決まらないので型を書く
```

- 式の中では型引数を書きません。引数の型と、文脈が期待する型（`let` の型注釈、関数の引数、戻り値、フィールド、代入先）から推論します。推論できないときはエラーになります（K0219）。
- ジェネリック宣言は 1 回だけ型検査します。型パラメータの値には受け渡し・代入・`match` での取り出しだけが使え、コードの中の `==` や `<` には制約が要ります（下の「制約」を参照。仕様の中の `==` は制約なしで使えます）。算術は使えません。
- コンパイラは使われている型引数ごとに宣言を複製し（単相化）、`Option<Int>`・`id<Int>` のような名前の通常の宣言として、インスタンスごとに証明・PBT・C 生成を行います（[ADR 0007](adr/0007-generics-by-monomorphization.md)）。一度も使われないジェネリック関数は検証されません（`kei verify` などが note で知らせます）。
- 型パラメータを要素とする配列（`[T]`）を扱うジェネリック宣言に、配列型を型引数として渡すことはできません（直接の入れ子配列になるため、K0202）。

### 制約

型パラメータに `Eq`（コードの中の `==`・`!=`）か `Ord`（`<`・`<=`・`>`・`>=` と `Eq`）を書くと、その値を比べられます。`Hash`（`hash_of(x)` と `Eq`）を書くと、ハッシュを取れます。`Show`（`to_str(x)`）を書くと、値を文字列にできます。`Json` を書くと、`std/json` で読み書きできます。複数は `+` でつなぎます。

```kei fragment
fn larger<T: Ord>(a: T, b: T) -> T {
    return if a < b { b } else { a }
}

struct Version: Ord { major: Int, minor: Int }

let v = larger(Version { major: 1, minor: 2 }, Version { major: 1, minor: 10 })   // minor が 10 の方
```

- 制約は、型の構造から決まります（関数を指定する書き方は、次の節にあります）。`Int`・`F64`・`Bool`（`false < true`）・`Str`（バイト列の辞書順）・`U64`（符号なし）とその篩型は `Eq` と `Ord` を満たし、`F64` を除いて `Hash` も満たします（`F64` は、等しい値でもビット列が違うことがあるため除きます）。
- 構造体・列挙型は、部品がすべて `Eq` なら `Eq`、すべて `Hash` なら `Hash` です。どちらも宣言しません。配列も、要素が `Eq` なら `Eq` です（`if words == ["a", "b"] { .. }`）。長さと、先頭から順に要素を比べ、違うところで止まります（[ADR 0225](adr/0225-arrays-compared-in-code.md)）。`Ord` は `struct Version: Ord { .. }` のように宣言したときだけ持ち、フィールドの宣言順の辞書式順序（列挙型はバリアントの宣言順、次にペイロード）になります。部品が `Ord` でなければ宣言の誤りです（K0239）。
- `Option<T>` は `Ord` を宣言しています。`None` が先で、`Some` は中身の順に並びます。
- `Show` も `Ord` と同じく、`struct Point: Show { .. }` のように宣言したときだけ持ちます（秘密を持つ型が、うっかりログに出ないようにするためです）。基本型とその篩型は宣言なしで持ちます。`Show` を持たない部品があれば宣言の誤りです（K0239）。`Option` と `Result` は宣言済みで、中身が `Show` なら持ちます。配列も、要素が `Show` なら持ちます（[ADR 0217](adr/0217-print-what-has-show.md)）。
- `to_str(x)` は値を Kei のリテラルの形で書きます。`Point { x: 1, y: 2 }`、`Some("a")`、`None`、`1.5` のようになり、文字列は引用符で囲んでエスケープします（`to_str("a")` は `"a"` の 3 文字）。配列は `[1, 2]` のようになります。`println(io, x)` は、`Str` をそのまま、ほかの型を `to_str(x)` と同じ形で表示します。`to_str` を使えるのはコードの中だけで、契約の中で使えるのは `Int` だけです。
- `hash_of(x)` は `0..2^31` の `Int` で、等しい値には同じ値を返します。それ以外は決めていないので、証明はハッシュの値に頼れません。`std/hashmap` の `Map<K, V>` と `Set<K>` は、`Hash` を持つどの型もキーにできます。
- `Json` も、`import "std/json"` のあるファイルで `struct Config: Json { .. }` のように宣言したときだけ持ちます（次の節）。
- 関数値と再帰型は、どれも持ちません。配列は、`Ord` と `Hash` を持ちません。
- 制約のない型パラメータを比べると K0237、制約を満たさない型を渡すと K0238 になります。メッセージは、宣言する `Ord` か `arrays.sort_by_key` のような代わりを示します。
- 比較はインスタンスごとに通常の関数になり、検証器はその定義で証明します。`std/arrays` の `sort` と `sort_by_key` は、結果が整列済みで元の配列の並べ替えであることをインスタンスごとに証明します（[ADR 0052](adr/0052-built-in-constraints-eq-ord.md)、`Hash` は [ADR 0062](adr/0062-hash-and-generic-maps.md)、`Show` は [ADR 0063](adr/0063-show.md)）。

### 表示や比較を自分の関数で決める

部品をそのまま並べたくないときは、型の宣言で、同じパッケージの関数を指定します（[ADR 0193](adr/0193-functions-for-constraints.md)）。

```kei fragment
pub opaque struct Email: Eq + Hash + Show(text) + Json(text, read) { name: Str, host: Str }

pub fn text(e: Email) -> Str {
    return e.name + "@" + e.host
}

pub fn read(s: Str) -> Option<Email> { .. }
```

- `Show(text)` は、`to_str(e)` を `text(e)` の結果にします。`Email` をフィールドに持つ型の `to_str` でも同じです。契約で使うときは、`to_str(e)` ではなく `text(e)` と書きます。
- `Json(write, read)` は、`write(x)` の値を JSON に書き、読むときは `read` に渡します。`write` が返す型は、`Json` を持つものなら、`Option` のほかは何でもかまいません。`None` は JSON の `null` になり、値がないことと区別できないからです。`read` が `None` を返せば、`json.decode` は `Err` になります。
- `Eq(same)` は、コードの中の `==` を `same(a, b)` にします。部品から決まる比べ方より速く比べられる型や、部品に再帰型があって `Eq` を持たない型に使います。`same` が契約の `==` と同じ答えを返すことが証明できなければ、エラーです。同じ値を違うと言う関数や、違う値を同じと言う関数は使えません。
- `opaque struct` は、`Eq`・`Hash`・`Show`・`Json` を、宣言したときだけ持ちます。関数を指定しなければ、部品から決まります。
- `Ord` と `Hash` には、関数を指定できません。型パラメータのある型も、関数を指定できません。
- 指定した関数が、`to_str` や `==` を通って自分を呼ぶとエラーです（K0215）。

### JSON との変換

構造体と列挙型に `Json` を宣言すると、JSON と相互に変換できます。変換の関数はコンパイラが Kei のソースとして書くので、手で書いた関数と同じように証明とテストの対象になります（[ADR 0133](adr/0133-json-of-your-own-types.md)）。

```kei fragment
import "std/json"

type Port = Int where 0 < self && self < 65536

struct Config: Json { name: Str, port: Port, note: Option<Str>, kind "type": Str }

fn load(text: Str) -> Result<Config, json.Error> {
    let c: Config = json.decode(text)?
    return Ok(c)
}
```

- 読んだ値は、型の `where` も含めて、型が言うことをすべて満たします。キーがない、値の種類が違う、`where` を満たさない、のどれも `Err` になります。`json.describe(e)` は、場所と理由を `db.port: the value is not a valid \`Port\`` のような 1 行にします。
- `Option` のフィールドは、キーがないか `null` なら `None` です。書くときは、`None` ならキーを省きます。
- 名前のあとの文字列は、JSON での名前です（`kind "type": Str`、列挙型なら `Circle "circle"(Int)`）。
- 列挙型の値は、`"Dot"`（値なし）、`{"Circle": 3}`（1 つ）、`{"Rect": [1, 2]}`（2 つ以上）になります。
- 知らないキーは読み飛ばします。`json.decode_with` に `unknown_keys: false` を渡すと `Err` になり、人が書いた設定ファイルのつづりの間違いを見つけられます。
- 部品にできるのは、`Int`・`F64`・`Bool`・`Str`・`json.Json`、`Json` を持つ型の配列・`Option`・`strmap.Map`、`Json` を宣言した型です。`U64`、`Option` の `Option`、再帰する型、`where` に `forall` や `spec fn` がある型は、宣言の誤りになります（K0239、K0238）。
- `let s: json.Schema<Config> = json.schema()` は、型の JSON Schema を `s.value` に作ります。型とフィールドのすぐ上のコメントが説明に、`where` の範囲が `minimum` などになります。AI のモデルに渡す道具の定義や OpenAPI 文書に使えます（[ADR 0134](adr/0134-schema-of-a-type.md)）。

### 関数値（クロージャ）

関数型は `fn(A, B) -> R` と書きます。ケイパビリティや `inout` も書けます（`fn(Fs, inout S, Id) -> R`）。関数型の引数を持つ関数には、名前付きの関数、ラムダ、ペイロードのあるヴァリアントを渡せます。

```kei fragment
import "std/arrays"

fn apply(f: fn(Int) -> Int, x: Int) -> Int
    requires pre(f, x)          // f の requires が x で成り立つ
    ensures result == f(x)
{
    return f(x)
}

let k = 3
let ys = arrays.map(xs, fn(x: Int) -> Int requires -1000 < x && x < 1000 { return x * k })
let odd = arrays.filter(xs, fn(x: Int) -> Bool { return x % 2 == 1 })
```

- ラムダは `fn(引数: 型, ...) -> 型 requires 条件 { return 式 }` の形です（`requires` は省略可）。引数と結果の型は省略できず、本体は 1 つの `return` に限ります。文を並べたいときは名前付きの関数を書いて渡します。
- 外側の変数は値としてコピーされます（捕捉）。ケイパビリティは捕捉できません（K0209）。使うときは、ラムダ自身の引数として受け取ります。
- ヴァリアントの名前は、その値を作る関数になります（[ADR 0194](adr/0194-variants-as-function-values.md)）。`core.map_err(r, Refused)` は、エラー `e` を `Refused(e)` に変えます。`arrays.map(xs, Some)` のように、型引数も決まります。契約の中では渡せません。
- 関数値を書けるのは、関数型の引数に渡す実引数だけです。`let` への束縛、構造体のフィールド、戻り値、配列の要素にはできません（K0227）。関数型の引数は呼び出すか、別の関数へ渡すことしかできません。ジェネリックな関数は渡せません。
- ケイパビリティか `inout` を取る関数値は、普通の関数と同じように呼びます（`save(files, &s, o)`）。何も返さない関数も渡せて、そのときは `->` を書きません。契約の中では呼べず（K0208）、`spec fn` と補題には渡せません（K0227）。ケイパビリティは、渡される側が必要とする分より多くてもかまいません。`fn(Io)` の引数に `fn(Fs)` の関数を渡せます（[ADR 0195](adr/0195-functions-with-effects-as-arguments.md)）。
- 仕様の中では `pre(f, x)` で `f` の `requires` を表せます（`requires` のない関数では `true`。コードの中では使えません、K0208）。ケイパビリティは書かず、`inout` の引数には呼び出す前の値を書きます。
- コンパイラは渡された関数ごとに呼び出し先を複製し（`apply@double` のような名前）、ラムダはトップレベルの関数に持ち上げて、インスタンスごとに証明・PBT・C 生成を行います。関数値を経由した再帰は書けません（K0228、[ADR 0028](adr/0028-function-values-by-defunctionalization.md)）。

### 構造化並行（scope）

`scope s { ... }` の中で `s.spawn(f, x, ...)` と書くと、呼び出し `f(x, ...)` がタスクとしてスレッドプールで並列に走ります。`t.await` でその結果を受け取ります。ブロックを抜けるときには、スコープのタスクはすべて終わっています。

```kei fragment
fn total(xs: [Int]) -> Int
    requires ...
{
    let mid = len(xs) / 2
    scope s {
        let a = s.spawn(sum, xs, 0, mid)    // 前半はタスクで
        let b = sum(xs, mid, len(xs))       // 後半はここで
        return a.await + b
    }
}
```

- タスクにできるのは、ケイパビリティも `inout` も取らない関数（名前付きの関数か関数型の引数）だけです。I/O はスコープの外で行い、値をタスクに渡します。
- 引数はタスクに移されます。共有されている値は、スポーンするときに複製してから渡します。タスク同士が状態を共有するのは `Shared<T>` を渡したとき（下の「共有する値」）だけなので、そのほかは並列に走らせても結果は逐次に呼んだ場合と同じです。検証器は `s.spawn(f, x)` を `f(x)` の呼び出しとして証明します。
- `s.spawn(...)` は `let` の値か、それだけの文として書きます。文として書いたタスクはハンドルを持たず、値を返さない関数を走らせます。スコープは、本体が終わるときにそれらがすべて終わるまで待ちます。接続ごとにタスクを始めるサーバーは、この形で書きます（[ADR 0045](adr/0045-tasks-with-capabilities.md)）。
- タスクの関数は、`Net`・`Clock` などのケイパビリティを受け取って I/O ができます。そのようなタスクは専用のスレッドで走ります。`inout` 引数は取れません。
- タスク `t` は `t.await` に、スコープ `s` は `s.spawn`・`s.channel`・`s.shared`・`s.cancel()` にしか使えず、返す・渡す・構造体に入れる・捕捉する・仕様に書くことはできません（K0229）。タスクは、束縛したブロックが終わるときに必ず待たれます。
- タスクを取り消すスコープは、`scope s cancels { ... }` と書きます。そこでは `s.cancel()` が、まだ始まっていないタスクを始めないようにします（何度呼んでも同じです）。タスクが `Err` を返したときも、同じスコープのまだ始まっていないタスクは取り消されます。`t.await` は `Option<R>` になり、走らなかったタスクは `None` です。タスクの関数の `ensures` は、`Some` の値についてだけ分かります。`cancels` と書かないスコープでは、`Err` を返すタスクがあっても、すべてのタスクが走ります（[ADR 0182](adr/0182-scopes-that-cancel.md)）。
- 取り消されるかもしれないタスクを待つ関数は、同じ引数でも、タスクが取り消される前に始まったかどうかで違う値を返すことがあります。そのため、この関数と、これを呼ぶ関数は、仕様（K0208）と関数値（K0227）には使えません。コードで呼び出し、結果について `ensures` に書いたことを使います（[ADR 0105](adr/0105-proved-facts-where-they-were-proved.md)）。
- `std/arrays.par_map(xs, f, grain)` は、`map` と同じ結果を、長さ `grain` 以下になるまで半分ずつ並列に計算して返します（[ADR 0031](adr/0031-structured-concurrency.md)）。

#### チャネル

スコープの中で `let ch: Chan<T> = s.channel(n)` と書くと、`T` の値を最大 `n` 個ためられるチャネルができます。タスクは、その端を `Send<T>`（送る）か `Recv<T>`（受け取る）型の引数で受け取ります。

```kei fragment
fn produce(tx: Send<Small>, from: Int, n: Int) -> Int
    requires 0 <= from && 0 <= n && from + n <= 1000000
{
    var i = 0
    while i < n
        invariant 0 <= i && i <= n
        decreases n - i
    {
        let ok = tx.send(from + i)          // 受け手がいなくなると false
        i = i + 1
    }
    return n
}

fn total(rx: Recv<Small>) -> Int {
    var sum = 0
    for x in rx decreases * {               // 閉じて空になるまで受け取る
        sum = (sum + x) % 1000000007
    }
    return sum
}

fn main(io: Io) {
    scope s {
        let ch: Chan<Small> = s.channel(4)
        let a = s.spawn(produce, ch, 0, 1000)
        let b = s.spawn(produce, ch, 1000, 1000)
        let t = s.spawn(total, ch)
        println(io, t.await)
    }
}
```

- 送るのはタスクだけです。スコープの本体は `ch.recv()` で受け取れますが、送れません。本体がチャネルを最後にタスクへ渡した後、`Send<T>` を持つタスクがすべて返るとチャネルは閉じ、`recv()` は残りを返した後に `None` を返します。一度閉じたチャネルが開き直すことはありません。`close` という操作はありません。ループの中で同じチャネルをタスクに渡しながら、閉じるまで受け取ろうとすると、デッドロックとして止まります。チャネルをループの中で作るか、受け取る値の数を数えてください。
- `for x in rx decreases * { ... }` は、チャネルが閉じて空になるまで、受け取った値を順に `x` として本体を実行します。送る側が終わらなければループも終わらないので、`decreases *` が要ります。`rx` は `Recv<T>` か、本体が持つ `Chan<T>` です。`invariant` も書けます（[ADR 0220](adr/0220-loops-over-channels.md)）。
- `send(v)` は、受け手（`Recv<T>` を持つタスクと、チャネルを最後に使う文までの本体）がいなくなると `false` を返し、値を捨てます。
- 検証器は、送る値が `T` を満たすことを証明します。受け取った値について分かるのは、`T` を満たすことだけです。
- 端はケイパビリティなので、変数に入れ直す・返す・構造体に入れる・仕様に書くことはできません。端を受け取るタスクは専用のスレッドで走ります。チャネルを作れるのは、ケイパビリティを受け取る関数だけです（受け取りのループに `decreases *` が必要なためです）。
- タスクが互いを待って先に進めなくなると、プログラムは `kei: deadlock` を表示して終了状態 105 で止まります（[ADR 0034](adr/0034-channels.md)）。

`select` は、複数の送受信のうち先に進めるものを 1 つ選んで実行します。

```kei
fn merge(a: Recv<Int>, b: Recv<Int>, out: Send<Int>) -> Int {
    var open = true
    while open
        decreases *
    {
        select {
            let x = a.recv() => {            // x: Option<Int>
                match x {
                    Some(v) => { let ok = out.send(v) }
                    None => { open = false }
                }
            }
            let y = b.recv() => {
                match y {
                    Some(v) => { let ok = out.send(v) }
                    None => { open = false }
                }
            }
        }
    }
    return 0                                // 片方が閉じたら終わる
}
```

- 腕は `let v = rx.recv() => { ... }`、`tx.send(x) => { ... }`（`let ok = tx.send(x)` で結果を束縛できる）、`after_millis(clock, ms) => { ... }` の 3 種類です。束縛した名前はその腕の中だけで使えます。
- 進める腕が複数あるときは乱数で選びます。`after_millis` は `Clock`（または `Io`）を受け取り、`ms` ミリ秒たっても進める腕がなければその腕を実行します。1 つの `select` に 1 つまでで、`ms` が 0 以上であることは証明義務です。
- 送る値は待つ前にすべて作ります。そのため、送る値の式でチャネルやタスクを使うことはできません（K0229）。
- 時間制限のない `select` も、デッドロックの検出に加わります。

#### 共有する値

在庫や口座のように、全部のタスクで 1 つの状態を使うときは、`let b: Shared<T> = s.shared(v)` と書いて、スコープに値を置きます。タスクは `Shared<T>` 型の引数で受け取り、`b.apply(f, x)` で、中の値に関数 `f` を当てます。`f` のほかの引数は、いくつでも、なくても（`b.apply(f)`）かまいません。

```kei
struct Stock { left: Int } where 0 <= self.left

fn buy(inout s: Stock, n: Int) -> Bool      // 最初の引数が、中の値
    requires 0 <= n
{
    if s.left < n {
        return false
    }
    s.left = s.left - n
    return true
}

fn left(s: Stock) -> Int {                  // 読むだけなら inout を付けない
    return s.left
}

fn client(io: Io, stock: Shared<Stock>) {
    println(io, stock.apply(buy, 2))
}

fn main(io: Io) {
    scope s {
        let stock: Shared<Stock> = s.shared(Stock { left: 5 })
        scope clients {
            for i in 0..3 {
                clients.spawn(client, io, stock)
            }
        }
        println(io, stock.apply(left))      // 必ず 1
    }
}
```

- 1 つの値に対して、関数は 1 つずつ動きます。途中の状態は、ほかのタスクから見えません。ほかのタスクが使っているあいだは待ちます。どのタスクが先に動くかは決まっていませんが、待っているタスクの番は必ず来ます。
- `f` は、名前で書いた関数か、関数型の引数です。最初の引数の型は `T` で、変えるなら `inout` を付けます。残りの引数と結果は、チャネルで送る値と同じく、移すか複製して渡します。
- `f` には、`Fs` などのケイパビリティを渡せます。残高を変えることと、記録をファイルに書くことを、1 つにまとめられます。その間、ほかのタスクは待ちます。
- `f` に、チャネルの端と `Shared<T>` は渡せません（K0229）。値を持ったまま別のタスクを待つことがないので、`Shared<T>` だけが原因でデッドロックになることはありません。
- 検証器は、中の値が `T` を満たすことだけを知っています。`apply` のたびに、`f` の `requires` を証明し、結果について `ensures` を使います。前の `apply` のときの値は覚えません。ほかのタスクが変えたかもしれないからです。いつでも成り立つことは、`T` の `where` に書きます。
- 確かめてから変える処理は、1 つの関数に書きます。`apply` を 2 回に分けると、その間にほかのタスクが値を変えます。`kei test --simulate` は、タスクの順番を変えながら `main` を動かすので、このような誤りを見つけられます。
- `Shared<T>` は、チャネルの端と同じくケイパビリティです。`var` に入れる・返す・構造体に入れる・仕様に書くことはできません（[ADR 0197](adr/0197-shared-values-behind-a-lock.md)）。

### Option と Result、`?`

`Option<T>`（`Some(T)` / `None`）と `Result<T, E>`（`Ok(T)` / `Err(E)`）は `std/core` の型で、import なしで使えます。

```kei
fn digit(c: Int) -> Result<Int, Str>
    requires 0 <= c && c < 256
    ensures match result { Ok(v) => 0 <= v && v <= 9, Err(m) => true }
{
    if '0' <= c && c <= '9' {
        return Ok(c - '0')
    }
    return Err("not a digit: " + from_byte(c))
}

fn two(s: Str) -> Result<Int, Str>
    requires len(s) == 2
{
    let a = digit(s[0])?        // Err ならその Err をそのまま返す
    let b = digit(s[1])?
    return Ok(a * 10 + b)
}
```

- `e?` は `Ok(v)`/`Some(v)` なら `v` になり、`Err(x)`/`None` なら関数からそれを返します。関数の戻り値は対応する `Result<_, E>`（エラー型 `E` も同じ）または `Option<_>` でなければなりません（K0225）。
- `?` は、文がいつも計算する所なら、式の途中にも書けます（`return Ok(digit(s[0])? * 10 + digit(s[1])?)`、[ADR 0161](adr/0161-question-marks-inside-expressions.md)）。`if`・`match` 式の分岐の中にも書けます（`return Ok(if s == "" { 0 } else { digit(s[0])? })`、[ADR 0203](adr/0203-question-marks-in-branches.md)）。`&&`・`||` の右側にも書けて、左側で決まったときは計算しません（`return Ok(s != "" && digit(s[0])? > 4)`、[ADR 0210](adr/0210-forms-that-models-write.md)）。`while` の条件にも書けて、1 回ごとに計算し直します（[ADR 0222](adr/0222-loop-conditions-that-act.md)）。書けないのは、関数の値の中です。
- `if`・`match` 式が、`let`・変数への代入・`return` の値の全体なら、分岐の中に `return`・`break`・`continue` も書けます。抜ける分岐には値が要らないので、値があるときだけ先へ進む形を、入れ子にせずに書けます（[ADR 0189](adr/0189-arms-that-leave.md)、[ADR 0218](adr/0218-leaving-a-loop-from-an-arm.md)）。

```kei
import "std/strconv"

fn port(s: Str) -> Result<Int, Str>
    ensures match result { Ok(p) => 0 < p && p < 65536, Err(_) => true }
{
    let p = match strconv.parse_int(s) {
        Ok(p) => p,
        Err(_) => return Err("not a number: " + s),
    }
    return if 0 < p && p < 65536 { Ok(p) } else { Err("out of range: " + s) }
}
```

- `match` の分岐には、`{ .. }` のブロックも書けます。ブロックは値を返さないので、`return`・`break`・`continue` か、戻らない関数の呼び出しで終わらなければなりません（K0206）。分岐を 1 行ずつ書くときと、ブロックのあとでは、`,` を省けます。1 行に並べた分岐の間と、`-1` のように `-` で始まるパターンの前では要ります（[ADR 0231](adr/0231-arms-end-with-their-line.md)）。`if` 式の `{ }` の中に書けるのは、値か、`return`・`break`・`continue` のどれか 1 つだけです。
- 文としての `match` では、分岐の文が 1 つなら波かっこを省けます: `match find(xs, 3) { Some(i) => println(io, i), None => return, }`。`let` は使う所がないので書けません。値だけの分岐（`Some(i) => i`）もエラーです。値が欲しいときは `let v = match ..` と書きます（[ADR 0213](adr/0213-short-arms-and-is.md)）。
- `is` は比較より強く結びつきます。`result is None == (n < 0)` は `(result is None) == (n < 0)` です。
- コンパイラは `?` を `match` に展開し、後続の文を `Ok`/`Some` の分岐に入れます（[ADR 0008](adr/0008-option-result-and-question-mark.md)）。
- `unwrap_or`・`ok`・`ok_or`・`map_err` は `import "std/core"` を書いて `core.unwrap_or(o, 0)` のように呼びます。
- `?` は、エラーの型が同じ関数でだけ使えます。違うときは `map_err` で変えます。同じ型のエラーに、起きた場所を書き足すときにも使えます（[ADR 0169](adr/0169-changing-errors-and-large-floats.md)）。

```kei fragment
let port = core.map_err(number(s), fn(e: Str) -> Str { return "port: " + e })?
```


### ケイパビリティとエフェクト

外界に触れる関数は、必要なケイパビリティを引数で受け取ります。`main` は根の `Io` を受け取り、`Io` はどのケイパビリティの引数にも渡せます。

```kei
import "std/os"
import "std/time"

fn greet(con: Console, name: Str) {           // 標準出力だけ。ファイルにもネットにも触れない
    os.print(con, "hello, " + name + "\n")
}

fn stamp(clk: Clock, con: Console) {          // 時刻と標準出力
    if time.monotonic_millis(clk) >= 0 { greet(con, "clock") }
}

fn main(io: Io) {
    greet(io, "kei")                          // Io は Console として渡せる
    stamp(io, io)
}
```

- 複数のケイパビリティを使う関数には、組に名前を付けて渡します。`capability Transport = Net + Clock` のように、メンバーは狭いケイパビリティか別の組です（`pub` で公開）。組は、そのメンバーや、より小さい組を求める引数に渡せます。渡せるかどうかは包含で決まり、`Io` はすべてを持ちます。`Io` をメンバーにすること、未知のメンバー、循環は K0209 です（[ADR 0057](adr/0057-named-capability-sets.md)）。std/tls は `Transport`（送受信）・`Handshake`（`Transport + Rand`）・`TrustStore`（`Fs + Env`）を、std/http は `Serve`（`Net + Clock + Rand`、接続の処理）・`Host`（`Serve + Proc`、ワーカーを起こす `serve`・`listen`）・`Client`（`tls.Handshake + tls.TrustStore`）を使います。
- `Console` を受け取った関数は、`Fs` や `Net` を求める関数を呼べません（渡す値がないため）。狭いケイパビリティを `Io` に戻すこともできません（K0209）。ケイパビリティを受け取らない関数は純粋です。
- エフェクトに別の構文はありません。外界への作用は受け取るケイパビリティ、失敗は `Result`、停止しない可能性は `decreases *` で表します。
- `kei cert` は関数ごとに `capabilities`（受け取るケイパビリティ）と `diverges`（`decreases *` の有無）を記録し、`kei cert --diff` と `kei review` はケイパビリティが増えた関数を示します。

### 秘密値（Secret）

鍵や共有秘密のように、値が処理時間に表れてはいけないものは `Secret<T>` で表します。`T` は `Int`・`Bool`・`Str` かその篩型です。構造体や配列の秘密の部分は、`Secret` のフィールドや要素にします。

```kei
// 鍵の各バイトを公開の値 c と xor する。分岐も添字も鍵に依存しない
fn mask(k: Secret<Str>, c: Byte) -> Secret<Str>
    ensures len(result) == len(k)
{
    var o: Secret<Str> = ""
    var i = 0
    while i < len(k)
        invariant 0 <= i && i <= len(k) && len(o) == i
        decreases len(k) - i
    {
        let b: Secret<Byte> = k[i]
        o = o + from_byte(bit_xor(b, c))
        i = i + 1
    }
    return o
}
```

- 秘密のまま計算できる操作は次のとおりです。`+`・`-`・`*`・単項の `-`・`!`、固定幅整数のビット演算とラップ算術、連結、公開位置での `substr` と添字。結果は秘密になります。`len` の結果は公開です。
- 次の使い方は K0241 です。`if`・`while`・`match`・`&&`・`||` の条件にすること。添字や `substr` の位置にすること。`==` などで比べること。`/`・`%`。秘密の量でのシフト。公開の引数・フィールド・戻り値・変数に渡すこと。`println` で表示すること。`to_str` で文字列にすること。`Secret` は `Show` を持たないので、秘密値を持つ構造体は `Show` を宣言できません。秘密の文字列は `crypto.equal` で比べます。答えも `Secret<Bool>` なので、MAC の検査は `declassify(crypto.equal(a, b))` と書きます。`Secret` という名前の型は宣言できません。
- 公開値は、秘密を求める場所にそのまま渡せます。秘密を公開値に戻せるのは `declassify(x)` だけです。`kei cert` は declassify の行を関数ごとの `declassifies` に記録し、`kei review` はそれが増えた関数を人が読む項目に挙げます。
- 仕様（`requires`・`ensures` など）の中では、`Secret<T>` は `T` そのものです。型は検査のあとで消えるので、証明の義務も生成される C も変わりません。保証するのは Kei のソースに秘密依存の分岐・添字がないことまでで、C コンパイラやプロセッサの振る舞いは対象外です（[ADR 0064](adr/0064-secret-values.md)）。

## 関数と契約

```kei fragment
fn name(a: Int, b: Bool) -> Int
    requires <Bool式>      // 呼び出し側の証明義務
    ensures  <Bool式>      // `result` で戻り値を参照（引数の名前にはできない）。本体の証明義務
{ ... }
```

- 仕様式（`requires` / `ensures` / `invariant` / `assert`）では `==>`、`forall i in lo..hi: e`、`exists`、`match` 式が使えます。仕様の算術は数学的整数（上限なし）です。`kei test` は 64 ビットで計算し、収まらなかった検査は、失敗にも成功にも数えません。100 万個を超える範囲の `forall`・`exists` は、両端と 0 の近くの数だけを調べます。それで決まらない検査も、同じように数えません（[ADR 0185](adr/0185-quantifiers-over-every-int.md)）。ループの不変条件だけは、判定できなくても、契約を試した結果を数えます（[ADR 0209](adr/0209-invariants-that-say-nothing.md)）。仕様の中で読む添字や `substr` の範囲も（再帰する `spec fn` の本体ではどの引数に対しても）配列や文字列の範囲内でなければなりません。コードと同じく、`&&`・`==>`・`||`・`if`・`match` と量化子の範囲がその前提になります。仕様の中で呼ぶ関数は、その `requires` と引数の型を満たす必要があります。再帰しない `spec fn` は使った場所で調べます。篩型の述語も範囲内で読む必要があります。たとえば `[3]` を返す関数の `ensures result[1] == 3` は、「specification reads within bounds」を証明できない誤り（`K0301`）になります。
- `assert` の中で関数を呼ぶと、その `ensures` と戻り値の範囲は、証明した範囲の引数についてだけ使われます。たとえば `assert f(x + 1) > 0` では、`x + 1` が 64 ビットに収まると分かるときだけ、`f` の `ensures` を使えます。配列や文字列を長くする関数（`push` や文字列の `+` をするもの）の `ensures` は使われません。コードで呼び、`let r = f(x)` の `r` について述べてください（[ADR 0105](adr/0105-proved-facts-where-they-were-proved.md)）。
- 式としての `if c { a } else { b }`（`else` は必須、`else if` で続けられる）と、`Bool` に対する `match b { true => ..., false => ... }` は、通常の式でも再帰 `spec fn` の場合分けでも使えます（[ADR 0015](adr/0015-if-expressions-and-typed-empty-arrays.md)）。
- 仕様から呼べるのは `spec fn` と、本体が `{ return <式> }` だけの純粋関数です。後者は仕様の中で定義が展開されます。それ以外の関数を呼ぶと `K0208` になります。理由（`reason`）は、本体が文なら `not_expression_body`、ケイパビリティを受け取る関数なら `impure_in_spec` です。本体は `if` 式や `with` を使えば 1 つの式で書けることが多いです。
- 実行コードからの呼び出しはモジュラーに検証されます（呼び出し先の `requires` を証明し、`ensures` を仮定します）。

### 再帰と停止性

再帰する関数（相互再帰を含む）には `decreases` が必須です（K0215）。測度は非負で、再帰呼び出しのたびに真に小さくなることが証明義務になります。

```kei
fn digit_sum(n: Int) -> Int
    requires 0 <= n
    ensures 0 <= result && result <= n
    decreases n
{
    if n < 10 { return n }
    return n % 10 + digit_sum(n / 10)
}
```

`decreases` には再帰型の値も書けます。再帰呼び出しでは引数の値の一部（`match` で取り出した子）を渡す必要があり、検証器は値の大きさで減少を確かめます。配列の要素も、その配列を持つ値の一部です。子を `[Tree]` で持つ木は、`for x in kids` の中で自分を呼べばたどれます（[ADR 0148](adr/0148-an-element-is-smaller-than-its-array.md)）。再帰型の配列も `decreases` に書けます。`spec fn` も `decreases` を付ければ再帰できます。帰納法が必要な性質は、`requires`/`ensures` と `decreases` を持つ関数（補題）として書き、呼び出して使います。

```kei fragment
spec fn has(t: Tree, x: Int) -> Bool decreases t {
    return match t {
        Leaf => false,
        Node(l, v, r) => v == x || has(l, x) || has(r, x),
    }
}

// 補題: (lo, hi) の範囲に収まる木に、範囲外の値はない
fn outside(t: Tree, lo: Int, hi: Int, x: Int)
    requires within(t, lo, hi) && (x <= lo || x >= hi)
    ensures !has(t, x)
    decreases t
{
    match t {
        Leaf => {}
        Node(l, v, r) => {
            outside(l, lo, v, x)
            outside(r, v, hi, x)
        }
    }
}
```

再帰する `spec fn` の定義は、引数の型の `where` を満たす引数について成り立ちます。仕様の整数には上限がないので、`Int` が 64 ビットに収まることは `decreases` の根拠にできません（`decreases 9223372036854775807 - n` など）。

契約（`requires`・`ensures`・`decreases`）は、ほかの関数の契約を通しても、自分自身を呼べません（K0215）。戻り値について再帰で述べるときは、`spec fn` を書いて `ensures` から呼びます。

全体は `tests/recursive/bst.kei`（挿入後も探索木であること、挿入した値が見つかること、`contains` が `has` と一致することを証明）にあります。PBT は再帰型の値を深さ 6 まで生成します。

### inout 引数

`inout` を付けた引数は、呼び出し側の変数をその場で書き換えます。呼び出し側は `&x` で可変な変数（`var` か、自分の `inout` 引数）を渡します。`&x.items[i].tags` のように、変数の中の場所も渡せます（[ADR 0158](adr/0158-places-as-inout-arguments.md)）。大きな配列や構造体をコピーせずに更新できるので、`xs = f(xs)` の形で毎回作り直すより速くなります。

```kei fragment
fn bump(inout c: Counter, by: Int)
    requires 0 <= by && by <= 100 && 0 <= c.n && c.n <= 1000000
    ensures c == old(c) with { n = old(c).n + by }
{
    c.n = c.n + by
}

fn main() {
    var c = Counter { n: 0 }
    bump(&c, 3)
    assert c.n == 3
}
```

- `ensures` の中では `c` は終了時の値、`old(c)` は呼び出し時の値です。`requires` の `c` は呼び出し時の値です。`old(c)` は、本体のループの `invariant`・`decreases`、`assert`、lemma の引数でも使えます（[ADR 0165](adr/0165-entry-values-inside-a-body.md)）。証明のための写しは要りません。計算には使えないので、要るときは `let before = c` と書きます。
- 呼び出し側の検証では、呼び出し後の `x` について分かるのは引数の型と `ensures` です。同じパッケージの関数なら、その関数がどこでも代入しないフィールドの値と、要素を置き換えるだけの配列の長さが変わらないことも、書かなくても分かります（[ADR 0223](adr/0223-what-a-function-leaves-alone.md)）。`c.slots[i].next = e` のように要素の中だけを変えるなら、各要素のほかのフィールドと長さも変わらないと分かります（[ADR 0232](adr/0232-what-stays-inside-an-element.md)）。別のパッケージの関数では、変わらない部分も `ensures` に書きます。`old(c) with { ... }` を使えば、変わる部分と合わせて 1 本で書けます。
- `&x` を含む呼び出しは、文がいつも計算する所なら、式の途中にも書けます（`return Ok(Neg(expr(&p)?))`、[ADR 0163](adr/0163-calls-that-change-a-variable-inside-expressions.md)）。`?` を書ける所と同じで、`while more(&p) decreases p.end - p.at { .. }` のように、ループの条件にも書けます（[ADR 0222](adr/0222-loop-conditions-that-act.md)）。不変条件は、条件を計算する前に成り立つことを書きます。式は左から右に計算するので、`x * 10 + bump(&x)` の左の `x` は、変わる前の値です。`x = f(&x)` は、`f` が `x` に書いた値が消えるのでエラーです。ほかの引数は呼び出しの前に計算するので、`x` を読めます（`push_all(&xs, len(xs))`）。`x` を使う関数の値は渡せません（K0217）。
- 1 つの変数の 2 か所は、違うフィールドに分かれる所なら、同じ呼び出しに渡せます: `pay(&s.bank, &s.clients[i], 5)`（[ADR 0216](adr/0216-two-places-of-one-variable.md)）。`&x` を 2 回渡すこと、`&x.a` とその中の `&x.a.b` を渡すこと、添字の先で分かれる `&x.a[i]` と `&x.a[j]` を渡すことはできません（K0217）。
- `inout` 引数を持つ関数は仕様の中では呼べません。`kei test` は、引数の写しを渡して動かします（[ADR 0154](adr/0154-functions-with-inout-parameters-are-tested.md)）。

### spec fn

仕様の中だけで使う定義です。コンパイル後のバイナリには残りません（checked モードの実行時チェックでは使われます）。

```kei
spec fn sorted(xs: [Int]) -> Bool {
    return forall i in 0..len(xs): forall j in i..len(xs): xs[i] <= xs[j]
}
```

結果の型が `where` 付きの型のときは、引数がそれぞれの型を満たすかぎり、定義がその型の値を返すことを証明します。証明した型は、その関数を使うすべての証明で使えます。大きさ・深さ・個数のように負にならない値を `Int` ではなく `Nat` で返すと、「0 以上」を言うための補題が要りません。配列や構造体を返すときは、部品の型の `where` については証明せず、使うこともできません（[ADR 0126](adr/0126-what-the-type-of-a-definition-promises.md)）。

```kei
type Nat = Int where self >= 0

enum Tree { Leaf, Node(Tree, Int, Tree) }

spec fn size(t: Tree) -> Nat
    decreases t
{
    return match t { Leaf => 0, Node(l, v, r) => 1 + size(l) + size(r) }
}
```

- 再帰する定義では、帰納法で証明します。`decreases` が許す引数での呼び出しは、結果が型を満たすと仮定できます。
- 使えるのは、定義が呼ぶ関数の型だけです。引数の型の `where` に現れるだけの `spec fn` については、結果の型を仮定しません。2 つの定義が、互いの型を根拠にできてしまうからです。
- 引数と結果の関係（`size(l) < size(t)` など）は、型では書けません。`lemma fn` で述べます。

### property

```kei fragment
property name(x: Int) requires <式> { assert <式> }
```

SMT で証明を試み、同時に `kei test` でプロパティベーステストが実行されます。証明できなくてもビルドエラーにはならず、証明書では `tested` になります。

### example

`example` は受け入れ例です。要求の具体例を契約の隣に書き、人が読んで「仕様が要求を表しているか」を確かめる入口にします。名前と本体だけを持ち、引数は取りません。本体で入力を作って関数を呼び、結果を `assert` します（呼び出しと `assert` の両方が必要、K0230）。

```kei
fn fee(amount: Int) -> Int
    requires 0 <= amount && amount <= 1000000
    ensures result == amount / 100
{
    let f = amount / 100
    return f
}

example one_percent_of_500 {
    let f = fee(500)
    assert f == 5
}
```

- `kei verify` は、呼び出した関数の契約だけから `assert` が導けることを証明します（ほかの呼び出し側と同じモジュラー検証）。証明できれば、契約がその例の結果を決めていることになります。入力が呼び出し先の `requires` を満たすことも証明義務です。
- 証明できない例はエラー（K0301）で、2 つを区別して示します。「例が契約と矛盾する」（契約が許すどの結果もその `assert` を満たさない）と、「契約がこの例の結果を決めていない」（反例は、契約が許す別の結果）です。どちらの場合も例を実際に実行し、コードが例と一致するかを添えます。
- 本体が `{ return 式 }` だけの関数は、その定義も契約の一部として扱います（仕様の中で展開されるのと同じ）。
- `kei test` は各例を 1 回実行します。証明されていない例があると `kei build` は失敗します。例は呼び出せません。`kei cert` は関数ごとに、その関数を呼ぶ例の数（`examples`）を記録します（[ADR 0038](adr/0038-acceptance-examples.md)）。

### protocol

`protocol` は状態機械を記述します。`var` で宣言した変数（型と初期値を書く）が状態、`action` が遷移で、`invariant` は到達できるすべての状態で成り立つべき性質です。`kei check-protocol PATH`（`kei test` と `kei cert` も同じ探索を行います）は、初期状態から幅優先で状態を探索します。既定では 10 手までの列を調べます（`--depth N` で変更）。

```kei
enum Client { Idle, Waiting, Holding }

protocol Lock {
    var clients: [Client] = [Idle, Idle]
    var held: Bool = false

    action request(c in 0..2)
        requires clients[c] is Idle
    {
        clients[c] = Waiting
    }

    action acquire(c in 0..2)
        requires clients[c] is Waiting && !held
    {
        clients[c] = Holding
        held = true
    }

    action release(c in 0..2)
        requires clients[c] is Holding
    {
        clients[c] = Idle
        held = false
    }

    invariant two: len(clients) == 2
    invariant exclusive: !(clients[0] is Holding && clients[1] is Holding)
    invariant held_by_one: held == (clients[0] is Holding || clients[1] is Holding)
}
```

- 不変条件が偽になる状態に到達したとき、action の契約がそこで失敗したとき（添字の範囲外、オーバーフロー、呼び出し先の `requires` 違反）、初期状態を作れないときはエラー（`K0232`）です。初期状態からの最短の action の列を、各手で変わった状態変数とともに示します。
- 探索した深さまでに一度も実行されなかった action はエラー（`K0233`）です。その action については何も確かめていないので、「違反なし」を空虚な成功として扱いません。
- action を 1 つずつガード（`requires`）なしにした変異プロトコルも探索します。それでもすべての不変条件が成り立つときは警告（`K0234`）です。そのガードを必要とする不変条件がないこと、つまり不変条件が足りないか、ガードが不要かのどちらかを示します。状態の履歴に関する性質（「一度中止した参加者は準備しない」など）は状態の不変条件では書けないため、この警告が残ることがあります。
- 不変条件を帰納法でも証明します。`P@init` がすべての不変条件を満たし、各 action が「不変条件とガードを満たす状態」から始めて不変条件を保つことを示せれば、深さに関係なく、到達できるすべての状態で成り立ちます（`assurance: proved`）。示せないときは、全状態を探索できていれば `complete`、そうでなければ `bounded` で、保つと示せなかった手を警告（`K0240`）で挙げます。示せないときは、変数どうしの関係など、到達できる状態が満たす性質を不変条件に足して強めます（[examples/twophase.kei](../examples/twophase.kei)）。探索や検査を既定より減らすこと（`--depth`・`--max-states`・`--sequences`・`--steps`）は逃げ道として証明書に残り、`--strict` は拒否します。`kei cert --diff` は保証の低下で失敗します（[ADR 0054](adr/0054-inductive-protocol-invariants.md)）。
- action の引数は `x in lo..hi`（`Int` の範囲。上下限には状態とそれより前の引数を使える）か、値を 1 つずつ試せる型（`Bool`、またはフィールドのない列挙型）です。それ以外の型や、action のないプロトコルは `K0231` です。不変条件は `invariant 名前: 式` と書き、仕様なので `forall`・`==>`・構造的な `==` を使えます。
- プロトコルは通常の宣言になり、`kei verify` がほかのコードと同じように証明します。状態変数の構造体 `P`、初期状態を返す関数 `P@init`、action ごとの関数 `P@a`（状態変数を `inout` 引数に取る）、不変条件ごとの `spec fn P@i` です。action はガードとすべての不変条件を仮定して証明されるため、配列の長さを不変条件に書いておけば（`len(clients) == 2`）action の中で添字に使えます。
- 探索は有界です。深さを使い切る前に全状態を調べ終えた場合は、そのことを報告します（`--json` の `complete`）。そうでなければ、不変条件はその深さまでの列についてだけ確かめられています（[ADR 0039](adr/0039-protocols-and-bounded-model-checking.md)、例題は [examples/twophase.kei](../examples/twophase.kei)）。

### actor implements

`actor A implements P { ... }` は、プロトコル `P`（同じパッケージで宣言）を独自の状態で実装します。プロトコルと同じく `var` で状態を宣言し、`refines { x: 式, ... }` をちょうど 1 つ書きます。これは actor の各状態がどの `P` の状態に当たるか（ビュー）を与えるもので、`P` の状態変数ごとに 1 つずつ書きます。`action` は `P` の action と同じ名前・同じ引数（`x in lo..hi` は `Int`）で、`requires` は書きません。`invariant` は actor 自身の状態についての性質です。`P` の action をすべて実装する必要はありません。

```kei fragment
// 保持者を番号で持つ実装（Lock は上の例）
actor Mutex implements Lock {
    var owner: Int = -1
    var waiting: [Bool] = [false, false]

    refines {
        clients: [client(owner, waiting, 0), client(owner, waiting, 1)],
        held: owner >= 0,
    }

    action request(c: Int) {
        waiting[c] = true
    }

    action acquire(c: Int) {
        waiting[c] = false
        owner = c
    }

    action release(c: Int) {
        owner = -1
    }

    invariant two: len(waiting) == 2
    invariant valid: -1 <= owner && owner < 2 && (owner >= 0 ==> !waiting[owner])
}

spec fn client(owner: Int, waiting: [Bool], c: Int) -> Client {
    return if owner == c { Holding } else if waiting[c] { Waiting } else { Idle }
}
```

- `kei verify` は action ごとに次を証明します。actor の不変条件を満たし、ビューが `P` の不変条件を満たし、`P` の action を実行できる（範囲とガードが成り立つ）状態から始めたとき、action は actor の不変条件を保ち、ビューを「古いビューに `P` の action を実行した結果」と等しくします。初期状態のビューが `P` の初期状態であることも証明します。失敗すると、食い違う `P` の状態変数を示します（「the view's `x` is what `P.a` makes it」）。
- `kei check-protocol`（`kei test` と `kei cert` も同じ検査を行います）は、`P` が許す action の列をランダムに作り、`P` と actor に並べて流して、各手のあとビューと `P` の状態を比べます。既定は最大 20 手の列を 10000 本です（`--sequences N`、`--steps N`、`--seed S`）。食い違い、action の失敗、ビューを計算できないこと（`refines` の中の添字の範囲外など）は `K0236` で、列を縮めたうえで最後の行に食い違う変数を示します。一度も実行されなかった actor の action は `K0233` です。
- actor とプロトコルが合わない（同じパッケージにプロトコルが見つからない、action が見つからない、引数やその型が違う、action が 1 つもない）ときは `K0235` です。引数の型はプロトコルと完全に同じでなければなりません。狭い篩型を書くと、action はそれを仮定するだけで誰も確かめないからです。このエラーがある間は、生成される関数の型検査をしません（分かりにくいエラーが重ならないように）。
- 証明は `P` の不変条件を仮定します。到達できるすべての状態でその不変条件が成り立つと言えるのは、`kei check-protocol` が帰納法で証明できたときだけです（できなければ探索した範囲まで）。ランダムな列による検査は何も仮定しません。actor も通常の宣言になります。構造体 `A`、`A@init`、ビューの `spec fn A@abs`、action ごとの関数 `A@a`（actor の状態を `inout` 引数に取る）です（[ADR 0040](adr/0040-actor-refinement-and-stateful-testing.md)、例題は [examples/twophase.kei](../examples/twophase.kei) の `Cluster`）。

### opaque spec fn と reveal

`opaque spec fn` は、定義を検証器から隠す仕様関数です。呼び出しは名前だけの値として扱われ、性質を受け渡すだけの関数は中身を展開せずに速く証明できます。定義が必要な関数では、必要になる位置より前に `reveal 名前`（他パッケージなら `reveal pkg.名前`）と書きます。それ以後、その関数の中の適用のそれぞれに「適用 = 本体」が事実として加わります。量化子や再帰する `spec fn` の中での適用でも同じです。

```kei
opaque spec fn strict(xs: [Int]) -> Bool {
    return forall i in 1..len(xs): xs[i - 1] < xs[i]
}

fn pass_on(xs: [Int]) -> Int
    requires strict(xs) && len(xs) > 1
{
    return first_is_smallest(xs)      // 中身は要らない
}

fn first_is_smallest(xs: [Int]) -> Int
    requires strict(xs) && len(xs) > 1
    ensures result < xs[1]
{
    reveal strict                     // ここから定義が見える
    return xs[0]
}
```

- opaque な関数は再帰できません（K0215）。`reveal` に書けるのは opaque な関数の名前だけです（それ以外は K0202）。
- 隠した定義のせいで証明できなかった場合は、診断のヒントにどの `reveal` を足せばよいかが出ます。
- 結果の型の `where` は、`reveal` しなくても使えます。

### lemma fn

補題は、値を受け取って何も返さない、証明のための関数です。コードではなく数学について述べるので、`Int` の引数は任意の整数で、本体の計算はあふれません。文として呼ぶと、`requires` が呼び出し側の義務に、`ensures` が以後の事実になります。帰納法は、`decreases` 付きの再帰で書きます。

```kei fragment
lemma fn sum_formula(n: Int)
    requires 0 <= n
    ensures 2 * sum_to(n) == n * (n + 1)
    decreases n
{
    if n > 0 {
        sum_formula(n - 1)
    }
}

fn triangle(n: Int) -> Int
    requires 0 <= n && n <= 1000
    ensures result == sum_to(n)
{
    sum_formula(n)
    return n * (n + 1) / 2
}
```

- 補題はケイパビリティと `inout` を受け取れず、値を返せず、タスクも始められません（K0213）。関数は受け取れます。渡した関数ごとに補題を証明します（[ADR 0196](adr/0196-sums-of-arrays.md)）。本体では `spec fn` を呼べ、引数も仕様の式として扱います。
- 引数の型の `where` は仮定できますが、`Int` が 64 ビットに収まることは仮定できません。要るときは `requires` に書きます。変数に入れる値と、ほかの補題に渡す値は、型の `where` を満たすことが証明義務になります。
- 補題の中で通常の関数の `ensures` を使えるのは、`assert` の中と同じく、引数が 64 ビットに収まると分かるときだけです（[ADR 0105](adr/0105-proved-facts-where-they-were-proved.md)）。
- 呼び出せるのは文としてだけです（式の中では K0208）。
- 補題と `reveal` はコンパイル時に取り除かれ、バイナリには残りません。検証の出力と `kei cert` では種類が `lemma` になります。
- 量化子のトリガ指定はありません（[ADR 0036](adr/0036-opaque-reveal-and-lemmas.md)）。

## 文

`let x = e` / `var x = e` / `x = e` / `x[i] = e` / `x.f = e` / `x.items[i].balance = e`（入れ子の代入。式で書くなら `x with { items[i].balance = e }`）/ `if c { } else if c { } else { }` / `match e { P => { } }` / `return e` / `assert e` / 関数呼び出し

```kei fragment
while cond
    invariant <Bool式>    // 0個以上
    decreases <Int式>     // 停止性の証明。条件が `i < n` のような形なら省ける
{ ... }
```

```kei fragment
for i in lo..hi
    invariant <Bool式>    // 0個以上。範囲の不変条件と decreases は自動
{ ... }
```

- 数えるだけのループには、不変条件も `decreases` も要りません。検証器は、本体から次のことを読み取ります（[ADR 0140](adr/0140-what-a-loop-shows.md)）。
  - `v = v + 1` のように定数ずつだけ変わる変数が、ループの前からどれだけ変わったか。`xs[i] = e` と `push` だけで変わる配列の長さも同じです。内側の `for` の中で変わるときは、その範囲が `0..3` のような 2 つの数か `const` なら、回数を掛けて上限を出します（[ADR 0234](adr/0234-loops-of-a-known-number-of-rounds.md)）。範囲に変数があれば、上限は `invariant` に書きます。
  - `while i < n` が、`i` のどの値で止まるか。
  - 構造体のうち、本体で代入しないフィールドは、ループの前と同じであること。`return` か `break` で終わるブロックの中だけで変わる変数は、周回の初めには、いつもループの前の値です（[ADR 0211](adr/0211-what-a-loop-leaves-alone.md)）。
  - `t[i][j] = e` や `c.slots[i].next = e` のように要素の中だけを変えるなら、各行の長さと、各要素の代入しないフィールドは、ループの前と同じであること（[ADR 0232](adr/0232-what-stays-inside-an-element.md)）。
- `decreases` を省くと、条件の比較から作ります（`a < b` なら `b - a`。`||` では、両側の残りの合計。[ADR 0233](adr/0233-loops-that-end-when-both-ends-are-reached.md)）。作った測度も証明義務になります。条件に整数の大小の比較がなければ、書く必要があります（`K0210`）。
- 式は左から右に計算します。`f(read(io), read(io))` では、左の `read` が先に動きます。`x.a[i] = v` は、添字、値、代入の順です（[ADR 0161](adr/0161-question-marks-inside-expressions.md)）。
- `for i in lo..hi` は、`i` を `lo` から `hi - 1` まで 1 ずつ増やしながら本体を実行します。`lo` と `hi` は最初に一度だけ評価します。`while` に展開され、範囲の不変条件（範囲が空でなければ `lo <= i <= hi`）と `decreases` が自動で付くので、それ以外の不変条件だけを書きます。本体で `i` に代入することはできません（`K0203`）。`decreases` は書けません（構文エラー）。`i` のスコープはループの中だけです。`for` は文の先頭でだけ特別な意味を持つ語で、予約語ではありません（[ADR 0087](adr/0087-for-loops.md)）。
- `for x in xs` は、配列の要素を順に `x` として本体を実行します。`for i, x in xs` と書くと番号にも名前が付き、不変条件に使えます（`x == xs[i]`）。`xs` は最初に一度だけ評価するので、本体で配列を変えても、回るのは始めにあった要素です。`Str` を渡すと、バイトを順に見ます。`x` にも `i` にも代入できません（[ADR 0138](adr/0138-loops-over-arrays.md)）。
- `break` のない `while true` のあとには、`return` を書く必要がありません。
- 呼ぶとプログラムが終わる関数は、戻り値の型を `Never` にします（`os.exit` もそうです）。そのあとには `return` が要らず、検証器も「ここから先は動かない」と扱います。`if` 式や `match` 式の分岐にも書けます。

```kei
import "std/os"
import "std/strconv"

fn fail(io: Io, why: Str) -> Never {
    os.eprint(io, "error: " + why + "\n")
    os.exit(io, 1)
}

fn main(io: Io) {
    let a = os.args(io)
    if len(a) == 0 {
        fail(io, "no argument")
    }
    let n = match strconv.parse_int(a[0]) {
        Ok(v) => v,
        Err(_) => fail(io, "not a number: " + a[0]),
    }
    println(io, n)
}
```

  `Never` の関数には `return` も `ensures` も書けません。どの道筋も、`Never` の関数の呼び出しか、`break` のない `while true` で終わる必要があります（[ADR 0167](adr/0167-functions-that-never-return.md)）。
- `break` はいちばん内側のループを終わらせ、`continue` は次の回に進みます（`for` では `i` を 1 増やしてから）。どちらも、ブロックの最後の文にだけ書けます。`break` の場所で不変条件が成り立つ必要はありません。ループの後では、「条件が偽になった」か「不変条件が成り立つ状態から `break` までのコードが動いた」のどちらかとして証明します。`continue` の場所では、不変条件が成り立ち、`decreases` の値が減っている必要があります。ループの外に書くと `K0243` です。`match` や `select` の腕の中に書いても、効くのは外側のループです（[ADR 0130](adr/0130-break-and-continue.md)）。
- `decreases *` は停止性を主張しないループです（サーバーのメインループなど）。ケイパビリティ（`Io`・`Net` など）を受け取る関数の中だけで使えます（`K0218`）。詳しくは [05-net.md](05-net.md)。
- 変数のシャドーイングは禁止です。`let`・`for` の変数とパターンの変数に書いた `_` は、名前ではなく、使わない値の印です。何度でも書けますが、値を読むことはできません（`K0201`、[ADR 0127](adr/0127-underscore-is-no-name.md)）。戻り値のある関数は全経路で `return` が必要です。

## 自動で付く証明義務

整数オーバーフロー（`+ - *`、単項 `-`）、ゼロ除算、`MIN / -1`、配列の添字範囲と長さ、文字列の添字範囲、`substr` の範囲、`from_byte` の値域（`0..256`）、篩型、呼び出し先の `requires`、`ensures`、ループ不変条件（入口・保存）、ループと再帰の `decreases`（非負・減少）、`assert`。

## 既知の制限

- 制約は `Eq`・`Ord`・`Hash`・`Show`・`Json` の 5 つだけで、ユーザー定義の制約はありません。
- `extern fn`（`std/os` などの外部関数）の契約は検証されず、信頼基盤に含まれます（`kei cert` の `trusted_externs`）。
- パフォーマンス上の挙動: `s = s + t`（文字列）と `xs = push(xs, v)` は、バッファが共有されていなければその場で追記します。`shop.shelves[i].items = push(shop.shelves[i].items, v)` のように、左辺がどんなに深い場所でも同じです。`s = s + a + b + c` も a, b, c を順に追記します（ただし a〜c のどれかが s を読むときは、普通に連結してから代入します）。入れ子の代入（`x.items[i].name = v` など）も、途中の配列が共有されていなければ、その場で書き換えます。`var a = x.items` のように取り出してから書き換えると、`a` と `x` が配列を共有するのでコピーが起きます。深い場所には直接代入してください。`let before = xs` のような写しを読むのが証明（`lemma` の呼び出し・`assert`・不変条件）だけなら、証明が通ったプログラムには写しが残らず、コピーも起きません（[ADR 0192](adr/0192-locals-that-only-proofs-read.md)）。

## 組み込み

| 名前 | 内容 |
|---|---|
| `println(io, x)` | `Str` はそのまま、`Show` を持つほかの型は `to_str(x)` と同じ形で出力（第 1 引数は `Console` か `Io`） |
| `to_str(n)` / `from_byte(b)` / `substr(s, lo, hi)` | 文字列の生成（`from_byte` は `0 <= b <= 255`、`substr` は `0 <= lo <= hi <= len(s)` が証明義務） |
| `len(xs)` | 配列の要素数または文字列（`Str`）のバイト数。2^48 以下なので、`len(xs) + 1` はあふれない（[ADR 0166](adr/0166-length-of-arrays-and-strings.md)） |
| `array(n, v)` | 長さ `n`、全要素 `v` の配列（`n >= 0` が証明義務） |
| `push(xs, v)` | 末尾に `v` を足した配列。`xs = push(xs, v)` と書くとその場で追記（償却 O(1)） |
| `old(p)` | `inout` 引数 `p` の呼び出し時の値（契約の中だけ。`ensures`・`invariant`・`assert` など） |
| `declassify(x)` | `Secret<T>` の値を意図して公開する（`kei cert` が行を記録） |

## 標準ライブラリ（コンパイラに同梱）

| パッケージ | 内容 |
|---|---|
| `std/core` | `Option<T>`・`Result<T, E>` とそのバリアント（import なしで使える）、`unwrap_or`、`ok`（`Result` を `Option` に変える）、`ok_or`（`Option` を `Result` に変える）、`map_err`（エラーを変える） |
| `std/math` | `Nat`、`abs`、`min`、`max`、`clamp`、`checked_add`・`checked_sub`・`checked_mul`（外から来た値の足し算・引き算・掛け算）、`checked_add_f64`・`checked_sub_f64`・`checked_mul_f64`・`checked_div_f64`（`F64` の計算。結果が大きすぎるときと 0.0 で割るときは `None`）、`saturating_add`（`Int` の上限で止まる。上限を決められないカウンターに使う）、`gcd` |
| `std/arrays` | `sorted`、`contains_spec`（`spec fn`）、`contains`、`index_of`（最初の場所を `Option<Int>` で返す）、並んだ配列から探す `binary_search`、`max`・`min`（空なら `None`）、`reverse`、`fill`、`slice`、`concat`、最後の要素を取り除いて返す `pop(&xs)` と、先頭の n 個だけを残す `truncate(&xs, n)`（どちらもその場で変えるので、要素の数によらず速い。[ADR 0168](adr/0168-taking-from-the-end-of-an-array.md)）、途中に入れる `insert(&xs, i, x)` と途中から取る `remove(&xs, i)`（後ろの要素をずらす）、関数を受け取る `map`・`filter`・`fold`・`any`・`all`（仕様用の `count_where`・`folded`）、和を表す仕様用の `sum_of` と、その補題 `sum_push`・`sum_set`・`sum_same`・`sum_between`（[ADR 0196](adr/0196-sums-of-arrays.md)） |
| `std/net` | ノンブロッキング TCP（`listen`、`accept`、`recv`、`send`、`close`）、ポーラー（`watch`、`wait`）、`workers`、`stopping`。ソケット・ポーラー・`stopping` は `Net`、`workers` は `Proc` が必要（時刻は `std/time`）。[05-net.md](05-net.md) |
| `std/http` | HTTP/1.1 のパーサ（`parse_head`、`chunked_body`）、レスポンス（`text`、`html`、`json`、`with_header`、`serialize`）、サーバー（`serve`、`next`、`reply`。`with_tls` で HTTPS に対応。1 接続に 1 タスクの形は `listen`・`accept`・`receive`・`send` で、大きな本文は `receive_part`・`send_part` で少しずつ扱う）、パスと静的ファイル（`path_clean`、`SafePath`、`serve_file`、`static_file`）、クエリとルーティング（`query_get`、`route_match`）、クライアント（`get`、`fetch`、`parse_url`。大きな本文は `open` と `read` で少しずつ受け取る。`https://` は `std/tls` で証明書を検証して接続）。[05-net.md](05-net.md) |
| `std/strings` | `has_prefix`、`index`（`Option<Int>`）、`contains`、`count`、`split`、`cut`（`Option<Cut>`）、`join`、`trim_space`、`trim_prefix`、`fields`、`replace_all`、`to_lower`/`to_upper`、`equal_fold`、`repeat`（上限付き、`Option<Str>`）。`Str` はバイト列なので、バイト列操作もこのパッケージで行う |
| `std/strconv` | `parse_int`（`Result<Int, ParseError>`、前後の空白や `+` は受け付けない厳格な形式）、`parse_float`（`Result<F64, ParseError>`、JSON の数の書き方だけを受け付け、最も近い値に丸める）、`format_int`、`parse_bool`（`"true"`/`"false"` のみ）、`quote`（制御文字を必ずエスケープし、ログ注入を防ぐ）、`unquote` |
| `std/bigint` | 桁数に上限のない整数 `BigInt`: `from_int`、`to_int`（`Option<Int>`。64 ビットに入らなければ `None`）、`parse`（`Result<BigInt, strconv.ParseError>`）、`format`、`add`、`sub`、`mul`、`div_rem`（`quotient` と `remainder`。`Int` の `/`・`%` と同じく 0 の方へ切り捨てる）、`pow`、`power_of_ten`、`neg`、`abs`、`sign`、`is_even`、`compare`。契約は、x の表す数を返す `bigint.value(x)` で書く。あふれないので、どの計算にも大きさの `requires` はない（[ADR 0190](adr/0190-decimal-numbers.md)） |
| `std/decimal` | 10 進数 `Decimal`（金額や税率のための型）: `from_int`、`of(125, 2)`（1.25）、`parse`（指数の書き方は読まない）、`format`、`fixed(x, 2)`（`"1.50"` のように桁をそろえる）、`add`、`sub`、`mul`、`neg`、`abs`、`sign`、`compare`、`places`、`to_int`、`to_f64`。どれも正確で、下の桁が黙って消えることはない。丸めるのは `round(x, 2, decimal.HalfEven)` と `div(a, b, 2, decimal.Down)` だけで、小数点より下の桁数と丸め方（`HalfEven`・`HalfUp`・`Down`・`Up`・`Floor`・`Ceil`）を必ず渡す。小数点より下は 1000 桁まで。契約は、x が 10⁻ⁿ の何個分かを返す `decimal.units(x, n)` で書く。`F64` から作る関数はない（[ADR 0190](adr/0190-decimal-numbers.md)） |
| `std/fmt` | `pad_left`、`pad_right`、`zero_pad`、`columns`。書式文字列は持たない（書式と引数の食い違いを型で防げないため） |
| `std/strmap` | `Str` キーのハッシュマップ `Map<V>`（`new`、`put`、`get`（`Option<V>`）、`get_or(m, k, d)`、`contains`、`remove`、`size`、`key_at`、`value_at`、`keys`、`values`、`entries`（`for e in strmap.entries(m)` で `e.key` と `e.value`））と集合 `Set`（`new_set`、`set_add`、`set_has`、`set_remove`、`set_size`、`set_at`、`set_items`）。エントリは挿入順に並び、`remove` は最後のエントリを空いた位置に移す。マップの内部の条件は型の `where` にあるので、使う側が契約や不変条件に書くことはない（[ADR 0014](adr/0014-hash-maps-strmap-intmap.md)） |
| `std/intmap` | `Int` キー版（API は `std/strmap` と同じ） |
| `std/json` | JSON の値 `Json`（`Null`・`Bool`・`Num`（数値のテキスト）・`Text`・`Arr`・`Obj`）、`parse`/`parse_with`（`Result<Json, Error>`。不正な UTF-8・重複キー・単独サロゲート・深すぎる入れ子を拒否）、`encode`（`Result<Str, Error>`。出力は必ず同じ値に解析し直せる）、`Json` を宣言した型の `encode`・`decode`・`decode_with`・`to_json`・`from_json`、型の JSON Schema を作る `schema`、`describe`（エラーを 1 行にする）、`get`・`at`・`size`・`as_str`・`as_bool`・`as_int`・`int`・`number`・`equal`（[ADR 0016](adr/0016-json-values-and-strict-parsing.md)、[ADR 0133](adr/0133-json-of-your-own-types.md)） |
| `std/cli` | コマンドの引数を構造体に読む `parse`（位置で渡す引数、`--name 値`、`--name`、コマンド。`Result<T, Stop>`）、使い方の文 `help`、理由を表示して終える `stop`（[ADR 0135](adr/0135-arguments-as-a-struct.md)） |
| `std/log` | 名前つきの値を持つログを、1 つの出来事につき 1 行で標準エラーに書く（logfmt か JSON。`debug`・`info`・`warn`・`error`、`with_fields`。ケイパビリティは `log.Output`。[ADR 0136](adr/0136-one-line-for-each-event.md)） |
| `std/crypto` | `sha256`・`sha384`・`sha512`・`hash`（`Hash` は `Sha256`・`Sha384`・`Sha512`）、`hmac`、`hkdf_extract`/`hkdf_expand`、ChaCha20-Poly1305 の `seal`/`open`（`open` は改ざんを検出すると `None`）、`x25519_public`/`x25519`（全ゼロの共有鍵は `None`）、`ed25519_public`/`ed25519_sign`/`ed25519_verify`、証明書チェーンの署名検証用の `p256_verify`・`rsa_pss_verify`・`rsa_pkcs1_verify`・`rsa_key_ok`（RSA は 2048〜8192 ビット、[ADR 0019](adr/0019-certificate-chain-signatures.md)）、TLS サーバーの署名用の `rsa_pss_sign`、耐量子の鍵カプセル化 ML-KEM-768（`mlkem768_keygen`/`mlkem768_generate`/`mlkem768_encaps`/`mlkem768_decaps`）と `sha3_256`、定数時間の `equal`、`random(rng, n)`（`Rand` が必要）。鍵・共有秘密・平文・乱数は `Secret<Str>`。鍵と nonce の長さは `requires` の証明義務。プリミティブは同梱の HACL\*（検証済み C）、ML-KEM と SHA-3 は同梱の libcrux（検証済み C）、HMAC・HKDF は Kei 製（[ADR 0018](adr/0018-bundled-hacl-crypto.md)、[ADR 0026](adr/0026-hybrid-key-exchange.md)） |
| `std/tls` | TLS 1.3（RFC 8446）の鍵スケジュール（`expand_label`、`derive_secret`、`early_secret`/`handshake_secret`/`master_secret`、`traffic_keys`、`finished`、`next_traffic_secret`）、レコード保護（`seal_record`/`open_record`（ChaCha20-Poly1305）、`record_length`、`nonce`、`alert_for`）、クライアントとサーバー（純粋な状態機械 `Session`（`client_roots`/`client`/`server`/`input`/`seal`/`close`）と、ブロッキングの `dial`/`dial_pinned`/`accept`/`write`/`read`/`shutdown`）、サーバーの身元 `identity`、ルートストア `system_roots`/`roots_of`、使われた鍵交換 `key_exchange`。暗号スイートは現在 `TLS_CHACHA20_POLY1305_SHA256` のみ。鍵交換は X25519MLKEM768 を優先し、相手が対応しなければ X25519 にフォールバック（[ADR 0026](adr/0026-hybrid-key-exchange.md)）。`dial` はサーバーの証明書チェーンを `std/x509` で検証し、ハンドシェイクの署名は Ed25519 と 3072 ビット以上の RSA-PSS だけを受け入れる（[ADR 0019](adr/0019-certificate-chain-signatures.md)）。`dial_pinned` は固定した Ed25519 公開鍵（ピン）でサーバーを信頼する。サーバーも Ed25519 と 3072 ビット以上の RSA-PSS だけで署名する（[ADR 0025](adr/0025-tls-server.md)）。セッション再開・クライアント証明書は今後（[ADR 0021](adr/0021-tls-protocol-in-kei.md)） |
| `std/x509` | X.509 証明書（RFC 5280）: 厳格な DER 解析 `parse`（`Cert`: 署名対象部分・署名アルゴリズム `SigAlg`・発行者と主体の DER・有効期間・公開鍵 `PublicKey`・拡張 `Ext`）、`pem_certs`/`pem_blocks`、秘密鍵の `private_key`（`PrivateKey`）/`key_matches`、`check_signature`（[ADR 0019](adr/0019-certificate-chain-signatures.md) の一覧）、SAN の DNS 名による `matches_host`、チェーン検証 `verify(chain, roots, host, now)`、`time_of_unix`、`der_read`。I/O を持たず全関数を証明済み（[ADR 0023](adr/0023-x509-validation.md)） |
| `std/encoding` | `hex_encode`/`hex_decode`、`base64_encode`/`base64_decode`（`=` パディング必須）、`base64url_encode`/`base64url_decode`（パディングなし、`=` は拒否）、`utf8_error`/`is_utf8`（UTF-8 検証）、`percent_encode`/`percent_decode`、`html_escape`（結果に `<`・`>`・引用符がないことを保証）。復号関数は `Result<Str, DecodeError>`（成功時は `Ok(バイト列)`、失敗時は最初の不正バイト位置を `at` フィールドに持つ `Err(DecodeError)`）を返し、非正規形は拒否。`be_bytes(n, 4)`・`be_int(s, at, 4)` と `le_bytes`・`le_int` は、数を決まったバイト数（1〜8）で書き、読む。`be` は上の桁から、`le` は下の桁から並べる |
| `std/hash` | 壊れたデータを見つけるチェックサム `crc32`・`adler32`。続きから計算する `crc32_more(crc32(a), b)` は `crc32(a + b)` と等しい（補題 `crc32_joined`）。改ざんを見つけるには `std/crypto` の `sha256` を使う（[ADR 0199](adr/0199-checksums-and-numbers-in-bytes.md)） |
| `std/os` | `read_stdin`、`print`、`eprint`、`args`、`exit`、`real_path`、`run`（外部プログラムを実行し終了コードを返す）、`run_io`（外部プログラムに入力を渡し、標準出力と終了コードを `Output` で返す。[ADR 0067](adr/0067-run-io.md)）、`start`・`exchange`・`stop`（起動したままの子プロセスと、指定した行が来るまで入出力をやり取りする。`Child`・`Reply`。[ADR 0069](adr/0069-child-processes.md)）、`read_line`（標準入力を 1 行読む。`LineResult`）、`read_bytes`（標準入力から指定したバイト数を読む。`BytesResult`）、`flush`（標準出力を書き出す。出力は、プログラムが入力・接続・チャネル・時刻などを待つ前と、終わるときにも書き出されるので、表示したあとに長い計算を続けるときだけ要る。[ADR 0219](adr/0219-output-before-waiting.md)）、`env`（環境変数。なければ `None`）、`environ`（すべての環境変数。`名前=値` の配列）、`self_path`（実行中のプログラムの絶対パス）。`real_path` は `Fs`、標準入出力は `Console`、引数・環境変数・`self_path` は `Env`、終了と外部プログラムは `Proc` が必要 |
| `std/fs` | ファイルとディレクトリ。`read`・`write`・`append`・`stat`・`list`・`mkdir_all`・`remove`・`rename` など。大きなファイルは、`lines` と `next_line` で 1 行ずつ、`reader(p, 0)` と `next(io, &r, n)` で n バイトずつ読む（閉じる操作はない。[ADR 0137](adr/0137-reading-a-file-by-lines.md)）。`truncate` は切り詰め、`sync` は書いた内容がディスクに届くまで待つ（[ADR 0200](adr/0200-files-in-pieces-and-on-the-disk.md)）。クライアントなど、外から来た名前は `read_beneath(io, dir, name)`・`open_beneath`・`write_beneath` などで扱う。`..` でもシンボリックリンクでも `dir` の外には出ない。読んでいる間に入れ替わるファイルは `open` で開いたままにする（[ADR 0206](adr/0206-paths-beneath-a-directory.md)）。失敗は `Result<_, fs.Error>` |

`std/math` と `std/arrays` は契約付きで、コンパイラのテストで証明および PBT 検証されています。`std/os` はランタイム提供の `extern fn` であり、証明対象外（信頼基盤 `trusted_externs`）です。

## コマンド

| コマンド | 内容 |
|---|---|
| `kei check [path]` | 構文・型検査。診断には該当するソース行と下線を示し、確実に直せる誤りには修正案（JSON の `fix`）を付ける |
| `kei fix [path] [--dry-run]` | 診断の修正案を 1 つずつ適用し、そのたびに検査し直す。直すはずの誤りが残る修正は元に戻す。`--dry-run` は適用せずに一覧を出す（[ADR 0027](adr/0027-diagnostics-and-kei-fix.md)） |
| `kei verify [path] [--timeout MS]` | Z3 で証明。解けない義務は、探し方を変えて 10 回まで問い直す（[ADR 0122](adr/0122-ask-in-other-ways.md)）。再帰する定義が出てくる義務では、問いにある呼び出しについてだけ定義を開く問いを 2 回足す（[ADR 0214](adr/0214-open-definitions-at-the-calls.md)）。同じ関数の別の義務に反例があるか、最後の回まで問うても決まらなければ、短い回だけで切り上げる（[ADR 0180](adr/0180-one-hard-obligation-at-a-time.md)）。どの問いも Z3 の資源上限（最後の回で `--timeout` の 1 ミリ秒あたり 1000、既定 1000 万。それまでの回はその 1〜30%。浮動小数点の項を含むときは 30 倍で、ビット演算を含むときは少し足す）で打ち切るので、同じ版の Z3 ならどの機械でも判定が同じになる（[ADR 0088](adr/0088-solver-resource-limit.md)）。失敗時は反例（引数とローカル変数の値）と修正ヒント。反例の出た関数は、反例と生成した入力で実行して確かめる。ソルバーが決められなかった（`K0302`）関数も、同じように実行する（[ADR 0125](adr/0125-run-what-the-solver-leaves-open.md)）。実際にその箇所で契約違反が起きれば `reproduced`（失敗した入力と行・理由を表示。`K0302` だった義務は `K0301` になる）、別の行で失敗すれば `fails_elsewhere`（先にそちらを直すよう案内）、違反が起きなければ `not_reproduced`（証明に必要な事実が足りないだけの可能性が高い）と示す。`--save-regressions` で再現した入力を `kei.regressions.json`（単一ファイルは `NAME.regressions.json`）に保存し、`kei test` が最初に実行する。`--no-replay` で実行確認を省く（[ADR 0024](adr/0024-replay-counterexamples.md)） |
| `kei test [path] [-n N] [--seed S]` | 契約から PBT を自動生成。保存した回帰入力、SMT が解いた入力、小さい入力の総当たり（長さ 3 までの配列や `0`・`1`・`-1`・`2` などの値をケースの半分まで）、乱数の入力の順に試し、失敗時は縮小。`requires` を満たさなかった入力の数はケースと分けて表示。終わらない入力（1 件で CPU 時間 2 秒、スタック 64 MiB、配列か文字列 1 つにつき 256 MiB まで）は飛ばして続け、契約の計算が 64 ビットに収まらない入力は判定しない。どちらも数を示す（[ADR 0120](adr/0120-inputs-that-say-nothing.md)）。終わらない入力が続く関数は `timeout` として、CPU 時間 10 秒（1,000 件より多く頼んだときは、1 件につき 10 ミリ秒）を使い切った関数は、試した件数を示して警告する（どちらも、証明書では `tested` にならない）。テストのプログラムは最適化せずにコンパイルする（`-n` が 5000 を超えるときは最適化する。[ADR 0106](adr/0106-unoptimized-harness.md)）。`protocol` の状態探索も行う |
| `kei test [path] --erased` | 同じテストで、実行時の検査を消したコード（`kei build` が作るもの）も入力ごとに動かし、結果が同じことを確かめる。違えば失敗（`K0401`）。コードの生成か C コンパイラの誤りを疑うときに使う（[ADR 0128](adr/0128-erased-code-gives-the-same-results.md)） |
| `kei check-protocol [path] [--depth N] [--max-states N] [--sequences N] [--steps N]` | `protocol` の状態を幅優先で探索し、不変条件の違反と action の失敗（最短の反例列付き、`K0232`）、一度も実行されない action（`K0233`）、どの不変条件も必要としないガード（`K0234`、警告）、帰納法で証明できない不変条件（`K0240`、警告）を報告（[ADR 0039](adr/0039-protocols-and-bounded-model-checking.md)）。`actor` はランダムな action の列をプロトコルと並べて流し、ビューの食い違いを報告（`K0236`、[ADR 0040](adr/0040-actor-refinement-and-stateful-testing.md)） |
| `kei build [path] [-o out] [--target T] [--cpu C]` | 全関数が証明済みなら実行時チェックを消した静的バイナリを生成。未証明ならビルド拒否。`kei check` と同じ警告も出す（[ADR 0229](adr/0229-warnings-of-a-build.md)）。既定では別のマシンでも動く CPU 水準（x86-64 は x86-64-v2、他はベースライン）向けに生成し、`--cpu`（または `KEI_CPU`）で変更できる（`native` でビルドしたマシン向けに最適化、[ADR 0012](adr/0012-portable-cpu-by-default.md)） |
| `kei build ... --allow-tested` | 証明できない関数も PBT が通れば許可（実行時チェックは残す） |
| `kei build ... --no-verify` | 証明せず実行時チェック付きでビルド |
| `kei run [path] [-- 引数...]` | ビルドして実行。`--` より後ろは、そのままプログラムの引数になる（[ADR 0129](adr/0129-arguments-after-two-dashes.md)） |
| `kei verify [path] --spec-check` | 契約そのものを調べる。満たす入力のない `requires`（`K0304`、エラー）、`requires` と型だけから導ける `ensures`（`K0305`、警告）、本体に小さな変異（`<` と `<=` の入れ替え、`1` の `2` への変更、代入の削除など）を入れても証明が通る箇所（`K0306`、警告）、どの結果も満たせない `ensures`（`K0308`、警告。関数は戻らず、呼び出しより後のコードは空虚に証明される）、引数によらず契約から従う `assert` しか持たない `example`（`K0309`、警告）を報告し、関数ごとの `spec_strength`（変異を検出できた割合）を出力する（[ADR 0022](adr/0022-spec-quality-check.md)、[ADR 0055](adr/0055-unsatisfiable-ensures.md)、[ADR 0089](adr/0089-tracking-contract-strength.md)） |
| `kei cert [path...]` | 関数ごとの保証レベル（`proved+tested` / `proved` / `tested` / `failed` / `unverified`）を JSON で出力。パッケージをいくつか渡すと、共通の関数の証明を 1 回で済ませ、証明書を順に出力する（[ADR 0107](adr/0107-certificates-together.md)）。`--spec-check` を付けると、関数ごとに `spec_strength` と仕様品質の詳細を加える |
| `kei cert --diff OLD NEW` | 2 つの証明書を比較し、保証レベルの低下、公開関数・`property`・`example` の削除、逃げ道や信頼する `extern` の追加をエラー（`K0603`）とし、契約や `spec fn` 定義の変更をレビュー対象として列挙。非公開の関数などの削除は、同じ変更で加えた関数や書き換えた関数の証明が、消した関数より弱いときだけエラーになる |
| `kei spec-lock [path]` | 契約を凍結する。公開関数（引数の名前を含むシグネチャ・`requires`・`ensures`、本体が `return` 1 つならその本体）、公開の `spec fn` と型、すべての `property` と `example`、プロトコルと actor のビュー、そしてそれらが名指す定義と型（private や import したものも推移的に）を `kei.spec`（単一ファイルは `NAME.spec`）に記録し、以後このファイルがある間は、パッケージを読み込むすべてのコマンドが食い違いで止まる（`K0604`）。実装と証明（`decreases`・private な補助関数・補題を含む）は自由に変えられる。人が変更をレビューしてから実行するコマンドで、MCP には提供しない（[ADR 0042](adr/0042-frozen-contracts.md)） |
| `kei review [PATH...] [--base REF] [--markdown \| --json] [--require-approval] [--summary FILE [--require-summary]] [--seed-rebuilt]` | `REF`（既定 `origin/main`）とのマージベースと比べ、人が読むべき変更と、機械が保証した変更に分けて示す。何が変わったかはソースの宣言ごとに調べ、変わった宣言 1 つにつき 1 項目を出す。人が読むのは、パッケージの約束（公開の関数の契約、型、定義と、`example`・`property`・`protocol`）が変わる・増える・なくなる変更、約束の意味を決めている非公開の定義や型の変更、証明されていない変更、保証の低下、逃げ道・`extern` の追加、`kei.mod`・`kei.sum` の変更である。契約が結果を決めていない関数・ケイパビリティを受け取る関数の本体の変更と、そうした関数から届く補助関数の変更も、人が読む側に入る。それ以外（契約が結果を決めている関数の、契約が変わっていない証明済みの実装変更など）は、機械が保証した変更になる。人が読む変更のうち、契約が結果を決めていない関数と、そこから届く補助関数は、新しい `example` の中の呼び出しの引数と、固定した種から作る乱数の入力で新旧の本体を実行し、最初に結果が違った入力（`fee(amount = 500)`: 5 -> 10）か、同じだった入力の数を添える。違いが見つからなくても保証ではないので、人が読む側に残る。未コミットの変更も対象。人の承認が要る変更（凍結した仕様、約束の変更と削除、`extern` を宣言したファイル、ケイパビリティの追加、検証器・ランタイム・seed、CI の設定）は先頭の節と JSON の `needs_approval` に出し、`--require-approval` を付けると、該当する変更があれば終了コード 3 で終わる。項目には ID（承認が要る変更は `A1`…、読むべき項目は `R1`…）が付く。`--summary FILE` は、FILE の `<!-- kei-summary -->` と `<!-- /kei-summary -->` の間に書いた要約を先頭に置き、要約がすべての ID を `[R1]` の形で引いているかを示す。`--require-summary` を付けると、引き漏れがあれば終了コード 4 で終わる。証明以外の根拠で確かめた変更も、機械が保証した変更に入れる。これに当たるのは、`kei __regen` の生成物がソースから作り直したものと一致するときのその本体の変更と、base で宣言済みの std の `extern` を新しく使うことである。`--seed-rebuilt` は、`compiler/seed/keifront.c` を base の seed から作り直して 1 バイトも違わなかったこと（CI が確かめる）を `kei review` に伝え、seed を承認の対象から外す。リポジトリ直下に `kei.review` があれば、変更に要るレビューの段階（trust・normal・strict）と理由も出す（[ADR 0011](adr/0011-kei-review-what-humans-read.md)、[ADR 0053](adr/0053-review-reads-what-contracts-leave-open.md)、[ADR 0065](adr/0065-review-runs-old-and-new-bodies.md)、[ADR 0090](adr/0090-changes-that-need-approval.md)、[ADR 0093](adr/0093-review-summary-card.md)、[ADR 0094](adr/0094-review-levels.md)、[ADR 0097](adr/0097-settled-without-a-reader.md)、[ADR 0098](adr/0098-review-reads-the-sources.md)） |
| `kei explain K0301` | エラーコードの説明 |
| `kei spec [--skill] [--json]` | AI 向けの英語の言語仕様と証明パターン集（`docs/spec/`）を出力。`--skill` はエージェント用の skill を出力する（[ADR 0037](adr/0037-kei-spec-for-models.md)） |
| `kei mcp` | AI エージェント向けの MCP サーバー（標準入出力）。`kei_check` / `kei_verify` / `kei_test` / `kei_check_protocol` / `kei_cert` / `kei_build` / `kei_fmt` / `kei_fix` / `kei_review` / `kei_explain` / `kei_doc` を提供し、パスは起動ディレクトリ内に限定、全ツールが `--strict` で動作 |

`path` は `.kei` ファイルかパッケージのディレクトリ（省略時は `.`）。`check` / `verify` / `test` / `cert` にはいくつでも渡せ、`dir/...` で配下の全パッケージを対象にできます。
`--strict`（または環境変数 `KEI_STRICT=1`）を付けると、検証を弱める指定（`--no-verify`・`--allow-tested`・既定 10000 ms を超える `--timeout`）を拒否し（`K0601`）、`kei verify` では証明されていない `property` もエラーにします（`K0602`）。CI やエージェントに任せる作業では常に付けることを推奨します。
`kei doc` 以外のコマンドは `--json` に対応しています。パッケージ管理のコマンドは [04-packages.md](04-packages.md) を参照してください。

## エラーコード

| 範囲 | 種類 |
|---|---|
| `K01xx` | 字句・構文 |
| `K02xx` | 名前・型・ケイパビリティ・import（`K0217` `inout` の誤用、`K0218` ケイパビリティのない関数での `decreases *`、`K0219` ジェネリクスの誤用（型引数を推論できないなど）、`K0220` ジェネリクスのインスタンスが多すぎる、`K0221` 循環 import、`K0222` パッケージなし、`K0223` 未使用 import、`K0224` モジュール/チェックサム、`K0225` `?` の誤用、`K0227` 関数値の誤用、`K0228` 関数値を経由した再帰、`K0229` スコープ・タスク・チャネル・共有する値の誤用、`K0230` 呼び出しか `assert` のない `example`、`K0231` action のないプロトコルや値を 1 つずつ試せない action の引数、`K0232` プロトコルの不変条件の違反や action の失敗、`K0233` 一度も実行されない action、`K0234` どの不変条件も必要としないガード（警告）、`K0235` プロトコルと合わない actor、`K0236` ランダムな action の列でプロトコルから外れる actor、`K0240` 帰納法で証明できないプロトコルの不変条件（警告）、`K0241` 秘密値に依存する分岐・添字・比較・除算や、公開の場所への受け渡し、`K0242` 使われていない非公開の型と関数（警告）、`K0246` 使われていない結果（`push(xs, 3)` とだけ書いた文や、`Result` を見ない `fs.write(..)`。警告）、`K0247` 読まれない変数（警告。要らない値は `let _ = ..` と書く）） |
| `K03xx` | 証明（`K0301` 反例あり（実行して見つかったものを含む）、`K0302` ソルバの上限に達したか判定不能、`K0303` ソルバなし、`K0304` 矛盾した `requires`、`K0305` 自明な `ensures`、`K0306` 生き残った変異体、`K0307` 確かめられなかった Lean の証明、`K0308` どの結果も満たせない `ensures`、`K0309` 契約を言い換えただけの `example`） |
| `K04xx` | プロパティベーステスト |
| `K05xx` | C コンパイル |
| `K06xx` | 保証の方針（`K0601` 厳格モードが拒否した逃げ道、`K0602` 厳格モードで証明されていない `property`、`K0603` 証明書の差分で保証が低下した、`K0604` 凍結した契約が `kei.spec` と食い違う） |

`kei explain <CODE>` で説明を表示します。

## 実装メモ

- コンパイラ: Kei（`compiler/`）。lex → parse → load（パッケージと import の解決）→ check → mono（ジェネリクスの単相化）→ verify（記号実行で検証条件を生成し SMT-LIB2 で Z3 へ）→ gen（C）→ `zig cc`（Linux では静的 musl、クロスコンパイル）または `cc`。`kei` そのものが `compiler/keifront` で、自分自身から生成した C（`compiler/seed/keifront.c`）を `tools/bootstrap.sh` でビルドしたものです。
- 環境変数: `KEI_Z3`（ソルバのパス）、`KEI_CC`（C コンパイラ）、`KEI_TRACE`（ビルドの段階ごとの時間と、`kei verify` で証明したパッケージの数を表示）、`KEI_HOME`（モジュール・検証結果・生成 C のキャッシュ、既定 `~/.kei`）、`KEI_NO_CACHE`（`1` で検証結果と生成 C のキャッシュを使わない）、`KEI_GIT_BASE`（取得先 URL プレフィックス、既定 `https://`）、`KEI_REGEN`（`target/testrun selfhost` 時に `compiler/stdlib`・`compiler/genrt`・`compiler/specdoc`・`compiler/seed` を再生成）。
- 検証キャッシュ: `kei verify`・`kei build` は、証明できた関数の結果だけを `$KEI_HOME/cache/verify/` に保存し、次回は Z3 を呼ばずに再利用します。キーは、その関数の本体と契約、呼び出す関数の契約（`spec fn` と展開される式関数は本体も含む）、呼び出す先がメモリ不足で止まりうるか・取り消されたタスクを待ちうるか、参照する型・構造体・列挙型、タイムアウト、`z3 --version` の出力、`kei` 実行ファイル自体のハッシュから計算します。どれか 1 つでも変われば再検証します。失敗やタイムアウトになった関数は保存しないため、反例と診断は毎回 Z3 から新しく得られます。壊れたキャッシュエントリは信用せず、再検証します。`kei cert` の実行時はキャッシュを使わず、常にすべての関数を証明し直します。
