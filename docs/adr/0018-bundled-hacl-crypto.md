# 0018. 暗号プリミティブは HACL\* の検証済み C を 1 ファイルにまとめて同梱し、HMAC と HKDF は Kei で書く

## 状態

採用。関連: ロードマップ S5、[ADR 0006](0006-tls-and-crypto-policy.md)（TLS と暗号の方針）、[ADR 0003](0003-errors-as-values-and-safe-types.md)

## 背景

ADR 0006 では「暗号プリミティブは自作せず、検証済みの実装を同梱する」と決めた。TLS 1.3 にはハッシュ（SHA-256・SHA-384）、HKDF、AEAD、鍵交換（X25519、のちに ML-KEM）、署名検証が必要で、アプリケーションでも HMAC や乱数、定数時間の比較が要る。

Kei のプログラムは C ソースを 1 つ生成して `zig cc` で静的バイナリにする。そのため、外部ライブラリをリンクするとビルドの手順とクロスコンパイルが複雑になる。HACL\*（Project Everest）は F\*/Low\* で、メモリ安全性・仕様に対する機能的正しさ・秘密値に依存しない実行時間を証明したうえで、可搬な C を出力している。この C は Firefox や Linux カーネルでも使われている。

## 決定

1. **HACL\* の可搬な C だけを同梱する**: `dist/gcc-compatible` から SHA-2・ChaCha20・Poly1305・ChaCha20-Poly1305・Curve25519（51 ビット版）・Ed25519 を選び、`tools/hacl/amalgamate.py` でローカルのヘッダを展開して 1 ファイル `runtime/hacl/hacl.c` にまとめる。取り込み元のコミットはファイル先頭に記録し、ライセンス（MIT）は `runtime/hacl/LICENSE` に置く。CPU 固有のアセンブリ（Vale）や SIMD 版は使わない（[ADR 0012](0012-portable-cpu-by-default.md)）。
2. **`std/crypto` を使うプログラムにだけ取り込む**: `crypto_` で始まる `extern` が到達可能なときだけ、コード生成がこの C と薄いラッパー `runtime/crypto.c` を出力に含める。ラッパーは長さを再確認し、長さが 32 ビットを超える入力ではプログラムを止める（黙って切り詰めない）。
3. **HMAC と HKDF は Kei で書く**: HACL\* の HMAC は SHA-1・MD5 などを一緒に取り込むため使わない。RFC 2104・RFC 5869 どおりに Kei で書き、出力長などの契約を証明する。
4. **API は誤用しにくい形にする**: 鍵・nonce・秘密鍵の長さは `requires` にして呼び出し側の証明義務にする。改ざんされた暗号文、全ゼロになる X25519 の共有鍵、乱数の取得失敗は `Option`（署名検証は `Bool`）で返し、認証に失敗した平文は返さない。秘密値の比較には定数時間の `equal` を用意し、`==` を使わないよう文書化する。
5. **古い方式は入れない**: MD5・SHA-1・RC4・CBC・RSA は `std/crypto` に置かない（ADR 0006）。

## 結果

- `std/crypto` の関数はすべて証明済みで、HACL\* と OS の乱数は `kei cert` の `trusted_base` と `trusted_externs` に現れる。既知ベクタ（FIPS 180-4、RFC 4231・5869・8439・7748・8032）と往復の PBT で、ラッパーと Kei 部分を確かめている。
- 証明書チェーンの検証用に、HACL\* の P-256（ECDSA 検証）・RSA-PSS・多倍長整数（RSA の公開鍵演算）も同梱した（[ADR 0019](0019-certificate-chain-signatures.md)）。PKCS#1 v1.5 のパディング生成は Kei で書いて証明し、公開鍵演算の結果と全体を比較する。複数のソースを 1 ファイルにまとめるため、各ソースの `static` 名には生成時に接頭辞を付ける。
- `std/crypto` を使うプログラムは生成される C が約 0.8 MiB 大きくなる。使わないプログラムには影響しない。
- AES-GCM は HACL\* に可搬な C 版がないため、まだ入っていない。別の検証済み実装も見つからなかったため、可搬な検証済みの C が出るまで保留する（[ADR 0026](0026-hybrid-key-exchange.md)）。ML-KEM は libcrux から同じ方式で取り込んだ（ADR 0026）。
- Kei 製のコード生成（`compiler/gen`）は、まだこの C を出力しない。そのため `std/crypto` を使うプログラムは、Rust 側のコード生成を使う `kei` コマンドでビルドする。
