# 0025. TLS サーバーはクライアントと同じ状態機械で書き、署名は Ed25519 と RSA-PSS に限る

## 状態

採用。関連: ロードマップ S5、[ADR 0006](0006-tls-and-crypto-policy.md)、[ADR 0019](0019-certificate-chain-signatures.md)、[ADR 0021](0021-tls-protocol-in-kei.md)

## 背景

`std/tls` にはクライアントのハンドシェイクと証明書の検証が揃ったが、Kei で書いたサーバーを `https://` で公開するには、サーバー側のハンドシェイクが必要になる。

サーバーとクライアントは、レコード層、鍵スケジュール、KeyUpdate、アラート、ストリームからのレコードとメッセージの切り出しを共有する。異なるのはハンドシェイクのメッセージの順序と、どちらが署名するかだけである。

サーバーは証明書の秘密鍵でハンドシェイクに署名する。ADR 0019 は、ハンドシェイクの署名として Ed25519、ECDSA P-384、3072 ビット以上の RSA-PSS、ML-DSA だけを認めている。このうち `std/crypto` で署名できるのは、Ed25519 と HACL\* による RSA-PSS だけである。一方、Let's Encrypt の certbot は既定で ECDSA P-256 の鍵を作る。

## 決定

1. **同じ状態機械を使う**: 接続の状態を表す型は `Session` とし、クライアントとサーバーで共有する。サーバー用のフェーズ（ClientHello 待ち、クライアントの Finished 待ち）を加え、レコード層・KeyUpdate・アラート処理・ブロッキング API（`read`・`write`・`shutdown`）は両者で共通にする。サーバーは `tls.server(identity, secret, random, salt)` で作り、ブロッキングの入口は `tls.accept(io, tcp, identity, timeout_ms)` とする。
2. **署名は Ed25519 と 3072 ビット以上の RSA-PSS**: ADR 0019 に合わせ、これ以外の鍵はサーバーの身元として受け付けない。ECDSA の鍵や 3072 ビット未満の RSA 鍵は、`tls.identity` が理由を示すエラーで拒否する。`std/crypto` には、このための `rsa_pss_sign` を加える。HACL\* が定数時間で冪乗し、返す前に署名を検証する。
3. **身元は起動時に確かめる**: `tls.identity(cert_pem, key_pem)` は、証明書チェーン（葉が先頭）と秘密鍵（PKCS#8、または PKCS#1 の RSA 鍵）を読み込む。そのうえで、鍵が葉の証明書と一致すること、RSA 鍵では実際に署名できることを確かめる。設定の誤りは、最初の接続ではなく起動時に分かる。暗号化された鍵ファイルは読まない。
4. **最初は機能を絞る**: クライアント証明書は要求しない。X25519 に対応しているが最初の ClientHello にその鍵共有を含めないクライアント（X25519MLKEM768 の鍵共有だけを送る Go 1.27 など）には HelloRetryRequest で X25519 の鍵共有を求め、X25519 に対応しないクライアントは handshake_failure で拒否する。セッションチケットを発行しないため、セッション再開にも対応しない。それでも届く 0-RTT のデータは、RFC 8446 に従って読み飛ばす。レコード保護は、AES-GCM が入るまで `TLS_CHACHA20_POLY1305_SHA256` だけである。互換モードのクライアント（セッション ID を送るもの）には ChangeCipherSpec を返す。

## 結果

- Go の `crypto/tls`・OpenSSL・`std/tls` 自身のクライアントと接続できることを、Ed25519 と RSA-3072 の両方の身元でテストしており、HelloRetryRequest を経由する接続も確認している。
- 主要なブラウザーと curl は X25519・ChaCha20-Poly1305・RSA-PSS に対応しているため、接続できる見込みである。ただし、ブラウザーでの確認はまだしていない。
- Let's Encrypt の証明書を使うときは、`certbot --key-type rsa --rsa-key-size 3072`（または 4096）で RSA 鍵を作る必要がある。P-256 の鍵での署名を許すかどうかは、ADR 0006 にある「設定で有効にし、`kei cert` に明記する」仕組みとあわせて改めて判断する。
- 接続状態の型の名前を `Client` から `Session` に変えた（`client_ok` → `session_ok`、`client_input` → `input`、`Conn.client` → `Conn.session`）。互換性のない変更である。
- X25519MLKEM768 には [ADR 0026](0026-hybrid-key-exchange.md) で対応した。サーバーは X25519MLKEM768 の鍵共有を優先し、HelloRetryRequest でも対応する相手には X25519MLKEM768 を求める。AES-GCM とセッション再開は、まだ実装していない。`std/http` のサーバーは `http.with_tls` で設定すると、接続ごとに `Session` を持って HTTPS を提供する。
