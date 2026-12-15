# 0061. ML-DSA は mldsa-native の C を同梱し、ML-KEM-1024 を加える

## 状態

採用。関連: ロードマップ S6、[ADR 0006](0006-tls-and-crypto-policy.md)、[ADR 0018](0018-bundled-hacl-crypto.md)、[ADR 0026](0026-hybrid-key-exchange.md)、[ADR 0046](0046-tested-externs.md)

## 背景

S6 では、耐量子暗号として ML-KEM（FIPS 203）、ML-DSA（FIPS 204）、SLH-DSA（FIPS 205）を `std/crypto` に入れる。ADR 0026 で ML-KEM-768 は入ったが、ML-KEM-1024 と二つの署名方式が残っていた。暗号は自作せず、検証済みの実装を同梱するのが ADR 0006 からの方針である。

ML-DSA の実装は次のものを調べた。

- **mldsa-native**（PQ Code Package、Linux Foundation 傘下）: 可搬な C90 で、ML-DSA-44・65・87 のすべてに対応する。ライセンスは Apache-2.0・ISC・MIT から選べる。CBMC で、可搬な C の全体（`mldsa/src` と `mldsa/src/fips202`）について、範囲外のメモリアクセスや整数のオーバーフローなどの未定義動作がないことを証明している。関数ごとの事前・事後条件（係数の範囲など）を `__contract__` として持ち、秘密値に依存した時間の差がないことも valgrind で毎回検査している。NIST ACVP のベクタで検査されている。v2.1.0 を使う。
- libcrux の ML-DSA: Rust 版は検証が進んでいるが、可搬な C の抽出物は ML-KEM ほど整っていない。
- HACL\* には ML-DSA がない。

SLH-DSA は、同じ PQ Code Package の slhdsa-c を調べた。上流が「開発中で、本番環境では使わないこと」と明記しており、まだ安定版がない。

## 決定

1. **ML-DSA は mldsa-native の可搬な C を同梱する**: `tools/mldsa/amalgamate.py` が、上流の単一ファイルビルド（`mldsa/mldsa_native.c`）をパラメータセットごとに 3 回取り込む構成（上流の `examples/monolithic_build_multilevel` と同じもの）を、`runtime/mldsa/mldsa.c` の 1 ファイルにまとめる。どの `#include` を展開するかは、スクリプトが自分で判断せず、C のプリプロセッサの行マーカーから読み取る。生成したファイルが上流のビルドと同じトークン列に前処理されることを、スクリプト自身が最後に確かめる。アセンブリのバックエンドは入れない。コメントは削るが、CBMC の契約は残す。
2. **使うプログラムだけに入れる**: `crypto_mldsa*` の extern を呼ぶプログラムにだけ、この C を組み込む。`kei cert` の `trusted_base` には、HACL\* や libcrux とは別の項目として記載する。
3. **API は純粋な ML-DSA だけ**: `std/crypto` に、パラメータセットを表す `MlDsa`（`MlDsa44`・`MlDsa65`・`MlDsa87`）と、`mldsa_keygen(p, seed)`（32 バイトの種から決定的に生成）、`mldsa_generate(p, rng)`、`mldsa_sign(p, secret, msg, ctx, rnd)`、`mldsa_sign_random(p, rng, secret, msg, ctx)`、`mldsa_verify(p, public, msg, ctx, sig)`、各長さを返す関数を加える。メッセージはそのまま署名し、鍵の用途を分けるための文脈文字列 `ctx`（255 バイト以下）を必ず取る。FIPS 204 の事前ハッシュ形式（HashML-DSA）、内部インターフェース、外部 μ の形式は提供しない。用途の多くは純粋な形式で足り、選択肢が増えると組み合わせの誤りが起きやすくなるためである。
4. **乱数は呼び出し側が渡す**: 上流の乱数 API は使わず（`MLD_CONFIG_NO_RANDOMIZED_API`）、署名の 32 バイトの `rnd` を Kei から渡す。OS の乱数で署名するのが FIPS 204 の推奨する hedged 署名であり、`mldsa_sign_random` がそれを行う。`rnd` を固定すれば決定的な署名になり、既知解テストもこの形で行う。
5. **失敗は値で返す**: 署名は、棄却サンプリングが試行回数の上限に達した場合（実際にはまず起きない）に `None` を返す。検証は、長さの合わない鍵・署名・文脈を、エラーにはせず、不正な署名として扱う。上流の仕様で、署名は秘密鍵の形式を検査しない。そのため、保存から読んだ秘密鍵は `mldsa_public_from_secret` で検査できるようにする。形式の崩れた秘密鍵（係数の範囲外や、公開鍵のハッシュ tr の不一致）には `None` を返す。
6. **ML-KEM-1024 は libcrux から加える**: ADR 0026 と同じ commit の抽出コードから `libcrux_mlkem1024_portable.c` を加え、`mlkem1024_keygen`・`mlkem1024_generate`・`mlkem1024_encaps`・`mlkem1024_decaps` を ML-KEM-768 と同じ形で提供する。鍵の組は同じ `MlKemKeys` を使い、長さは `mlkem1024_keys_ok` で表す。
7. **乱数を取り違えにくくする**: encaps の 32 バイトの乱数は、知られると公開鍵だけから共有鍵を計算できてしまう。そこで ML-KEM-768・1024 の両方に、OS の乱数を使う `mlkem768_encaps_random(rng, ek)`・`mlkem1024_encaps_random(rng, ek)` を加え、乱数を直接渡す形には「新しい秘密の乱数でなければならない」ことを明記する。直接渡す形は、既知解テストと、TLS のようにすでに乱数を持っている呼び出し側のために残す。ML-DSA の `mldsa_sign_random` と同じ組み立てである。
8. **SLH-DSA は保留する**: 安定した検証済みの可搬な C 実装が出るまで入れない（AES-GCM と同じ扱い）。

