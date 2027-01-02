# Changelog

このプロジェクトの主な変更を記録します。形式は [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に、バージョンは [Semantic Versioning](https://semver.org/lang/ja/) に従います（1.0 からの約束は [docs/07-compatibility.md](docs/07-compatibility.md) にあります）。

## [Unreleased]

### 追加
- 整数を 16 進・8 進・2 進でも書けるようにした: `0xFF`、`0o644`、`0b1010`、`0x7FFF_FFFF`。契約やパターンにも書ける。`Int` に入らない 64 ビットの 16 進には、`U64` としての書き方（`u64_of(0xcbf29ce4, 0x84222325)`）を答える（ロードマップ L40、ADR 0230）

### 変更
- `kei build` と `kei run` も、`kei check` と同じ警告（見ていない `Result`、読まれない変数など）を標準エラーに出すようにした。前は、警告があっても何も言わなかった。終了コードは変わらない。`kei build --json` は、警告があれば `diagnostics` として出す（ロードマップ D29、ADR 0229）

### 修正
- `kei doc` が、`http.limits_ok` のように契約が使う関数の中身を隠すことがあった。同じファイルの `opaque struct` に同じ名前のフィールドがあると、隠すべき定義と区別できなかった

## [1.4.0] - 2027-01-02

AI が最初に書いた 1 回目で気づいて直せることに力を入れた版です。v1.0 の約束どおり、今までのプログラムは直さずに使えます。

- **エラーの読みやすさ**: `elif` や `range(3)` のように、ほかの言語の書き方をしたときのエラーが、Kei での書き方を答える。証明できない条件は、どの部分が成り立たないかと、それを書いた場所を言う。
- **見落としの警告**: 見ていない `Result` と、どこも読まない変数に警告を出す。終了コードは変わらない。
- **書き方**: 配列を、コードの中でも `==` で比べられる。`arrays.max`・`arrays.binary_search`・`strmap.values` などを足した。

### 追加
- コードの中でも、配列を `==` と `!=` で比べられるようにした: `if words == ["a", "b"] { .. }`。要素が `Eq` を持てば、配列も、配列を部品に持つ構造体・列挙型・`Option` も `Eq` を持つ。結果が契約の `==` と同じことは、型ごとに証明する（ロードマップ L39、ADR 0225）
- パッケージの名前を付けずに `max(a, b)` や `max(xs)` と書いたとき、引数の数から、どのパッケージの関数かを選ぶようにした。`kei fix` が `math.max(a, b)`・`arrays.max(xs)` に直す。前は、同じ名前の関数が 2 つのパッケージにあると、候補を並べるだけだった
- `std/arrays` に `max`・`min`（空なら `None`）・`reverse`・並んだ配列から探す `binary_search` を、`std/strmap`・`std/intmap`・`std/hashmap` に値だけの配列を返す `values` を足した（ロードマップ S32）
- 計算したのに使わない値に、警告を出すようにした。`push(xs, 3)` のように何も起こさない文と、`fs.write(..)` のように `Result` を見ない文は `K0246`、どこも読まない変数は `K0247`。終了コードは変わらない。要らない値は `let _ = ..` と書く（ロードマップ D27、ADR 0227）
- ほかの言語の書き方をしたときのエラーが、Kei での書き方を答えるようにした。`Color.Red`・`range(3)`・`0..=n`・`elif` などは `kei fix` が直し、タプル・メソッド・例外・ラムダなどは `hint` が例を示す。`import` を忘れたパッケージの型について、同じ原因のエラーを重ねて出さなくなった（ロードマップ D28、ADR 0228）

### 変更
- `requires`・`assert`・ループの不変条件が証明できないとき、どの部分が成り立たないかと、それを書いた場所をメッセージに出すようにした: ``cannot prove precondition of `listen`: `l.body <= 1000000` at limits.kei:11``。条件をほかの関数にまとめていても、中を開いて調べる。証明の判定は変わらない（ロードマップ V43、ADR 0226）

### 修正
- 反例を動かして、呼び出した関数の `requires` で止まったのに、「別の行で失敗した」（`fails_elsewhere`）と言っていた。「再現した」（`reproduced`）と言うようにした
- `kei fix` が、`1;0` の `;` を取り除いて `10` にすることがあった。`;` を取り除くのは、そのあとにコメントしかないときだけにした
- `std/strmap`・`std/intmap`・`std/hashmap` の説明が、`keys`・`entries` などの順番をいつも「入れた順」と言っていた。`remove` は最後の要素を空いた場所へ移すので、「`remove` するまでは入れた順」と書き直した。動きは変わらない

## [1.3.0] - 2027-01-01

AI が最初に書いた形のまま通ることと、タスクを使うプログラムの速さに力を入れた版です。v1.0 の約束どおり、今までのプログラムは直さずに使えます。

- **書き方**: 値を返す分岐に `break` と `continue` を書ける、チャネルを `for x in rx` で読める、`while` の条件で変数を変えられる、など。`println` は、`Option` や構造体もそのまま表示する。
- **証明**: 同じパッケージの関数が変えない部分は、`ensures` に書かなくても分かる。AI ベンチの難しい 2 本の模範解答では、契約が 12 行減った。
- **速さ**: チャネルで値を渡し合うタスクが速くなった。手元で測ったプログラムは、11.4 秒から 0.18 秒になった。1 接続 1 タスクの HTTP サーバーでは、応答の遅れが縮む代わりに、CPU を使う時間が増える（下の「変更」）。

動きが変わるのは 2 つだけです。`x > f(&x)` のように右側が変数を変える比較は、言語仕様のとおりに左から計算します。`Str` の 1 バイトを `&s[0]` と渡す書き方は、文字列を壊していたので、エラーになります（下の「修正」）。

### 追加
- 1 つの変数の 2 か所を、違うフィールドに分かれる所なら、同じ呼び出しに `&` で渡せるようにした: `pay(&s.bank, &s.clients[i], 5)`。どちらもコピーせずに書き換える（ロードマップ L34、ADR 0216）
- `println(io, x)` に、`Show` を持つどの値も渡せるようにした: `println(io, Some(3))`、`println(io, point)`。文字列はそのまま、ほかの値は `to_str(x)` と同じ形で出る。配列も、要素が `Show` を持てば `Show` を持つので、`to_str(["a"])` と、配列を持つ構造体の `: Show` も書ける（ロードマップ L35、ADR 0217）
- 値を返す `match` と `if` の分岐に、`return` と同じように `break` と `continue` も書けるようにした: `let line = match os.read_line(io) { os.Line(l) => l, os.EndOfInput => break }`。`while let` と、条件の付いたパターン（`Some(n) if n > 0 =>`）のエラーは、直し方を言う（ロードマップ L36、ADR 0218）
- チャネルが閉じて空になるまで受け取るループを、`for x in rx decreases * { .. }` と書けるようにした。`decreases *` を忘れると、`kei fix` が足せるエラーになる（ロードマップ L37、ADR 0220）
- `while` の条件に、`?`、`&x` を渡す呼び出し、`state.apply(..)` を書けるようにした: `while next(&page) decreases page.end - page.at { .. }`。1 回ごとに計算し直し、不変条件は条件を計算する前に成り立つことを書く（ロードマップ L38、ADR 0222）

### 変更
- チャネルで値を渡し合うタスクを速くした。4 コアの Linux で、値を 1 つずつ 30 万個渡す時間が 11.4 秒から 0.18 秒になった。計算が長いタスクやファイルを読むタスクがあっても、ほかのタスク・接続・タイマーは進む。1 接続 1 タスクの HTTP サーバーでは、99% の応答が返るまでの時間が縮み、1 リクエストあたりの CPU 時間は 1 割ほど増える（接続が少ないと、もっと増える）（ロードマップ P13、ADR 0224）
- 同じパッケージの関数が、`inout` の引数のどの部分を変えないかを、`ensures` に書かなくても使えるようにした。代入しないフィールドの値と、要素を置き換えるだけの配列の長さが変わらないことが分かる（ロードマップ V42、ADR 0223）
- `forall` や `exists` の中で 1 行の関数を呼ぶ定義について、`assert !is_name("a/b")` のような `assert` を証明できるようにした。前は「決められない」（K0302）になった（ロードマップ V41、ADR 0221）
- プログラムが待つ前に、標準出力にたまった分を書き出すようにした。サーバーが `println(io, "ready")` と表示して接続を待つときに、`os.flush` を呼ばなくても、`ready` をパイプの先から読める。表示する内容と順番は変わらない（ロードマップ S31、ADR 0219）
- `os.start` で始めたプログラムと、どのタスクからでも話せるようにした。前は、始めたスレッドからしか話せなかった。いくつかのタスクが同じプログラムに `os.exchange` を呼ぶと、1 つずつ順番に行う（ロードマップ P13、ADR 0224）

### 修正
- `x > clear(&x)` のように、左右のどちらかが変数を変える比較や、`f(io) >= g(io)` のように両方が関数を呼ぶ比較で、`Bool`・`Str`・構造体などを `>` か `>=` で比べると、右側を先に計算していた。言語仕様のとおり、左から計算する。証明も実行と同じ順番で計算していたので、契約と実行が食い違うことはなかった（ADR 0161）
- 同じ接続を 2 つのタスクが待つと、データが届いていても、片方が時間切れまで起きないことがあった（ADR 0224）
- 2 つのタスクが別々のプログラムへ同時に書き込み、片方が読まずに終わると、プログラムの全体が止まることがあった（ADR 0224）
- `up(&s[0])` のように、`Str` の 1 バイトを `inout` の引数に渡せてしまい、文字列の中身が書き換わっていた。コンパイルのエラー（K0203）にした
- `println(io, "a\0b")` と文字列をじかに書くと、0 のバイトから後ろが表示されなかった

## [1.2.0] - 2026-12-31

AI が最初に書いた形のまま通ることと、外から来た入力を安全に扱うサーバーを書けることに力を入れた版です。v1.0 の約束どおり、今までのプログラムは直さずに使えます。

- **書き方**: `&&` の右側や式の途中の分岐に `?` を書ける、分岐の波かっこを省ける、型に名前だけを付けられる、など。v1.1.0 の AI ベンチで落ちた書き方をもとに選んだ。
- **証明**: ループの不変条件に書くこと、`F64` の範囲を示す `assert`、再帰する定義のための補題が減る。
- **サーバー**: タスクで状態を共有する `Shared<T>`、本文を少しずつ受け取り、送る関数、外から来た名前でもディレクトリの外に出ないファイル操作。
- **速さ**: 初回のビルドが速くなり、手元で測ったレイトレーサーは 50 秒から 6.8 秒になった。

`a[i][f(&i)] = v` のように、後ろの添字が前の添字の変数を変える代入だけは、動きが変わります（下の「修正」）。

### 追加
- タスクのあいだで値を共有できるようにした: `let bank: Shared<Bank> = s.shared(v)` と置き、`bank.apply(transfer, from, to, amount)` で関数を当てる。関数は 1 つずつ動き、途中の状態はほかのタスクから見えない。`requires` と、型の `where` を保つことは、いつもどおり証明する。接続ごとにタスクを動かすサーバーが、1 つの状態を使える（ロードマップ C6、ADR 0197）
- `std/hash`: 壊れたデータを見つけるチェックサム `crc32`・`adler32`。`crc32_more(crc32(a), b)` で続きから計算でき、`crc32(a + b)` と等しいことを証明している（ロードマップ S25、ADR 0199）
- `std/encoding` に、数を 1〜8 バイトで書き、読む `be_bytes`・`be_int`（上の桁から）と `le_bytes`・`le_int`（下の桁から）。収まらない数は書けず、書いた数を読むと元に戻ることを証明している（ロードマップ S25、ADR 0199）
- `std/fs` に、ファイルを少しずつ読む `reader`・`next`、切り詰める `truncate`、書いた内容がディスクに届くまで待つ `sync`（ロードマップ S26、ADR 0200）
- `std/fs` に、外から来た名前でも決めたディレクトリの外に出ない `read_beneath`・`open_beneath`・`write_beneath`・`append_beneath`・`stat_beneath`・`list_beneath`・`mkdir_all_beneath`・`remove_beneath`・`rename_beneath`・`sync_beneath` と、名前が別のファイルに移っても同じファイルを読み続けられる `open`・`read_open`・`stat_open`・`close`（ロードマップ S29、ADR 0206）
- `std/http` の 1 接続 1 タスクのサーバーに、本文を少しずつ受け取る `receive_head`・`receive_part` と、少しずつ送る `send_head`・`send_part`・`send_end`。大きなファイルを、少ないメモリで受け取り、配れる（ロードマップ S30、ADR 0207）
- `std/encoding` に、ページに埋め込む文字列を作る `html_escape`
- `&&`・`||` の右側にも、`?` と、`&x` を渡す呼び出しを書けるようにした。左側で決まれば計算しない: `if words[0] != "item" || read(words, &sums) is None { .. }`（ロードマップ L32、ADR 0210）
- パターンでは、ほかのパッケージのヴァリアントをパッケージ名なしでも書けるようにした: `match net.recv(c) { Data(s) => .., Pending => .. }`（ロードマップ L32、ADR 0210）
- 文としての `match` で、分岐の文が 1 つなら波かっこを省けるようにした: `match find(xs, 3) { Some(i) => println(io, i), None => return, }`。`is` は比較より強く結びつくようにし、`result is None == (n < 0)` を読めるようにした（ロードマップ L33、ADR 0213）
- 式の途中の `if`・`match` の分岐でも、`?` と、`&x` を渡す呼び出しを書けるようにした: `return Ok(match a { Some(s) => Some(num(s)?), None => None })`（ロードマップ L31、ADR 0203）
- `std/arrays` に、配列の途中に入れる `insert` と、途中から取る `remove`（ロードマップ S28）
- `std/http` のクライアントに、本文を少しずつ受け取る `open`・`read`・`close_body`。失敗の理由は `Failure` の `reason` で見分けられる。`fetch` もこの上に作り直し、細かく区切って送られる本文を受け取る時間が、本文の長さの 2 乗に比例しなくなった。サーバーが途中の応答（1xx）を送り続けるときは、期限まで読まずに、ヘッダーの大きさの上限で止める（ロードマップ S27、ADR 0201）

### 変更
- 契約の最後が定数で本体が空の関数（`ensures x < LIMIT {}`）を読めるようにした（ロードマップ L32、ADR 0210）
- `type Table = [U32]` のように、`where` を書かずに型に名前だけを付けられるようにした。`Table` と書いても `[U32]` と書いても同じである（ロードマップ L32、ADR 0210）
- `kei test`: ループの不変条件が、全部の整数にわたる `forall` のように判定できない物でも、契約を試した結果は数えるようにした。証明できた関数が、このために 1 件もテストされないことがあった。`--json` の結果にも、件数が足りない理由 `reason` と直し方 `hint` を加えた（ロードマップ D25、ADR 0209）
- ループの不変条件に書くことを減らした。本体で代入しない構造体のフィールドと、`return` か `break` で終わるブロックの中だけで変わる変数は、ループの前の値のままだと分かる。`let price = if minus { -m } else { m }` のように分岐の型が違う `let` は、共通の元の型になる（ロードマップ V38、ADR 0211）
- `F64` の計算の結果の範囲を、型や契約に書いた数から求めるようにした。`f64_from(part) / f64_from(whole) * 100.0` が 0 から 100 までに入ることや、各成分が -2 から 2 までのベクトルの内積の範囲を、`assert` を足さなくても証明できる（ロードマップ V39、ADR 0212）
- 再帰する `spec fn` を使う証明が、補題を足さなくても通りやすくなった。ソルバーが決められなかった義務は、問いに出てくる呼び出しについてだけ定義を書いて、もう一度問う。`(a + b) + c == a + (b + c)` のような文字列の連結の順番も、間に等式が挟まっても決まるようになった（ロードマップ V40、ADR 0214）
- 標準パッケージ・構造体・列挙型にない名前を書いたときのエラーに、ある名前を並べるようにした。`spec fn` をコードから呼んだときは、それを計算する関数を示す（`strmap.has` なら `strmap.contains`）（ロードマップ D26、ADR 0215）
- 文字列の探索（`std/strings` の `index`・`last_index`・`contains`・`cut`・`count`・`split`・`replace_all`）と、`std/encoding` の base64 を速くした。1 MB の文章で、探索は 5〜8 倍、base64 は書くのが約 14 倍、読むのが約 4 倍速い。契約も結果も変わらない
- 初回のビルドを速くした。もう型を満たすと確かめた値を聞き直さず、`F64` の大きさだけで分かる問いには計算の回路を付けない。1 台の Linux で、約 380 行のレイトレーサーの初回のビルドは 50 秒から 6.8 秒になった。HTTPS を使うプログラムでは、暗号のライブラリのうち使う関数だけをコンパイルする（ロードマップ P12、ADR 0205）

### 修正
- `a[i][f(&i)] = v` のように、後ろの添字が前の添字の変数を変えると、違う要素に代入していた。言語仕様のとおり、添字を左から順に計算する。証明も実行と同じ順番で計算していたので、契約と実行が食い違うことはなかった

## [1.1.1] - 2026-12-29

**チャネルの不具合を 2 つ直した版なので、チャネルを使うプログラムには更新をお勧めします。** どちらも v1.1.0 までの版にあります。1 つは、証明の通ったプログラムが、消えたメモリを読み書きするものです。今までのプログラムは直さずに使えます。ただし、チャネルから 2 回読んだ値が同じだという誤った証明に頼っていた契約は、証明できなくなります。

### 変更
- `kei check` と、何も変えていないときの `kei verify` を速くした。大きなパッケージ（`compiler/cli`）で、`kei check` は約 25%、`kei verify` は約 17% 短い。コンパイラの前半で同じものを何度も探し直すのをやめた。診断も、作る C も、証明の内容も変わらない

### 修正
- `scope` の本体で `?` のあとにチャネルを作ると、使っているタスクより先にチャネルが消えた。証明の通ったプログラムでも、消えたメモリを読み書きすることがあった（ロードマップ C7）。
- チャネルの端を受け取る関数を、1 つの式だけの関数で包むと、2 回の呼び出しが同じ値を返すと証明された。チャネルから読む値は毎回違うので、この証明は誤りだった（ロードマップ C7）。

## [1.1.0] - 2026-12-29

機能を足す版です。v1.0 の約束どおり、今までのプログラムは直さずに使えます。大きな追加は、桁数に上限のない整数と 10 進数（`std/bigint`・`std/decimal`）、入れ子のパターン、`const`、型ごとに決められる `==`・表示・JSON、ファイルや状態に触れる関数の受け渡しです。この最後の 2 つを使って業務のルールを型に書く方法を、[docs/09-domain-models.md](docs/09-domain-models.md) にまとめました。

**不具合の修正が 2 つあるので、更新をお勧めします。** どちらも v1.0.1 までの版にあります。

- `pub opaque struct` を持つパッケージで関数の本体を変えても、手元の `kei verify` が前の証明を使い、「証明済み」と表示することがあった。v0.5.0 からの版で起きる。更新すると、手元の証明はすべてやり直される。
- 使っているパッケージが自分の関数を値として渡すとき、自分のパッケージに同じ名前の関数があると、そちらが呼ばれた。

### 追加
- AI ベンチに、小さなプログラムを丸ごと作る課題を 5 問加えた（ADR 0188）: 口座のサーバー・URL の一括取得・強制終了に耐えるキーバリューストア・レイトレーサー・1 円もずれない請求書と利息の計算。隠したテストで動きを確かめ、同じ問題を Go と Rust でも出せる
- パターンの中にパターンを書けるようにした: `Some(Ok(x))`、`Some(None)`、`Node(Leaf("a" | "b"), _)`。フィールドの場所の名前が、そのフィールドの型のヴァリアントなら、ヴァリアントを表す。足りない腕は `Some(Err(_))` のようにパターンの形で示し、前の腕に取り尽くされたパターンはエラーにする（ロードマップ L24、ADR 0187）
- 値を返す `match`・`if` の分岐に、`return` と `?` を書けるようにした: `let v = match r { Ok(v) => v, Err(_) => return 0 }`。`match` の腕には、`return`・`break`・`continue` で終わるブロックも書ける。書けるのは、`let`・変数への代入・`return` の値の全体になっている `match` と `if` である（ロードマップ L25、ADR 0189）
- `std/bigint`: 桁数に上限のない整数。四則（`add`・`sub`・`mul`・`div_rem`）・`pow`・`compare`・`parse`・`format`・`to_int` があり、結果が数学の整数の計算と等しいことを証明してある。18 桁までの数は配列を使わずに計算する（ロードマップ S22・S24、ADR 0190）
- `std/decimal`: 金額や税率のための 10 進数。足し算・引き算・かけ算は正確で、丸めるのは `round` と `div` だけである。桁数と丸め方は必ず引数で渡す。「分けた金額を足すと元に戻る」のような性質を、使う側の契約に書いて証明できる（ロードマップ S23、ADR 0190）
- 値に名前を付ける `const` を足した: `const MAX_BODY: Int = 8 * 1024`。コードでも契約でも使え、`pub const` はほかのパッケージからも使える。型の `where` を満たすことと、途中であふれないことを証明する（ロードマップ L27、ADR 0191）
- 型の宣言で、`==`・`to_str`・JSON に使う関数を指定できるようにした: `pub opaque struct Email: Eq + Show(text) + Json(text, read) { .. }`。`opaque struct` も、宣言すれば `Eq`・`Hash`・`Show`・`Json` を持てる。`std/decimal` の `Decimal` と `std/bigint` の `BigInt` を、`==` で比べ、`to_str` で表示し、JSON で読み書きできる（ロードマップ L26、ADR 0193）
- ペイロードのあるヴァリアントを、関数の値として渡せるようにした: `core.map_err(r, Refused)?`、`arrays.map(xs, Some)`（ロードマップ L28、ADR 0194）
- ケイパビリティや `inout` を取る関数を、引数で渡せるようにした: `load: fn(Fs, S, Id) -> Option<Order>`、`save: fn(Fs, inout S, Order)`。何も返さない関数も渡せる。例 `examples/shop` は、同じ手順をファイルとメモリの両方で動かす（ロードマップ L29、ADR 0195）
- `std/arrays` に、配列の合計を表す `sum_of` と、その補題 `sum_push`・`sum_set`・`sum_same`・`sum_between` を足した。「合計は明細の和に等しい」を、自前の補題なしに証明できる。補題（`lemma fn`）は、関数を引数に取れる（ロードマップ V37、ADR 0196）
- 例 `examples/shop`: 注文を JSON ファイルに保存するプログラムを、ドメイン駆動設計の形で書いた。値オブジェクト・集約・不変条件・リポジトリの書き方を [docs/09-domain-models.md](docs/09-domain-models.md) にまとめた（ロードマップ D24）

### 変更
- `std/bigint` の大きな数どうしの割り算を 3〜6 倍速くした（ADR 0190）。桁ごとに配列を作り直すのをやめ、1 つの配列の中で引いていく。10 桁以上の数で割る `std/decimal` の `div` などにも効く
- `std/bigint` の大きな数どうしのかけ算を、180 桁で約 1.9 倍、18,000 桁以上で 5〜7 倍速くした（ADR 0190）。9 行ぶんを足してから桁を上げ、64 組（576 桁）以上は Karatsuba 法で半分に分ける。180 桁どうしの足し算も約 3 倍速い
- 証明だけが読む `let` を、証明が通ったプログラムに残さないようにした（ロードマップ P11、ADR 0192）。`let before = xs` のような写しがあると、次に `xs` へ書き込むときに配列全体をコピーしていた。`std/bigint` で 3,000 の階乗を計算する時間は、この環境で 198 ミリ秒から 14 ミリ秒になった
- `main` に書いた `return 0` のエラーを、`kei fix` が `return` に直すようにした。戻り値の型がない関数で値を返したときは、書くべき型（`-> Int` など）をヒントに出す

### 修正
- `pub opaque struct` を持つパッケージで、関数の本体を変えても、前の証明を使って「証明済み」と表示することがあった（健全性の誤り、ロードマップ V36）。`kei verify` が覚えている証明の鍵に、構造体の中身を使う関数の本体が入っていなかった。起きるのは、そのパッケージに対して `kei` を直接動かし、そこから別のパッケージの関数も呼んでいるときである。v0.5.0 から v1.0.1 までの版で起きる。それらの版では、`~/.kei/cache/verify` を消してから証明すると正しい結果になる。CI のように、前の証明が残っていない環境には影響しない
- 使っているパッケージが自分の関数を値として渡すとき（`twice(half, n)`）、`kei` に渡したパッケージに同じ名前の関数があると、そちらが呼ばれていた（ロードマップ L30）。型が合えばエラーにならず、結果だけが変わった。書いた場所のパッケージの関数を呼ぶようにした。証明は、実際に呼ばれる関数について行っていた
- 自分を名前で呼ぶ関数を、関数の値として渡せなかった（`arrays.map(xs, factorial)` が K0228 になった）。K0228 になるのは、関数の値を通して自分を呼ぶときだけにした
- `kei build --allow-tested` は、証明できた関数のテストが、求めた件数に届かなかっただけでも、ビルドを断っていた。証明できた関数では、件数が少なくても断らないようにした。テストに失敗した関数があれば、今までどおり断る
- Zig を使わずに `cc` でビルドすると（`KEI_CC=cc` など）、`f64_sqrt` を使うプログラムがリンクできないことがあった（K0501）。C の数学の関数がある `libm` をリンクするようにした
- `kei test` は、契約の計算の途中で 64 ビットに入らない数が出たら、残りを計算せずに次の入力へ進むようにした。`forall` の続きも、再帰する `spec fn` の続きも計算しない。結果は変わらず、時間だけが短くなる（`std/decimal` のある関数のテストは 8.3 秒から 0.3 秒になった）

## [1.0.1] - 2026-12-27

不具合の修正だけの版です。**正しくない契約が「証明済み」になる誤りを直したので、v1.0.0 までの版を使っているなら、更新して証明し直すことをお勧めします。** `_` を `match` の最後に書いたプログラムの結果は変わりません。

### 修正
- 検証器: `match` で `_` のあとに腕を書くと、正しくない契約が「証明済み」になることがあった（健全性の誤り、ロードマップ V34）。`_` のあとの腕は決して実行されない。それなのに、その腕の中で呼んだ、戻らない関数（`os.exit` など）の `ensures` を、`match` のあとの証明に使っていた。`_` を最後に書いたプログラムには影響しない。v0.3.0 から v1.0.0 までの版で起きる
- 環境変数 `KEI_BIN`（`install.sh` がコマンドを置くフォルダ）を設定したまま `kei` を使うと、同梱の Z3 と Zig が見つからず、証明が必ず失敗していた。`kei` はこの変数を読まないようにした
- `match` のパターン `Some(None)` や `Some(Red)` は、中身が `None` や `Red` のときだけに当てはまるように見えて、どんな値にも当てはまっていた（中身にその名前を付けていた）。フィールドの型のヴァリアントと同じ名前を付けると、エラー（K0205）にする。「名前は、ほかの名前を隠さない」という仕様に実装を合わせる変更で、[互換性の約束](docs/07-compatibility.md)の例外 3 にあたる（ロードマップ D23、ADR 0186）

## [1.0.0] - 2026-12-27

互換性を約束する最初の版です。Kei 1.0 で証明とビルドが通ったプログラムは、その後の 1.x でも、同じ意味のまま通り続けます（約束の範囲と例外は [docs/07-compatibility.md](docs/07-compatibility.md)）。v1.0 の 6 つの条件を確かめた結果は [docs/08-v1-readiness.md](docs/08-v1-readiness.md) にあります。

**v0.5.0 から互換性のない変更が 4 つあります。** どれも標準ライブラリの名前と型で、古い書き方はエラーになり、直し方を示します（下の「変更」）。

- `core.some_or` は `core.ok_or` になった。今までの `core.ok_or` は、`core.unwrap_or(core.ok(r), d)` と書く。
- `json.JsonError` は `json.Error` になった。
- `os.read_file`・`os.write_file`・`os.list_dir` は、`std/fs` の `fs.read`・`fs.write`・`fs.list` に替わった。
- `os.env` は `Option<Str>` を返す。

v0.5.0 の例・ベンチ・AI ベンチのプログラムのうち、もともと `kei verify --strict` に通る 156 本で確かめると、153 本がそのまま通ります。残りの 3 本のうち 1 本は `kei fix` だけで直り、`os.read_file` の結果を見分けている 2 本は、`match` の腕を `Ok` と `Err` に書き直します。

### 追加
- つまずきやすい書き方のエラーに、直し方を書くようにした（ロードマップ D20）: 値を返す `match` の腕の間の `,` を忘れたとき、腕に `return` やブロックを書いたとき、`x with { a: v }` と書いたとき、`main` に `Fs` などを足したとき、`io.fs` と書いたとき。`?` のエラーの型が合わないときは `core.map_err` を案内する。`with` の `:` と、パッケージ名を付けていないヴァリアントは、`kei fix` が直す
- `std/math` の `checked_sub(a, b)` と `checked_mul(a, b)` は、`Int` に収まらなければ `None` を返す（ロードマップ D22）
- `let Some(x) = ..`・`if let`・`{ }` のない `match` の腕・配列の `+`・コードで呼んだ `spec fn` のエラーに、直し方を書くようにした（ロードマップ D22）
- `os.environ(io)` は、すべての環境変数を `名前=値` の配列で返す（ロードマップ S21、ADR 0184）

### 変更
v1.0 からは名前と型を変えられないので、紛らわしい名前と重複を直した（ロードマップ S21、ADR 0184）。古い名前はエラーになり、書き方を示す。

- `core.ok_or(o, e)` は、Rust と同じく `Option` を `Result` に変える。今までの `core.some_or` で、`some_or` はなくなった。`Result` の値か代わりの値は、`core.unwrap_or(core.ok(r), d)` と書く
- `json.JsonError` は `json.Error` になった
- `os.read_file`・`os.write_file`・`os.list_dir` をなくした。`fs.read`・`fs.write`・`fs.list` を使う。どれも `Result` を返し、失敗した理由が分かる
- `os.env(io, name)` は `Option<Str>` を返す。変数がなければ `None` で、空の変数と区別できる

### 修正
- `kei fix` が足す `decreases` に、再帰で変わらない引数を選ぶことがあった（ロードマップ D22）
- 全部の整数にわたる `forall` や `exists` があると、`kei test` は数を 1 つずつ調べ続け、時間切れになっていた。両端と 0 の近くだけを調べ、決まらなければ「調べられなかった」と示す（ロードマップ D21、ADR 0185）
- 関数の引数の型や別の `capability` の中で使っている `capability` の宣言に、「使われていない」（K0242）と警告していた（ロードマップ D20）

## [0.5.0] - 2026-12-26

v0.4.0 で実際のプログラムを書いて、つまずいた所を直した版です。v1.0 からは互換性を約束するので、その前に変えておきたい所も変えました。**互換性のない変更が 3 つあります。**（下の「変更」に、書き換え方があります）

- std のマップや接続などの中身（`m.n`・`m.keys[i]` など）は、外から読めなくなった。`strmap.size(m)`・`strmap.key_at(m, i)` などを使う。
- タスクを取り消す `scope` は、`scope s cancels { .. }` と書く。
- std の関数 4 つの、引数・戻り値・エラーが変わった（`arrays.index_of`・`tls.write`・`http.serialize`・`fs.read_at`）。

v0.4.0 の例・ベンチ・AI ベンチのプログラムのうち、もともと `kei verify --strict` に通る 122 本で確かめると、120 本がそのまま通ります。残りの 2 本は、上の変更に合わせて数行を直せば通ります。

主に加わったもの:

- `?` や、`&x` を渡す呼び出しを、式の途中に書ける。`match` に数・文字・文字列の値を書ける。
- 戻らない関数の型 `Never` と、構造体の中身をパッケージの外から隠す `opaque struct` を使える。
- `len(xs) + 1` があふれないことを、条件を足さずに証明できる。証明できない関数の `kei verify` も、早く終わる。
- `arrays.sort` が速くなった（100 万件で 0.1 秒ほど）。

### 追加
- `inout` の引数に、変数の中の場所を渡せるようにした（ロードマップ L18、ADR 0158）: `count(&r.paths, p)`、`raise(&t.people[i].pay, 5)`。ほかと共有していなければ、何もコピーせずにその場で書き換える
- `std/strmap`・`std/intmap`・`std/hashmap` に `entries`・`keys`・`get_or`・`set_items` を、`std/math` に `saturating_add` を加えた（ロードマップ S17、ADR 0160）
- `?` を式の途中に書けるようにした（ロードマップ L19、ADR 0161）: `return Ok(Point { x: read(a)?, y: read(b)? })`。`x.a[i] = f()?` と `x.a = f(&y)` も書ける
- `&x` を渡す呼び出しのほかの引数で `x` を読めるようにした（ロードマップ L19、ADR 0161）: `strmap.put(&m, k, strmap.size(m))`
- `match` に数・文字・文字列の値を書けるようにした（ロードマップ L20、ADR 0162）: `match op { '+' | '-' => 1, _ => 0 }`。`|` は列挙型のヴァリアントにも使える
- `&x` を渡す呼び出しを式の途中に書けるようにした（ロードマップ L21、ADR 0163）: `return Ok(Neg(expr(&p)?))`、`args = push(args, expr(&p)?)`。書ける所は `?` と同じで、左から右に計算する
- `old(p)` を、ループの `invariant`・`decreases`、`assert`、lemma の引数でも使えるようにした（ロードマップ V30、ADR 0165）。証明のために `let before = p` と写しを取らなくてよい
- 配列と文字列の長さを 2^48 以下と定め、検証器がそう仮定するようにした（ロードマップ V31、ADR 0166）。`len(xs) + 1` や `2 * i + 1` があふれないことを、条件を足さずに証明できる。ランタイムはもともと 2^43 個以上の配列を作らずに止まる
- 戻らない関数を表す戻り値の型 `Never` を加え、`os.exit` と `cli.stop` をその型にした（ロードマップ L22、ADR 0167）。そのあとの `return` は要らず（書いてあってもよい）、`Err(e) => fail(io, e)` のように式の分岐にも書ける。`Never` という名前の型は、自分では宣言できなくなった
- `std/arrays` に `pop(&xs)` と `truncate(&xs, n)` を加えた（ロードマップ S19、ADR 0168）。配列の最後の要素を、残りをコピーせずに取り除く
- `std/core` に、`Result` のエラーを変える `map_err` を、`std/math` に、結果が大きすぎると `None` を返す小数の計算 `checked_add_f64`・`checked_sub_f64`・`checked_mul_f64`・`checked_div_f64` を加えた（ロードマップ S20、ADR 0169）
- 証明できない関数の `kei verify` が早く終わるようになった。長く探す義務を、関数ごとに 1 つだけにした。ループの不変条件の候補に `i < len(xs)` の形を加え、候補を試す時間も短くした（ロードマップ V32、ADR 0180）
- `opaque struct` を加えた（ロードマップ L23、ADR 0181）: `pub opaque struct Map<V> { .. }`。フィールドは、作ったパッケージだけが読み書きできる（ほかは K0245）。検証器も中身を使わないので、中身を変えても、使う側の証明は壊れない

### 変更
- `import` を忘れたパッケージの名前を使うと、「no import is named `strmap`」と言い、`kei fix` が std の `import` を足すようにした（ロードマップ D18、ADR 0159）。`x.f(..)` の形の呼び出しも 1 つのエラーになり、`kei fix` が `f(x, ..)` に直す
- `arrays.sort` と `arrays.sort_by_key` を、挿入ソートから併合ソートに変えた（ロードマップ S16、ADR 0157）。30 万件に 100 秒以上かかっていたのが、100 万件でも 0.1 秒ほどになった。契約は変わらない。
- C が 400 KB 以上になる大きなプログラムは、直した所が届く部分の C だけをコンパイルし直すようにした（ロードマップ P10、ADR 0170）。関数を 1 つ直したあとの `kei build examples/todo` は、1.4 秒から 0.5 秒になった。zig を使うときに効く。
- 間違えやすい書き方のエラーに、直し方を書くようにした（ロードマップ D19）。`to_f64(n)`・`str(n)` などは `kei fix` が `f64_from(n)`・`to_str(n)` に直す。`import` した列挙型の値を `Dir` と書くと `fs.Dir` を、`cli.parse<Args>(..)` と書くと `let` に型を書くことを案内する。反例を実行しなかった理由も、正しく言うようにした
- **互換性のない変更**: std の公開関数を見直した（ロードマップ S18、ADR 0164）
  - `arrays.index_of` は `Option<Int>` を返す（前は、なければ `-1`）。最初の場所だと約束し、`contains`・`fill` とともに `Int` 以外の配列にも使える
  - `tls.write` は `Result<Int, Str>` を返す（前は、成功なら `""`）
  - `http.serialize` の 4 番目の引数 `extra` をなくした。ヘッダーは `http.with_header` で足す
  - `fs.read_at` は、パイプや端末をエラーにする。全部を読むなら `fs.read`、1 行ずつなら `fs.next_line` を使う
- **互換性のない変更**: std の次の型の中身を見えなくした（ロードマップ L23、ADR 0181）: `strmap`・`intmap`・`hashmap` の `Map` と `Set`、`fs.Lines`、`log.Logger`、`os.Child`、`net.Listener`・`net.Conn`、`http.Server`・`http.Conn`、`tls.Session`・`tls.Conn`・`tls.Identity`、`x509.Cert`
  - マップの `m.n`・`m.keys[i]`・`m.vals[i]` は `size(m)`・`key_at(m, i)`・`value_at(m, i)` に変える。集合は `set_size(s)`・`set_at(s, i)`
  - 同じキーが 2 度入らないことを証明に使うときは、`keys_differ(m)` を呼ぶ
  - いつも成り立つ `ok(m)`・`set_ok(s)` はなくした。書いてある所を消せばよい
  - まだつないでいない接続は `net.no_conn()`・`net.no_listener()` で作る
  - 動かしたプログラムの `c.id >= 0` は `os.started(c)` に変える。まだ動かしていない物は `os.no_child()` で作る
  - TLS の状態は `tls.session(c)`、証明書の中身は `x509.not_after(c)`・`x509.is_ca(c)`・`x509.cert_key(c)` などで読む
- **互換性のない変更**: タスクを取り消す `scope` は、`scope s cancels { .. }` と書くようにした（ロードマップ C5、ADR 0182）
  - `s.cancel()` を呼ぶスコープと、`Err` を返したタスクで残りを取り消したいスコープに `cancels` を書く。`t.await` は、そこでだけ `Option` になる
  - 書かないスコープでは、`Result` を返すタスクがあっても `t.await` の型は変わらず、すべてのタスクが走る

### 修正
- `https://` の応答が途中で切られても、長さの書かれていない応答だと成功として返していた。エラーを返すようにした。`http.fetch` の制限時間も、接続・送信・受信の全体に 1 つだけ使う（ロードマップ S18、ADR 0164）
- 正しいのに証明できなかった 2 つの形を、証明できるようにした（ロードマップ V29、ADR 0156）。`forall` や `exists` の中で関数を使う `assert`・`ensures`・不変条件と、配列を持つ値を `==` で比べる再帰の `spec fn` である。配列を持つ構造体を `arrays.sort_by_key` で並べるプログラムは、このせいで `std` の中の補題が証明できず、ビルドできなかった。
- `where` を持つ構造体を受け取る関数を値として渡すと（`arrays.map(spans, moved)` など）、その関数の中で `where` の条件を使えず、正しいのに証明できないことがあったのを直した
- `where` の中で関数を呼ぶ構造体が、`where` を持つ別の構造体を中に持つと、`kei test` が異常終了することがあった。直した
- 1 つの式に入出力をする呼び出しが 2 つ以上あると、gcc でビルドしたときに右から動くことがあった（`f(read(io), read(io))`）。どの C コンパイラでも左から動くようにした（ロードマップ L19、ADR 0161）
- 途中で `return` する関数を `arrays.map(xs, f)` や `core.map_err(r, f)` に渡すと、正しいのに証明できなかった。証明できるようにした（ロードマップ V33、ADR 0183）
- `f()??` のように `?` を続けた式を証明できず、文としても書けなかった。どちらもできるようにした
- 取り消しのある `scope` の中で `let r = t.await` と書き、`Option` や `Some` をファイルのどこにも書かないと、K0302 になった。動くようにした

## [0.4.0] - 2026-12-25

**0.3.0 までの版を使っている場合は、更新してください。** 0.3.0 までの検証器には、間違った契約が「証明済み」になる誤りがいくつもありました（下の「修正」）。更新すると、本当は証明されていなかった関数が報告されることがあります。いちばん多いのは、契約や `spec fn` の中で、範囲の外を読むかもしれない `xs[n - 1]` です。`if n <= 0 || n > len(xs) { 0 } else { .. xs[n - 1] .. }` のように、範囲の外の場合を書くと通ります。

- `kei` のすべてが Kei で書かれ、C コンパイラだけでビルドできるようになった。
- `break`・`continue`、`for x in xs`、配列の配列、構造体の `where`、自分の型と JSON の変換、`std/cli`・`std/log` などを加えた。
- ベンチ 14 本のすべてが、Go と同じか速くなった。
- 配布物に、中身の一覧（SBOM）と、どこでビルドしたかの署名つきの証明を付けた。
- 削除した関数（`u64_lt`・`u64_le`、`std/net` の `now_ms`・`unix_time`）の呼び出しは、`kei fix` で書き換えられる。`std/crypto`・`std/tls`・`std/x509` の秘密は `Secret<Str>` になったので、呼び出しを手で直す必要がある。

### 追加
- AI ベンチの結果を、kei の版ごとに 1 つの表に並べるようにした（ロードマップ X18）。`bench/ai/run.py history` が表を作る。リリースの手順を `CONTRIBUTING.md` に書いた。既存のファイルを直す 13 問も測り（ロードマップ X14）、Claude Opus 5.6 が全問に合格した。
- `inout` の引数を持つ関数も `kei test` で確かめるようにした（ロードマップ V28、ADR 0154）。`kei verify` はその反例を動かし、`kei review` は変更の前後の結果を比べる。証明書では `+tested` が付く。
- ファイル・通信・プロセスを扱う `extern` を、kei 自身のテストで模型と比べて確かめるようにした（ロードマップ V27、ADR 0151）。証明書の `trusted_externs` には `tested(20000, 1) by tests/externs/files of kei` のように載る。`--no-verify` のビルドは、`extern` の契約も呼ぶたびに確かめる。
- 引数にも結果にも出てこない型引数を、宣言した所で `K0219` にする（ロードマップ V26、ADR 0150）。そういう関数は、どう書いても呼べない。
- `std` のジェネリックな関数がすべて CI で証明されることを確かめる `tests/instances` を加えた。`cli.help` は呼べない形だったので、`parse` と同じ `Result<T, Stop>` を返すように直した。
- 子を配列で持つ木（`enum Doc { Text(Str), List([Doc]) }`）の再帰が終わることを、`decreases t` だけで証明できるようにした（ロードマップ V25、ADR 0148）。`decreases` には再帰型の配列も書ける。`spec fn` の `forall`・`exists` の中で、自分を子に適用する定義も書ける。
- 配列の配列を書けるようにした（ロードマップ L17、ADR 0147）: `let g = array(h, array(w, 0))`、`g[y][x] = v`。行ごとに長さが違ってよく、`[[Nat]]` のような篩型はどの段でも効く。`arrays.map` などの総称関数も、配列の配列に使える。
- AI ベンチに、動いているファイルを直す課題 13 問を加えた（ロードマップ X14、ADR 0146）: 不具合の修正・契約の強化・機能の追加・関数の分割。前の契約が約束していたことを新しいファイルも約束しているかを証明して採点し、契約を弱めた答えと、人が読む必要のある答えの数も示す。
- 値を共有しながら書き換えるベンチを 4 本加えた（ロードマップ P5、ADR 0141）: 版を残す編集（`undo`）、グラフの探索（`graph`）、版を残す探索木（`versions`）、入れ子の構造体の書き換え（`nested`）。結果の表に、書き込みの前にコピーした回数も載せる。
- 数えるだけのループに、不変条件と `decreases` を書かなくてよくなった（ロードマップ L16、ADR 0140）。`n = n + 1` で変わる変数の範囲、`push` で作る配列の長さ、`while i < n` が止まる値を、検証器が本体から読み取る。
- 配列を回す `for x in xs` と `for i, x in xs` を加えた（ロードマップ L15、ADR 0138）。`&x` を渡す呼び出しを、`return`・`if`・`match` の値と `?` の前にも書けるようにした（ADR 0139）。`break` のない `while true` のあとには `return` が要らない。
- ファイルを 1 行ずつ読む `fs.lines`・`fs.next_line` と、位置を指定して読む `fs.read_at` を加えた（ロードマップ S15、ADR 0137）。メモリーは 1 行分だけ使い、閉じる必要がない。
- ログを書く `std/log` を加えた（ロードマップ S14、ADR 0136）: `log.info(io, l, "listening", [log.field("port", p)])` が、名前つきの値を 1 行（logfmt か JSON）で標準エラーに書く。値に改行が混ざっていても行は分かれず、`Secret` の値は渡せない。
- コマンドの引数を構造体に読む `std/cli` を加えた（ロードマップ S13、ADR 0135）: `Json` を宣言した構造体を書き、`cli.parse("top", os.args(io))` で読む。`Option` と `Bool` のフィールドは `--name` で、ほかは位置で渡す。値を持つ列挙型は `todo add` のようなコマンドになる。`--help` の文は型とコメントから作る。`core.unwrap_or(ポート番号の Option, 80)` と `array(n, None)` の型引数も、注釈なしで決まるようにした。
- 型から JSON Schema を作る `json.schema` を加えた（ロードマップ L14、ADR 0134）: `let s: json.Schema<Config> = json.schema()` の `s.value` を `json.encode` で書き出すと、AI のモデルに渡す道具の定義や OpenAPI 文書に使える。型・フィールド・バリアントの上のコメントが `description` に、`where` の範囲が `minimum`・`exclusiveMaximum`・`maxLength` などになる。
- 自分の型を JSON と相互に変換できるようにした（ロードマップ L13、ADR 0133）: `struct Config: Json { name: Str, port: Port }` と宣言すると、`let c: Config = json.decode(text)?` で読み、`json.encode(c)` で書ける。読んだ値は型の `where` をすべて満たし、エラーは `db.pool: expected an integer, found a string` のように場所を言う。JSON での名前は `kind "type": Str` のように変えられる。`std/json` の `JsonError` に `path`、`Options` に `unknown_keys` を加えた。`json.Options { .. }` を自分で組み立てているプログラムには `unknown_keys: true` を足す
- `let x: T = f(..)?` で、`f` の型引数を `let` に書いた型から決めるようにした
- `std/strconv` に `parse_float` を加えた（ロードマップ S12）: `2`・`-0.5`・`1.5e-9` のような文字列を、最も近い `F64` に読む。無限大になる数は `OutOfRange` になる
- 構造体に `where` を付けられるようにした（ロードマップ L12、ADR 0131）: `struct Span { lo: Int, hi: Int } where self.lo <= self.hi`。値を渡す・返す・しまう所で条件を証明し、受け取った側では事実として使える。`std/strmap`・`std/intmap`・`std/hashmap` は、`ok(m)` を契約ではなく型に持つ。`requires strmap.ok(m)` や `invariant strmap.ok(m)` は要らなくなった（書いてあってもそのまま動く）。条件が自分自身を前提にすると `K0244` になる
- `break` と `continue` を使えるようにした（ロードマップ L11、ADR 0130）。ループの外に書くと `K0243` になる
- `kei run PATH -- 引数` でプログラムに引数を渡せるようにした（ロードマップ D17、ADR 0129）。`kei verify` の表示は、証明できた関数のうち、読み込んだパッケージのものを数だけにした（`--json` は変わらない）。標準ライブラリの関数をパッケージ名なしで呼ぶと、`import` を足す修正案か、候補のパッケージを示すヒントが出る
- `kei test --erased` を加えた（ロードマップ R7、ADR 0128）: テストの入力ごとに、実行時の検査を消したコード（`kei build` が作るもの）も動かし、結果が違えば失敗にする。`std` と `compiler/` の全関数で週に 1 度動かす。main の CI では、seed を gcc・clang・zig でビルドした 3 つの `kei` が、同じ seed を書き出すことも確かめる
- AI ベンチでモデルどうしを比べられるようにした（ロードマップ X4、ADR 0119）: `bench/ai/run.py` が Claude Code の CLI でモデルに課題を解かせ、`kei verify` と `kei test` だけを道具として渡し、答えを採点して集計する。証明の長い課題 32 問を `bench/ai/hard/` に足した。Claude Opus 5.5 と 5.6 の結果は `bench/ai/results/` にある
- trust で通る変更の割合を測るようにした（ロードマップ X17、ADR 0096）: `kei review --json` の `trust_blockers` に、変更が `trust` の条件から外れた理由を種別ごとに出す。マージ済み PR の適格率と理由の内訳を週次で集計し、[docs/trust-rate.md](docs/trust-rate.md) と README の表を生成する
- レビューの段階を加えた（ロードマップ X16、ADR 0094）: リポジトリ直下の `kei.review` に `level trust|normal|strict` と `path PREFIX LEVEL` を書くと、`kei review` が変更に要る段階を理由付きで出す（`<!-- review-level: L -->`、JSON の `review_level`）。`trust` は人の確認なしでマージしてよい段階で、承認が要る変更、人が読む項目、証明に含まれないファイルのいずれかがあれば `normal` 以上になる。`strict` は差分を読んだうえでの承認を求める。個人の設定 `KEI_REVIEW_LEVEL` は段階を上げる方向にだけ効く。CI は `trust` の PR にラベル `human-review-skipped` を付け、それ以外はラベル `human-approved` を待つ。`kei.review` と承認の判定に関わるファイルの変更は人の承認が要る
- 試用で残った 3 点を直した（ロードマップ D13）: `main` のシグネチャの fix（`K0211`）は、狭いケイパビリティを `Io` に変えるのに加えて結果型も取り除く。`con.println(x)` のようなメソッド呼び出しには `println(con, x)` への fix を付けた。反例を実行すると、それより前の `ensures` で先に止まるときは、そのことと、直した後に検証し直す行を示す。`install.sh` は最新版を releases のフィードから調べ（API の回数制限を受けない）、それでも分からなければ `KEI_VERSION` を指定する方法を示す
- 人が読む箇所の要約と確認カードを加えた（ロードマップ X15、ADR 0093）: `kei review` の項目に ID（承認が要る変更は `A1`…、読むべき項目は `R1`…）を付けた。`kei review --summary FILE` は、エージェントが書いた要約を出力の先頭に置き、要約がすべての ID を引いているかを示す。`--require-summary` を付けると、引き漏れがあれば終了コード 4 で終わる。CI は PR の説明にある要約を `kei review` のコメントの先頭に置く。エージェント向けのスキル `.claude/skills/kei-review-summary` が要約を書いて確認カードで人に示し、人が承認を選んだときだけラベル `human-approved` を付ける
- 値の一部を置き換える更新式 `b with { p = v, ... }` を加えた（ロードマップ V14、ADR 0092）: `b` のうち並べた場所（`accounts[i].balance` のようにフィールドと添字をたどった先）だけを左から順に置き換えた新しい値で、契約でもコードでも使える。`ensures result == b with { ... }` の 1 本で、何が変わり、ほかは何も変わらないことを書ける。`examples/bank.kei` の `credit` の `ensures` は 5 本から 1 本になった。`with` は予約語にしない。`std/arrays` に総和の仕様関数 `sum_to` と、1 要素を置き換えたときの補題 `sum_to_with` を加えた
- `K0208` に理由 `not_expression_body` を加えた: 本体が `{ return <式> }` でない関数を仕様から呼んだときに付き、`if` 式や `with` で本体を式にする書き方をヒントで示す
- 人の承認が要る変更を CI で止めるようにした（ロードマップ X13、ADR 0090）: `kei review` は、凍結した仕様、公開契約と `example`、`extern` を宣言したファイル、ケイパビリティの追加、検証器・ランタイム・seed、CI の設定の変更を、先頭の「Needs a person's approval」節と JSON の `needs_approval` に出す。`--require-approval` を付けると、該当する変更があれば終了コード 3 で終わる。該当する変更があるのにラベル `human-approved` が付いていない PR では、CI がステータス `human-approval` を失敗にする。ラベルは push のたびに外れる
- CI が証明する範囲をツリーから決めるようにした（ロードマップ V16、ADR 0091）: `tools/assurance.py` が `std/` と `compiler/` の下のパッケージをすべて列挙して `kei cert --strict` をかけ、証明書が作られない、`ok` が偽、証明されていない関数がある、のいずれかに当たれば CI を失敗にする。対象から外すパッケージは `tools/assurance-scope.txt` に理由付きで書く（`extern fn` を持つパッケージは、import 先の証明書で証明されることを確かめる）。ジョブの要約に、パッケージごとの関数の数と水準、外したものとその理由を出す。CI が証明する std のパッケージは 7 から 15 になった
- 仕様の強さを週次で測るようにした（ロードマップ V15、ADR 0089）: `spec-strength.yml` が証明済みの std と `compiler/...` に `kei verify --spec-check` をかけ、`tools/spec_strength.py` が関数ごとの `spec_strength` と生き残った変異体を `docs/spec-strength.md` に、分布を README に書く。`--spec-check` は高速パスで決まらなかった変異体を厳密パスで問い直す。引数によらず契約から従う `assert` しかない `example` には警告 `K0309` を出す。わざと誤らせた std の実装の一覧 `tests/wrong/` がすべて証明に失敗することを CI で確かめ、そのために `std/strings` の `index`・`last_index`・`count`・`split` と `std/math` の `gcd`・`clamp` の契約を強めた
- `for i in lo..hi { ... }` を加えた（ロードマップ L10、ADR 0087）: `i` を `lo` から `hi - 1` まで 1 ずつ増やすループで、`while` に展開する。範囲の不変条件と `decreases` は自動で付くので、書き手はそれ以外の不変条件だけを書けばよい。境界は一度だけ評価し、本体で `i` に代入することはできない（`K0203`）。`for` は文の先頭でだけ特別な意味を持つ語なので、予約語は増えていない
- std の契約と調べ方（ロードマップ S11）: `std/strings` の `split`・`fields` に結果の長さの上限、`cut` に前後の長さの関係、`index`・`last_index` に「`None` ならどこにも現れない」を加えた。`std/math` に `checked_add(a, b) -> Option<Int>`（和が `Int` に収まらなければ `None`）を足した。MCP には、std のパッケージや起動ディレクトリ内のパッケージの API を契約付きで返す `kei_doc` を加えた
- 使われていない非公開の型と関数に警告 `K0242` を出すようにした（ロードマップ D11、ADR 0086）: `pub` でない関数と型がパッケージの中で一度も参照されていなければ、`kei check`・`kei verify`・`kei lsp` が警告する（列挙型はバリアントの使用も数える。`main` のない単独のファイルは対象外）。終了コードは変えない。あわせて、コンパイラと `std/http` の使われていない関数を削除した
- 配列・構造体・列挙型・文字列を引数に取る関数の反例も、`kei verify` が実行して確かめるようにした（ロードマップ X10、ADR 0080）。検証器が反例の値を JSON で出し、テストハーネスがそれを読んで実行する。`--save-regressions` で保存した入力も、`kei test` が最初に実行する。値の一部をモデルが決めていない反例は、これまでどおり `not_run` と示す
- 配列リテラルの末尾にカンマを書けるようにした（構造体リテラルと同じ）。要素を 1 行に 1 つずつ書くとき、最後の要素の後にもカンマを付けられる
- `main` のシグネチャの誤り（`fn main(con: Console)` など）に `kei fix` の修正案を付けた（`K0211`）。引数の型を `Io` にし、名前はそのまま残す
- RC 操作の計測カウンタを加えた（ロードマップ P2、ADR 0077）: ランタイムを `-DKEI_RC_STATS` 付きでコンパイルすると（`KEI_CC="cc -DKEI_RC_STATS"`）、終了時に inc・dec・確保・共有バッファのコピーの数を標準エラーに書く
- ベンチを 10 本にした（ロードマップ P1、ADR 0076）: 再帰的な木（`trees`）、マージソート（`msort`）、整数演算（`collatz`）、`std/json` の解析と符号化（`json`）、`std/http` のリクエスト解析と応答（`http`）を加えた。Go 版をすべてに、C 版を libc だけで書けるものに置き、出力が一致することを確かめる。`Bench` ワークフローは、実行時間がベースより 10% 以上遅いと警告を出す。`main` への push では `bench/README.md` の結果の表を書き直す（`bench/bench.py --readme`）
- 言語仕様の凍結と互換性の約束（ロードマップ L8、ADR 0075）: `kei spec` に文法（EBNF）の節と互換性の節を加えた。参照部分（パターン集の前まで）が 30 ページ（80 桁 × 66 行）以内であることと、文法がすべてのキーワードを含むことを、テストで確かめる。Kei 1 の互換性の約束を `docs/07-compatibility.md` に書いた。1.x で証明・ビルドできたプログラムは、後の 1.y でも受理され、証明され、同じように動く
- 削除した関数の表 `compiler/migrate` を加えた（ロードマップ L8、ADR 0075）: 型検査は表にある関数の呼び出しを `K0201` で報告して置き換え先を示し、`kei fix` は同じ行から呼び出しを書き換え、必要な import を足す。`net.now_ms`・`net.unix_time` は `time.monotonic_millis`・`time.unix_seconds` に書き換わる
- `kei.mod` の `kei X.Y` 行を言語の版として扱うようにした（ロードマップ L8）: `kei new` と `kei mod init` は今の版を書き、読み込み時は自分より新しい版や `X.Y` の形でない行を `K0224` で拒む
- リリースを再現可能にし、署名と SBOM を付けた（ロードマップ R4、ADR 0074）: `tools/package.py` は、時刻・所有者・順序を固定したアーカイブと、中身を記した SPDX 2.3 の SBOM（`kei-VERSION-TARGET.spdx.json`）を書く。`tools/reproduce.sh` は、別のチェックアウトから作り直したアーカイブと SBOM がバイト単位で一致することを確かめる。CI とリリースでこれを実行する。リリースの各配布物には、ビルドの来歴と SBOM を Sigstore で署名した証明を付ける。`gh attestation verify FILE --repo keilang/kei-lang` で確かめられる
- コンパイラのファズを追加した（ロードマップ R3、ADR 0073）: `tests/fuzz` が、どの入力でも安全で `ensures` が正しい型付きのプログラムを種から作り、自分で計算した出力と、`--no-verify`・検証済みの両ビルドの出力を比べる。あわせて、検証器が正しい関数を拒まないこと、PBT で契約が破れないこと、偽の `ensures` を足した変異体が証明されないことを確かめる。CI では毎回 1,000 本、夜間には 100,000 本を流す。見つけたバグは `tests/fuzz_regressions/` に固定する
- プロジェクトのページを GitHub Pages に置いた（`site/`、日本語と英語）: Kei のしくみ、AI エージェントとの使い方、Go・Rust・C・Zig と比べた実行時間とビルド時間の実測、セルフホストを紹介する
- Rust のコードを削除した（ロードマップ R6e6、ADR 0072）: `kei` は Kei だけで書かれており、`sh tools/bootstrap.sh` で seed から C コンパイラのみでビルドする。Rust の `kei` にだけあった内部コマンド（`kei __vcs`・`kei __c` など）の出力は、代わりに `kei --vcs`・`kei --smt`・`kei --c` などで得られる。`KEI_DUMP_SMT` は `kei --smt PATH` に置き換えた
- `kei` を Rust なしで作れるようにした（ロードマップ R6e5、ADR 0072）: `sh tools/bootstrap.sh` は、Kei 製のコンパイラが自分自身から生成した C の seed（`compiler/seed/keifront.c`）を C コンパイラだけでビルドし、`target/kei` を作る。seed は `kei __seed` で作り直す（`--check` で確認のみ）。CI・ベンチマーク・リリースは cargo を使わなくなった。版は `VERSION` ファイルにまとめた
- Kei 製のテスト実行器 `compiler/testrun` を追加した（ロードマップ R6e4、ADR 0072）: `tests/cases/*.json` のケースごとに `kei`（または短いシェルスクリプト）を実行し、終了コード・標準出力・標準エラー・JSON 出力（部分一致のパターン）を期待する結果と比べる。ケースは並行に実行する。Rust のテストファイル 47 個（722 ケース）をすべてこの形式に移し、残る Rust のテストは実行器を呼ぶ `tests/cases.rs` だけになった。TCP で通信するテストのために、送受信を台本で指示できる証明済みのツール `tests/tcp` を加えた
- Rust 版との比較テストを凍結した（ロードマップ R6e3、ADR 0072）: 最後に全件で一致を確かめたうえで、`tests/cli_port.rs`・`codegen_port.rs`・`verify_port.rs` を外した。代わりに `tests/golden.rs` が `examples/` の義務（種類と位置）を記録と比べ、`tests/sound`・`tests/sound_opaque` のプログラムが証明されないことを確かめる。`tests/driver.rs` は引数の読み方を記録と比べる。生成パッケージが最新であることは `kei __regen --check` で確かめる
- 生成パッケージ（`compiler/stdlib`・`compiler/specdoc`・`compiler/genrt`）を `kei __regen` で作り直すようにした（ロードマップ R6e2、ADR 0072）。`--check` を付けると、古いものを挙げて終了コード 1 で終わる。C ランタイムの原本は `src/codegen.rs` から `runtime/*.c` に移した
- `keifront` を `kei` そのものにした（ロードマップ R6e1、ADR 0072）: 引数の読み取り・`--strict` での拒否・`dir/...` の列挙・同梱の Z3 と Zig の探索を `compiler/cli/driver.kei` が行い、Rust の `kei` は引数を渡すだけになった。ソルバーが答えなかった関数は、Rust の検証器で証明し直さずに、証明されなかったもの（`K0303`）として報告する
- `std/os` に `self_path`（実行中のプログラムの絶対パス）を追加した
- `kei lsp` を Kei 製にした（ロードマップ R6d17、ADR 0071）: 読み取り・応答・解析を別々のタスクにし、チャネルだけでやり取りする。解析中もホバーや「定義へ移動」に答える。これで Rust で動くコマンドはなくなった。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `std/os` に `read_bytes`（標準入力から指定したバイト数を読む。`BytesResult`）と `flush`（標準出力を書き出す）を追加した
- `kei mcp` と `kei __outputs` を Kei 製にした（ロードマップ R6d16、ADR 0071）: MCP サーバーの応答と、`kei review` が新旧の本体を同じ入力で比べるための実行を `keifront` が行う。MCP で出す文書は生成パッケージ `compiler/specdoc` に埋め込む。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei review` を Kei 製にした（ロードマップ R6d15、ADR 0071）: 変更されたパッケージの証明書をマージベースのものと比べ、人が読むべき変更を `keifront` が並べる。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei fmt`・`kei spec`・`kei doc` を Kei 製にした（ロードマップ R6d14、ADR 0071）: 対象ファイルの収集と報告を `keifront` が行う。`kei spec` の文書は生成パッケージ `compiler/specdoc` に埋め込み、`kei doc std` は埋め込んだ標準ライブラリのソースを一時ファイルなしで読む。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei cert --diff` を Kei 製にした（ロードマップ R6d13、ADR 0071）: 2 つの証明書の列を比べて保証の変化を報告する処理を `keifront` が行う。壊れた JSON を読んだときの理由の文言は `std/json` のものになる。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei cert` を Kei 製にした（ロードマップ R6d12、ADR 0071）: 証明・PBT・プロトコルの探索・仕様の検査の結果を `keifront` が証明書にまとめる。契約・本体・定義のハッシュは Rust 版と同じ値になる。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei verify --spec-check` と `kei verify --stability` を Kei 製にした（ロードマップ R6d11、ADR 0071）: 仕様の検査の問い合わせや、種を変えて繰り返す証明を `keifront` が配る。`--stability` は 1 回ごとの区切りを待たずに次の回の証明を始めるので、Rust 版より少し速い。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei test --simulate` と `kei export-lean` を Kei 製にした（ロードマップ R6d10、ADR 0071）: 決定的スケジューラでの実行は、種を 32 個ずつ 1 つのシェルで回し、そのかたまりをコア数ぶん並行に走らせる（Rust 版と同じ速さ）。報告は最初に失敗した種より前の結果だけから作るので、並行実行の進み具合で `max_steps` が変わらない。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei fix` と `kei spec-lock` を Kei 製にした（ロードマップ R6d9、ADR 0071）: 修正案を当てて誤りが消えたかを確かめる処理と、凍結の記録を書く処理を `keifront` が行う。`tests/cli_port.rs` が出力・終了コード・書き換えたファイルを Rust 版と比べる。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei build` と `kei run` を Kei 製にした（ロードマップ R6d8、ADR 0071）: `keifront` が証明・`--allow-tested` の PBT・C 生成・C コンパイラでのビルド・実行まで行う。`tests/cli_port.rs` が出力・終了コード・ビルドしたプログラムを Rust 版と比べる。`KEI_RUST_CLI=1` で Rust 版に戻せる
- プロトコルを含むプログラムの `kei test` と `kei check-protocol` を Kei 製にした（ロードマップ R6d7、ADR 0071）: `keifront` が探索器をビルドして各プロトコルを探索し、ガードを外した変異体とアクターを試し、不変条件を帰納法で証明して、報告（テキスト・`--json`）まで出す。`kei __test-rest` はなくなった。`tests/cli_port.rs` が出力と終了コードを Rust 版と比べる。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei verify` の残りの仕事を Kei 製にした（ロードマップ R6d6、ADR 0071）: 反例の再実行と `--save-regressions`、ループ不変条件の候補探しと修正案の作成、Lean の証明確認を `keifront` が行い、報告（テキスト・`--json`）まで出す。`kei __verify-rest` は、証明ワーカーが判定を返さなかった関数があるときの予備としてだけ使う。`tests/cli_port.rs` が出力と終了コードを Rust 版と比べる。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei test` を Kei 製にした（ロードマップ R6d5、ADR 0071）: `keifront --cli test` が保存済みの回帰入力を読み、ソルバーに PBT の初期入力を求め、ハーネスを生成し、`kei build` と同じ C コンパイラでビルドして実行し、報告（テキスト・`--json`）を出す。プロトコルを含むプログラムは、探索器をまだ Rust の `kei` が動かすので `kei __test-rest` に任せる。`tests/cli_port.rs` が出力と終了コードを Rust 版と比べる。隠しコマンド `kei __seeds [--kei] [--seed S] PATH` は、ソルバーが作る初期入力を両方の版で出す。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei verify` のコマンドを Kei 製にした（ロードマップ R6d4、ADR 0071）: `keifront --cli verify` がパッケージを読み、凍結した契約と照合し、証明し、すべての関数が証明できたパッケージは報告（テキスト・`--json`）まで出す。反例の再実行・ループ不変条件の候補探し・Lean の証明確認が残るパッケージは、判定を受け取った `kei __verify-rest` が仕上げる。`tests/cli_port.rs` が出力と終了コードを Rust 版と比べる。`kei verify dir/...` の注記（`note:`）は、各パッケージの `== PATH` の行の後に出るようになった。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei verify` の証明の段取りを Kei 製にした（ロードマップ R6d3、ADR 0071）: `keifront --cli prove` がパッケージを並行に読み、検証キャッシュを引いたうえで、共有する関数は 1 回だけ証明するようにまとめ、残りをコア数ぶんの `keifront --serve` に配る。キャッシュの鍵は `compiler/cli/vkey.kei` が計算し、Rust 版と一致する（隠しコマンド `kei __cache-keys [--kei] PATH`、`tests/cli_port.rs` が全パッケージで比べる）。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei new`・`kei get`・`kei mod` とモジュールの解決（`kei.mod`・`kei.sum`・Minimal Version Selection・git での取得）を Kei 製にした（ロードマップ R6d2、ADR 0071）: `keifront` が自分でモジュールを探して build list を作る。`tests/cli_port.rs` が、ローカルの git リポジトリを相手にした一連の操作で、表示と `kei.mod`・`kei.sum` の中身が Rust 版と一致することを確かめる。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `kei check` と `kei explain` を Kei 製にした（ロードマップ R6d1、ADR 0071）: Rust の `kei` が build list を付けて `keifront --cli check`・`--cli explain` を呼ぶ。診断の抜粋・修正案・`--json` の出力や、凍結した契約（`kei.spec`）との照合も `compiler/cli` が行う。`tests/cli_port.rs` が全ファイル・全パッケージ・誤りを含むプログラム・凍結したパッケージへの変更で、標準出力・標準エラー・終了コードが Rust 版と一字一句一致することを確かめる。隠しコマンド `kei __spec-record [--kei] PATH` は `kei spec-lock` が書く記録を両方の版で出す。`KEI_RUST_CLI=1` で Rust 版に戻せる
- `keifront` を Rust 版フロントエンド（stage0）なしでビルドするようにした（ロードマップ R6c、ADR 0070）: `keifront` が自分自身から作った C（`compiler/seed/keifront.c`）を `kei` に埋め込み、初回はこれをコンパイルする。`compiler/` を変えた後で seed が古い場合は、seed から作った `keifront` で現在のソースの C を作ってからビルドする。seed は `KEI_REGEN=1 cargo test --test selfhost` で作り直せ、古ければテストが落ちる
- `kei test` の PBT ハーネス、`kei test --simulate` のプログラム、`kei check-protocol` の探索器の C も Kei 製にした（ロードマップ R6b、ADR 0070）: 既定で `compiler/gen`（`keifront --harness`・`--c --simulate`・`--c --explore`）が作る。ソルバーの種・保存した回帰入力（`--seeds`）とループ先頭の状態の記録（`--trace`）も扱う。`kei __c --harness [--seeds FILE] [--trace NAME]...`・`--simulate`・`--explore` が Rust 版と Kei 版の C を出し、`tests/codegen_port.rs` が全プログラムとパッケージ（ハーネス 274 件、シミュレーション、全プロトコル）で一字一句一致することを確かめる（計 984 件）。`KEI_RUST_CODEGEN=1` で Rust 版に戻せる
- `kei build` の C 生成を Kei 製にした（ロードマップ R6a、ADR 0070）: 既定で `compiler/gen`（`keifront --c`）が C を作る。隠しコマンド `kei __c [--trusted] [--kei] PATH` が Rust 版（`src/codegen.rs`）または Kei 版の C を出し、`tests/codegen_port.rs` がリポジトリの全プログラム（checked・trusted の両モードで 458 件）について両者が一字一句一致することを確かめる。補題の消去・`opaque spec fn`・`F64`・固定幅整数と `U64`・`Hash`/`Show` の組み込み・文字列の大小比較・`scope`・タスク・チャネル・`select`・`Secret` を移し、並行処理と暗号（HACL*・libcrux・mldsa-native）のランタイムも `compiler/genrt` に入れた。`KEI_RUST_CODEGEN=1` で Rust 版に戻せる。Kei 版のフロントエンドを動かせないときは、その旨を表示して Rust 版で C を作る
- `std/os.run_io(proc, argv, input)`: 外部プログラムを起動して `input` を標準入力に渡し、標準出力と終了コードを `Output { status, out }` で返す。入力の書き込みと出力の読み取りを並行して進めるため、大きな入出力でも詰まらず、相手が入力を読まずに終わっても呼び出し元は止まらない。Kei 版の検証器が Z3 を動かすために加えた（ADR 0067）
- `std/os` の子プロセスとの対話: `start(proc, argv)` で起動したままの子プロセスに、`exchange(proc, c, input, until)` で入力を渡し、`until` と等しい行の手前までの出力を `Answer` で受け取る（子が先に終われば `Ended`）。`stop` で入力を閉じて終了を待つ。`read_line(con)` は標準入力を 1 行読む（読む前に標準出力を書き出す）。`keifront --serve` はこれらを使い、プログラムを 1 回だけ読み込んで Z3 を 1 つ起動したままにし、標準入力で指定された関数を証明する（ADR 0069）
- 検証器の Kei 移植を進めた（ロードマップ R2 の第 1〜第 4 段階と第 5 段階の一部）: `compiler/verify` が、Rust 版の検証器が扱うすべての関数について、Rust 版と同じ宣言・事実・義務を作るようになった。対象は `Int`・`Bool`・`Str`・`F64`・固定幅整数・配列・構造体・列挙型とその篩型、再帰型、`let`・代入（添字・フィールドを含む）・`if`・`while`・`match`・`return`・`assert`・`reveal`、量化子、関数呼び出し（契約・式本体の展開・`inout`・再帰の停止性）、再帰する `spec fn` と `opaque spec fn`、`Hash`/`Show` の組み込み関数、`scope`・タスク・チャネル・`select`、actor によるプロトコル精緻化の義務。`F64` のリテラルは、10 進表記から最も近い倍精度の値（偶数丸め）を多倍長整数で正確に求める。さらに、義務ごとのゴールの簡約（自明な連言と、事実から含意で導けるものを落とす）と、事実の刈り込み（ゴールに関わる事実だけを残す）も Rust 版と同じ結果を出す。Z3 に渡すスクリプト（高速パスのチャンクと厳密パスの問い合わせ）も Rust 版と同じものを組み立て、`std/os.run_io` で自分で Z3 を動かして同じ判定を出す。数関数ぶんのスクリプトをパスごとにまとめて 1 つの Z3 プロセスに渡し、`kei` はこれをコア数だけ並列に動かす。`compiler/check` の全関数の判定は 4.2 秒で出る（Rust 版は 1 コアで 11 秒）。診断も `kei verify` と同じものを出す。証明できなかった義務は `K0301` で、Z3 のモデルから読んだ変数の値を Kei の表記で示す反例を添える（`F64` は読み戻すと同じ値になる最短の 10 進表記）。ソルバーが決められなかった義務は `K0302` で、その答えを添える。どちらにもファイル・位置・ヒントが付く。`tests/verify_port.rs` が `examples/`・`std/`・`tests/` の全プログラムで両者の出力（隠しコマンド `kei __vcs`・`--smt`）を比べ、4995 関数すべてで義務もスクリプトも完全に一致し、未移植の関数が 1 つもないことを確かめる。判定と診断は抜粋したプログラムで比べる。`kei verify` も既定でこの検証器を使う（ADR 0066、ADR 0068）
- `kei review` が新旧の本体を比べる（ロードマップ X9）: 契約が結果を決めていない関数と、そこから届く補助関数について、新しい `example` の中の呼び出しの引数と、固定した種の乱数 500 件で新旧の本体を実行し、最初に結果が違った入力（`fee(amount = 500)`: 5 -> 10）か、同じだった入力の数を注記に添える（JSON では `outputs`）。違いが見つからなくても人が読む側に残る（ADR 0065）
- 秘密値の型 `Secret<T>`（ロードマップ S6）: `T` は `Int`・`Bool`・`Str` かその篩型。コードの中では、秘密値を `if`・`while`・`match`・`&&`・`||` の条件にすること、添字や `substr` の位置に使うこと、`==` などで比べること、`/`・`%`、秘密の量でのシフト、公開の引数・フィールド・戻り値・変数への受け渡し、`println` を `K0241` で拒否する（JSON 診断の `reason` は `branch`・`index`・`compare`・`divide`・`shift`・`public_place`・`secret_type`・`not_secret`）。`+`・`-`・`*`・ビット演算・連結・公開位置での `substr` と添字は秘密のまま計算でき、`len` は公開。公開値は秘密の場所へそのまま入り、逆向きは `declassify(x)` だけで、`kei cert` が関数ごとの `declassifies`（行）に記録し、`kei review` と `kei cert --diff`（`declassify_added`）が人に読ませる。仕様の中では値そのものとして扱い、型検査のあとで消すので証明と生成コードは変わらない（ADR 0064）
- 制約 `Show`（ロードマップ L7b の残り）: 構造体・列挙型は `struct Point: Show { .. }` と宣言したときだけ持ち（秘密を持つ型がうっかりログに出ないように）、基本型は宣言なしで持つ。`to_str(x)` が `Show` を持つすべての型を受け取り、値を Kei のリテラルの形（`Point { x: 1, y: 2 }`・`Some("a")`・`None`、文字列は引用符とエスケープ付き）で書く。コードの中だけで使え、契約の中では `Int` だけを受け取る。`Option` と `Result` は `Show` を宣言した（ADR 0063）
- 制約 `Hash` と任意のキー型のハッシュマップ（ロードマップ L7b の一部）: `Hash` は `Eq` と同じく型の構造から決まり（`F64`・配列・関数値・再帰型は持たない）、`hash_of(x)` で `0..2^31` の `Int` を返す。ハッシュの値は決めておらず、証明はそれに頼れない。`std/hashmap` の `Map<K, V>`（`K: Hash`）と `Set<K>` は `std/strmap` と同じ関数と契約を持ち、全操作を proved。文字列キーは `std/strmap` より速く、整数キーは `std/intmap` と同じ速さ。`Option<T>` は `Ord` を宣言し、`None` がすべての `Some` より前に並ぶ（ADR 0062）
- `std/crypto`: 耐量子署名 ML-DSA（FIPS 204）。パラメータセット `MlDsa`（`MlDsa44`・`MlDsa65`・`MlDsa87`）と `mldsa_keygen`（32 バイトの種から決定的に生成）・`mldsa_generate`・`mldsa_sign`（文脈文字列と 32 バイトの `rnd` を取る）・`mldsa_sign_random`（OS の乱数で hedged 署名）・`mldsa_verify`（長さの合わない入力は不正な署名として扱う）・`mldsa_public_from_secret`（秘密鍵の形式を検査し、公開鍵を返す）と、鍵・署名の長さを返す関数。CBMC で未定義動作がないことを証明済みの mldsa-native v2.1.0 の可搬な C を同梱し（`runtime/mldsa`、`tools/mldsa/amalgamate.py`）、使うプログラムにだけ組み込む。ML-KEM-1024 の `mlkem1024_keygen`・`mlkem1024_generate`・`mlkem1024_encaps`・`mlkem1024_decaps` も libcrux から加えた。encaps には、OS の乱数を使う `mlkem768_encaps_random`・`mlkem1024_encaps_random` を加え、乱数を直接渡す形には新しい秘密の乱数が必要なことを明記した。NIST ACVP-Server のベクタのうち、提供するインターフェースの全ケース（ML-DSA 210 件、ML-KEM-768・1024 で 140 件）と一致することを `tests/crypto/acvp` で確かめる（ADR 0061）
- `std/http` の仕上げ（ロードマップ S4）: ルーター `route`・`match_route`（`Matched(tag, captures)`・`NoRoute`・`NotAllowed(methods)`、HEAD は GET のルートにも一致）と `not_found`・`not_allowed`・`allow`、ハンドラの中で呼ぶ `security_headers`・`allow_origin`・`access_line` を追加。行末が CR のない LF の要求は、タイムアウトを待たずに 400 で返すようにした。HTTP/1.1 準拠テスト 32 項目と遅いクライアントの試験を、イベントループと 1 接続 1 タスクの両方で追加。`examples/todo` の API をルーターで書き直した（ADR 0056）
- 決定的シミュレーション（ロードマップ C4）: `kei test PATH --simulate [-n N] [--seed S]` は、パッケージの `main` を、すべてのタスクが 1 スレッド上で走るスケジューラでシードごとに実行する。タスクがチャネル・`select`・タスクの開始と待ち合わせ・ソケット・時計に触れるたびに、シード付きの生成器が次に走るタスクを選ぶので、同じシードなら同じインタリーブになる。時刻は仮想（待ちは実時間をかけずに進む）、`std/net` はプロセス内のネットワーク（読み書きがランダムな長さで分かれる）、`std/rand` と `std/crypto.random` はシードから決まる。終了状態が 0 でない実行、デッドロック、終わらない実行は、最小の失敗シードと再現コマンドを添えて `K0402` で報告する（ADR 0059）
- プロトコルの不変条件の帰納的証明（ロードマップ V11）: `kei check-protocol`・`kei test`・`kei cert` が、`P@init` がすべての不変条件を満たし、各 action が不変条件とガードを満たす状態から不変条件を保つことを証明する。すべて証明できれば、探索の深さによらず到達できる全状態で成り立つ（証明書の `assurance: proved`、手ごとの結果は `inductive`）。証明できなければ、全状態を探索したときは `complete`、そうでなければ `bounded` とし、保つと示せなかった手を警告 `K0240` で挙げる。`kei cert --diff` は保証の低下を `protocol_assurance_lowered` で失敗にし、`kei review` は読むべき変更に挙げる。`--depth`・`--max-states`・`--sequences`・`--steps` を既定より下げることは逃げ道 `protocol_bounds_lowered` として証明書に残り、`--strict` は拒否する（`K0601`）。`examples/twophase.kei` に不変条件を 5 つ足し、帰納法で証明できるようにした（ADR 0054）
- 満たせない `ensures` の検査（ロードマップ V12）: `kei verify --spec-check` は、`requires` と型の下でどの結果も満たせない `ensures` を警告 `K0308` で報告する（関数ごとの `unsatisfiable`）。そのような関数は `decreases *` のループで戻らないことでしか証明できず、呼び出しより後のコードは空虚に証明される。`kei cert` は、信頼する `extern` の契約が満たせなければ証拠を `failed` にして `ok` を偽にする（ADR 0055）
- ケイパビリティの組に名前を付ける（ロードマップ S10）: `capability Transport = Net + Clock` で組を宣言できる（メンバーは狭いケイパビリティか別の組、`pub` で公開）。渡せるかどうかは包含で決まり、`Io` はすべてを、組はそのメンバーとより小さい組を受け付ける引数に渡せる。`Io` をメンバーにすること、未知のメンバー、循環は `K0209`、名前の重複は `K0205`。`kei cert` の `capabilities` には組をメンバーに分けて載せる。std/tls の公開関数を `Io` から `Transport`・`Handshake`・`TrustStore`・`Rand` に、std/http の公開関数を `Serve`（接続の処理）・`Host`（ワーカーを起こす `serve`・`listen`）・`Client`・`Net`・`Fs` に狭めた。リクエストを処理するコードは `Proc` を持たないので、プログラムを起動できない。`net.stopping` は `Proc` ではなく `Net` を取る（呼び出し側は今までどおり `Io` を渡せる）（ADR 0057）

### 変更
- 配列の長さが負にならないことを C コンパイラに伝えるようにした（ロードマップ P8）: `0 <= i && i < len(xs)` の比較が 1 回になり、ベンチの `graph` が約 20% 速くなった。
- 配列と文字列の管理情報を 32 バイトから 24 バイトに縮め、小さな配列をキャッシュの 1 行に収めた（ロードマップ P8、ADR 0155）: 文字列の配列をコピー・解放するときは、要素ごとの関数呼び出しをなくした。ベンチの `graph` と `undo` が約 25%、`json` が約 5% 速くなった。使うメモリーは同じか少し減った。要素 1 つが 1 MB 以上の配列は作れない。
- 読むだけの値の参照の数を増減させないようにした（ロードマップ P9、ADR 0152）: `let n = p.nodes[k]` や、引数の一部を返す関数の結果は、元の変数が生きている間はそれを借りる。`kei` 自身の `kei verify` のやり直しは、`compiler/cli` で 2.0 秒から 0.85 秒になった。
- 木のような再帰する型が速くなった（ロードマップ P7、ADR 0143・0144・0145）: 変わらない部分木を箱ごと共有し、箱を隙間なく並べ、`Tree` や `Option<Str>` のように片方が空の列挙型から目印をなくした。`bench/versions` は 0.58 秒から 0.25 秒、`bench/trees` は 0.15 秒から 0.09 秒になった。
- 入れ子の代入（`c.teams[t].people[p].pay = v`）が、途中の配列を共有していなければ、その場で書き換えるようになった（ロードマップ P6、ADR 0142）。これまでは、1 か所を変えるたびに内側の配列を丸ごとコピーしていた。奥の配列への `push` と文字列への `+` も、その場で追記する。
- `kei review` が新旧の関数の結果を比べる作業を速くした（ADR 0113）: 1,024 バイトを超える文字列は、先頭・長さ・ハッシュで表して比べ、報告にもそう書く。C を生成する関数を変えた変更の `kei review` は、4 コアで 39 秒から 14 秒になった。変わったパッケージの名前だけを出す `--packages` も加えた
- `kei verify --stability N` が、いくつものパッケージを 1 回で測るようにした（ADR 0112）: 共通の関数は 1 回だけ測る
- 知らない型や関数の名前がたくさんあるファイルの `kei check` を速くした: 直し方の候補を探すたびに、関係のない行まで 1 文字ずつに切り分けていた。知らない型の名前が 300 か所あるファイルでは、5.9 秒が 0.2 秒になった
- 証明できるかどうかが、運に左右されにくくなった（ADR 0122、0123）: ソルバー（Z3）が証明を見つけられるかどうかは、探す順番に左右される。そのため、関係のない行を 1 つ足しただけで、通っていた証明が `K0302` になることがあった。1 回で決まらない義務は、探し方・渡す事実・乱数の種を変えて、短い回から順に最大 10 回問い直すようにした。「`forall` の不変条件が次の回でも成り立つ」ことの証明では、ゴールと同じ値について前提の `forall` が言うことも書いて渡す。行列を 1 本の配列に並べたときの `a[row * width + column]` のように、計算した添字を使う証明が、運によらず通るようになった。事実が足りないと見える義務は早くあきらめ、`K0302` のヒントでそう伝える。反例が見つかった関数では、残りの義務に長い時間をかけない。間違ったプログラムの結果を待つ時間が、数分から数秒になることがある。AI が書いて証明できた 264 本のプログラムでは、証明の合計時間が 1,400 秒から 200 秒になった。決まらない義務 1 つにかける手数の上限は、これまでより少し小さい
- 木やリストのような再帰する型についての証明を速くした（ADR 0122）: 値が型を満たすことの定義を、Z3 が 1 段ずつ展開する形で書くようにした。これまでは、木を 1 つ受け取る関数の証明が何分もかかり、`K0302` になることがあった
- `kei build` の C のコンパイルを速くした（ADR 0108、0109）: 大きなプログラムの C は、最大 4 つに分けて同時にコンパイルする。`std/crypto` が使う C ライブラリは、プログラムとは別に 1 回だけコンパイルし、2 回目からは Zig のキャッシュに残った結果を使う。TLS のサーバー `examples/webserver` のビルドは、4 コアで 17 秒から 2 秒になった（初回は 9 秒）。seed から `kei` を作る `tools/bootstrap.sh` は 71 秒から 27 秒になった。C が 400 KB に満たない、暗号を使わないプログラムは、これまでと同じ実行ファイルになる
- いくつものパッケージを変えたときの `kei review` を速くした: 関数の新旧の本体を動かして比べる作業を、パッケージごとに同時に進める
- 分岐のあとの証明が、枝の数だけ増えないようにした（ロードマップ V17、ADR 0102）: `if` の枝で文字列や配列を返す関数を呼んだり、`match` を並べたりすると、検証器は枝の状態をまとめられず、分岐が続くたびに、あとの義務が何倍にもなっていた。枝の中で分かった事実に枝の条件を付けて残し、`if`・`match`・`select` のあとを 1 つの状態にまとめるようにした。3 つの腕の `match` が 7 つ続く例では、義務が 8,747 個から 17 個になる。`compiler/cli` の証明は 36 秒から 28 秒になった。あわせて、前の `match` で付けた名前を別の型の変数に使い直すと、証明が「kei の不具合」で終わることがある問題を直した
- 再帰する型の値を使うプログラムの証明を速くした（ロードマップ V22、ADR 0124）: 再帰する型の値を渡したり返したりするたびに、型に `where` がなくても「値は型を満たす」という義務が付いていた。いつも成り立つので、型の部品のどこかに `where` があるときだけ付けるようにした。`compiler/cli` の証明の義務は 72,964 個から 35,399 個に、時間は 28 秒から 14 秒になった
- 再帰型があるパッケージでも、間違った契約の反例がすぐ出るようにした（ロードマップ V18、ADR 0111）: ソルバーには、関数の義務に名前が出てくる定義と型だけを渡す。これまでは、再帰型と再帰する `spec fn` の定義、それにすべての型の宣言を、どの関数の問いにも付けていた。そのため、それを使わない関数の間違った契約にも、何秒もかけて「決められない」（`K0302`）としか答えられないことがあった。今は、1 秒以内に反例が出る。大きなパッケージの証明も速くなった（4 コアで、`compiler/cli` は 48 秒から 36 秒）
- リストや木の `==` について、当たり前の事実を証明できるようにした（ロードマップ V19、ADR 0121）: `a == b` なら `b == a` であることや、`a == b` なら `size(a) == size(b)` であることは、これまで補題を書かないと証明できず、「決められない」（`K0302`）になるまで最長で 200 秒待たされた。`Int`・`Bool`・構造体・列挙型だけでできた型では、どちらも補題なしですぐ証明できる。文字列・配列・`F64` を含む型では、`==` の左右の入れ替えと、2 つの `==` をつなぐことが補題なしでできる。等しい値に関数を使った結果が同じであることには補題が要り、証明できないときのヒントがその書き方を示す。間違った契約には、`t = Node(Leaf, 1, Leaf)` のような反例が出る
- ふつうの `F64` の計算をすぐ証明できるようにした（ロードマップ V24、ADR 0132）: 割合（`f64_from(a) / f64_from(b) * 100.0`）・平均・2 点の距離が有限であることは、これまで何分たっても証明できず、`K0302` になっていた。検証器が結果の大きさと符号をソルバーに伝えるので、数秒以内に証明できる
- `spec fn` の結果の型を証明し、使うすべての場所で使えるようにした（ロードマップ V23、ADR 0126）: 結果の型が `where` 付きの型のとき、定義がその型の値を返すことを `kei verify` が確かめる。再帰する定義は帰納法で証明する。木の大きさや深さを `Nat`（0 以上の整数）で返せば、「0 以上」を言うための補題が要らなくなる。これまでは、結果の型を書いても確かめも使いもしなかったので、`Nat` と書いた定義が負の値を返していても通っていた。そういうプログラムは、エラー（`K0301` か `K0302`）になる
- ソルバーが決められない関数（`K0302`）も実行して、コードの間違いか証明の不足かを示すようにした（ロードマップ V21、ADR 0125）: 生成した入力と、ソルバーが疑わしいと答えた値で動かす。義務が破れたら、その入力を付けて `K0301` にする。破れなければ、コードはおそらく正しく、証明の事実が足りないと伝える。証明できていたプログラムのコードを 1 か所ずつ書き換えた 101 本のうち、具体的な入力を示せるものが 90 本から 100 本に増えた
- `kei cert --diff` が、内部の関数を消しただけでは失敗しなくなった（ロードマップ X17、ADR 0101）: 公開関数・`property`・`example` が消えたときは、これまでどおり `K0603` になる。それ以外の関数は、呼び出し元が証明し直されているので注記にとどめ、同じ変更で加えた関数や書き換えた関数の証明が、消えた関数より弱いときだけ失敗にする。失敗の理由はテキストの出力にも書く
- `kei test` と `kei cert` のテストを速くした（ADR 0099、0106）: 大きなテストハーネスを、コアの数までのプログラムに分けて同時にコンパイルする。関数が多いときは、小分けにして、空いたコアから順に動かす。ハーネスにはテストする関数と契約から呼ばれうる関数だけを入れ、最適化せずにコンパイルする（`-n` が 5000 を超えるときは最適化する）。代わりに、C の未定義動作はその場で止める。`kei test compiler/cli` は 4 コアで 178 秒から 21 秒になった
- 再帰が深すぎてスタックを使い切った関数だけを、`kei test` が `timeout` として打ち切るようにした（ADR 0106）: これまでは、ハーネス全体が落ちて、残りの関数の結果も失われていた。1 ケースの制限時間は、経過時間ではなく CPU 時間で測る
- `kei check`・`kei verify`・`kei test`・`kei cert` が、パッケージをいくつでも受け取るようにした（ADR 0107）: `kei cert P1 P2` は、共通の関数を 1 回だけ証明し、証明書を順に出力する。`compiler/cli` と `compiler/keifront` の証明書は、4 コアで 136 秒から 94 秒になった。1 つのパッケージしか扱わないコマンドに 2 つ以上渡すと、使い方の誤りとして止める（これまでは最後の 1 つだけを使っていた）
- Zig の C ライブラリを、対象と CPU の水準ごとに 1 回だけ作るようにした（ADR 0100）: これまでは、`kei build` のあとの最初の `kei test` や `kei verify` と、Linux のカーネルを更新したあとの最初のコンパイルで、もう一度作っていた（4 コアで 25 秒ほど）。できる実行ファイルは変わらない
- `kei verify --stability N` に `--shard I/N` を加えた（ADR 0099）: 関数を重さが偏らないように N 組に分け、その 1 組だけを調べる
- `F64` を使う関数の証明を速くした（ADR 0088）: 義務を続けて問う高速パスでも、浮動小数点の義務は Z3 の専用の手順で 1 件ずつ解く。判定は変わらない。`tests/float/ok.kei` の `kei verify` は 73 秒から 9 秒になった
- 大きなパッケージの `kei check` や `kei build` を速くした: 空の配列 `[]` と、構造体や enum の `==`・`<`・`to_str` を展開するときに、ファイル全体の構文木を何度も写していた。`kei check compiler/cli` は 4.5 秒から 2.6 秒になった
- `kei review` が、機械で確かめられる変更を人が読む項目からさらに外すようにした（ロードマップ X17、ADR 0097）: `extern` の宣言は字句解析で判定し、コメントや文字列リテラルの中に現れる語は数えない。base で宣言済みの std の `extern` を新しく使うことと、`kei __regen` の生成物がソースから作り直したものと一致するときのその本体の変更は、機械が保証した変更に移す。CI の新しいジョブ `seed` は、base の seed から PR の seed を作り直し、1 バイトも違わなければ `kei review` に `--seed-rebuilt` を渡して、seed を承認の対象から外す。あわせて、`kei review` のコード、証明書を作るコード、base の証明書を CI に取ってくるスクリプトを変えるときは、承認（`ci`）が要るようにした
- 証明の判定が機械の速さに左右されないようにした（ロードマップ V13、ADR 0088）: Z3 への問い合わせは、実時間ではなく Z3 の資源上限（`rlimit`）で打ち切る。上限は `--timeout` の 1 ミリ秒あたり 1000（既定 1000 万）で、浮動小数点の項を含む問い合わせはその 30 倍とする。実時間の上限は `--timeout` の 10 倍で、暴走を止めるためだけに使う。`kei cert` は Z3 の版と上限を記録する（`solver_version`・`solver_rlimit`）。CI の Z3 は 5.5.0 に固定した
- 組み込みと同じ名前の関数の診断（ロードマップ D12）: `fn push(...)` のような関数には「組み込み関数の名前」という `K0205` を 1 つだけ出す。これまでは再帰と誤認して `decreases` がないという `K0215` も出し、`kei fix` が `decreases` を足そうとしていた。その名前での呼び出しにも誤りを重ねて出さない
- AI が読む指示を今の Kei に合わせた: `AGENTS.md` の例はそのままではコンパイルできなかった（未使用の import）ので直し、範囲を回すループを `for` で書いた。`kei spec` の証明パターンの範囲ループも `for` にした。`K0302` の説明（時間切れではなく資源の上限）、`kei fix` が直す範囲、`replay.status` の `not_run`、`std/hashmap` の案内を直し、MCP の `kei_review`・`kei_verify` の説明も今の動作に合わせた。`AGENTS.md` のコード片は、`kei spec` と同じくテストで証明する
- 例と文書（ロードマップ D10）: `examples/ledger.kei` の残高を `Balance` 型にし、`apply` を続けて呼べるようにした。仕様に `inout` を 2 つ取る `transfer` の例と、篩型と `if` の使い分けを足した
- 反例と診断の質（ロードマップ D9、ADR 0085）: 反例や生成した入力を実行して診断と別の行で失敗したときは、その診断を「再現した」とせず `fails_elsewhere` と示す。`Io` などを受け取りテストとして実行できない関数の反例には、実行しなかった理由を付ける。`ensures` の `&&` を項ごとに検査し、偽の項を指して、該当する `return` の行を示す。ループ内の桁あふれ・事前条件・添字には不変条件を、再帰関数には `ensures` や `lemma fn` を案内して Lean は勧めない。`"a" + (n + 1)` に `to_str` の fix を付ける
- 初回の待ち時間と長い反例の表示（ロードマップ D8、ADR 0084）: 新しい環境での最初の `kei verify` が遅いのは、Zig が C ライブラリをビルドするためだった。`kei` はその準備が要るときに標準エラーで知らせ、`install.sh` は最後にその準備を済ませる（`KEI_NO_WARM=1` で省ける）。反例の長い文字列と配列は、長さだけでなく先頭と末尾も示す
- PBT が乱数の前に小さい入力を総当たりするようにした（ロードマップ X11、ADR 0083）: 長さ 3 までの配列や `0`・`1`・`-1`・`2` などの値を、ケースの半分まで順に試す。乱数では引き当てにくい要素どうしの関係による誤りも見つかり、反例も小さくなる。`kei test` は、`requires` を満たさずに捨てた入力をケースと分けて表示する（`--json` には総当たりで試した数 `enumerated` を加えた）
- 求めた件数を試せなかった PBT を「通った」と伝えないようにした（ロードマップ X12、ADR 0081）: `kei test` は前提に合う入力が足りなかった関数を `pass` ではなく `weak` と表示し、そうした関数があれば最後の行でその数を示す（`--json` では `short`）。`kei cert` と `kei build --allow-tested` は、`weak` をテストの証拠に数えない。テストに失敗した関数は、証明の結果によらず `kei cert` で `failed` になる。`-n 0` は拒否する。`kei cert` の終了コードは証明書の `ok` と一致させた
- `kei review` の新旧比較で、ハーネスが 1 つの関数でクラッシュしても（深い再帰のスタックあふれなど）、残りの関数は比べるようにした。これまでは同じ実行に入っていた全関数が「the test harness stopped」になっていた。クラッシュした実行は関数ごとに分けてやり直し、それでも止まる関数だけを比べられなかったものとして扱う
- 再帰的な型の箱を、配列ではなく参照カウントと値だけの表現にした（ロードマップ P4、ADR 0079）: `bench/trees` の箱は 64 バイトから 32 バイトになり、C 版の約 2 倍から約 1.4 倍になった
- 生成したプログラムが、要素の大きさによらず小さなバッファを空きリストで使い回すようにした（ロードマップ P3、ADR 0078）: 2 のべき乗を割り切らない要素（24 バイトの再帰的な型の箱など）も malloc と free を呼ばなくなり、空きリストは 1 クラスあたり 8 MiB まで持つ。`bench/trees` は 24% 速くなった
- 生成する C の参照カウント操作を減らした（ロードマップ P2、ADR 0077）: `match` の束縛は、照合する値が生きていて変わらない間は借用にする。ローカル変数は最後に使う文で参照を移す（`let`・`var`・代入・`return`）。`var x = y.f` の後で `y.f` に代入し直す形では、フィールドの参照を共有せずに引き取る。要素がコンパイル時に決まる配列リテラルは、静的記憶域の不滅のバッファにする。inc は `trees` で 1,485 万から 0、`json` で 8,660 万から 2,500 万になり、命令数はそれぞれ 51%・17% 減った。`std/strmap`・`std/intmap`・`std/hashmap` の `set_add`・`set_remove` は、毎回作っていた空の表を作らなくなった
- 契約の表示（`kei spec-lock` の記録、`kei cert`・`kei review` の契約の文面）で、文字列リテラルを Kei の書き方にそろえた（ADR 0071）。これまでは Rust の `{:?}` を使っており、結合文字などが `\u{302}` のように Kei のソースにない形で表示されていた
- Rust 版フロントエンド（stage0: `src/lexer.rs`・`parser.rs`・`typeck.rs` とローダ）を撤去した（ロードマップ R6c、ADR 0070）。`KEI_STAGE0` と開発用コマンド `kei tokens`・`kei ast`・`kei core` もなくなった。`compiler/` はジェネリクスや `?` を含む言語の全機能を使って書ける。`tests/selfhost.rs` は Rust 版との比較の代わりに、Kei 製の各部品が証明済みで、リポジトリの全ファイルを読めることを確かめる
- `kei verify` が Kei 製の検証器（`compiler/verify`）で証明するようになった（`kei build`・`kei cert`・`kei export-lean`・`kei lsp` も同じ）。`kei` は検証キャッシュにない関数だけを `keifront` に渡し、コア数だけのプロセスで Z3 を動かして、判定と診断を読み戻す。結果は Rust 版と同じ。複数のパッケージをまとめて検証するときは、パッケージ間で共有される関数（キャッシュのキーが同じもの）を 1 回だけ証明するため、キャッシュを使わない `kei verify compiler/...` は約 30 秒から約 10 秒に縮んだ。義務の生成は Rust 版より速い（`compiler/check` で CPU 時間 1.9 秒、Rust 版は 2.2 秒）。関数は、大きさから見積もった手間の大きい順に小さな塊に分け、空いた `keifront` のプロセスに配る。`keifront` はプログラムを 1 回だけ読み込み、Z3 を 1 つ起動したまま使い続けるため、1 パッケージの検証も Rust 版と同じくらいの速さになった（ADR 0069）。ソルバーが決められなかった義務の Lean 4 命題も Kei 版で作る。仕様の検査（`--spec-check`、`kei cert` が記録する `determined`）も Kei 版で行う。矛盾する `requires`・自明な `ensures`・満たせない `ensures`・契約が結果を決めるかの問い合わせと、本体の変異体（Rust 版と同じ箇所・同じ変更）の証明を、`keifront` のプロセスに配る。結果は Rust 版と一致し、速さもほぼ同じ（`std/strings` で 8.2 秒、Rust 版も 8.2 秒）。安定性の測定（`--stability`）も Kei 版で行う。シードと事実の並び順の変え方を Rust 版にそろえており、生成するスクリプトは一字一句一致し、分類も同じになる。ループ不変条件の候補（ロードマップ X6）も Kei 版で確かめる。候補を作るのはこれまでどおり `kei` で、`keifront` は文字列で受け取った候補をループに加えて証明する。提示される候補は Rust 版と一致する。検証キャッシュも Kei 側に移した（R6d3）。`KEI_RUST_VERIFY=1` で Rust 版の検証器に戻せる（ADR 0068）
- **互換性のない変更**: `std/crypto`・`std/tls`・`std/x509` の秘密を `Secret<Str>` にした。`hmac`・`hkdf_extract`・`hkdf_expand`・`x25519`・`open`（平文）・`random`・ML-KEM の `dk` と共有秘密・ML-DSA の秘密鍵・TLS の鍵スケジュール・`x509.PrivateKey` の種と秘密指数が対象。秘密を受け取る引数にはこれまでどおり `Str` を渡せる。結果を公開値として使う場合は `declassify` を書く。秘密の比較は `crypto.equal` で行い、その答えも `Secret<Bool>` になった（MAC の検査は `declassify(crypto.equal(a, b))`）。`Secret` という名前の型は宣言できなくなった（ADR 0064）
- 書き方を 1 つに戻した（ロードマップ L9）: `std/net` の `now_ms`・`unix_time` を削除し、時刻は `std/time` の `monotonic_millis`・`unix_seconds` に統一した（`monotonic_millis` は `0 <= result <= 2^62` を約束する）。std/http・std/tls・examples もそれに合わせた。`U64` の比較は `<`・`<=` などの演算子に統一し、`u64_lt`・`u64_le` は書けなくした（`K0201`。`kei fix` が `a < b` に書き換える）
- 文書と実装のずれを止める（ロードマップ D6）: `docs/02-concept.md` を今の言語に合わせた（エフェクト行・`|r|` 形式のラムダ・メソッド呼び出しの `.map` をやめ、ケイパビリティ・構造化並行・`protocol` の現在の書き方と、保証レベル・`kei review`・`kei spec-lock` を反映）。`tests/docs.rs` が `docs/*.md` と README の ```` ```kei ```` のコード片をすべて `kei check` にかける（意図して不完全な片は ```` ```kei fragment ````）。ADR 0048 の `time.sleep_ms` を `time.sleep_millis` に直した
- 多義な診断コードに `reason` を付けた（ロードマップ D7）: `K0229`（スコープ・タスク・チャネルの誤用、11 種）と `K0208`（仕様とコードの取り違え、3 種）の JSON 診断に、`channel_direction`・`impure_in_spec` のような安定した `reason` を加えた。番号は変えない。一覧は `kei explain K0229` で見られる（ADR 0058）
- 検証を速くした: 両方の枝が続く `if` を 1 つの状態にまとめ（各枝の事実は条件付きにする）、前提がすでに仮定済みの含意は結論だけを加え、義務に不要な長さ・範囲や量化子の事実を刈り込む。`kei verify` に複数のパッケージを渡すと並列に読み込み、1 つの作業キューで Z3 のプロセスを使い回して検証する。`compiler/` 全体の検証（キャッシュなし）は 52 秒から 22 秒になった。`compiler/verify` にも同じ変更を移植し、引き続き Rust 版と同じ義務を出す
- `kei review` の「機械が保証した変更」を、契約が結果を決めている関数に限った。`kei cert` は関数ごとに `determined`（戻り値と `inout` の最終値が契約で 1 つに決まるか。ケイパビリティを受け取る関数は常に偽）と `calls`（パッケージ内で呼ぶ関数）を記録する。証明済みで契約が変わらない本体の変更でも、ケイパビリティを受け取るインタフェースの関数は `io_changed`、結果が決まらないものは `behavior_open`、そうした関数から届く補助関数の変更は `helper_open` として「Read these」に挙がる（ADR 0053）
- 生成する C を速くした: 構造体フィールドの配列要素への代入（`x.f[i] = v`）で毎回配列全体を複製していたのを、配列が共有されていないときはその場で書き換えるようにした。`compiler/verify` で `compiler/check` の義務を作る時間は 48 秒から 4.5 秒に縮み、Rust 版と同程度になった

### 修正
- `kei verify` と `kei build` のキャッシュが、まちがった証明を使い回すことがあった（ADR 0153）。呼び出す先の関数が、本体を変えたためにメモリ不足で必ず止まるようになっても、呼ぶ側を証明し直さなかった。鍵は検証器が作るようにし、本体から求めた事実も入れた。前の版のキャッシュは使わない。
- `match f(x).y { .. }` のように、関数の結果の一部を直接 `match` に渡すと、解放した値を読むことがあった。
- `std/os` と `std/net` に、途中に NUL バイトがある名前を渡すと、そこで切れた別の名前として扱っていた。`os.write_file(io, "a\0b", ..)` は `a` を書き換えた。いまは失敗になる。
- `os.exchange` が、前のやり取りの答えが残っているときに、渡された入力を子に送らないことがあった。
- `net.workers` が、子を起動している間に届いた終了の合図を取りこぼし、止まらないことがあった。
- `os.run` が、待っている間に合図が届くと、子の終了状態の代わりに -1 を返していた。
- `r.ps[i].xs[j] = v` のような代入が証明できないときに、場所の名前が `$place3` と出ていたのを、`r.ps[..].xs` と出すようにした
- `int`・`bool`・`str` のような名前の列挙型と、その配列を使うと、証明が「kei の不具合」（`K0302`）で止まっていたのを直した
- `for` の本体に直接書いた `let v = f(x)?` などの `?` が、証明できなかったり C コンパイラのエラーになったりしていたのを直した（`while` の本体や、`for` の中の `if` の中では動いていた）。どこからも使われないジェネリック関数に `return Ok(None)` や、ループの中の `?` があると、プログラム全体がビルドできなくなっていたのも直した
- **間違ったプログラムが証明されることがあったのを直した**: 要素の型に `where` が付いた配列（`type Nat = Int where self >= 0` の `[Nat]` など）の要素に `xs[i] = v` で代入するとき、`v` が条件を満たすことを確かめていなかった。`[Nat]` に負の数が入り、その配列を読む関数の、証明したはずの契約が破れた。0.1.0 からの不具合で、`s.xs[i] = v` や `xs[i].ys[j] = v` でも起きた。これからは、条件を満たすと証明できない代入を `K0301`（element of `xs` satisfies its type）で拒む。`kei build --no-verify` と `kei test` が実行時に行う検査も、同じ所と `push` で抜けていたので加えた
- `spec fn` の本体で `return None` や、最初の腕が `None`・`[]` の `match` が「型が決まらない」となっていたのを直した（ロードマップ D16）。`let _ = f(x)`・`for _ in 0..n`・`Node(_, v, _)` の `_` は、名前ではなく使わない値の印にした（ADR 0127）。何度でも書け、その値を読むと `K0201` になる。反例の `enum` の値は、`std/core.Some<Int>(3)` ではなく `Some(3)` と、プログラムと同じ形で表示する。
- `kei test` が、正しい関数を失敗にしたり、1 つの入力のせいで関数の結果を失ったりしていたのを直した（ロードマップ D15、ADR 0120）: 契約の計算が 64 ビットに収まらない入力は、失敗にも成功にも数えない。型の `where` を満たさない入力では動かさない。終わらない入力（1 件で CPU 時間 2 秒、スタック 64 MiB、配列か文字列 1 つにつき 256 MiB まで）は、それだけを飛ばして続ける。数と、終わらなかった入力の例を表示する。1 件に時間のかかる関数は、1,000 件までなら合わせて 10 秒でやめる。`std/` と `compiler/` で、途中で打ち切られて `tested` にならなかった関数は、24 個から 0 になった。`kei verify` が反例を動かすときも同じである
- 契約や `spec fn` が計算の途中で作った配列や文字列を、解放していなかったのを直した。証明を消していないプログラム（`--no-verify` と `kei test`）で、契約を計算するたびにメモリが増え、何 GB にもなることがあった
- AI ベンチの採点が、関数リテラルを使う課題（38・39・40）の正しい答えを落とすことがあったのを直した。リテラルの名前は行と桁で決まるので、前に補助関数を足すだけで「与えた定義が変わった」と判定していた。テストが 5 秒で打ち切られて `proved` にとどまる参照解（08）より、水準の高い答えも落としていた
- 検証器: `where` のある型を含む値から再帰する `spec fn` が作った文字列や配列を、補題に渡せないことがあったのを直した（ADR 0105）。たとえば `[Byte]` やランレングス圧縮の `[Run]` を文字列に戻す `spec fn` の値を、連結の結合律の補題に渡すと、値が型に収まることを証明できず `K0302` になった
- `std/os` の `exchange` が、子プロセスの長い返事を受け取るのに、長さの 2 乗に比例する時間をかけていたのを直した: 続きを読むたびに、返事の終わりの行を先頭から探し直していた。テストハーネスの出力をこれで受け取る `kei review` は、大きな変更で 1 分以上かかることがあった
- 名前の付け方によって、ビルドできなくなったり、プログラムの意味が変わったりすることがあった（ロードマップ D14、ADR 0103）。`__place` で始まる変数に構造体の配列のフィールドを入れると、証明済みの契約が実行時に成り立たないことがあった（健全性の誤り）。変数 `result`、フィールド `int`・`default`・`NULL`、型と同じ名前の関数などは、検査と証明が通るのに C のコンパイルで失敗した（`K0501`）。`std/arrays` を使うプログラムで `f` という関数や `T` という型を宣言すると、標準ライブラリの中でエラーになった。コンパイラが作る名前には利用者が書けない `$` を入れ、生成する C の名前は種類ごとに分けた。`ensures` が `result` を使う関数の引数には、`result` と名付けられない（`K0205`）。`Option<Int>` などを受け取る関数の反例も、再実行して確かめられるようになった。`kei test` は、総称関数を他のパッケージの型で使ったもの（`show_all<Option<Int>>` など）も試す。`kei.spec` で凍結した `example`・`property` の本体に `for` か `x.f[i] = v` があると、記録の作り直しが要る（`K0604`）。本体を動かしただけで記録と食い違う誤りを直したためである
- 契約の凍結（`kei.spec`、ADR 0042）が、契約の使う定義の一部を凍結していなかった。モジュールのパスに `-` があるとき（`example.com/my-app`）のほかのパッケージの定義、型引数が配列のジェネリック（`Held<[Int]>`・`fits<[Int]>`）の定義、チャネルで受け渡す型（`Recv<Msg>` の `Msg`）が抜けていて、これらを変えても `K0604` にならなかった。当てはまるパッケージでは、今の記録に足りない項目が `K0604` で示されるので、内容を確かめて `kei spec-lock` を実行し直す
- 検証器: 文字列を `<`・`<=`・`>`・`>=` で比べるプログラムで、正しくない契約が「証明済み」になることがあった（健全性の誤り、ADR 0104）。文字列の順序を定める公理が、Z3 の中にだけある「長さが負の文字列」についても述べていて、自分自身と矛盾していたためである。再帰する `spec fn` の中で文字列を比べていると、そのプログラムのほかの関数も影響を受けた。公理が、長さが 0 以上の文字列についてだけ述べるようにした。文字列を持つ型の並べ替え（`std/arrays` の `sort`）のように、正しい契約なのに矛盾のせいで証明済みになっていたものは、公理に事実を 1 つ足して、正しく証明できるようにした。`F64` を持つ再帰型の `==` にも同じ種類の誤りがあり、あわせて直した。これまで証明済みだった関数が、この版で「決められない」（`K0302`）になったときは、契約かループの不変条件が足りない。`std/` と `compiler/` では 2 つの関数がこれに当たり、不変条件を書き足した
- 検証器: 値を返す関数に `result` という名前の引数があると、その関数を呼ぶプログラムで、正しくない契約が「証明済み」になることがあった（健全性の誤り）。検証器の中で、関数の本体に出てくる引数の `result` が戻り値に置き換わり、`inc(x) == inc(x) + 1` のような矛盾した事実になっていたためである。戻り値を指す `result` は、`ensures` の中だけで使うようにした。あわせて、`ensures` を持つ関数の引数には `result` という名前を付けられないようにした（`K0205`）
- 検証器: 仕様の中で関数を使うと、正しくない契約が「証明済み」になることがあった（健全性の誤り、ADR 0105）。関数について証明したこと（戻り値が型に収まることと `ensures`）を、証明した範囲の外でも使っていたためである。仕様の整数には上限がないので、`assert max_of(x + 1, 0) >= 0` のように、64 ビットに収まらない引数にも関数を適用できる。この `assert` を書くと、`x + 1` があふれないことまで証明できた。証明したことは、引数がその型の値で、`requires` を満たすところでだけ使うようにした。配列や文字列を長くする関数の `ensures` は、`assert` や補題の中では使わない（メモリが足りずに必ず止まる関数を `assert` で使うと、何でも証明できた）。証明している途中の関数自身の契約と、引数の型の外では止まらない再帰の `spec fn` の定義にも同じ種類の誤りがあり、あわせて直した。自分自身を呼ぶ契約は誤り（`K0215`）になる
- 補題（`lemma fn`）は、64 ビットの値ではなく数学の値について述べるようにした（ADR 0105）。`Int` の引数は任意の整数で、本体の計算はあふれない。これまでは、64 ビットに収まるとは限らない `spec fn` の値を渡しても確かめず、正しくない契約を証明できた。補題の中でタスクを始めることはできなくなった（`K0213`）
- 取り消されるかもしれないタスクを待つ関数は、仕様（`K0208`）と関数値（`K0227`）では使えないようにした（ADR 0105）。同じ引数でも、タスクが取り消される前に始まったかどうかで違う値を返すことがあるためである。これまでは、そういう関数を呼ぶだけの 1 行の関数が引数で決まる 1 つの値とみなされ、`once(n) + once(n)` は偶数だ、といった正しくない契約を証明できた
- 検証器: 取り消されて始まらなかったタスクについても、タスクの関数の `ensures` を `await` の後で使っていたのを直した（健全性の誤り、ADR 0105）。必ず止まる関数をタスクにして取り消すと、何でも証明できた。`ensures` は、`t.await` が `Some(v)` のときの `v` について使う。あわせて、`if` の後で始めたタスクを待つと、もう一方の枝での引数についての `ensures` を使い、正しい契約を証明できないことがあったのを直した
- 検証器: ソルバーがエラーを出した後の答えを信じていたため、偽の契約が「証明済み」になることがあったのを直した（健全性の誤り、ADR 0110）。起きるのは、再帰する `spec fn` か再帰型の `where` に 32 バイトを超える文字列リテラルがあるときと、前提がとても多い関数で、計算量の上限に途中で達したときである。エラーの後の答えは使わず、残りの義務を 1 つずつ尋ね直す。`kei` が誤った式を渡したときは、`K0302` にエラーの内容を表示し、`kei` の不具合だと伝える
- 検証器: `forall`・`exists`・再帰する `spec fn`・再帰型の `where` の中で適用した `opaque spec fn` は、`reveal` しても定義が伝わらず、正しい契約が証明できなかった。どの引数についても定義が伝わるように直した（ADR 0036）
- `kei review` が見落としていた変更を、人が読む項目に出すようにした（ロードマップ X17、ADR 0098）: これまでは変更前後の証明書を比べていたので、証明書に載らない変更が「変更なし」や「機械が保証した変更」になり、`trust` で通ることがあった。型の定義、引数の入れ替え、`pub` の有無、使われていない総称関数、値として渡すだけの関数、`property`・`example` の削除、`main`、`kei.mod` などの変更である。何が変わったかはソースの宣言ごとに調べ、証明書からは、どこまで確かめたかだけを読むようにした。変わった宣言を漏らさないことと、人が読むべき変更が必ず読む項目に入ることは、契約として証明した。公開の契約に加えて、その意味を決めている定義や型の変更と、公開の宣言・`property`・`example` の削除にも承認（`public_contract`）が要る。新旧の本体を同じ入力で比べる実行は、読み込みから両方を同時に進めるので、`compiler/cli` の関数 1 つの変更なら約 12 秒が約 9 秒になる。`kei cert` は、チャネルの端を受け取る関数を、契約が結果を決めている関数（`determined`）に数えない
- 性質テストのハーネスが、作った入力と、関数が返した値のメモリを返すようにした（`kei test`・`kei cert`・`kei review`）。大きな構造体を受け取る関数が多いパッケージでは、テストの途中でメモリが足りなくなり、証明書を作れないことがあった。`compiler/cli` の 905 個の関数で使うメモリは、12 GB を超えていたのが約 200 MB になった
- 除数が変数の `%` を含む証明が遅かったのを直した（ADR 0095）: 検証器は `%` を SMT の `mod` で、`/` を `div` で直接表す。これまでは `a % b` を `a - b * (a / b)` に展開していたので、最大公約数のように、再帰する `spec fn` の中で `x % y` を使うと、証明に数分かかることがあった。また、契約の中の 0 による剰余は、値が決まらないものとして扱う（これまでは `a % 0 == a` を証明できた）
- `compiler/check` と `compiler/gen` の PBT のハーネスが異常終了していた（CI が証明書のエラーを捨てていたため、気づかなかった）。循環した入力で深く再帰していた `mentions`・`base_f`・`has_rc_f` を、スタックと手数の上限でたどる形にし、`seed_targets` の引数の数に上限を設けた
- 検証器が関数の一部を扱えずに途中で止まったとき、その関数を「証明済み」と報告することがあった。止まった関数は、ほかの義務がすべて証明できても「決められない」（`K0302`）とし、止まった理由を示す
- 配列・構造体・文字列を引数に取る関数の反例を、実行していないのに「生成した入力では壊れなかった、証明に事実が足りないかもしれない」と案内していた。反例を実行できなかったときは、そのこと（`replay.status` が `not_run`）を示すようにした
- `install.sh` が `TMPDIR` を使い、アーカイブを展開先の隣に展開するようにした（小さな tmpfs で容量が足りなくなっていた）。root で実行したときに tar が所有者を変えようとして失敗しないよう、`--no-same-owner` を付けた
- F64 の掛け算と足し算が、C コンパイラによって融合積和（FMA）にまとめられることがあった。FMA を持つ CPU 向けのビルドや定数の畳み込みで、結果が仕様（演算ごとに丸める）と変わり、証明と実行がずれていた。生成した C を `-ffp-contract=off` でコンパイルするようにした
- `kei test`: 引数の名前が C の予約語（`default` など）の関数があると、PBT ハーネスの C がコンパイルできなかった（`std/http` で起きていた）。また、`--seed` に 10^17 以上を渡すと、ハーネスの乱数の種が -1 になっていた
- 複数のスレッドが同時に `os.start` で子プロセスを起動すると、パイプの端がほかの子プロセスに受け継がれ、`os.stop` が子プロセスの終わりを待ち続けることがあった。パイプを作るときから close-on-exec にした（Linux では `pipe2`）
- 検証器: Z3 の `smt.mbqi` と `smt.array.extensional` は `(reset)` のあとも残るため、厳密パスの問い合わせは、同じ Z3 プロセスで直前に何を解いたかによって設定が変わっていた。そのため、同じ義務が先に検証した関数によって証明されたり不明になったりしていた。どのスクリプトでも 2 つの設定を明示するようにし、厳密パスでは MBQI をオン、配列の外延性をオフにする（外延性を外すと理論は弱くなるので `unsat` は健全なまま。これまでの判定はすべて変わらない）
- 検証器: `opaque spec fn` の適用に対して戻り値の型の事実（`Int` なら 64 ビットの範囲）を仮定していたが、`spec fn` の本体は数学的な式として扱われ、その型に収まるかは検査されない。型に収まらない値を返す関数を `reveal` すると仮定と定義が矛盾し、以降の義務がすべて空虚に証明された（偽の `ensures` が通った）。展開される `spec fn` と同じく、`opaque spec fn` の適用でも戻り値の型の事実を仮定しないようにした
- zig cc の `-O2` が、契約の中の文字列添字を含む量化子ループを誤ってコンパイルし、正しいプログラムの実行時検査が範囲外で失敗することがあった。配列と同じく、契約の中の文字列の読み取りをインライン化しない関数で行うようにした
- 検証器: 配列の型が要素について述べる事実を、長さ未満の添字に限った。篩型を要素に持つ配列に `[]` を入れる（`var a: [Pos] = []`）と、空の配列なのに証明できなかった。篩型を含む構造体・列挙型を要素に持つ配列の `[]` も証明できるようになった。あわせて健全性の穴を 2 つ塞いだ。1 つは、空の `[Never]` のように、要素型を満たす値がない配列を受け取る関数で、偽の事後条件が証明できたこと。もう 1 つは、仕様の中で組み立てた再帰型の配列（`[Leaf(0)][0]`）を読むと、型に合わない値についての誤った事実が関数の前提に入ったことである
- 検証器: 仕様の中で配列や文字列の長さを超えた添字を読むと、配列を作ったときの埋め値が見えていた（`ensures result[1] == 3` が要素 1 つの `[3]` で証明され、`kei test` では範囲外で失敗した）。`requires`・`ensures`・`invariant`・`assert` と `spec fn` の本体で読む添字と `substr` の範囲に、範囲内であることの義務（specification reads within bounds）を加えた。`&&`・`==>`・`||`・`if`・`match` と量化子の範囲が、コードと同じく前提になる。仕様の中の関数呼び出しには、その `requires` と引数の型も義務にした（`assert` の中も同じ）。篩型の述語も範囲内で読む必要がある。`std/strmap` の `hash_upto` は長さを超える `i` に 0 を返すようにした（ADR 0060）
- 検証器: 同じ関数で続けて書いた 2 つの `match` が同じ名前を束縛すると、2 つ目の腕が 1 つ目の値を見ていた（`assert` が誤って証明された）。腕ごとに束縛し直すようにした

## [0.3.0] - 2026-12-14

### 追加
- 制約付きジェネリクス（ロードマップ L7）: 型パラメータに `Eq`（コードの中の `==`・`!=`）と `Ord`（`<`・`<=`・`>`・`>=` と `Eq`）を `fn larger<T: Ord>(a: T, b: T) -> T`、`<T: Ord + Eq>` のように書ける。制約はユーザーが実装するものではなく型の構造から決まる。`Int`・`F64`・`Bool`（`false < true`）・`Str`（バイト列の辞書順）・`U64`（符号なし）とその篩型は両方を満たし、構造体・列挙型は部品がすべて満たせば `Eq` を、`struct Version: Ord { .. }` と宣言すればフィールドの宣言順（列挙型はバリアントの宣言順、次にペイロード）の `Ord` を持つ。配列・関数値・再帰型はどちらも持たない。制約のない型パラメータの比較は K0237、制約を満たさない型は K0238、制約の書き方の誤りは K0239。コードの中で構造体・列挙型を `==` で、`U64` を `<` で比べられるようになった。`std/arrays` に `sort`・`sort_by_key` と仕様 `sorted_by`・`is_permutation`（要素ごとの出現回数で定義、opaque）・`occurrences` を加え、`sort` と `sort_by_key` は結果が整列済みで置換であることをインスタンスごとに証明する。`sorted` はジェネリックになった。検証器に `Str` の順序を加え、証明だけを目的とする最初のパスでは `str_canon` と `Bool` の引数を持つ再帰 `spec fn` を定義式の公理で与えるようにした（ADR 0052）

### 修正
- リリースのワークフロー: x86_64 macOS の配布物を、廃止された `macos-13` ではなく `macos-15-intel` でビルドするようにした。また、配布物を下書きのリリースに添付してから公開するようにした（このリポジトリは不変リリースのため、公開後には添付できない）

## [0.2.0] - 2026-12-14

このタグのリリースには配布物がありません（リリースのワークフローが公開後に添付しようとし、不変リリースに拒否されたため）。配布物が必要な場合は、0.2.0 の内容をすべて含む 0.3.0 を使ってください。

### 追加
- 軽量タスク（ロードマップ C3c、C3 完了）: ケイパビリティを受け取るタスクを、専用の OS スレッドではなく、CPU の数だけのスケジューラ上の軽量タスクとして動かす（x86-64 と AArch64。ほかは従来どおり専用スレッド）。ソケットの準備・`net.recv_wait`・`time.sleep_millis`・チャネル・`select`・スコープの待ちでは、スレッドを眠らせずタスクだけを止め、ソケットはスケジューラの epoll / kqueue にエッジトリガーで登録する。CPU の数は `taskset` やコンテナの制限に従い、`net.workers` のワーカーで分け合う。`examples/webserver` を 1 接続 1 タスクで書き直し、hey 64 並列で `http.serve` と同等の性能になった（ADR 0048）
- インストール体験（ロードマップ D5）: リリースの配布物に、`kei` が使う Z3（5.5.0）と Zig（0.17.1）を同梱した（`bin/kei`・`libexec/kei/`・`licenses/`）。どちらも PyPI の wheel から取り、PyPI が公開する SHA-256 で確かめる（`tools/package.py`）。`kei` は `KEI_Z3`・`KEI_CC` がなければ、自分の隣の Z3 と Zig を PATH のものより先に使う。証明書の `solver` には、同梱の Z3 を `z3 (bundled)` と記録する（インストール先のパスを残さない）。`install.sh` は OS と CPU に合った配布物を取得して SHA-256 を確かめ、`~/.kei/install` に展開し、`~/.local/bin/kei` にリンクする（`KEI_INSTALL`・`KEI_BIN`・`KEI_VERSION`・`KEI_ARCHIVE`）。CI は配布物を素の `ubuntu:24.04` コンテナと PATH を絞った macOS でインストールし、`examples/hello.kei` の実行と `examples/verified.kei` の証明を確かめる。リリースには Homebrew の formula `kei.rb` を添付する（ADR 0051）
- `kei doc` とチュートリアル（ロードマップ D4）: `kei doc [PATH...] [--html] [--private] [-o DIR [--check]]` がパッケージの API ページを Markdown か HTML で生成する。各宣言は書かれたとおりに示し（関数は本体の手前まで、つまりシグネチャと契約、型・`spec fn`・本体が `return` 1 つの関数・プロトコルは全体）、直前の `//` コメントを説明に、ファイル先頭のコメントをパッケージの説明にする。`std` で標準ライブラリ、`--private` で `pub` でない宣言も含め、`-o DIR` では索引（`README.md` か `index.html`）も書く。`--check` は DIR のページが最新かを確かめる。ページは Kei 製の `compiler/doc`（全関数を証明済み）が作る。標準ライブラリの API を `docs/api` に追加。Kei を 20 本の短いプログラムで学ぶ `docs/by-example`（Kei by Example）を追加し、各プログラムが `--strict` で証明され、末尾の `// Output:` どおりに出力することをテストする（ADR 0049）
- extern の契約テスト（ロードマップ V9）: `kei test` と `kei cert` が、外の世界を変えない `extern fn`（ケイパビリティなし、または `Rand`・`Clock` を読むだけのもの）を、import した std のものも含めて PBT で呼び、C の実装が `ensures` を満たし、`requires` を満たす入力で止まらないことを確かめる。`requires` が `Str` の長さを固定していれば、その長さの入力を生成する。証明書の `trusted_externs` は `{"name", "evidence"}` の列になり、証拠は `tested(件数, seed)`・`failed: ...`・`untested: 理由` のいずれか。失敗があると `kei test` は失敗し、証明書の `ok` は偽になる。`kei cert --diff`・`kei review` は古い形式の証明書も読める。導入時に見つかった問題として、`std/crypto` の extern 8 つ（ChaCha20-Poly1305 の seal、X25519、Ed25519、ML-KEM-768）の `requires` に、C 側が要求する鍵・nonce・シード・暗号文の長さを加えた（ADR 0046）
- Lean 4 エクスポート（ロードマップ V6）: `kei export-lean [path]` が、ソルバーが決められなかった義務（`K0302`）のうち整数と真偽値の断片（`+ - *`、0 でないリテラルによる除算と剰余、比較、論理結合子、`if`）で正確に書けるものを、Lean 4 の Lake プロジェクト（パッケージは `lean/`、単一ファイルは `lean-NAME/`）に定理として書き出す。定理名は関数・義務の種類・命題のハッシュから作る。`Proofs.lean` に証明を書くと、`kei verify`・`kei build`・`kei cert` が Lean（`KEI_LEAN` か PATH の `lake`）で検査し、受け入れた義務を証明済みに数える（出力の `lean`）。検査は、`Proofs.lean` が `KeiObligations` 以外を import せず構文の追加・メタプログラム・`axiom`・属性・`set_option` を使わないことを確かめてから、Kei がいま作った命題と一緒に隔離したディレクトリで `lake build` し、`leanchecker` でカーネルに通し直し、定理ごとに命題との一致と標準の 3 つの公理だけへの依存を確かめる。受け入れなかった定理と検査できなかったプロジェクトは `K0307`。証明書の水準に `proved(lean)`・`proved(lean)+tested` を加え（`proved` の下、`kei cert --diff` は proved からの変化を低下として報告）、`trusted_base` に Lean を加える。診断の `K0302` には書き出せる場合に `lean`（定理名と命題）を付ける。例は `tests/lean/cube.kei`（ADR 0044）
- 1 接続 1 タスクの HTTP サーバー（ロードマップ C3b）: `http.listen`・`http.accept`・`http.receive`・`http.send`・`http.close` を追加。接続ごとのタスクは、`http.serve` と同じ証明済みの状態遷移（上限・タイムアウト・keep-alive・HTTPS）を使いながら、ブロッキング風に書ける。`net.recv_wait`（読み取り自体で待つ）と `net.accepted_conns` を追加し、std/net のシステムコールをロックの外に出した（記述子ごとに進行中の呼び出しを数え、最後の呼び出しが終わるまで閉じない）。例は `tests/httptask`（ADR 0047）
- タスク内の I/O（ロードマップ C3 の前半）: タスクの関数が `Net`・`Clock` などのケイパビリティを受け取れるようになった（`inout` は引き続き不可）。そのようなタスクは専用のスレッドで走る。`s.spawn(f, x)` を文として書くと、ハンドルのないタスクになる（`f` は値を返さない）。スコープは本体の終わりで、そのタスクがすべて終わるまで待つ。std/net のハンドル表とポーラーをスレッド安全にし、`net.accept_ready` を追加。1 接続 1 タスクのエコーサーバー（`tests/tasknet`）を追加（ADR 0045）
- ループ不変条件の候補提示（ロードマップ X6）: `kei verify` がループを含む関数を証明できないとき、候補を診断に添える。候補は変数・`len`・定数の間の上下関係、定数倍、配列や文字列の先頭・末尾部分についての `forall`/`exists`、ループが書き込んだ部分、ループの上限をカウンタに置き換えた `ensures` から作る。反例の再実行と並べて走らせる別のハーネスでループ先頭の状態を集め、それに反する候補を捨て、残りを Houdini 方式で検証器にかけて成り立つものだけを残し、外せるものを外す。関数が証明できるようになるか失敗が減るときだけ、`--json` の `suggestion`（`invariants`・`proves`・前後の失敗の数）とテキストで示し、証明できるようになるときは `decreases` の前に `invariant` 行を挿入する `fix` を付ける（`kei fix` では適用しない）。`--no-suggest` で止められる。examples/ の 10 関数で不変条件を外すと 10 関数すべてで証明を取り戻す候補が出る（`tests/infer.rs`、ADR 0043）
- 仕様の凍結 `kei spec-lock`（ロードマップ X5）: 公開関数の契約（引数の名前・`inout`・型、`requires`・`ensures`、本体が `return` 1 つならその本体）、公開の `spec fn` と型、すべての `property` と `example`、プロトコルと actor のビュー、そしてそれらが名指す定義と型（private なもの、import したものも推移的に）を `kei.spec`（単一ファイルは `NAME.spec`）に記録する。記録がある間は、パッケージを読み込むすべてのコマンドと LSP が型検査の直後に記録と比べ、食い違いがあれば記録と現在の本文を並べた `K0604` で止まる。読めない記録や、凍結したパッケージのファイルを 1 つだけ指定した場合も `K0604`。`decreases`・private な補助関数・補題・ループ不変条件は凍結しない。凍結の更新は人が `kei spec-lock` を実行し直して行い（受け入れた変更を一覧にする）、MCP には提供しない。証明書に `spec_lock`（記録のパスとハッシュ）を加え、`kei cert --diff` は記録の削除で失敗し、`kei review` は記録の変更を常に「Read these」に挙げる。MCP の `kei_build` はソースや記録を上書きする出力先を拒む。`bench/ai/score.py --frozen` は記録だけで契約を守らせて採点する。ハッシュの計算で、文字列リテラルの中の `@数字` を位置の印として消していた不具合を直した（ADR 0042）
- AI 向けベンチ（ロードマップ X4）: `bench/ai/tasks/` に、契約だけを渡して実装と証明を書かせる課題 50 問（配列・文字列・構造体と列挙型・再帰と再帰データ・関数値を使う std・構造化並行・固定幅整数）を参照解つきで追加し、すべて `kei verify --strict` で証明。`bench/ai/score.py` は参照解からプロンプト（契約のある `pub fn` の本体・private な関数・補題を消したもの）を作り、答えを `kei cert --strict` の証明書で採点する。課題の関数が同じシグネチャ・`requires`・`ensures` のまま参照解と同じ水準に達し、与えた定義が変わらず、エスケープ・仮定・`extern` がないときだけ合格（`decreases` の追加は許す）。Claude Sonnet 5.5 による 10 問のパイロットの結果を `bench/ai/results/` に記録（10 問すべて合格）（ADR 0041）
- `actor implements` と状態付きテスト（ロードマップ V8）: `actor A implements P { var ... refines { x: 式, ... } action a(引数) { ... } invariant 名前: 式 }` でプロトコル `P` を独自の状態で実装する。`refines` は actor の各状態が当たる `P` の状態（ビュー）を与え、action は `P` の action と同じ名前・同じ引数で書く（合わなければ K0235）。`kei verify` は各 action が、actor の不変条件と、ビューが `P` の不変条件を満たし `P` の action を実行できることを仮定して、actor の不変条件を保ち、ビューを `P` の action と同じように変えることを証明する（`P` の action の本体を古いビューで記号実行し、状態変数ごとに比べる）。初期状態のビューが `P` の初期状態であることも証明する。`kei check-protocol`・`kei test`・`kei cert` は `P` が許す action の列をランダムに作り（既定で最大 20 手を 10000 本、`--sequences`・`--steps`・`--seed`）、`P` と actor に並べて流してビューを比べ、食い違いや action の失敗を縮めた列と食い違う変数で報告する（K0236）。証明書に `actors` を追加。`examples/twophase.kei` に別のデータ表現の実装 `Cluster` と、バグ版 `tests/protocol/actor_bug.kei` を追加。プロトコルと actor の誤り（K0231・K0235）がある間は、生成された関数の型検査をしない（ADR 0040）
- `protocol` と有界モデル検査（ロードマップ V7）: `protocol P { var x: T = 初期値 ... action a(i in lo..hi) requires ガード { ... } invariant 名前: 式 }` で状態機械を書く。`kei check-protocol [path] [--depth N] [--max-states N]` が初期状態から幅優先で状態を探索し（既定は深さ 10）、不変条件の違反と action の失敗を最短の反例列付きで報告する（K0232）。一度も実行されない action はエラー（K0233）、ガードを外しても不変条件が破れない action は警告（K0234）。action の引数は範囲・`Bool`・フィールドのない列挙型に限る（K0231）。プロトコルは状態の構造体・初期状態の関数・action ごとの関数・不変条件ごとの `spec fn` に展開されるため、action は `kei verify` で証明される。`kei test` と `kei cert` もプロトコルを探索し、証明書に状態数・深さ・全状態を調べたか・action ごとの実行回数・変異の検出数を記録する。MCP ツール `kei_check_protocol` を追加。例題は TLA+ の TwoPhase を書き写した `examples/twophase.kei`（288 状態）と、不変条件ごとのバグ版（`tests/protocol`）（ADR 0039）
- 受け入れ例 `example`（ロードマップ X7）: `example 名前 { ... }` で要求の具体例を契約の隣に書く。本体は入力を作って関数を呼び、結果を `assert` する（呼び出しと `assert` がなければ K0230）。`kei verify` は呼び出した関数の契約だけから `assert` が導けることを証明し、失敗した場合は「例が契約と矛盾する」か「契約がこの結果を決めていない」かを区別して、例を実行した結果（コードが例と一致するか）を添える。`kei test` は各例を 1 回実行し、証明されていない例があると `kei build` は失敗する。`kei cert` は関数ごとに、その関数を呼ぶ例の数 `examples` を記録する。`examples/bank.kei` に引き出し・振替と例 5 つを追加。引数のない関数の PBT は 1 回だけ実行するようにした（ADR 0038）
- `kei spec`（ロードマップ X3）: モデルが一度に読める英語の言語仕様と、証明が通る書き方のパターン集（ループ不変条件、オーバーフローの回避、配列の構築、`inout`、文字列の走査、再帰と補題、opaque、`Result` と `?`、Map の不変条件、純粋な核と I/O の殻、関数値）を出力する。仕様は `kei` に埋め込まれ、`--json` で本文とパターンを分けて返す。MCP リソース `kei://spec` を追加し、`kei spec --skill` でエージェント用の skill を出力する。コード片はすべて `kei verify --strict` で証明されることと、キーワード・診断コード・std パッケージの網羅をテストで確かめる。K0208・K0213 の説明に `lemma fn` を加えた（ADR 0037）
- `select`（ロードマップ C2 の後半）: `select { let v = rx.recv() => { ... } tx.send(x) => { ... } after_millis(clock, ms) => { ... } }` で、先に進める腕を 1 つ選んで実行する（複数なら乱数で選ぶ）。`after_millis` は `Clock` を受け取り、1 つまで、待ち時間は 0 以上が証明義務。送る値は待つ前にすべて作るので、その式でチャネルやタスクを使うのは K0229。検証器は非決定的な分岐として腕ごとに検証する。時間制限のない `select` はデッドロック検出（終了状態 105）に加わる。例は `tests/chan/select.kei`（ADR 0034）
- モジュラ検証（ロードマップ V5）: `opaque spec fn` は定義を検証器から隠し、呼び出しを名前だけの値として扱う。関数本体の `reveal 名前` より後では、その関数の中の適用のそれぞれに定義の等式を事実として加える（量化子は使わない）。隠した定義のせいで証明できない義務には、足すべき `reveal` をヒントで示す。`lemma fn` は値を受け取って何も返さない証明用の関数で、本体を検証し、文として呼ぶと `requires` が義務に、`ensures` が以後の事実になる（`decreases` 付きの再帰で帰納法を書ける）。補題と `reveal` は C を生成する前に取り除く。検証の出力と `kei cert` では種類を `lemma` と表示し、`kei build` が実行時チェックを消す条件に補題の証明も含める。量化子のトリガ指定は加えない。`parse.primary` を式の種類ごとに分け、証明を 1.76 秒から約 0.25 秒にした（ADR 0036）
- `kei lsp`（ロードマップ D3）: 標準入出力の言語サーバー。ファイルを開いたときと保存したときに、パッケージ（`kei.mod` の下でなければファイル単体）を `kei verify` と同じ処理で検証し、反例と実行確認の結果を含む診断を送る。関数のホバーで契約と証明の状態を、定義へ移動で関数・型・構造体・列挙型・バリアントとローカルの束縛の宣言を示し、`kei fix` の修正案をクイックフィックスとして出す。VS Code 拡張（構文の色分けと LSP クライアント）を `editors/vscode` に追加（ADR 0035）
- チャネル（ロードマップ C2 の前半）: `let ch: Chan<T> = s.channel(n)` でスコープに容量 `n` のチャネルを作り、タスクは端を `Send<T>`・`Recv<T>` 型の引数で受け取る。`send(v)` は `Bool`（受け手がいなくなると `false`）、`recv()` は `Option<T>`（送り手のタスクがすべて返り、空になると `None`）を返す。送るのはタスクだけで、`close` はない。端はケイパビリティとして扱い、束縛し直す・返す・構造体に入れる・仕様に書くのは K0209・K0229。チャネルを作れるのはケイパビリティを受け取る関数だけ（K0218）。検証器は送る値が `T` を満たすことと容量が 1 以上であることを証明し、受け取る値は `T` の任意の値として扱う。端を持つタスクは専用のスレッドで走り、待ちの循環は `kei: deadlock` を表示して終了状態 105 で止める。生産者・消費者、パイプライン、ワーカープールの例（`tests/chan`）と、FIFO 性・容量をランダムな構成で確かめるランタイムのテストを追加（ADR 0034）
- `F64`（ロードマップ L5c）: 有限の IEEE 754 倍精度浮動小数点数を組み込みの型として追加。`NaN` と `±Infinity` は値に含まず、`+ - * /` の結果が有限であることを証明義務にする（0 による除算とあふれは反例付きの K0301）。`==` は IEEE 754 の等しさで同値関係になり、`%` はない。リテラルは `2.0`・`1.0e-9` の形で、丸めると無限大になるリテラルは K0102。`Int` と混ぜると K0202 になり、変換の関数をヒントで示す。組み込み関数 `f64_from`・`f64_to_int`（範囲は証明義務）・`f64_floor`・`f64_ceil`・`f64_abs`・`f64_sqrt`（`0.0 <= x` が証明義務）を追加し、`F64` の篩型も書ける。検証器は Z3 の浮動小数点の理論で丸めまで正確に表し、`println` と反例は読み直すと同じ値になる最短の桁で表示する（ADR 0033）
- パス・ファイル・時刻・乱数（ロードマップ S2）。`std/path`: `clean`・`join`・`join_all`・`split`・`base`・`dir`・`ext`・`is_abs`・`local`（`..` で外に出ないパスだけを `LocalPath` として返す）。`clean` は「結果は常に正規形（`is_clean`）」と「正規形の入力はそのまま返る」を証明しており、冪等性はこの 2 つから導ける。`std/fs`: `read`・`write`・`append`・`stat`・`is_file`・`is_dir`・`mkdir`・`mkdir_all`・`remove`・`rename`・`list`・`describe`。どれも `Fs` を受け取って `Result` を返し、失敗は操作・パス・`ErrorKind`・OS のメッセージを持つ `fs.Error` になる。空のパスと NUL を含むパスは OS に渡す前に拒否する。`std/time`: `unix_seconds`・`unix_millis`・`monotonic_millis`・`sleep_millis`（`Clock`）、`utc`・`unix_of`・`weekday`・`format`・`parse`（RFC 3339 を厳格に解析）。`std/rand`: `bytes`・`below`・`range`・`shuffle`（`Rand`、OS の暗号論的乱数のみ）。Go の `path`・`time` との突き合わせテスト（`tests/stdref`）と、それらを使う `examples/du` を追加（ADR 0032）
- `U64`（ロードマップ L5b）: 64 ビットの符号なし整数を、ビット列（2^63 以上は負の `Int`）として `std/core` に追加。`Int` と並ぶ基底型で、混ぜると K0202 になり変換の関数をヒントで示す。`==` は使え、`U64` の篩型も書ける。組み込み関数 `u64_from`・`u64_to_int`（範囲は証明義務）・`u64_of`・`u64_hi`・`u64_lo`・`u64_lt`・`u64_le` を追加し、ラップとビット演算の組み込み関数が `U64` を受け付ける。`U64` で書いた SHA-512（`tests/fixed/sha512.kei`）を証明済み（ADR 0030）
- 構造化並行（ロードマップ C1）: `scope s { ... }` ブロックと `s.spawn(f, 引数...)`・`t.await`・`s.cancel()`。タスクは純粋な名前付き関数に限り、引数は spawn の時点でタスクに移し、共有されていれば深く複製するため、参照カウントは非原子のままでデータ競合が起きない。タスクはスコープの外に出られず（束縛以外での使用、`var` での束縛は K0229）、ブロックを抜ける前に必ず待つ。`Err` を返したタスクと `cancel` は未開始のタスクを取り消し、取り消しがありうるタスクの `await` は `Option<R>` を返す。検証器は `spawn` を通常の呼び出しとして扱い、PBT はタスクをその場で実行する。ランタイムは pthread のスレッドプール（Windows では逐次実行）で、ThreadSanitizer でデータ競合がないことをテストする（ADR 0031）
- `std/arrays`: `slice`・`concat` と、スコープで配列を半分ずつ並列に処理する `par_map(xs, f, grain)`
- 細分化ケイパビリティ（ロードマップ V4）: 組み込みの型 `Fs`・`Net`・`Clock`・`Rand`・`Env`・`Proc`・`Console`。`Io` はいずれの引数にも渡せるが、狭いケイパビリティを `Io` に戻すことと、別のケイパビリティの代わりに渡すことは K0209。`std/os`（ファイルは `Fs`、標準入出力は `Console`、引数と環境変数は `Env`、終了と外部プログラムは `Proc`）、`std/net`（ソケットは `Net`、時刻は `Clock`、ワーカーは `Proc`）、`std/crypto.random`（`Rand`）、組み込みの `println`（`Console`）を移行し、`Io` を渡す既存のコードはそのまま動く。`decreases *` は何らかのケイパビリティを受け取る関数で使える。`kei cert` は関数ごとに `capabilities` を記録し、`kei cert --diff` と `kei review` はケイパビリティが増えた関数を示す（ADR 0029）
- 関数値とラムダ（ロードマップ L6）: 関数型 `fn(A) -> R` の引数に、名前付きの関数かラムダ `fn(x: Int) -> Int requires ... { return 式 }` を渡せる。外側の変数は値としてコピーして捕捉する。仕様の中の `pre(f, x)` で `f` の `requires` を表す。コンパイラは渡された関数ごとに呼び出し先を複製し、ラムダをトップレベルの関数に持ち上げるため、実行時に関数ポインタはなく、インスタンスごとに証明と PBT を行う。束縛・戻り値などへの関数値の使用（K0227）と関数値を経由した再帰（K0228）は診断する。`std/arrays` に `map`・`filter`・`fold`・`any`・`all` を追加。検証器は仕様の中の純粋な関数呼び出しを未解釈関数として表し、その `ensures` を事実として使う（ADR 0028）
- 診断の改善と `kei fix`（ロードマップ D2）: 診断に該当するソース行と下線を表示し、確実に直せる誤りには修正案を付ける（JSON の `fix`: 説明と、範囲をテキストで置き換える編集の列）。対象は他の言語の書き方（`;`・`let mut`・`+=`・`++`・`.len()`・条件式の `=`・`func`/`def`・`and`/`or`/`not`・`String` などの型名）、変数・関数・型の綴りの誤り（最も近い候補が 2 つ以上なら付けない）、`let` で宣言した変数への代入、`Io` の渡し忘れ、`decreases` の付け忘れ、未使用の `import`、`Str` と `Int` の連結、`return` の書き忘れ。`kei fix [path] [--dry-run] [--json]` は修正案を 1 つずつ適用して検査し直し、誤りが減らない修正は元に戻す。MCP ツール `kei_fix` を追加（ADR 0027）
- `std/tls`: 耐量子ハイブリッドの鍵交換 X25519MLKEM768。クライアントは X25519MLKEM768 と X25519 の両方の鍵共有を送り、サーバーは X25519MLKEM768 を優先し、なければ X25519 を使う（どちらもなければ HelloRetryRequest で求める）。使われた鍵交換を返す `key_exchange` を追加し、Go の `crypto/tls`（1.24 と 1.27）との相互接続をクライアント・サーバーの両方で確認（ADR 0026）
- `std/crypto`: ML-KEM-768（FIPS 203）の `mlkem768_keygen`・`mlkem768_generate`・`mlkem768_encaps`（不正な公開鍵は `None`）・`mlkem768_decaps`（改ざんされた暗号文には無関係な共有鍵を返す暗黙の拒否）と `sha3_256`。形式検証済み libcrux の C を同梱し（`runtime/libcrux`、`tools/libcrux/amalgamate.py`）、使うプログラムにだけ組み込む。NIST の KAT 100 件と、往復・改ざん・不正な公開鍵に対する PBT で確認（ADR 0026）
- 反例の実行確認（ロードマップ X2）: `kei verify` が `K0301` の出た関数を実行時検査付きで動かし、反例の入口での引数（診断の `inputs`）を単独で実行してから PBT を行う。診断の `replay` に `reproduced`（反例そのもの、またはテストが見つけた入力で実際に失敗した）・`not_reproduced`（実行しても契約を破らない。不変条件の不足などで証明が足りないだけの可能性が高い）・`not_run` を記録し、1 行の説明を表示する。`--save-regressions` で再現した入力を `kei.regressions.json`（単一ファイルは `NAME.regressions.json`）に保存し、`kei test`・`kei cert`・`kei build --allow-tested` が最初に実行する。`--no-replay` で実行確認を省ける（ADR 0024）
- `std/http`: サーバーの HTTPS 対応。`with_tls(cfg, identity)` を `serve` に渡すと、同じイベントループ・プリフォーク・上限・タイムアウトのまま TLS 1.3 で待ち受ける（ハンドシェイクも読み込みのタイムアウト内）。接続を閉じる前に close_notify を送り、平文の HTTP が送られてきた接続は応答せずに閉じる。`examples/webserver` は証明書と鍵のファイルを引数に渡すと HTTPS で動く。Go の `net/http` クライアントとの相互接続（keep-alive で 3 リクエスト）をテストで確認
- `std/tls`: OS の乱数で新しいサーバー接続を作る `server_for` と、`session_ok` の実行時版 `is_valid`
- `std/tls`: TLS 1.3 サーバーのハンドシェイク。`identity(cert_pem, key_pem)` で証明書チェーンと秘密鍵を読み込み、鍵が葉の証明書と一致するかを確認する。状態機械 `server` とブロッキングの `accept(io, tcp, identity, timeout_ms)` を追加し、`server_name` でクライアントが指定したホスト名（SNI）を返す。署名は Ed25519 と 3072 ビット以上の RSA-PSS のみ（ADR 0019）。X25519 に対応しつつその鍵共有を含まない ClientHello には、HelloRetryRequest で X25519 の鍵共有を求める。クライアント証明書・セッション再開には未対応で、届いた 0-RTT データは読み飛ばす。Go の `crypto/tls`（1.24 と 1.27）・OpenSSL・`std/tls` のクライアントとの相互接続テストと、メモリ上でのクライアント・サーバー間の往復と任意入力に対する PBT で確認（ADR 0025）
- `std/crypto`: RSA-PSS の署名 `rsa_pss_sign`（HACL\* の定数時間の実装を使い、返す前に署名を検証する）
- `std/x509`: 秘密鍵の読み込み `private_key`（PKCS#8 の Ed25519・RSA、PKCS#1 の RSA。暗号化された鍵と ECDSA の鍵は理由を示して拒否）、`key_matches`、任意のラベルの PEM を読む `pem_blocks`
- `std/http`: クライアントの `https://` 対応。`https://` の URL では `fetch`・`get` が `std/tls` で接続し、サーバーの証明書チェーンを `ClientOptions.roots`（空なら OS のルートストア）で検証する。`Url` に `secure`、`ClientOptions` に `roots` を追加し、Go の HTTPS サーバーとの相互接続テストで確認
- `std/tls`: 証明書チェーンの検証。`dial(io, host, port, roots, timeout_ms)` は Certificate メッセージのチェーンを `std/x509` でルートまで検証し、CertificateVerify は Ed25519 と 3072 ビット以上の RSA-PSS だけを受け入れる（ADR 0019）。OS のルートストアを読む `system_roots`（`SSL_CERT_FILE`、Debian・Fedora・macOS・openSUSE の既定の場所）と `roots_of`、状態機械の `client_roots` を追加。Go の `crypto/tls` サーバーとの相互接続テストに、RSA・Ed25519 のチェーンでの接続と、ホスト名不一致・別のルート・期限切れ・P-256 や RSA-2048 によるハンドシェイク署名の拒否を追加
- `std/x509`: X.509 証明書の厳格な解析（最短形式の DER、バージョン 3 のみ、内外の署名アルゴリズムの一致、重複拡張と理解しない critical 拡張の拒否）、PEM の読み込み、発行者の鍵による署名の確認、SAN の DNS 名による名前照合（CN は使わず、ワイルドカードは左端の 1 ラベルのみ）、チェーン検証（有効期間・CA フラグ・鍵用途・EKU・パス長、最大 10 段）。I/O を持たず全関数を証明済み。Python の `cryptography` で作った証明書（Ed25519・P-256・RSA PKCS#1 v1.5・RSA-PSS）と、改ざん・不正な DER・規則違反のチェーンで確認し、システムのルートストアの全証明書を解析できることも確認（ADR 0023）
- `kei verify --spec-check [--json]`（ロードマップ V3）: 契約そのものの品質を調べる。満たす入力のない `requires`（`K0304`、エラー）、`requires` と型だけから導ける `ensures`（`K0305`、警告）、本体に小さな変異（比較演算子の入れ替え、整数リテラルの変更、代入の削除など、1 関数あたり最大 12 個）を入れても証明が通る箇所（`K0306`、警告）を報告し、関数ごとの `spec_strength`（変異を検出できた割合）を出力する。`kei cert --spec-check` は関数ごとに `spec_strength` を加え、MCP の `kei_verify` は `spec_check` を受け付ける（ADR 0022）
- `std/crypto`: 証明書の署名検証 `p256_verify`（ECDSA P-256、非圧縮形式の公開鍵）、`rsa_pss_verify`（MGF1、ソルト長はハッシュ長）、`rsa_pkcs1_verify`（RSASSA-PKCS1-v1_5）、`rsa_key_ok`（2048〜8192 ビット、指数は 3 以上 2^31 未満の奇数）。HACL\* の P-256・RSA-PSS・多倍長整数を同梱する C に追加し、PKCS#1 v1.5 のパディングは Kei で組み立てて全体を比較する。証明書チェーンの検証専用で、ハンドシェイクの署名には使わない（ADR 0019）。Python の `cryptography` で作ったベクタ（2048・3072 ビット、SHA-256/384/512）と、改ざん・鍵の制限・任意入力に対する PBT で確認
- `std/tls`: TLS 1.3 クライアントのハンドシェイク。I/O を持たない状態機械（`client`・`client_input`・`seal`・`close`。ServerHello・EncryptedExtensions・Certificate・CertificateVerify・Finished・KeyUpdate・NewSessionTicket・アラートを処理）と、ブロッキング API の `dial`・`write`・`read`・`shutdown`。サーバーは固定した Ed25519 公開鍵で信頼し、検証を省くモードはない。全関数を証明済みで、Go の `crypto/tls` サーバーとの相互接続テスト（CI）と、任意の入力で接続状態にならないことを確かめる PBT で確認
- `kei verify --stability N [--json]`（ロードマップ V1）: 検証キャッシュを使わずに、Z3 のシード（`smt.random_seed`・`sat.random_seed`）と各クエリの事実の並び順を変えて N 回証明し、関数を `stable`・`unstable`・`failed` に分類する。`unstable` か `property` 以外の `failed` があれば終了コード 1 を返す。週次の CI ジョブ `stability.yml` が、証明対象の std と `compiler/...` を N=5・タイムアウト 3000 ms で測定する（ADR 0020）
- `std/tls`（開発中）: TLS 1.3 の鍵スケジュール（HKDF-Expand-Label、Derive-Secret、各段階のシークレット、トラフィック鍵、Finished）と、ChaCha20-Poly1305 によるレコード保護（パディング、内側の content type、シーケンス番号から作る nonce、長さの上限、ストリームからのレコード切り出し）。全関数を証明済みで、NIST ACVP の TLS 1.3 KDF ベクタと往復・改ざん検出の PBT で確認（ADR 0021）
- 例 `examples/todo`: JSON API（CRUD）と Web ページ。ルーティング（`/api/todos/:id`）、未知のフィールドや型の誤りを 400 で知らせる厳格な JSON 入力、`json.encode` による出力、静的ファイル配信、アクセスログ。I/O を持たない API パッケージは全関数を証明済みで、プロパティテストと実ソケットでの E2E テストで確認
- `std/crypto`: SHA-256/384/512、HMAC、HKDF、ChaCha20-Poly1305（`seal`/`open`、改ざんを検出すると `None`）、X25519（全ゼロの共有鍵は `None`）、Ed25519、定数時間の `equal`、OS の乱数 `random`。プリミティブは HACL\* の検証済み C を 1 ファイルにまとめて同梱し（`runtime/hacl`、`tools/hacl/amalgamate.py`）、`std/crypto` を使うプログラムにだけ取り込む。HMAC・HKDF は Kei 製。全関数を証明済みで、FIPS 180-4・RFC 4231・5869・8439・7748・8032 の既知ベクタと往復の PBT で確認。`kei cert` の `trusted_base` に HACL\* を明記（ADR 0018）
- `std/json`: JSON の値型 `Json`、厳格なパーサ（不正な UTF-8・重複キー・単独サロゲート・BOM・深すぎる入れ子を位置付きで拒否）と、必ず同じ値に解析し直せる出力を返す `encode`。数値はテキストのまま保持する。全関数を証明済みで、JSONTestSuite と PBT で受理・拒否と往復を確認（ADR 0016）
- 固定幅整数 `Byte`・`U16`・`U32`・`I32`: `std/core` の篩型としてプレリュードに入り、import なしで使える。狭い型への格納は証明義務で、黙ったラップや切り捨ては起こらない。ラップの組み込み関数 `wrap_byte`・`wrap_u16`・`wrap_u32`・`wrap_i32`・`wrapping_add`・`wrapping_sub`・`wrapping_mul`、ビット演算 `bit_and`・`bit_or`・`bit_xor`・`bit_not`・`shl`・`shr`・`rotl`・`rotr`（符号なし型のみ、シフト量の範囲は証明義務）を追加。検証器はビットベクタで表す。`U32` で書いた SHA-256（`tests/fixed/sha256.kei`）を証明済み（ADR 0017）
- `std/strmap`（`Str` キー）と `std/intmap`（`Int` キー）: ハッシュマップ `Map<V>`（`new`・`put`・`get`・`contains`・`remove`・`size`・`key_at`・`value_at`）と集合 `Set`（`new_set`・`set_add`・`set_has`・`set_remove`・`set_size`・`set_at`）。挿入順の密な配列と開番地法の索引で実装し、キーが互いに異なること・探索の正しさを含む不変条件 `ok(m)` と各操作の契約を証明済み。ベンチ `bench/maps.kei` を追加し、Go の `map` 版より速く動作する（ADR 0014）
- 仕様の中の `==`/`!=` がすべての型（構造体・列挙型・配列・型パラメータの値）で使えるようになった。意味は構造的等価で、`compiler/mono` が型ごとに比較用の `spec fn` を生成する。配列を通って自分自身に戻る型の比較は K0226（ADR 0013）
- 式としての `if c { a } else { b }`（`else` 必須）と、`Bool` に対する `match`（パターン `true`・`false`）。再帰 `spec fn` の場合分けにも使える（ADR 0015）
- `[]` が使う場所が期待する型（代入先・引数・フィールド・戻り値）を持つようになった（`var xs: [Int] = []`）。型が決まらない場所では従来どおり K0202（ADR 0015）
- `kei build --cpu CPU`（環境変数 `KEI_CPU`）: 生成コードの CPU 水準を指定する。`native` でビルドしたマシン向けに最適化する
- `kei review [PATH...] [--base REF] [--markdown | --json]`: base とのマージベースと比べ、人が読むべき変更（インタフェースの契約の変更・追加・削除、契約が参照する `spec fn` の定義変更と影響を受ける契約、保証の低下、逃げ道・`extern` の追加、証明されていない変更）と、機械が保証した変更（契約が変わっていない証明済みの実装変更、証明済みの補助関数）を分けて示す。MCP ツール `kei_review` を追加し、CI は PR ごとに結果をジョブ概要と PR コメントに出力する（ADR 0011）
- `kei cert` に関数ごとの `public`・契約の本文（`contract.text`）・契約が依存する定義（`contract.uses`）・`body_hash` と、`definitions`（`spec fn` などの定義とハッシュ）を追加。`kei cert --diff` は定義の変更をレビュー対象として列挙する
- 再帰型と再帰 `spec fn`: `enum Tree { Leaf, Node(Tree, Int, Tree) }`・`struct Node { v: Int, next: Option<Node> }`・`enum List<T> { Nil, Cons(T, List<T>) }` のような型が書ける。再帰するペイロードは `compiler/mono` が長さ 1 の配列に包む。`decreases` に再帰型の値を指定でき、検証器は値の大きさで停止性を証明する。再帰 `spec fn` と型の事実は `define-funs-rec` で Z3 に渡す。有限の値を作れない型は K0212、`decreases` のない再帰 `spec fn` は K0215 で拒否。PBT は再帰型の値を深さ 6 まで生成する（ADR 0010、`tests/recursive/bst.kei` で二分探索木の挿入・探索を証明）
- テストハーネスが異常終了したとき、`kei test` が空の「全件合格」にせずエラーとして扱うようになった
- 増分検証キャッシュ（ロードマップ V2）: 証明できた関数の結果だけを `$KEI_HOME/cache/verify/` に保存して再利用する。キーは関数の本体・契約、依存する関数の契約と型、タイムアウト、Z3 のバージョン、`kei` 実行ファイルのハッシュから計算し、いずれかが変われば再検証する。失敗した関数は保存しないため、反例と診断は毎回 Z3 から新しく得る。`kei cert` はキャッシュを使わず、`KEI_NO_CACHE=1` で無効化できる。無変更の `kei verify compiler/...` は 24 秒から 0.7 秒に
- 生成バイナリの縮小: 使われない関数やランタイム（OS・ネットワーク部分）を C に出力せず、リンカで未使用セクションを除去し、アンワインドテーブルを省くようにした。ベンチのバイナリが 64〜70% 小さくなった（例: `sieve` 29.7 KB → 8.8 KB）
- 生成 C のキャッシュ（`$KEI_HOME/cache/cc/`）: 生成した C が前回と変わらないときは同一のパスで C コンパイラに渡し、`zig cc` のキャッシュが効くようにした
- `KEI_TRACE=1` で `kei build` の各段階の所要時間（読み込み・検証・C 生成・C コンパイル）と、検証キャッシュのヒット数を表示
- `kei fmt [--check] [--json] [PATH...]`（および `--stdout FILE`）: Kei ソースを唯一のレイアウトに整える。トークンとコメントはそのままに、空白とインデントだけを変え、改行位置は書き手のものを残す。構文解析できないファイルには触れず、整形後のトークン列が元と一致しなければ書き換えない（K0120）。Kei 製の `compiler/fmt`（全関数を証明済み）で実装し、MCP ツール `kei_fmt` と CI の `kei fmt --check .` を追加（ADR 0009）
- Web サーバーの高速化: リクエストヘッダを 1 パスで解析してメタ情報も同時に取り出し、サーバーループの状態をその場で更新するようにした。また、ランタイムのバッファプールを 32〜4096 バイトの 2 の冪サイズに拡張（1 ワーカーで req/s +24〜28%、p50 レイテンシ -28〜-32%、Neon による macOS での計測）
- `std/strings`（`index`・`split`・`cut`・`join`・`trim_space`・`fields`・`replace_all`・`to_lower`・`equal_fold` など）、`std/strconv`（厳格な `parse_int`・`parse_bool`、`format_int`、制御文字を必ずエスケープする `quote`、`unquote`）、`std/fmt`（`pad_left`・`zero_pad`・`columns`）。全関数を証明済みで、往復性は PBT で確認
- `Option<T>` と `Result<T, E>`（`std/core`）: 型とバリアント（`Some`・`None`・`Ok`・`Err`）は import なしで使える。`e?` で `Err`/`None` を早期 return でき（`let`・代入・`return` の値全体と呼び出し文に限る）、コンパイラが `match` に展開する（ADR 0008）。診断 K0225（`?` の誤用）を追加
- ジェネリクス: 型パラメータ付きの `fn`・`struct`・`enum`（`fn id<T>(x: T) -> T`、`Option<Int>`）。型引数は引数の型と文脈が期待する型から推論する。`compiler/mono` が使われているインスタンスごとに宣言を複製（単相化）し、それぞれに対して証明・PBT・C 生成を行う（ADR 0007）。診断 K0219（型引数の推論失敗・ジェネリクスの誤用）と K0220（インスタンスが多すぎる）を追加
- `kei` は既定で読み込みと型検査を Kei 製フロントエンド（`compiler/keifront`）で行うようになった（ADR 0001）。出力は `kei core` 形式（ファイル表付きの正規テキスト）で、Rust 側の検証器と C 生成が `src/astparse.rs` で読み戻す。`keifront` は `kei` に埋め込まれており、初回実行時に `$KEI_HOME/front/` へビルドしてキャッシュされる。`KEI_STAGE0=1` で Rust 版フロントエンドに戻せる
- `compiler/load` が `kei` から渡されたビルドリストで依存モジュールを解決できるようになった（`load_with`）。`keiload --core` と `kei core [--roundtrip | --compare CORE PATH]` を追加
- 厳格モード `--strict`（または `KEI_STRICT=1`）: `--no-verify`・`--allow-tested`・既定（10000 ms）を超える `--timeout` を拒否し（K0601）、証明されていない `property` をエラーにする（K0602）
- `kei cert` に逃げ道の一覧 `escapes`（証明されていない `property`・`decreases *`・延長したタイムアウト）と、関数ごとの契約ハッシュ `contract.hash` を追加
- `kei cert --diff OLD NEW`: 2 つの証明書を比較し、保証レベルの低下・関数の削除・逃げ道や信頼する `extern` の追加をエラー（K0603）とし、契約の変更をレビュー対象として列挙。CI に厳格検証と base ブランチとの証明書差分を取る `assurance` ジョブを追加
- `kei mcp`: AI エージェント向けの MCP サーバー（ツール `kei_check`・`kei_verify`・`kei_test`・`kei_cert`・`kei_build`・`kei_explain` と言語資料リソースを提供。パスは起動ディレクトリ内に限定し、全ツールが `--strict` で動作して検証を弱められない）と、エージェント向けの手引き `AGENTS.md`
- 文字列型 `Str`（連結・比較・添字・`substr`・`to_str`・`from_byte`）と文字リテラル `'a'`
- `std/os`: ファイルの読み書き、標準入出力、コマンドライン引数、終了コード
- 標準ライブラリ専用の `extern fn`（`kei cert` の `trusted_externs` に列挙）
- `push(xs, v)`。`xs = push(xs, v)` と `s = s + t` はその場で追記（償却 O(1)）
- 参照カウントによるメモリ解放（`-DKEI_TRACK_ALLOC` で生存バッファ数を確認できる）
- `inout` 引数と `&x`、`ensures` の `old(p)`。呼び出し側の変数をコピーせずにその場で更新
- Kei で書いた Kei のレキサ（`compiler/lex`、全関数を証明済み）と `kei tokens`
- Kei で書いた Kei のパーサ（`compiler/parse`、arena AST、全関数を証明済み）と `kei ast`
- `p.xs = push(p.xs, v)` と `p.s = p.s + t`（構造体フィールド）もその場で追記
- Kei で書いたパッケージローダ（`compiler/load`、名前の修飾とリンク）と `kei ast --linked`
- `std/os`: `list_dir`（`DirResult`）と `real_path`
- Kei で書いた C バックエンド（`compiler/gen`、全関数を証明済み）。Rust 版と同一の C を出し、自分自身を不動点までコンパイルできる
- Kei で書いたコンパイラドライバ `compiler/keic`（読み込み→C 生成→C コンパイラ）。Rust 版でビルドした keic が自分自身をビルドし、2 段目と 3 段目の C が完全一致する（Linux ではバイナリも一致）
- `std/os`: `run`（外部プログラムの実行）と `env`（環境変数）
- `compiler/parse` の機能的性質を証明: 構文解析に成功した結果は整形式の木（各ノードの子は必ずそれより前のノード）
- `s = s + a + b + ...`（構造体フィールドも）は各項をその場で追記し、s 全体をコピーしない。Kei 製 C 生成が約 13 倍速くなった（keic 全体で 1.4 秒 → 0.11 秒）
- 文字列リテラルは初回に一度だけ確保して使い回す（毎回 malloc しない）。`to_str` を snprintf なしで実装。文字列処理のベンチが約 2 倍速に
- 検証器の高速化（共有前提の push/pop、未使用シンボルと無関係な前提の刈り込み）と生成 C の軽量化。`kei verify compiler/...` が約 21 秒 → 約 6 秒、`strings` ベンチが約 3 倍速、バイナリサイズが約 28% 小さく
- `bench/`: 生成コードのベンチマーク（`bench/bench.py`）。C・Go・Rust・Zig の参照実装と、CI で base コミットと比較して実行時間・バイナリサイズ・ビルド/検証時間の退行を検出する `Bench` ワークフロー
- 検証器: 33 バイトを超える文字列リテラルを定数として一度だけ定義し、各仮定に展開しない（`compiler/gen` の証明が 65 秒 → 25 秒）
- `compiler/lex` の機能的性質を証明: 字句解析に成功した結果はトークン位置が後戻りせず、最後の 1 つだけが Eof
- `compiler/gen` の `c_ident` が C の識別子に使える文字しか出さないことを証明
- Kei で書いた型検査器 `compiler/check`（全関数を証明済み）と `compiler/keicheck`。リポジトリ全体とエラー集（`tests/check`）で `kei check` と同じ診断を同じ順で出す。keic も型検査を行うようになった
- `kei check` の再帰判定を一度だけ計算するようにし、大きなパッケージで約 19 倍速く（keic 全体で 0.78 秒 → 0.04 秒）
- 字句エラーにも Rust 版と同じメッセージを付ける（`compiler/lex`）
- `KEI_ONLY=f,g kei verify` で指定した関数だけを証明（開発用）
- `kei verify` は関数ごとに全コアで並列に証明する。`KEI_TRACE=1` で関数ごとの証明時間を表示
- `std/net`: ノンブロッキング TCP（世代付きハンドル）、epoll / kqueue のポーラー、単調時計、ワーカープロセスの起動と監視、SIGTERM / SIGINT の検出
- `std/http`: HTTP/1.1 のリクエストパーサ（chunked を含む）とレスポンス書き出し。受理したリクエストのヘッダが CR/LF を含まないこと、Content-Length と Transfer-Encoding の併用（スマグリング）を受理しないことなどを証明
- `std/http`: イベントループのサーバー（`serve` / `next` / `reply`）。キープアライブ、パイプライン、背圧、サイズ制限（431/413）、タイムアウト（408）、接続数上限、グレースフルシャットダウン
- `while ... decreases *`: 停止性を主張しないループ。`Io` を取る関数だけで使える（K0218）
- 標準ライブラリの `extern fn` は、個別の実装がなければランタイムの `kei_x_<名前>` を呼ぶ
- `examples/webserver` と、実ソケットでの結合テスト `tests/net.rs`
- `std/encoding`: hex・base64（標準 / URL セーフ）・UTF-8 検証・パーセントエンコーディング。全関数を証明済みで、復号や検証は非正規形を拒否し、不正な入力では最初の不正バイト位置を返す（ロードマップ S7）
- `std/http`: `path_clean`（正規化結果を篩型 `SafePath` で返し、`..` で外に出ないことを証明）、`serve_file`（`SafePath` のみを受け取りディレクトリトラバーサルを書けない）、`static_file`（パス全体をパーセント復号・正規化してから prefix と照合して配信）、`query_get`（`Found`・`Missing`・`Malformed`）、`route_match`（`:name`・`*`）、`content_type`（ロードマップ S8）
- `std/http` の HTTP クライアント: `get`・`fetch`・`parse_url`・`header_value`。レスポンスはサーバーと同じ証明済みパーサで解析し、サイズ上限と全体のタイムアウトを守る（平文 `http://` のみ）。`std/net` に `dial`・`ready` を追加（ロードマップ S9）
- 設計判断の記録 `docs/adr/` を追加（0002: ネットワークの並行モデル、0003: 失敗は値で返し危険な入力は型で防ぐ、0006: TLS 1.3・AEAD のみ採用し耐量子ハイブリッド鍵交換を既定）

### 変更
- `std/tls`: `client`・`client_roots` に ML-KEM の種 `kem_seed`（64 バイト）、`server` に encaps 用の乱数 `kem_rand`（32 バイト）の引数を追加（互換性のない変更）。`dial`・`dial_pinned`・`accept`・`server_for` は変わらない
- `std/tls`: クライアントとサーバーが同じ接続状態を使うようになり、型 `Client` を `Session` に改名した（`client_ok` → `session_ok`、`client_input` → `input`、`Conn.client` → `Conn.session`。互換性のない変更）
- `std/tls`: 公開鍵を固定する従来の `dial` を `dial_pinned` に改名し、`dial` は証明書を検証する安全な既定にした
- 配列の添字アクセス（`xs[i]`）の型が、篩型を剥がさない要素の型になった（`[U32]` の要素は `U32`）
- PBT: 篩型を要素に持つ配列（`[Nat]`・`[U32]`）の要素を、その篩型の生成器から作るようにした。事前条件の算術が `int64_t` をあふれた入力は、事前条件を満たさないものとして捨てる
- 検証器で `Str` の `==` を「内容の代表値が等しい」と符号化し、再帰 `spec fn` に渡す文字列引数も代表値に変換するようにした。等しい文字列について仕様関数の結果が等しいことを導けるようになり、`==` が量化子を含まなくなった
- 生成した再帰的な構造的等価関数に反射律を与え、再帰型の値について `ensures result == t` を証明できるようにした
- 標準ライブラリの 2 択の列挙型を `Result`・`Option` に置き換えた（互換性のない変更）: `encoding.Decoded` → `Result<Str, DecodeError>`、`http.Clean` → `Result<SafePath, PathError>`、`http.Route` → `Option<[Str]>`、`http.ParsedUrl` → `Result<Url, Str>`、`http.Fetch` → `Result<ClientResponse, Str>`、`net.Listen` → `Result<Listener, Str>`、`net.Dial` → `Result<Conn, Str>`。3 つ以上の状態を持つ `Param`・`Accept`・`Recv` などはそのまま

### 修正
- 文字列リテラルの未知のエスケープ（`"\x00"`・`"\e"` など）が黙ってバックスラッシュを落とした文字列になっていた（`"\x00"` が `"x00"` になる）。文字リテラルと同じく K0101 にし、使えるエスケープを示す。`\x00`・`\u0000`・`\u{0}` には `\0` に直す修正案を付ける
- 実行時検査付きのビルド（PBT ハーネスと `--no-verify`）で、契約の量化子ループが正しいプログラムを「array index out of bounds」で止めることがあった。zig cc 同梱の LLVM の誤最適化（IndVarSimplify）を避けるため、契約の中の配列読みをインライン展開しない `kei_at_spec` に分けた
- 検証中に Z3 が異常終了すると（CI のランナーでまれに起きる）、これまでは「broken pipe」や「z3 exited unexpectedly」とだけ表示され、その関数が未証明として扱われていた。新しい Z3 プロセスで 1 回だけ証明し直すようにし、再試行でも異常終了した場合は Z3 の終了状態と標準エラーの先頭を添えて `K0303` を報告する
- 配列経由の再帰型（`enum Json { Arr([Json]) }` など）で、配列リテラルや `match` で取り出した配列を関数に渡すと、検証器が型の条件を示せずに失敗していた
- `kei build` で生成したバイナリがビルドしたマシンの CPU 向けになっており、別の CPU のマシンでは `Illegal instruction` で落ちることがあった。既定を x86-64-v2（他のアーキテクチャはベースライン）にし、キャッシュするフロントエンドも同じ水準でビルドするようにした（ADR 0012）
- 名前に `[`・`]`・`,` を含むジェネリクスのインスタンス（`Option<[Int]>` など）を検証すると、Z3 が宣言を拒否して関係するすべての証明義務が失敗していた
- `z3` が見つからないとき（K0303）、`kei build` が検証済みとみなして実行時チェックを消していた。検証器がその関数を `unknown` と報告し、ビルドを拒否するようにした
- `add`・`sub`・`mul`・`div`・`mod`・`neg` という名前の関数や、`old(x)` と関数 `old_x` の組み合わせが、生成 C の内部名（ランタイムの補助関数や `old` スナップショット）と衝突してビルドできなかった（内部名を `kei_` 始まりに変更）
- `kei cert` が PBT ハーネスのビルド失敗を無視し、テストが 1 件も実行されていない証明書を `ok` にしていた。K0501 を出し、証明書を `ok` にしないようにした
- 停止性が証明された関数でも、巨大な入力（`fuel` が 2^62 など）で PBT が終わらないことがあった。1 ケースが 2 秒を超えると `timeout` として報告し（`kei test` では警告）、残りの関数のテストを続けるようにした
- Linux の glibc と GCC で `KEI_CC=cc` を使うと、ランタイムの `accept4` が未宣言でコンパイルできなかった
- Windows 向けクロスコンパイルで `realpath` が未定義になっていた
- 共有された配列・文字列に追記してコピーが起きるたびに容量が倍になり、64 回ほどでメモリ不足になっていた
- `(x) = v` でパーサが panic していた
- CR などの制御文字を含む文字列リテラルが不正な C を生成していた
- 篩型の述語が関数を呼ぶと、生成した C がコンパイルできなかった

## [0.1.0] - 2026-12-12

最初の公開プロトタイプ。

### 言語
- `Int`（64bit）・`Bool`、篩型 `type T = Int where ...`、配列 `[T]`、構造体、列挙型、`match` / `is`
- 契約 `requires` / `ensures`、ループの `invariant` / `decreases`、再帰関数の `decreases`
- `spec fn`（仕様専用の定義）、`property`
- 入れ子の代入 `x.items[i].balance = v`
- `Io` ケイパビリティ
- パッケージ、`pub`、`import` と別名

### 検証とテスト
- 記号実行による検証条件の生成と Z3 での証明。反例を Kei の値で表示
- オーバーフロー、ゼロ除算、添字範囲、篩型、停止性を自動で証明義務に
- 契約からのプロパティベーステスト生成（境界値・SMT シード・乱数、縮小）
- 検証証明書 `kei cert`

### ツール
- `kei check / verify / test / build / run / cert / explain`、すべて `--json` 対応
- `kei new`、`kei get`、`kei mod init / tidy / download / verify / graph`
- `kei.mod` / `kei.sum`、Minimal Version Selection、git からの取得、`replace`
- 標準ライブラリ `std/math`、`std/arrays`
- `zig cc` による静的単一バイナリとクロスコンパイル

[1.4.0]: https://github.com/keilang/kei-lang/releases/tag/v1.4.0
[1.3.0]: https://github.com/keilang/kei-lang/releases/tag/v1.3.0
[1.2.0]: https://github.com/keilang/kei-lang/releases/tag/v1.2.0
[1.1.1]: https://github.com/keilang/kei-lang/releases/tag/v1.1.1
[1.1.0]: https://github.com/keilang/kei-lang/releases/tag/v1.1.0
[1.0.1]: https://github.com/keilang/kei-lang/releases/tag/v1.0.1
[1.0.0]: https://github.com/keilang/kei-lang/releases/tag/v1.0.0
[0.5.0]: https://github.com/keilang/kei-lang/releases/tag/v0.5.0
[0.4.0]: https://github.com/keilang/kei-lang/releases/tag/v0.4.0
[0.3.0]: https://github.com/keilang/kei-lang/releases/tag/v0.3.0
[0.2.0]: https://github.com/keilang/kei-lang/releases/tag/v0.2.0
[0.1.0]: https://github.com/keilang/kei-lang/releases/tag/v0.1.0
