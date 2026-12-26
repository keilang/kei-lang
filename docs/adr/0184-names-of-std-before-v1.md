# 0184. v1.0 の前に、std の紛らわしい名前と重複をなくす

## 状態

採用（ロードマップ S21）。関連: [ADR 0164](0164-public-functions-of-std-before-v1.md)、[ADR 0151](0151-externs-of-the-os-are-tested-against-a-model.md)

## 背景

v1.0 からは、公開した関数の名前と型を変えられない。公開した版でプログラムを書き、std の公開関数を読み直すと、直しておきたい所が 4 つあった。

- `core.ok_or(r, d)` は `Result` の値か `d` を返す。Rust の `ok_or` は `Option` を `Result` に変える関数で、意味が逆に近い。Rust に慣れた人や AI は間違える。Kei でその働きをするのは `some_or` である。
- `json.JsonError` は、パッケージ名を 2 回書いている。`fs.Error`・`net.Error` とそろっていない。
- `os.read_file`・`os.write_file`・`os.list_dir` は、`fs.read`・`fs.write`・`fs.list` と同じことをする。`os.write_file` は `Bool` を返すので、失敗した理由も分からない。
- `os.env` は、変数がないときも空のときも `""` を返す。

## 決定

- `core.ok_or(o, e)` は、`Option` を `Result` に変える。`some_or` はなくす。`Result` の値か代わりの値は、`core.unwrap_or(core.ok(r), d)` と書く。
- `json.JsonError` は `json.Error` にする。
- `os.read_file`・`os.write_file`・`os.list_dir` と、その結果の型をなくす。ファイルは `std/fs` で扱う。
- `os.env(io, name)` は `Option<Str>` を返す。変数がなければ `None` である。
- `os.environ(io)` を加える。すべての環境変数を `名前=値` の配列で返す。`os.env` はこの配列から探すので、環境変数を読む外部関数は `environ` の 1 つだけになり、探す部分は Kei で書いて証明できる。

**古い名前は残さない。** 同じことをする関数が 2 つあると、AI はどちらも使い、`kei spec` にも両方を載せることになる。古い名前を使ったプログラムは、必ずコンパイルエラーになる。動いたまま意味が変わることはない。

**2 つの PR に分ける。** CI は、コンパイラを前の版から作り直す。だから、コンパイラが使っている関数は、同じ PR では消せない。先に `os.environ` を加え、コンパイラが古い関数を使わないようにする。

## 採らなかった案

- `ok_or` を `result_or` のような新しい名前に変え、`some_or` は残す。Rust の名前で書いた人には、`ok_or` がないと言うだけになる。
- 古い名前を、警告を出して残す。v1.0 のあとも消せない。
