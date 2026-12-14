# 0046. extern の契約を、C の実装に対するテストで裏付ける

## 状態

採用。関連: ロードマップ V9、[ADR 0003](0003-errors-as-values-and-safe-types.md)、[ADR 0024](0024-replay-counterexamples.md)

## 背景

`extern fn` は C で書かれた実装（暗号は HACL\* と libcrux、OS とネットワークは Kei のランタイム）を呼ぶ。検証器は extern の本体を見ず、`requires` を呼び出し側の義務に、`ensures` を事実として使う。つまり extern の契約は信じられているだけで、契約と C の実装が食い違えば、その上に積んだ証明がすべて揺らぐ。

ロードマップ V9 の内容は、extern に `ensures` を書いた場合にそれを PBT で必ず検査し、信頼基盤を「信じる」から「テストで裏付ける」に変えることだった。完了条件は、std の全 extern に契約と PBT があり、`kei cert` の `trusted_externs` に `tested(n, seed)` が載ることである。

決める必要があったのは、次の 3 点である。

- PBT で extern をどう呼ぶか。
- 外の世界に作用する extern（ファイル・ネットワーク・標準入出力・プロセス）をどう扱うか。
- 証明書にどう記録するか。

## 決定

- テストのときだけ、テストできる extern ごとに、同じ引数・同じ契約で本体が extern の呼び出しだけのラッパー関数 `NAME@extern` を作る。既存の PBT ハーネスがこのラッパーをほかの関数と同じように扱い、`requires` を満たす入力を生成し、C の実装が返した値で `ensures` を検査する。契約から外れた入力で C 側が止まる場合も失敗になる。ラッパーは検証せず、ビルドにも含めない。
- import した std の extern もテストする。その extern の証拠は、それを使うプログラムの信頼基盤の一部だからである。結果は関数名でなく extern の名前で、種類 `extern` として報告する。
- テストするのは、外の世界を変えない extern に限る。ケイパビリティを受け取らないもの、`Rand`（乱数を読むだけ）と `Clock`（時刻を読むだけ）を受け取るものが対象である。`Clock` で何も返さない extern（`sleep`）は待つだけで検査するものがないので除く。`Fs`・`Net`・`Console`・`Proc`・`Env` を受け取る extern は、テストのたびにファイルや接続や出力を作ってしまうので呼ばない。
- 入力の生成では、`requires` が `len(key) == 32` のように `Str` の長さを固定していれば、その長さの文字列を作る。ランダムな文字列はまずその長さにならず、ほとんどの入力が捨てられるからである。
- 証明書の `trusted_externs` は名前の列から `{"name", "evidence"}` の列に変える。証拠は `tested(件数, seed)`、`failed: 理由 (input ...)`、`untested: 理由`（ケイパビリティのため、待つだけのため、など）のいずれかである。テストに失敗した extern があると、証明書の `ok` は偽になり、`kei test` も失敗する。`kei cert --diff` と `kei review` は、古い形式（名前だけ）の証明書も読める。

## 結果

- 導入時に、`std/crypto` の extern 8 つ（ChaCha20-Poly1305 の seal、X25519 の 2 つ、Ed25519 の 2 つ、ML-KEM-768 の 3 つ）で失敗が出た。C 側は鍵・nonce・シード・暗号文の長さを確かめて止まるのに、Kei の `requires` にその条件がなかった。検証器は短い鍵での呼び出しを正しいとみなしうる状態だった。公開の関数は同じ条件を `requires` に持っていたので実害はなかったが、extern 自体に `requires` を加えた。いまは std の純粋な extern と `Rand`・`Clock` の extern がすべて `tested(1000, 42)` になる。
- `ensures` のない extern（署名の検証など、`Bool` を返すもの）は、契約に沿った入力で止まらないことだけを確かめる。
- ファイル・ネットワーク・標準入出力・プロセスの extern は `untested` と理由付きで証明書に残る。完了条件の「std の全 extern に PBT」は満たしていない。一時ディレクトリに閉じ込めた `Fs` のテストは今後の課題である。
- C の実装が入力の長さ 4 GiB 以上で止まる条件（ハッシュなど）は、生成される入力では届かないので `requires` に書いていない。
- `kei test` は import した std の extern もテストするため、`std/crypto` を使うプログラムではテストが数秒長くなる。
