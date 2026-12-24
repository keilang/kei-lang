# 0091. CI が証明する範囲をツリーから決める

## 状態

採用（ロードマップ V16）。どの証明書にも載らない関数の扱いは [ADR 0150](0150-every-generic-function-of-std-is-proved.md) で置き換えた。関連: [ADR 0011](0011-kei-review-what-humans-read.md)、[ADR 0088](0088-solver-resource-limit.md)、[ADR 0005](0005-ai-friendly-accident-resistant.md)

## 背景

CI の assurance ジョブは、証明するパッケージを手書きの一覧で持っていた。`std/` のうち一覧にあったのは 7 つで、`std/strings`・`std/json`・`std/tls`・`std/x509` などは、ほかのパッケージから import された関数しか証明されていなかった。新しいパッケージを足して一覧に書き忘れると、そのパッケージは証明されないまま CI が通る。また、証明書の比較の手順は `kei cert` のエラーを捨てていたため、証明書が作れなくても CI は失敗しなかった。

## 決定

- `tools/assurance.py` が、`std/` と `compiler/` の直下で `.kei` ファイルを持つディレクトリをすべてパッケージとして列挙し、それぞれに `kei cert PKG --strict` を実行する。一覧は書かない。
- 対象から外すパッケージは `tools/assurance-scope.txt` に理由付きで書く。書き方は 2 種類とする。
  - `via`: そのパッケージ単独では検証できない（`extern fn` を宣言しているため）。関数は、そのパッケージを import するパッケージの証明書の中で証明される。CI は、そこに出てくる関数がすべて証明済みであることを確かめ、どの証明書にも出てこない関数を要約に挙げる。
  - `skip`: 証明書を作らない。理由を要約に出す。
- 次のいずれかに当たれば CI を失敗にする: 証明書が作られなかった、証明書の `ok` が偽、パッケージ自身の関数に証明済みでないものがある、`via` のパッケージの関数が import 先で証明されていない、`tools/assurance-scope.txt` に書いたパッケージが存在しない。
- ジョブの要約に、パッケージごとの関数の数と水準（proved+tested・proved・それ以外）、`via` と `skip` の理由、失敗の一覧を出す。
- 証明書の比較（`kei cert --diff`）は、この手順が作った証明書をそのまま使う。週次の安定性の確認（`stability.yml`）も、同じ一覧（`tools/assurance.py --list`）を使う。

## 結果

- CI が証明するパッケージは、`std/` が 7 から 15 に、`compiler/` は `compiler/...` と同じ 22 になった。`extern fn` を持つ 6 つ（`std/crypto`・`std/fs`・`std/net`・`std/os`・`std/rand`・`std/time`）は `via` とした。
- 全パッケージの証明書を作ったところ、これまでの CI が見逃していた失敗が 2 つ見つかった。証明書の比較の手順が `kei cert` のエラーを捨てていたためである。
  - `compiler/check` と `compiler/gen` の PBT のハーネスが異常終了していた（証明書の `ok` が偽）。木や型の表を、深さを燃料で制限して再帰的にたどる関数（`mentions`・`base_f`・`has_rc_f`）が、PBT の作る循環した入力で深く再帰してスタックがあふれていた。D9 の `has_loop` と同じく、スタックと手数の上限でたどる形に直した。引数の数だけ配列を作る `seed_targets` は、巨大な数が来るとメモリを使い果たしていたので、上限を設けた。
  - `compiler/cli` を証明すると、`std/strings.index` の量化子を使った契約が、キャッシュなしではソルバーの資源上限に達した。V15 の変更で、再帰の仕様関数による契約に直した（[ADR 0089](0089-tracking-contract-strength.md)）。
- 呼び出されていないジェネリック関数は、インスタンスがないので、どの証明書にも出てこない（`std/arrays` の大半など）。今回はこれを失敗にせず、要約の「Declared but in no certificate」に挙げる。インスタンスなしでジェネリック関数を検証する方法は別に考える。
- パッケージを足すと自動で対象に入ること、証明できない関数や証明書の欠けで失敗すること、外したパッケージが理由付きで出ること、存在しないパッケージを外すと失敗することを、`tests/cases/v16.json` で確かめる。
