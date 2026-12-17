# 0071. `kei` のコマンドは `keifront` が実行し、Rust の `kei` は引数を渡すだけにする

## 状態

採用（ロードマップ R6d）

## 背景

R6c で stage0 がなくなり、`compiler/` で言語の全機能を使えるようになった。残っている Rust のコードの大半は CLI（`src/main.rs` と各コマンドのモジュール）である。最終的には `kei` そのものを Kei 製にする（R6e）が、コマンドを一度に移すと、どこで出力が変わったのかを確かめられない。R2（ADR 0066）と R6a・R6b（ADR 0070）では、移した部分の出力を全プログラムで Rust 版と比べてから既定を切り替えた。CLI も同じ方法で移す。

コマンドの出力は、人よりも AI のエージェントやスクリプトが読むことが多い。診断の文面・`--json` の書式・終了コードが移植で少しでも変わると、それを読む側が壊れる。

## 決定

- `keifront` に `--cli CMD ARGS...` を足す。移したコマンドは、Rust の `kei` が引数を `keifront` に渡し、標準出力・標準エラー・終了コードをそのまま返す。プログラムを読むコマンドでは、`keifront` が自分でモジュールを探して build list を作る（R6d2 でモジュールの解決を移すまでは、Rust の `kei` が `--resolved`・`--dep` を付けていた）。
- `KEI_RUST_CLI=1` で Rust 版のコマンドを使う。Rust 版は R6e で消す。
- コマンドの実装は新しいパッケージ `compiler/cli` に置き、他の `compiler/` のパッケージと同じく全関数を証明する。
- 移したコマンドごとに、`tests/cli_port.rs` で Rust 版と Kei 版の標準出力・標準エラー・終了コードが一字一句一致することを確かめる。対象はリポジトリの全ファイル・全パッケージと、誤りを含むプログラム（`tests/ui`・`tests/fix`）である。`--json` の書式は `serde_json::to_string_pretty` と同じにする。
- 最初に移すのは `kei check` と `kei explain`、凍結した契約（`kei.spec`、ADR 0042）との照合である（R6d1）。照合は `kei core` の形式を S 式として読み直して行う。各宣言のダンプは core のテキストの部分文字列になるので、Rust 版と同じハッシュが得られる。SHA-256 は `std/crypto.sha256`（同梱の HACL*）を使う。
- 凍結記録を書く処理（`kei spec-lock`）はまだ Rust に残すが、隠しコマンド `kei __spec-record [--kei] PATH` で、書く内容を Rust 版と Kei 版の両方で出せるようにする。`tests/cli_port.rs` はこれを全パッケージで比べる。
- 契約の表示に出る文字列リテラルは、両方の版で Kei の書き方にそろえる。`"`・`\`・改行・復帰・タブ・NUL はエスケープし、そのほかの ASCII 制御文字は `\u{..}` で書き、それ以外の文字はそのまま書く。これまでの Rust 版は Rust の `{:?}` で書いていたので、結合文字などが `\u{302}` のように Kei のソースにない書き方で表示されていた。

## 結果

- `kei check`（テキスト・`--json`）は 258 件のファイルとパッケージで、`kei explain` は K0000〜K0999 のすべてのコードで、Rust 版と一字一句一致した。凍結記録はリポジトリの全パッケージで同じ内容になり、凍結したパッケージに契約の変更・削除・追加や壊れた記録があるときの診断も一致した。違いは、記録が JSON として読めないときの理由の文面だけである（JSON パーサの言い回しが違う）。
- 速さは Rust 版と同等である（`compiler/verify` の `kei check` は 0.58 秒対 0.60 秒、`std/strmap` は 0.04 秒対 0.05 秒）。数 MB の文字列リテラルを含む `compiler/genrt` の凍結記録も 0.5 秒で作れる。
- R6d2 では、モジュールの解決（`kei.mod`・`kei.sum`・Minimal Version Selection・git での取得）と `kei new`・`kei get`・`kei mod` を移した。移したコマンドには Rust の `kei` が build list を付けず、`keifront` が自分でモジュールを探して build list を作る。git の標準エラーは一時ファイルに受けて、失敗の理由として Rust 版と同じ文面で表示する。ローカルの git リポジトリを相手にした一連の操作（作成・`tidy`・`get` でのバージョンの上げ下げ・取得・検証・キャッシュの改ざん・`replace`）で、表示と `kei.mod`・`kei.sum` の中身が Rust 版と一致した。
- R6d3 では、`kei verify` の証明の段取りを移した。`keifront --cli prove` が、パッケージを並行に読み、検証キャッシュを引いたうえで、複数のパッケージが共有する関数は 1 回だけ証明するようにまとめ、残りをコア数ぶんの `keifront --serve` プロセスに並行に配り、きれいに証明できた関数をキャッシュに書く。並行には `scope` のタスクとチャネルを使う。キャッシュの鍵は `compiler/cli/vkey.kei` が core のテキストから計算し、`src/vcache.rs` と一致することを全パッケージで確かめる（`kei __cache-keys [--kei] PATH`）。そのため Rust 版と Kei 版はキャッシュを共有できる。std・examples・tests の全パッケージで、`kei verify` の出力が Rust 版と一致した。反例の再実行・ループ不変条件の候補・Lean への書き出しは、まだ Rust の `kei` が行う。
- R6d3 を進める途中で、ランタイムの不具合が見つかった。複数のスレッドが同時に子プロセスを起動すると、パイプの端がほかの子プロセスに受け継がれ、子プロセスを止めるときに入力の終わりが届かずに待ち続けた。パイプは作るときから close-on-exec にする（Linux では `pipe2`）。
- R6d4 では、`kei verify` のコマンドを `keifront` に移した（`keifront --cli verify`）。`keifront` がパッケージを読み、凍結した契約と照合し、証明する。すべての関数が診断なしで証明できたパッケージは、報告（テキスト・`--json`）も `keifront` が出す。反例を再実行する、ループ不変条件の候補を探す、Lean の証明を確かめるといった続きの仕事があるパッケージは、`keifront` が判定を標準入力に渡して `kei __verify-rest` を呼ぶ。Rust の `kei` がそのパッケージを読み、これまでどおりに報告を仕上げる。これで、証明できたパッケージを Rust の `kei` が読み込むことはなくなった。std・examples・tests の全パッケージで、出力（テキスト・`--json`）と終了コードが Rust 版と一致した。違うのは `dir/...` での注記（`note:`）の位置だけで、Kei 版は各パッケージの `== PATH` の行の後に出す。Rust 版は読み込みの途中で出すので、並び順が実行ごとに変わることがあった。
- R6d3 の時点では、複数パッケージの `kei verify` が Rust 版より 1 割ほど遅かった。原因は二重の読み込みではなく、仕事の振り分けにあった。Kei 版は関数の手間を core のテキストの長さから見積もっていたが、Rust 版は文の数から見積もっていたため、塊の分け方が違っていた。Kei 版も文の数で見積もるようにすると、速さは Rust 版と同じになった（キャッシュなしの `examples/...` で 2.4 秒対 2.4 秒、キャッシュありの `compiler/check` で 0.46 秒対 0.46 秒）。凍結した契約との照合も、記録があるパッケージでだけプログラムを読むようにした。
- R6d5 では、`kei test` を `keifront` に移した（`keifront --cli test`）。PBT の初期入力をソルバーに求める部分（`compiler/verify/seeds.kei`）は Rust 版と同じ Z3 スクリプトを作り、std・examples・tests・compiler の全パッケージで入力が一致する（`kei __seeds [--kei] PATH`）。`keifront` は保存済みの回帰入力を読み、ハーネスを生成し、`kei build` と同じ C コンパイラ（`KEI_CC`、同梱の zig、PATH の zig、`cc` の順）でビルドし、関数ごとの結果がそろうまで実行する。ハーネスが出す JSON の数値は、Rust 版が `serde_json` で書き直していた表記（`5.526758770238406e+19` のような指数の書き方）にそろえる。std・examples・tests の 90 か所で、出力（テキスト・`--json`）と終了コードが Rust 版と一致し、合計時間もほぼ同じだった（579 秒対 591 秒）。違うのは C コンパイラが失敗したときの一時ファイルのパスだけである。プロトコルを含むプログラムは、探索器をまだ Rust の `kei` が動かすので、`keifront` が `kei __test-rest` に任せる。
- R6d6 では、`kei verify` の残りの仕事を `keifront` に移した。移したのは、証明できなかった関数の反例をハーネスで再実行して「反例で再現した」「テストで見つかった」「再現しなかった」を添える処理と `--save-regressions`（`compiler/cli/vrest.kei`）、Lean に任せた義務を `lake build` と `leanchecker` で確かめる処理（`compiler/cli/lean.kei`）、およびループ不変条件の候補を実行時のループ先頭の状態で絞り込み、Houdini 法で証明できる組を探して修正案（`fix`）にする処理（`compiler/cli/infer.kei`）である。候補探しは Rust 版と同じく関数あたり 30 秒で打ち切るので、`compiler/cli` は `std/time` を使う。std・examples・tests の全ファイルで、出力（テキスト・`--json`・`--strict`）と終了コードが Rust 版と一致した。`kei __verify-rest` は、`keifront` の証明ワーカーが判定を返さなかった関数があるときの予備としてだけ残す。
- R6d7 では、プロトコルを含むプログラムの `kei test` と `kei check-protocol` を `keifront` に移した（`compiler/cli/protocols.kei`）。`compiler/gen` が生成した探索器をビルドし、各プロトコルを探索し、ガードを外した変異体を走らせ、アクターをランダムな操作列で試す。不変条件の帰納法による証明（ADR 0054）は、`keifront --serve` が新しい要求 `?induct\tN` で受ける。`init` と各 action の関数に不変条件を `ensures` として足した写しを作り、Kei 製の検証器で証明する（`compiler/verify/induct.kei`）。tests/protocol と examples の 11 プログラムで、どちらのコマンドも出力（テキスト・`--json`）と終了コードが Rust 版と一致し、速さも同じだった。これで `kei __test-rest` はなくなった。
- R6d8 では、`kei build` と `kei run` を `keifront` に移した（`compiler/cli/bcmd.kei`）。読み込み、凍結した契約との照合、`kei verify` と同じ証明（キャッシュと並行実行を含む。反例の再実行と不変条件の候補探しはしない）、`--allow-tested` のときの PBT、`compiler/gen` による C 生成、C コンパイラでのビルド、`kei run` での実行までを `keifront` が行う。生成した C は従来どおり SHA-256 で名付けたキャッシュ（`$KEI_HOME/cache/cc`）に置く。プログラムを実行するには、標準入出力を引き継ぐ既存の `std/os.run` を使うので、extern は増えていない。証明器が答えを返さなかった関数は、Rust 版のように Rust の検証器で証明し直さず、`K0303` を付けて証明されなかったものとして扱う。examples・std・tests の 7 プログラムで、`kei build` の 5 通り・`kei run` の 3 通りのフラグについて、出力・終了コード・ビルドしたプログラムが Rust 版と一致した。
- R6d9 では、`kei fix` と `kei spec-lock` を `keifront` に移した（`compiler/cli/fixcmd.kei`）。`kei fix` は、読み込みと型検査の誤りに付いた修正案（`compiler/cli/fix.kei`）を 1 つずつ当て、その誤りが消えなかった修正は元に戻す。編集の位置を文字単位で数えてファイルに適用する処理も Kei に移した。`kei spec-lock` は、凍結の記録（`compiler/cli/speclock.kei` の `entries`・`record_text`）を書き、受け入れた変更を報告する。tests/fix の 23 件について、テキスト・`--json` と `--dry-run` の有無の 4 通りで、出力・終了コード・書き換えたファイルが Rust 版と一致した。`kei spec-lock` も、新しい凍結、契約を変えた後の再凍結、読み込みの誤り、パッケージの一部だけを凍結しようとした場合で一致した。
- R6d10 では、`kei test --simulate` と `kei export-lean` を `keifront` に移した（`compiler/cli/simcmd.kei`、`compiler/cli/lean.kei`）。`kei test --simulate` は決定的スケジューラのプログラムを C コンパイラでビルドし、種を 32 個ずつ 1 つのシェルの中で順に実行して、そのかたまりをコア数ぶん並行に走らせる。シェルを種ごとに起動すると Rust 版の約 2 倍かかったが、まとめることで同じ速さになった。1 回の実行は 60 秒で打ち切る（`timeout` コマンドがあれば使い、なければ見張りのサブシェルで止める）。報告は、最初に失敗した種より前の結果だけから作る。Rust 版は失敗した後に終わった実行も `max_steps` に数えるため、並行に走った種しだいで値が変わることがあった。Kei 版の報告は常に同じになる。tests/sim の全プログラムなど 28 通りで、出力と終了コードが Rust 版と一致した。`kei export-lean` は、Z3 で証明できなかった義務を Lean の定理として書き出し、既存の証明を残したまま古くなった定理と足りない定理を報告する。初回の書き出し・再実行のほか、古い証明や足りない証明がある場合・義務がない場合・ファイルがない場合でも Rust 版と一致した。
- R6d11 では、`kei verify --spec-check` と `kei verify --stability N` を `keifront` に移した（`compiler/cli/speccheck.kei`）。どちらも、プログラムを読み込んだ `keifront --serve` をコア数ぶん起動し、要求を配る。`--spec-check` は、関数ごとの空虚さ・自明な `ensures`・満たせない `ensures` の検査と変異体を、Rust 版と同じ順に同じまとまりで尋ねる（変異体は 1 つずつ先に、契約の検査は小さなまとまりで）。変異させる箇所は `compiler/verify` の `spec_fns` が数える。`--stability` は、N 回の実行を関数 1 つずつの要求にして、`?seed` で種を変えた同じプロセスに配る。Rust 版は 1 回ごとに全関数を終えてから次へ進むが、Kei 版は実行の区切りを待たないので、少し速い。報告は、時間以外は Rust 版と一致した（tests/spec_quality・例・標準ライブラリなど）。応答のないまま終わった要求は 1 回だけ尋ね直し、それでも答えがなければ決まらなかったものとして扱う。
- 比較の途中で、Rust 版にもある不具合が 2 つ見つかった。引数の名前が C の予約語（`std/http` の `default` など）だと、ハーネスの C がコンパイルできない。`--seed` が 10^17 以上だと、ハーネスの乱数の種が -1 になる。2 つとも Rust 版と Kei 版の生成器で直した。ハーネスの引数の欄は、本体のコードの変数と同じく `v_` を付けた名前にし、種は 64 ビットのまま `keifront --harness` に渡す。
- `declassify(x)` は Rust 版が core を読むときに `x` に置き換えるので、Kei 版も照合の前に同じ置き換えをする。秘密をどこで公開するかは、関数が約束することには含めない。
