# 0044. SMT が決められない義務を Lean 4 で証明して取り込む

## 状態

採用。関連: ロードマップ V6、[ADR 0004](0004-smt-first-with-pbt.md)、[ADR 0005](0005-ai-friendly-accident-resistant.md)、[ADR 0036](0036-opaque-reveal-and-lemmas.md)

## 背景

Kei は SMT ソルバー（Z3）を証明の主軸にしている（ADR 0004）。ただし非線形の整数算術のように、Z3 が真偽を決められずに `unknown`（`K0302`）を返す性質がある。例えば `n * n * n - n` が 6 で割り切れることは、`0 <= n <= 1000000` の範囲でも Z3 には決められない。これまでの選択肢は、補題や `assert` で分割するか、テストで済ませるか、関数を作り直すかだった。いずれも、性質そのものを直接証明する手段にはならない。

ロードマップ V6 の内容は、証明義務を Lean 4 の定理として出力し、Lean で証明したものを取り込んで `proved(lean)` とすることである。完了条件は、SMT がタイムアウトする非線形算術の例 1 つを Lean で証明して取り込み、`kei cert` に `proved(lean)` が出ること、Lean 側を `lake build` で再検査できることだった。

決める必要があったのは、次の 4 点である。

- どの義務を出力し、どう Lean に訳すか。
- 証明を、何をもって受け入れるか。
- 書き手（人やエージェント）が、証明ファイルで偽の性質を通せないようにする方法。
- 証明書での扱い。

## 決定

### 出力

- 出力するのは、ソルバーが決められなかった義務（`K0302`）だけとする。反例が見つかった義務（`K0301`）は偽なので出力しない。
- 訳すのは、正確に訳せる断片に限る。具体的には、整数と真偽値の定数、`+ - *`、0 でない数値リテラルによる除算と剰余（Kei の切り捨ては `Int.tdiv`・`Int.tmod`、ユークリッド除算は `Int.ediv`・`Int.emod`）、比較、論理結合子、`if` である。0 による除算は SMT と Lean で意味が違うため、除数が変数の義務は訳さない。数値リテラルには必ず `: Int` を付ける。付けないと、変数を含まない `0 - 1` を Lean が自然数として読み、0 になってしまう。
- 前提のうち断片の外にあるもの（配列や文字列についての事実など）は落とす。前提を減らすと命題は強くなるだけなので、健全性は保たれる。結論が断片の外にある義務は出力しない。
- 義務は、関数名・義務の種類・命題のハッシュ（SHA-256 の先頭 8 バイト）を並べた名前の定理になる。コードや契約が変わって命題が変われば名前も変わるため、古い証明が新しい義務に使われることはない。同じ名前で命題の違う義務が 2 つあれば、どちらも受け入れない。
- `kei export-lean [path]` は、パッケージでは `lean/`、単一ファイル NAME.kei では隣の `lean-NAME/` に Lake プロジェクトを書く。中身は `KeiObligations.lean`（義務ごとの `def NAME : Prop`、毎回書き直す）、`Proofs.lean`（初回だけ `sorry` のひな型を書き、以後は書き手のもの）、`lakefile.toml`、`lean-toolchain`（Lean 4.36.0）である。`Proofs.lean` に足りない定理と、もう求められていない定理を表示する。
- 検証の診断では、出力できる `K0302` に `lean`（定理名と命題）を付け、テキストでは `kei export-lean` で証明できることを 1 行で示す。

### 受け入れ

`kei verify`・`kei build`・`kei cert` は、ソルバーの後に、`Proofs.lean` が定理を宣言している未決定の義務を Lean で検査する。手順は次のとおり。