## 結果

- NIST ACVP-Server のベクタについて、`std/crypto` が提供するインターフェースの全ケースが一致する。ML-DSA は鍵生成 75 件、署名 90 件（決定的・hedged の両方）、検証 45 件。ML-KEM-768・1024 は鍵生成 50 件、encaps 50 件、decaps 20 件（改ざんされた暗号文での暗黙の拒否を含む）、公開鍵の検査 20 件。ベクタは `tests/crypto/acvp/gen.py` で ACVP-Server から行単位のテキストに変換し、Kei で書いたツール（`tests/crypto/acvp/tool`）で確かめる。
- 署名・検証と encaps・decaps の往復、改ざんした署名・メッセージ・文脈・鍵の拒否を PBT で確かめている（10 万件で確認、CI では件数を絞る）。ADR 0046 の extern 契約テストも、新しい extern すべてについて通る。`std/crypto` の関数はすべて証明済みである。
- ML-DSA を使うプログラムは、生成される C が約 0.8 MiB 大きくなり、C のビルドが数秒長くなる。ML-KEM-1024 は ML-KEM-768 と共通部分が多く、増えるのは約 20 KiB である。
- mldsa-native の CBMC の証明は、未定義動作がないことと関数ごとの範囲の契約までで、FIPS 204 との機能的な一致は証明していない。機能的な正しさは ACVP のベクタと PBT で裏付けている。libcrux（機能的な一致まで証明済み）とは検証の範囲が違うため、`trusted_base` の記載でも区別している。
- mldsa-native の関数はスタックの 1 フレームが大きい（ML-DSA-87 の署名で約 105 KiB、呼び出し全体の最大は約 190 KiB）。Kei のスタック（メインスレッド 8 MiB、タスクとファイバー 64 MiB）には十分収まる。ただ、ガードページは 4 KiB なので、スタックが尽きかけたところで呼ぶと、ガードページを飛び越えてしまうおそれがある。`-fstack-clash-protection` を C のビルドに加えるかどうかは、対象のすべてのターゲットで確かめてから別に決める。
- `kei cert` の `trusted_base` は、宣言された extern を見て mldsa-native や libcrux を載せる。実際に到達するかどうかは見ないため、使わないプログラムでも載ることがある（安全側に倒した過大な記載で、ML-KEM を加えたときから同じである）。
- ML-DSA はまだ TLS の署名には使っていない。証明書の署名やハンドシェイクで使うかは、ブラウザーや Go の対応を見て別に決める。
- 秘密値の型（`Secret<T>`）の設計は、S6 の残りとして別に扱う。
