# 設計判断の記録（ADR）

Kei の設計で、後から「なぜこうなっているのか」を確かめたくなる判断を 1 件 1 ファイルで残します。

| 番号 | 判断 | 状態 |
|---|---|---|
| [0001](0001-kei-compiler-is-primary.md) | 新しい言語機能は Kei 製コンパイラにだけ実装し、Rust 版フロントエンドは凍結する | 採用 |
| [0002](0002-network-concurrency-model.md) | ネットワークの並行モデル（イベントループ＋プリフォーク） | 採用 |
| [0003](0003-errors-as-values-and-safe-types.md) | 失敗は値で返し、危険な入力は型で防ぐ | 採用 |
| [0004](0004-smt-first-with-pbt.md) | 検証は SMT 自動証明を主軸に、PBT を並ぶ柱に、Lean を逃げ道にする | 採用 |
| [0005](0005-ai-friendly-accident-resistant.md) | 設計の軸: AI が扱いやすく、事故が起こりにくいこと | 採用 |
| [0006](0006-tls-and-crypto-policy.md) | TLS と暗号は現代的な方式だけを採用し、耐量子のハイブリッドを既定にする | 採用（証明書の検証は 0019 で置き換え） |
| [0007](0007-generics-by-monomorphization.md) | ジェネリクスは単相化し、インスタンスごとに検証する | 採用 |
| [0008](0008-option-result-and-question-mark.md) | `Option`・`Result` は `std/core` に置いて import なしで使えるようにし、`?` は文の値に限定する | 採用 |
| [0009](0009-kei-fmt-token-layout.md) | `kei fmt` はトークン列の空白だけを整え、改行は書き手に任せる | 採用 |
| [0010](0010-recursive-types-by-boxing.md) | 再帰型は箱に包んで実装し、検証では再帰定義と大きさで扱う | 採用 |
| [0011](0011-kei-review-what-humans-read.md) | `kei review` で、人が読むべき変更と機械が保証した変更を分けて示す | 採用（機械が保証した変更の条件は 0053 で変更） |
| [0012](0012-portable-cpu-by-default.md) | `kei build` は既定で、別のマシンでも動く CPU 水準のコードを生成する | 採用 |
| [0013](0013-structural-equality-in-contracts.md) | 仕様の中の `==` はすべての型で構造的等価とし、フロントエンドが比較関数を生成する | 採用 |
| [0014](0014-hash-maps-strmap-intmap.md) | Map と Set は、キーの型ごとのパッケージとして Kei で実装し、索引の不変条件まで証明する | 採用 |
| [0015](0015-if-expressions-and-typed-empty-arrays.md) | 式としての `if` と `Bool` の `match` を入れ、`[]` は使う場所の型から決める | 採用 |
| [0016](0016-json-values-and-strict-parsing.md) | JSON は木の値として表し、数値はテキストのまま保持し、厳格に受理する | 採用 |
| [0017](0017-fixed-width-integers.md) | 固定幅整数は `Int` の篩型として入れ、ラップとビット演算は組み込み関数で明示する | 採用 |
| [0018](0018-bundled-hacl-crypto.md) | 暗号プリミティブは HACL\* の検証済み C を 1 ファイルにまとめて同梱し、HMAC と HKDF は Kei で書く | 採用 |
| [0019](0019-certificate-chain-signatures.md) | 証明書チェーンの署名は WebPKI に合わせて受け入れ、ハンドシェイクの署名は現代的な方式だけにする | 採用 |
| [0020](0020-proof-stability.md) | 証明の安定性は、Z3 のシードと事実の並び順を変えて繰り返し証明して測る | 採用 |
| [0021](0021-tls-protocol-in-kei.md) | TLS 1.3 のプロトコルは Kei で書いて証明し、暗号だけを検証済みの C に任せる | 採用 |
| [0022](0022-spec-quality-check.md) | 仕様の品質は、前提の矛盾・自明な事後条件・変異テストの 3 つで調べる | 採用（満たせない事後条件の検査を 0055 で追加） |
| [0023](0023-x509-validation.md) | 証明書は厳格に解析し、チェーンは理解できる規則だけで検証する | 採用 |
| [0024](0024-replay-counterexamples.md) | 反例は実行して確かめてから「バグ」と呼び、確かめた入力を回帰テストとして残す | 採用 |
| [0025](0025-tls-server.md) | TLS サーバーはクライアントと同じ状態機械で書き、署名は Ed25519 と RSA-PSS に限る | 採用 |
| [0026](0026-hybrid-key-exchange.md) | 鍵交換は X25519MLKEM768 を優先し、ML-KEM は libcrux の検証済み C を同梱する | 採用 |
| [0027](0027-diagnostics-and-kei-fix.md) | 診断に修正案を機械可読なパッチとして付け、`kei fix` は誤りが減るときだけ適用する | 採用 |
| [0028](0028-function-values-by-defunctionalization.md) | 関数値は渡された関数ごとに特殊化し、ラムダは単一の式に限る | 採用 |
| [0029](0029-fine-grained-capabilities.md) | `Io` を細分化したケイパビリティに分け、エフェクトはケイパビリティ引数と `decreases *` で表す | 採用 |
| [0030](0030-u64-as-bit-pattern.md) | `U64` は 64 ビットのビット列として持ち、`Int` とは行き来させない | 採用 |
| [0031](0031-structured-concurrency.md) | 構造化並行は純粋な関数のタスクで始め、値はスポーン時に移して検証器は逐次の呼び出しとして読む | 採用 |
| [0032](0032-path-fs-time-rand.md) | パス操作は純粋な関数として証明し、ファイル・時刻・乱数は失敗と単位を型と名前で明示する | 採用 |
| [0033](0033-f64-finite-values.md) | `F64` は有限値だけを持ち、演算の結果が有限であることを証明する | 採用 |
| [0034](0034-channels.md) | チャネルはスコープに属し、送るのはタスクだけにして、送り手が全員終わったら閉じる | 採用 |
| [0035](0035-language-server.md) | 言語サーバーは保存したファイルを検証し、コマンドラインと同じ診断を出す | 採用 |
| [0036](0036-opaque-reveal-and-lemmas.md) | 定義を隠す opaque spec fn と、ゴーストの補題 lemma fn を加える | 採用 |
| [0037](0037-kei-spec-for-models.md) | モデル向けの言語仕様を英語で書き、コンパイラに埋め込んで kei spec で出す | 採用 |
| [0038](0038-acceptance-examples.md) | 受け入れ例 example を、契約から結果が導けることの証明として加える | 採用 |
| [0039](0039-protocols-and-bounded-model-checking.md) | protocol を通常の宣言に展開し、有界の明示状態探索で検査する | 採用（不変条件の帰納的証明を 0054 で追加） |
| [0040](0040-actor-refinement-and-stateful-testing.md) | actor の action がプロトコルの action の精緻化であることを証明し、ランダムな action 列でも確かめる | 採用 |
| [0041](0041-vericoding-benchmark.md) | AI 向けベンチは契約だけを渡し、証明書で採点する | 採用 |
| [0042](0042-frozen-contracts.md) | 契約を kei.spec に凍結し、食い違いですべてのコマンドを止める | 採用 |
| [0043](0043-invariant-candidates.md) | 失敗したループに、証明済みの不変条件の候補を添える | 採用 |
| [0044](0044-lean-export.md) | SMT が決められない義務を Lean 4 で証明して取り込む | 採用 |
| [0045](0045-tasks-with-capabilities.md) | タスクはケイパビリティを受け取れ、ハンドルのないタスクはスコープの終わりで待つ | 採用 |
| [0046](0046-tested-externs.md) | extern の契約を、C の実装に対するテストで裏付ける | 採用 |
| [0047](0047-http-task-per-connection.md) | std/http に 1 接続 1 タスクの API を加え、実行時は OS スレッドのまま計測する | 採用 |
| [0048](0048-light-tasks.md) | I/O をするタスクを、少数の OS スレッドの上の軽量タスクとして動かす | 採用 |
| [0049](0049-kei-doc.md) | `kei doc` は宣言を書かれたとおりに示し、Kei 製のフロントエンドで作る | 採用 |
| [0051](0051-release-archives.md) | 配布物に Z3 と Zig を同梱し、`install.sh` で 1 行でインストールする | 採用 |
| [0052](0052-built-in-constraints-eq-ord.md) | 制約は組み込みの `Eq` と `Ord` だけとし、型の構造から決める | 採用（`Str` の順序の公理は 0104 で訂正） |
| [0053](0053-review-reads-what-contracts-leave-open.md) | `kei review` は、契約が決めていない挙動の変更を人に読ませる | 採用 |
| [0054](0054-inductive-protocol-invariants.md) | プロトコルの不変条件を帰納法で証明し、できなければ探索した範囲までの保証として示す | 採用 |
| [0055](0055-unsatisfiable-ensures.md) | どの結果も満たせない `ensures` を仕様品質の検査で報告し、`extern` では証拠の失敗とする | 採用 |
| [0056](0056-http-router.md) | std/http のルーターはタグを返し、ミドルウェアは関数呼び出しで書く | 採用 |
| [0057](0057-named-capability-sets.md) | ケイパビリティの組に名前を付け、包含で受け渡す | 採用 |
| [0058](0058-diagnostic-reasons.md) | 多義な診断コードに、安定した `reason` を付ける | 採用 |
| [0059](0059-deterministic-simulation.md) | 決定的シミュレーションは main を単一スレッドのスケジューラで走らせる | 採用 |
| [0060](0060-specification-reads-within-bounds.md) | 仕様の中の添字・`substr`・関数呼び出しにもコードと同じ前提を課す | 採用 |
| [0061](0061-ml-dsa-and-ml-kem-1024.md) | ML-DSA は mldsa-native の C を同梱し、ML-KEM-1024 を加える | 採用 |
| [0062](0062-hash-and-generic-maps.md) | `Hash` は型の構造から決め、ハッシュの値は決めない | 採用 |
| [0063](0063-show.md) | `Show` は宣言で持ち、`to_str` は値を Kei のリテラルで書く | 採用 |
| [0064](0064-secret-values.md) | 秘密値の型 `Secret<T>` で、秘密に依存する分岐・添字・比較を型検査で止める | 採用 |
| [0065](0065-review-runs-old-and-new-bodies.md) | `kei review` は、契約が決めていない本体の新旧を同じ入力で実行して比べる | 採用 |
| [0066](0066-verifier-port-by-identical-obligations.md) | 検証器の Kei 移植は、Rust 版と一字一句同じ義務を出すことで確かめる | 採用 |
| [0067](0067-run-io.md) | 外部プログラムとの入出力は `std/os.run_io` の 1 関数で行う | 採用 |
| [0068](0068-kei-verifier-by-default.md) | `kei verify` は Kei 版の検証器で証明し、キャッシュは当面 Rust 側に置く | 採用 |
| [0069](0069-child-processes.md) | 子プロセスとの対話を `std/os` の `start`・`exchange`・`stop` で行い、`kei verify` は `keifront` に関数を配る | 採用 |
| [0070](0070-rust-removal-plan.md) | Rust のコードは、Rust 版と同じ出力を全プログラムで確かめながら段階的に Kei に移して撤去する | 採用 |
| [0071](0071-cli-in-keifront.md) | `kei` のコマンドは `keifront` が実行し、Rust の `kei` は引数を渡すだけにする | 採用 |
| [0072](0072-kei-driver.md) | `keifront` を `kei` にし、Rust の撤去を段階に分ける | 採用 |
| [0073](0073-compiler-fuzzing.md) | コンパイラのファズは、生成器が自分で計算した出力と比べる | 採用 |
| [0074](0074-reproducible-signed-releases.md) | リリースは 2 回ビルドして一致を確かめ、Sigstore の証明と SBOM を付ける | 採用 |
| [0075](0075-language-freeze-and-compatibility.md) | 言語仕様は文法を含めて `kei spec` に置き、Kei 1 の互換性は証明まで約束する | 採用 |
| [0076](0076-benchmark-suite-and-regression-warnings.md) | ベンチは 10 本に増やし、10% の悪化を警告し、表は main への push で書き直す | 採用 |
| [0077](0077-ownership-moves-and-borrows.md) | 生成する C は、借用・最後の使用での移動・フィールドの取り出しで参照カウントを減らす | 採用 |
| [0078](0078-pool-buffers-of-any-element-size.md) | 小さなバッファは要素の大きさによらず空きリストに戻し、空きリストは大きさで上限を決める | 採用 |
| [0079](0079-compact-boxes-for-recursive-types.md) | 再帰的な型の箱は、参照カウントと値だけの専用の表現にする | 採用 |
| [0080](0080-replay-composite-counterexamples.md) | 配列・構造体・列挙型・文字列の反例も、テキストでハーネスに渡して実行する | 採用 |
| [0081](0081-one-verdict-for-short-test-runs.md) | 求めた件数を試せなかった PBT は「通った」と表示せず、証拠にも数えない | 採用 |
| [0082](0082-v1-order-by-what-humans-need-not-read.md) | v1.0 までの残りの項目を「人が読まなくてよい部分を任せられること」の順に並べる | 採用 |
| [0083](0083-small-inputs-in-order.md) | PBT は乱数の前に小さい入力を総当たりし、前提で捨てた入力をケースと分けて示す | 採用 |
| [0084](0084-first-run-and-long-counterexamples.md) | 初回の C ライブラリの準備を知らせて install.sh で済ませ、長い反例は先頭と末尾を示す | 採用 |
| [0085](0085-diagnostics-point-at-the-cause.md) | 診断は失敗の原因の場所と、その場所に合う手当てを示す | 採用 |
| [0086](0086-unused-private-declarations.md) | 使われていない非公開の型と関数に警告を出す | 採用 |
| [0087](0087-for-loops.md) | `for i in lo..hi` は `while` に展開する糖衣にする | 採用 |
| [0088](0088-solver-resource-limit.md) | 証明の打ち切りは Z3 の資源上限で決める | 採用 |
| [0089](0089-tracking-contract-strength.md) | 仕様の強さを週次で測り、誤った実装の一覧で確かめる | 採用 |
| [0090](0090-changes-that-need-approval.md) | 人の承認が要る変更を CI で止める | 採用 |
| [0091](0091-assurance-scope.md) | CI が証明する範囲をツリーから決める | 採用 |
| [0092](0092-update-expressions.md) | 値の一部を置き換える更新式 `with` | 採用 |
| [0093](0093-review-summary-card.md) | 人が読む箇所の要約と確認カード | 採用 |
| [0094](0094-review-levels.md) | レビューの段階（trust・normal・strict） | 採用 |
| [0095](0095-faster-assurance-ci.md) | CI の assurance ジョブから重複した作業を除く | 採用 |
| [0096](0096-trust-rate.md) | trust で通る変更の割合を測る | 採用 |
| [0097](0097-settled-without-a-reader.md) | 証明以外の根拠で確かめた変更を、人が読む項目から外す | 採用 |
| [0098](0098-review-reads-the-sources.md) | 何が変わったかはソースから、どこまで確かめたかは証明書から読む | 採用 |
| [0099](0099-harness-in-parts.md) | 大きなテストハーネスを、いくつかのプログラムに分けて同時にコンパイルする | 採用 |
| [0100](0100-one-c-library-per-target.md) | zig の C ライブラリを、対象と CPU の水準ごとに 1 回だけ作る | 採用 |
| [0101](0101-functions-that-are-gone.md) | 消えた関数は、保証が失われるときだけ失敗にする | 採用 |
| [0102](0102-one-state-after-branches.md) | 分岐のあとの状態を 1 つにまとめる | 採用 |
| [0103](0103-names-of-the-compiler.md) | コンパイラが作る名前は、利用者が書けない名前にする | 採用 |
| [0104](0104-axioms-hold-of-every-value.md) | 検証器の公理は、ソルバーの中にしかない値についても成り立つように書く | 採用 |
| [0105](0105-proved-facts-where-they-were-proved.md) | 関数について証明したことは、証明した範囲でだけ使う | 採用 |
| [0106](0106-unoptimized-harness.md) | テストのプログラムは最適化せず、C のライブラリだけを最適化する | 採用 |
| [0107](0107-certificates-together.md) | いくつものパッケージの証明書を 1 回で作り、共通の関数の証明を分け合う | 採用 |
| [0108](0108-programs-in-parts.md) | 大きなプログラムの C は、4 つに分けて同時にコンパイルする | 採用 |
| [0109](0109-c-libraries-apart.md) | 暗号の C ライブラリは、プログラムとは別に 1 回だけコンパイルする | 採用 |
| [0110](0110-answers-after-an-error.md) | ソルバーがエラーを出したら、その後の答えは使わない | 採用 |
| [0111](0111-only-what-an-obligation-names.md) | ソルバーには、義務が触れる定義と型だけを渡す | 採用 |
| [0112](0112-stability-of-what-changed.md) | 証明の安定性は、証明が変わりうる関数だけを、5 回ずつ測る | 採用 |
| [0113](0113-long-outputs-in-review.md) | `kei review` の出力の比較は、長い文字列を要約し、行を文字列のまま比べる | 採用 |
| [0114](0114-macos-where-it-matters.md) | macOS のチェックは 1 台のマシンで済ませ、macOS に関わる PR と main で動かす | 採用 |
| [0115](0115-assurance-jobs-side-by-side.md) | assurance は、証明書の組と同時に始めて、組が終わるのを中で待つ | 採用 |
| [0116](0116-kei-from-main.md) | 同じソースの kei は、CI で作り直さずに main が作ったものを使う | 採用 |
| [0117](0117-certify-a-stacked-base-in-shards.md) | 積んだ PR の base の証明書も、組に分けて作る | 採用 |
| [0119](0119-running-models-on-the-benchmark.md) | AI ベンチは Claude Code の CLI でモデルを動かし、道具は証明器だけを渡す | 採用 |
| [0120](0120-inputs-that-say-nothing.md) | 判定できない入力は、失敗にも成功にも数えない | 採用 |
| [0121](0121-equality-of-recursive-values.md) | 再帰型の値は箱を外して証明し、`==` を等しさとして扱う | 採用 |
| [0122](0122-ask-in-other-ways.md) | 解けない義務は、探し方を変えて短く聞き直す | 採用 |
| [0123](0123-facts-for-the-goals-own-values.md) | ゴールの値について、前提の `forall` が言うことを書き出す | 採用 |
| [0124](0124-only-a-where-is-to-prove.md) | 値の型について証明するのは、`where` が言うことだけにする | 採用 |
| [0125](0125-run-what-the-solver-leaves-open.md) | ソルバーが決められない関数も、動かして調べる | 採用 |
| [0126](0126-what-the-type-of-a-definition-promises.md) | `spec fn` の結果の型は、定義について証明し、使うすべての場所で使う | 採用 |
| [0127](0127-underscore-is-no-name.md) | `_` は名前ではなく、使わない値の印にする | 採用 |
| [0128](0128-erased-code-gives-the-same-results.md) | 検査を消したコードも、同じ入力で動かして結果を比べる | 採用 |
| [0129](0129-arguments-after-two-dashes.md) | `kei run` は、`--` の後ろだけをプログラムに渡す | 採用 |
| [0130](0130-break-and-continue.md) | `break` と `continue` を入れる | 採用 |
| [0131](0131-where-on-structs.md) | 構造体に `where` を付けられるようにする | 採用 |
| [0132](0132-floats-by-their-size.md) | F64 の計算が有限であることを、値の大きさから証明する | 採用 |
| [0133](0133-json-of-your-own-types.md) | 自分の型を `Json` と宣言して、JSON と相互に変換する | 採用 |
| [0134](0134-schema-of-a-type.md) | 型から JSON Schema を作る | 採用 |
| [0135](0135-arguments-as-a-struct.md) | コマンドの引数を構造体に読む | 採用 |
| [0136](0136-one-line-for-each-event.md) | ログは 1 つの出来事を 1 行で書く | 採用 |
| [0137](0137-reading-a-file-by-lines.md) | ファイルを開いたままにせずに 1 行ずつ読む | 採用 |
| [0138](0138-loops-over-arrays.md) | 配列の要素を順に見る `for` | 採用 |
| [0139](0139-calls-that-change-a-variable.md) | 変数を変える呼び出しを、値が要る所に書く | 採用 |
| [0140](0140-what-a-loop-shows.md) | 数えるループには、何も書かなくてよい | 採用 |
| [0141](0141-benchmarks-that-share-and-update.md) | 値を共有しながら書き換えるコードも、Go と比べて測る | 採用 |
| [0142](0142-write-nested-places-where-they-are.md) | 入れ子の書き換えは、共有していなければその場で行う | 採用 |
| [0143](0143-share-the-box-of-an-unchanged-part.md) | 木の変わらない部分は、箱ごと共有する | 採用 |
| [0144](0144-cut-boxes-from-chunks.md) | 箱は、まとめて確保した領域から順に切り出す | 採用 |
| [0145](0145-a-null-pointer-instead-of-a-tag.md) | 片方が空の列挙型は、目印の代わりに空のポインターで見分ける | 採用 |
| [0146](0146-ai-benchmark-for-upkeep.md) | 保守作業の AI ベンチは、前の約束が残っているかを証明で確かめる | 採用 |
| [0147](0147-arrays-of-arrays.md) | 配列の要素に、配列も置ける | 採用 |
| [0148](0148-an-element-is-smaller-than-its-array.md) | 配列の要素は、その配列より小さい | 採用 |
| [0149](0149-what-a-person-has-to-read.md) | 人が読むべき変更と、読まなくてよい変更の境目 | 採用 |
| [0150](0150-every-generic-function-of-std-is-proved.md) | 型引数を持つ std の関数を、CI で必ず 1 回は証明する | 採用 |
| [0151](0151-externs-of-the-os-are-tested-against-a-model.md) | OS を呼ぶ extern は、kei 自身のテストで模型と比べる | 採用 |
| [0152](0152-lend-what-is-only-read.md) | 読むだけの値は、参照の数を増やさずに貸す | 採用 |
| [0153](0153-cache-keys-from-the-program.md) | 証明のキャッシュの鍵は、検証器がプログラムから作る | 採用 |
| [0154](0154-functions-with-inout-parameters-are-tested.md) | `inout` の引数を持つ関数も、写しを渡して性質テストにかける | 採用 |
| [0155](0155-an-array-of-five-words-fills-a-cache-line.md) | 配列の管理情報を 24 バイトにし、小さな配列をキャッシュの 1 行に収める | 採用 |
| [0156](0156-quantifiers-in-goals-and-definitions.md) | 証明する `forall` に既知の事実を混ぜず、`forall` を持つ定義は等式として伝える | 採用 |
| [0157](0157-sort-by-merging.md) | `arrays.sort` は併合ソートにする | 採用 |
| [0158](0158-places-as-inout-arguments.md) | 変数の中の場所を、`inout` の引数に渡す | 採用 |
| [0159](0159-a-package-without-an-import.md) | `import` のないパッケージの名前も、名前として読む | 採用 |
| [0160](0160-maps-give-their-entries-as-an-array.md) | マップは中身を配列で渡し、`for` は配列だけを回す | 採用 |
| [0161](0161-question-marks-inside-expressions.md) | `?` を式の途中に、変える変数をほかの引数に書く | 採用 |
| [0162](0162-values-in-patterns.md) | `match` に値を書く | 採用 |
| [0163](0163-calls-that-change-a-variable-inside-expressions.md) | 変数を変える呼び出しを式の途中に書く | 採用 |
| [0164](0164-public-functions-of-std-before-v1.md) | v1.0 の前に std の公開関数を見直す | 採用 |
| [0165](0165-entry-values-inside-a-body.md) | 関数の本体の中で入ったときの値を使う | 採用 |
| [0166](0166-length-of-arrays-and-strings.md) | 配列と文字列の長さは 2^48 以下 | 採用 |
| [0167](0167-functions-that-never-return.md) | 戻らない関数の型 `Never` | 採用 |
| [0168](0168-taking-from-the-end-of-an-array.md) | 配列の最後から取り除く関数は std に置く | 採用 |
| [0169](0169-changing-errors-and-large-floats.md) | エラーを変える関数と、大きすぎると `None` を返す小数の計算 | 採用 |
| [0170](0170-compile-only-what-changed.md) | 大きなプログラムは、変わった部分の C だけをコンパイルし直す | 採用 |
| [0180](0180-one-hard-obligation-at-a-time.md) | 証明できない関数では、長く探す義務を 1 つだけにする | 採用 |
| [0181](0181-opaque-struct.md) | `opaque struct`: フィールドを、型を作ったパッケージだけのものにする | 採用 |
| [0182](0182-scopes-that-cancel.md) | タスクを取り消す `scope` は `cancels` と書く | 採用 |
| [0183](0183-the-same-call-in-code-and-contracts.md) | コードと契約の同じ呼び出しは、同じ値を返す | 採用 |
| [0184](0184-names-of-std-before-v1.md) | v1.0 の前に、std の紛らわしい名前と重複をなくす | 採用 |
| [0185](0185-quantifiers-over-every-int.md) | テストは、広すぎる範囲の `forall` を一部だけ調べる | 採用 |
| [0186](0186-a-field-is-not-named-like-a-variant.md) | パターンのフィールドに、その型のヴァリアントの名前を付けられない | 採用（0187 で広げた） |
| [0187](0187-patterns-inside-patterns.md) | パターンのフィールドには、パターンを書ける | 採用 |
| [0188](0188-ai-benchmark-for-whole-programs.md) | プログラムを丸ごと作る AI ベンチは、動かして採点し、同じ問題をほかの言語でも出す | 採用 |
| [0189](0189-arms-that-leave.md) | 値を返す `match` の腕は、値を返さずに抜けられる | 採用 |
| [0190](0190-decimal-numbers.md) | 10 進数の計算は、桁数に上限を置かず、丸めをその場で書く | 採用 |
| [0191](0191-constants.md) | 定数は、引数のない関数の短い書き方とする | 採用 |
| [0192](0192-locals-that-only-proofs-read.md) | 証明だけが読む `let` は、プログラムに残さない | 採用 |
| [0193](0193-functions-for-constraints.md) | 型の宣言で、`==`・`to_str`・JSON に使う関数を指定できるようにする | 採用 |
| [0194](0194-variants-as-function-values.md) | ペイロードのあるヴァリアントを、関数の値として渡せるようにする | 採用 |
| [0195](0195-functions-with-effects-as-arguments.md) | ケイパビリティや `inout` を取る関数を、引数で渡せるようにする | 採用 |
| [0196](0196-sums-of-arrays.md) | 配列の合計と、その補題を std に置く。補題は関数を受け取れるようにする | 採用 |
| [0197](0197-shared-values-behind-a-lock.md) | タスクが分け合う値を `Shared<T>` に入れ、関数を 1 つずつ順に当てる | 採用 |
| [0198](0198-measured-against-go.md) | 「Go より書きやすいか」を並べて測り、差の大きいところから直す | 採用 |
| [0199](0199-checksums-and-numbers-in-bytes.md) | チェックサムは `std/hash`、数とバイト列の変換は `std/encoding` に置く | 採用 |
| [0200](0200-files-in-pieces-and-on-the-disk.md) | ファイルを少しずつ読む型は開いたままにせず、同期は名前で頼む | 採用 |
| [0201](0201-http-bodies-in-pieces.md) | HTTP の本文は `open` と `read` で少しずつ受け取り、`fetch` もその上に作る | 採用 |
| [0202](0202-tasks-that-hide-mistakes.md) | AI ベンチに、見えるテストを通っても間違いが残りやすい課題と、動いているプログラムを変える課題を足す | 採用 |
| [0203](0203-question-marks-in-branches.md) | 式の途中の `if`・`match` の分岐にも `?` を書ける | 採用 |
| [0204](0204-goal-in-four-parts.md) | 当面の目標を 4 つに分け、それぞれを Go と並べて測る | 採用 |
| [0205](0205-ask-only-for-what-is-new.md) | 初回のビルドでは、もう確かめたことを聞き直さず、使わないコードをコンパイルしない | 採用 |
| [0206](0206-paths-beneath-a-directory.md) | 外から来た名前は、ディレクトリの外に出ない関数で開く | 採用 |
| [0207](0207-server-bodies-in-pieces.md) | HTTP サーバーの本文は、読み終えた分だけ次を受け取り、相手が受け取った分だけ次を送る | 採用 |
| [0208](0208-hostile-input-in-the-benchmark.md) | セキュアさは、攻撃する側の入力を送る隠しテストで測る | 採用 |
| [0209](0209-invariants-that-say-nothing.md) | ループの不変条件を判定できなくても、契約を試した結果は数える | 採用 |
| [0210](0210-forms-that-models-write.md) | AI が最初に書く形を、そのまま読む | 採用 |
| [0211](0211-what-a-loop-leaves-alone.md) | ループが触らない物は、証明でも変わらないと分かるようにする | 採用 |
| [0212](0212-ranges-of-floats.md) | F64 の範囲は、型や契約の数から区間で計算して、ソルバーに渡す | 採用 |
| [0213](0213-short-arms-and-is.md) | 文としての `match` の分岐は波かっこを省け、`is` は比較より強く結びつく | 採用 |
| [0214](0214-open-definitions-at-the-calls.md) | 再帰する定義は、問いに出てくる呼び出しについてだけ開く問いを先に試す | 採用 |
| [0215](0215-names-that-exist.md) | ない名前のエラーは、ある名前を並べる | 採用 |
| [0216](0216-two-places-of-one-variable.md) | 1 つの変数の、違うフィールドに分かれる 2 か所を、同じ呼び出しに渡せる | 採用 |
| [0217](0217-print-what-has-show.md) | `println` は `Show` を持つ値をそのまま表示し、配列も `Show` を持つ | 採用 |
| [0218](0218-leaving-a-loop-from-an-arm.md) | 値を返す分岐に `break` と `continue` をそのまま書ける | 採用 |
| [0219](0219-output-before-waiting.md) | 待つ前に、標準出力を書き出す | 採用 |
| [0220](0220-loops-over-channels.md) | `for x in rx` で、閉じるまでチャネルから受け取る | 採用 |
| [0221](0221-definitions-inside-asserts.md) | `assert` の中でも、定義が呼ぶ関数を開く | 採用 |
| [0222](0222-loop-conditions-that-act.md) | 変数を変える呼び出しを、ループの条件に書く | 採用 |
| [0223](0223-what-a-function-leaves-alone.md) | 関数が変えない部分を、契約に書かなくても使う | 採用 |
| [0224](0224-light-tasks-move-between-threads.md) | 軽量タスクを、起こしたスレッドの上で続け、手の空いたスレッドにも移す | 採用 |
| [0225](0225-arrays-compared-in-code.md) | コードの中でも、配列を `==` で比べる | 採用 |
| [0226](0226-which-part-does-not-hold.md) | 証明できなかった条件は、どの部分が成り立たないかをメッセージに書く | 採用 |
| [0227](0227-values-that-nothing-uses.md) | 計算したのに使わない結果と変数に、警告を出す | 採用 |
| [0228](0228-forms-of-other-languages.md) | ほかの言語の書き方には、Kei での書き方を答える | 採用 |
| [0229](0229-warnings-of-a-build.md) | 警告は、プログラムを作るコマンドでも出す | 採用 |
| [0230](0230-integers-in-other-bases.md) | 整数を 16 進・8 進・2 進でも書けるようにする | 採用 |
| [0231](0231-arms-end-with-their-line.md) | `match` の腕は、行の終わりで終わる | 採用 |
| [0232](0232-what-stays-inside-an-element.md) | 要素の中を変えても、その要素の残りは変わらないと分かるようにする | 採用 |
| [0233](0233-loops-that-end-when-both-ends-are-reached.md) | `\|\|` の条件からも `decreases` を決める | 採用 |
| [0234](0234-loops-of-a-known-number-of-rounds.md) | 回数の決まった内側のループで数えた量に、上限を付ける | 採用 |

## 書き方

- ファイル名は `NNNN-短い名前.md` とします。番号は連番で増やし、使い回しません。
- 見出しは「状態」「背景」「決定」「結果」の 4 つとします。日付は書きません（履歴は git に残ります）。
- 判断を変えるときは、古い ADR を消さずに状態を「置き換え（NNNN）」にし、新しい ADR を書きます。
