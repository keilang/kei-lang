# 0081. 求めた件数を試せなかった PBT は「通った」と表示せず、証拠にも数えない

## 状態

採用（ロードマップ X12）

## 背景

PBT のハーネスは、関数ごとに `pass`・`weak`・`gave_up`・`timeout`・`fail` のどれかを返す。`pass` は求めた件数（`-n`、既定 1,000）をすべて試せたこと、`weak` は前提に合う入力が足りず、求めた件数に届かなかったこと（100 件以上か半分以上は試せた）を表す。`gave_up` はそれより少なかったこと、`timeout` は途中で時間切れになったことを表す。

外部のレビューで、コマンドによってこの結果の扱いが違うことが指摘された。コードで確かめると、次のとおりだった。

- `kei test` は `weak` の行を `pass` と表示し、全体の結果を「all property-based tests passed」と書いていた。`gave_up` と `timeout` は警告になるが、最後の行は同じだった。
- `kei cert` は `weak` を `tested` の根拠に数え、関数の水準を `proved+tested` や `tested` に上げていた。
- `kei build --allow-tested` も、証明できなかった関数の `weak` を、テストを通ったものとして受け入れていた。
- `-n 0` を受け付けていた。1 件も試さずに、すべての関数が `pass` になっていた。
- `kei cert` は、証明に成功してテストに失敗した関数を `proved` としていた。証明とテストの結果が食い違うのは、検証器・生成した C・ランタイム・信頼した前提のどこかが誤っている場合である。
- `kei cert` の終了コードは、証明書の `ok` と別の式で計算していた。診断にエラーがあるとき、`ok` は `false` なのに終了コードは 0 になり得た。MCP の `isError` は終了コードから決まるので、同じずれが AI にも伝わる。

どれも、確かめた量より強い成功を伝えている。ADR 0005 の「空虚な成功を疑う」に反する。

## 決定

- `kei test` は `weak` の行を `weak` と表示する。`pass` 以外の結果が 1 つでもあれば、最後の行を「no property-based test failed, but N ran fewer cases than asked (M)」にする。`--json` の結果に、求めた件数に届かなかった関数の数 `short` を加える。終了コードは今までどおり、失敗があるときだけ 1 にする。
- 証拠として数えるのは `pass` だけにする。`kei cert` の関数の水準、trusted extern の `evidence`、`kei build --allow-tested` の受け入れは、どれも `weak` を試していないものとして扱う。
- `-n` は 1 以上とし、`-n 0` は終了コード 2 で拒否する。
- `kei cert` では、テストに失敗した関数は証明の結果によらず `failed` にする。
- `kei cert` の終了コードは、証明書の `ok` と同じ式で決める。

`--strict` で `weak`・`gave_up`・`timeout` を失敗にする案も検討したが、採らなかった。`--strict` はすでに証明されていない性質を拒否する。証明された関数では、PBT が少ない件数で終わっても保証は下がらない。今の生成器は前提の厳しい関数で入力を作れないことが多く（ロードマップ X11）、`examples/bank.kei` や Kei by Example にも、証明済みで PBT が `gave_up` になる関数がある。テストが証拠になる場面（`kei cert` と `--allow-tested`）で `pass` だけを数えれば、弱い証拠が成功として伝わることはなくなる。

## 結果

- `tests/verdicts/short.kei` で、`weak` の表示、最後の行、`kei cert` の水準（`proved` のまま）、`-n 0` の拒否を確かめる（`tests/cases/verdicts.json`）。
- 既存のテスト（740 件）は、変更なしにすべて通った。`--allow-tested` で `weak` を受け入れていたものは見つからなかった。
- 証明とテストの食い違いを、`kei cert` 以外（`kei verify` の要約、MCP）でも異常として報告することと、`gave_up` を減らす生成の改善は、ロードマップ X11 で扱う。