1. `Proofs.lean` を 1 度だけ読み、Lean を動かす前に調べる。`import` は `KeiObligations` だけを許す。Lean のプレリュードには証明に要るタクティク（`omega`・`grind`・`decide` など）があり、エラボレーターを拡張する手段はない。コメントの外に、構文の追加（`macro`・`syntax`・`notation`・`infix` など）、メタプログラム（`elab`・`#eval`・`run_cmd`）、`axiom`、`unsafe`、属性（`@[..]`・`attribute`）、`set_option`、外部コード（`extern`・`implemented_by`）、`module` が現れれば拒否する。文字列リテラルや «引用名» も拒否する。コメントの読み取りを誤らせる手段になるからである。
2. 一時的な専用ディレクトリに、Kei が書いた Lake ファイル・`lean-toolchain`・**いま Kei が作った命題**の `KeiObligations.lean` と、手順 1 で調べた `Proofs.lean` の中身だけを置いて `lake build` する。プロジェクトの `KeiObligations.lean`（書き換えられるかもしれない）、`lakefile.lean` のようなビルドスクリプト、`.lake` の古いビルド結果は使わない。
3. 付属の `leanchecker` で、`Proofs` のすべての宣言をカーネルに通し直す。カーネルの検査を飛ばして足された宣言は、ここで捕まる。
4. 定理ごとに `theorem kei_check : KeiObligations.NAME := @NAME` と `#print axioms kei_check` だけのファイルを検査する。エラーも警告もなく、依存する公理が Lean の標準の 3 つ（`propext`・`Classical.choice`・`Quot.sound`）だけのときに受け入れる。`sorry`、利用者の `axiom`、`native_decide`（`Lean.ofReduceBool`）は拒否される。型強制で別の命題の定理を当てはめても、強制の中の `sorry` が公理として現れる。
5. Lean の各段階には 10 分の上限を設ける。

受け入れた義務は診断から消え、その関数の証明済みの数に加わる（出力の `lean` に数える）。宣言されているのに受け入れなかった定理には、理由を付けた `K0307` を出す。プロジェクト全体を検査できなかったとき（Lean が見つからない、`lake build` の失敗、手順 1 の拒否、カーネルの拒否）も `K0307` で、義務は `K0302` のまま残る。黙って未証明に戻すことはしない。

### 証明書

- `kei cert` の水準に `proved(lean)` と `proved(lean)+tested` を加える。強い順に `proved+tested`・`proved`・`proved(lean)+tested`・`proved(lean)`・`tested`・`unverified` と並べる。Lean による証明は SMT の証明より信頼基盤が広い（Lean のカーネルと、Kei による義務の翻訳が加わる）ため、`proved` より下に置く。そのため `kei cert --diff` は、proved から proved(lean) への変化を水準の低下（`K0603`）として報告する。
- Lean の証明を使った証明書は、`trusted_base` に Lean 4 のカーネルと Kei の翻訳を加える。
- `kei review` は proved(lean) を証明済みとして扱う。

## 結果

- `tests/lean/cube.kei` の `cube_diff`（`ensures result % 6 == 0`、`return n * n * n - n`）は、Z3 では `K0302` になる。`tests/lean/lean-cube/Proofs.lean` の証明（6 で割った余りで場合分けし、`omega` と `grind` で閉じる）を取り込むと、`kei verify` は「4/4 obligations, 1 in Lean」、`kei cert` は `proved(lean)+tested` になる。CI は Lean 4.36.0 を入れて、この検査を毎回行う（`tests/lean.rs`）。
- 独立レビューでは、偽の契約を `proved(lean)` にする方法が 5 つ見つかった。公理を検査する項の取り違え、プロジェクトの命題ファイルの信用、ビルド結果とビルドスクリプトの信用、`import` の読み取りの甘さ、自然数として読まれるリテラルである。どれも上の手順で塞ぎ、再現例がすべて拒否されることを確かめた。
- 訳せるのは整数と真偽値の断片だけで、配列・文字列・構造体についての義務は出力されない。ソルバーは義務を毎回もう一度試すので、Lean で証明した義務でも `kei verify` の時間は短くならない。
- 定理の名前は命題のハッシュを含むため、無関係な変更で変数の番号や前提が変わっても、証明を書き直す必要が出ることがある。`kei export-lean` が、足りない定理ともう求められていない定理を示す。
- LSP と `--spec-check` は Lean の検査を行わない。その義務は未決定のまま示されるので、安全側に倒れる。
