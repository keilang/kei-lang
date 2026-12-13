# 0026. 鍵交換は X25519MLKEM768 を優先し、ML-KEM は libcrux の検証済み C を同梱する

## 状態

採用。関連: ロードマップ S5・S6、[ADR 0006](0006-tls-and-crypto-policy.md)、[ADR 0018](0018-bundled-hacl-crypto.md)、[ADR 0021](0021-tls-protocol-in-kei.md)、[ADR 0025](0025-tls-server.md)

## 背景

ADR 0006 では、TLS の鍵交換に耐量子ハイブリッドの X25519MLKEM768 を既定かつ優先で使うと決めた。これまでの `std/tls` は X25519 だけで鍵を交換しており、X25519MLKEM768 の鍵共有だけを送るクライアント（Go 1.27 など）には HelloRetryRequest で X25519 を求めていた。いま記録された通信は、将来の量子計算機で X25519 が破られれば解読される（"harvest now, decrypt later"）。

ML-KEM（FIPS 203）は HACL\* に含まれていない。Cryspen の libcrux は、Rust で書いた ML-KEM を hax と F\* で検証し（パニックしないこと、FIPS 203 の仕様との機能的な一致、秘密値に依存した分岐やメモリアクセスがないこと）、Charon・Eurydice・KaRaMeL で C に抽出したコードを公開している。OpenSSH もこの抽出コードを使っている。

S5 の残りだった AES-GCM も調べたが、HACL\*、hacl-packages、libcrux のいずれにも、可搬な（x86-64 の AES-NI に依存しない）検証済みの C 実装はなかった。HACL\* の AES-GCM は x86-64 と POWER 向けの Vale のアセンブリだけで、arm64 では使えない。

## 決定

1. **ML-KEM-768 は libcrux の可搬な C を同梱する**: `libcrux-ml-kem/extracts/c/generated` のうち ML-KEM-768 と SHA-3 に必要なファイルを、`tools/libcrux/amalgamate.py` で `runtime/libcrux/mlkem.c` の 1 ファイルにまとめる。HACL\* と重複する KaRaMeL のヘッダーは HACL\* 側の定義を使う。抽出コードでは数百の関数が強制インライン（`always_inline`）になっており、そのままでは C のビルドに数分かかるため、通常の `inline` に置き換える。結果の値と秘密値への非依存性は変わらない。
2. **使うプログラムだけに入れる**: `crypto_mlkem*`・`crypto_sha3*` の extern を呼ぶプログラムにだけ、この C を組み込む。`kei cert` の `trusted_base` には、HACL\* とは別の項目として libcrux を記載する。
3. **API**: `std/crypto` に `sha3_256`、`mlkem768_keygen(seed)`（64 バイトの種から決定的に生成）、`mlkem768_generate(io)`、`mlkem768_encaps(ek, rand)`、`mlkem768_decaps(dk, ct)` を加える。鍵・暗号文・乱数の長さは `requires` と `ensures` で表す。`mlkem768_encaps` は FIPS 203 の入力検査（長さと係数の範囲）に通らない公開鍵に対して `None` を返す。`mlkem768_decaps` は改ざんされた暗号文に対しても失敗せず、無関係な共有鍵を返す（暗黙の拒否）。抽出コードは秘密値を消去しないため、C のラッパーがスタック上のコピーを消去する。
4. **TLS では X25519MLKEM768 を優先する**: クライアントは X25519MLKEM768 と X25519 の両方の鍵共有を送る。古典的なサーバーとも再送なしに接続するためである。サーバーは、X25519MLKEM768 の鍵共有があればそれを使い、なければ X25519 の鍵共有を使う。どちらの鍵共有もない場合は、クライアントが対応する最良のグループを HelloRetryRequest で求める。共有鍵は、ML-KEM の共有鍵の後ろに X25519 の共有鍵をつないだもの（draft-ietf-tls-ecdhe-mlkem）とする。
5. **乱数は独立に取る**: ML-KEM の種（クライアント）と encaps の乱数（サーバー）は、X25519 の秘密鍵から導出せず、OS の乱数から別に取る。X25519 の秘密鍵は量子計算機で公開鍵から復元されうるため、そこから導出すると ML-KEM の部分も破られてしまう。そこで `tls.client`・`tls.client_roots` には `kem_seed`、`tls.server` には `kem_rand` の引数を加える。
6. **AES-GCM は保留する**: 可搬な検証済み C が出るまで、レコード保護は `TLS_CHACHA20_POLY1305_SHA256` だけとする。環境によって使える暗号スイートが変わる構成（x86-64 だけで AES-GCM を使えるなど）は事故のもとになるため採らない。

## 結果

- NIST の ML-KEM-768 の KAT 100 件（libcrux が公開するもの）と一致し、往復・改ざん時の挙動・不正な公開鍵の拒否を PBT で確かめている。`std/crypto` と `std/tls` の関数はすべて証明済みである。
- Go の `crypto/tls`（1.24 と 1.27）との相互接続を、クライアント・サーバーの両方で確認した。X25519MLKEM768 だけに対応する相手、X25519 だけに対応する相手、HelloRetryRequest を経由する接続を含む。OpenSSL 3.0 のように ML-KEM に対応しない相手とは X25519 で接続する。`tls.key_exchange(session)` で、使われた鍵交換を確かめられる。
- ML-KEM を使うプログラムは、生成される C が約 0.7 MiB 大きくなり、C のビルドが数秒長くなる。ClientHello は約 1.5 KiB になる。
- `tls.client`・`tls.client_roots`・`tls.server` に引数を加えたため、互換性のない変更になる（`dial`・`dial_pinned`・`accept`・`server_for` は OS の乱数を使うため変わらない）。
- TLS 1.3 で必須とされる `TLS_AES_128_GCM_SHA256` には、まだ対応していない。主要なブラウザー、Go、OpenSSL、curl は ChaCha20-Poly1305 に対応しているため、実用上の影響は小さいと見ている。ML-KEM-1024 と ML-DSA・SLH-DSA は S6 の続きで扱う。
