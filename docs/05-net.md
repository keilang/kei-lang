# 05. ネットワークと Web サーバー

`std/net`（TCP とポーラー）と `std/http`（HTTP/1.1 のパーサとサーバー）で、証明済みの Web サーバーを書けます。
最初の目標は「堅牢な Web サーバー」です。並行モデルの判断は [ADR 0002](adr/0002-network-concurrency-model.md)、API の設計原則は [ADR 0003](adr/0003-errors-as-values-and-safe-types.md) にあります。

```kei
import "std/http"

fn route(req: http.Request) -> http.Response {
    if req.path == "/" {
        return http.text(200, "hello\n")
    }
    return http.text(404, "not found\n")
}

fn main(io: Io) {
    var srv = http.serve(io, http.defaults("0.0.0.0", 8080))
    while http.running(srv)
        decreases *
    {
        let ev = http.next(io, &srv)
        match ev {
            http.Incoming(t, req) => {
                http.reply(io, &srv, t, route(req))
            },
            http.Idle => {},
        }
    }
}
```

完全な例は [examples/todo](../examples/todo)（JSON API と Web ページ。`kei build examples/todo -o todo && ./todo 8080`）と [examples/webserver](../examples/webserver/main.kei)（最小の例。`kei build examples/webserver -o ws && ./ws 8080 4`）です。

## 構成

| 層 | 書く言語 | 保証 |
|---|---|---|
| アプリ（`route`） | Kei | 普通の関数なので証明と PBT の対象。`Io` を取らなければ純粋関数 |
| `std/http` サーバー | Kei | 範囲外アクセス・オーバーフローなし、全ループ停止（`next` と `reply` は必ず戻る） |
| `std/http` パーサ | Kei | 上に加えて機能的性質（下記）を証明、PBT で往復性を確認 |
| `std/net` | C ランタイム（`extern`） | 信頼基盤（`kei cert` の `trusted_externs`） |

並行モデルは **イベントループ＋プリフォーク** です。1 プロセスが epoll（Linux）/ kqueue（macOS・BSD）で多数の接続を捌き、
`Config.workers` 個のプロセスが listen ソケットを共有します。プロセスごとにヒープが独立しているので参照カウントにアトミック操作は要りません。
最初のプロセスは監視役として残り、落ちたワーカーを再起動します。

## 終わらないループ: `decreases *`

サーバーのループは本質的に終わらないので、`while` に `decreases *` と書けます。停止性を主張しないループで、
ケイパビリティ（`Io`・`Net` など）を受け取る関数の中だけで使えます（それ以外は K0218）。ケイパビリティを取る関数は仕様から呼べないので、
「終了したなら事後条件が成り立つ」という部分正当性のままでも健全です。純粋関数と仕様は従来どおり停止の証明が必要です。

## std/http

### パーサ

- `parse_head(buf, limits) -> Head`: `Incomplete` / `Parsed(Request, 消費バイト数)` / `Rejected(ステータス)`
- `chunked_body(buf, from, limits) -> Body`: `BodyIncomplete` / `BodyDone(本文, 終端)` / `BodyRejected(ステータス)`
- `head_end(buf, from)`: CR LF CR LF の位置。届いた分だけ続きから探せる

証明済みの性質（`kei verify` で確認できます）:

- 受理したリクエストのメソッドとヘッダ名は token（RFC 9110 の tchar だけ）、ヘッダ値と Host に CR・LF・NUL などの制御文字が入らない（`headers_ok`）
- request-target は表示可能な ASCII だけ、`HTTP/1.0` か `HTTP/1.1`
- 消費バイト数は入力長と `max_head` 以下、ヘッダ数は `max_headers` 以下、Content-Length は `max_body` 以下
- Content-Length と Transfer-Encoding が両方あるリクエストは受理しない（リクエストスマグリング対策、RFC 9112 6.1）

厳格さの方針: 行末は CR LF のみ（裸の LF は 400）、obs-fold は 400、`Content-Length` の重複は 400、
`Transfer-Encoding` は `chunked` のみ（他は 501）、`Expect` は `100-continue` のみ（他は 417）、HTTP/1.1 は Host がちょうど 1 つ。

### レスポンス

`text` / `html` / `json` / `respond(status, content_type, body)` と `with_header(r, name, value)`。
`with_header` の引数は篩型 `Name`（token）と `Value`（制御文字なし）なので、ハンドラがヘッダインジェクションを起こすコードは証明が通りません。
`serialize` は Content-Length・Transfer-Encoding・Connection を自分で付け、ハンドラが付けたものは捨てます（フレーミングを壊せない）。
1xx・204・304 と HEAD には本文を付けません。

### パス・クエリ・ルーティング・静的ファイル

危険な書き方がそもそもできない API にしています。

| 関数・型 | 内容 |
|---|---|
| `path_clean(p) -> Result<SafePath, PathError>` | パーセント復号済みのパスを正規化します（パーセント復号自体は行いません）。`.`・`..`（ルートより上には出ない）・連続する `/` を解決し、末尾の `/` は 1 つだけ残します。成功時は `Ok(SafePath)`、失敗時は最初に見つかった NUL・バックスラッシュ（`\`）のバイト位置を `at` フィールドに持つ `Err(PathError)` を返します |
| `SafePath` | 篩型 `Str where safe_path(self)`。`/` で始まり、空・`.`・`..` のセグメント（末尾の単一の `/` は可）および NUL・バックスラッシュ（`\`）を含まないことが型で保証されます |
| `serve_file(io, root, path: SafePath)` | `root` ディレクトリ配下のファイルを返します。`SafePath` しか受け取らないため、ディレクトリトラバーサルを起こすコードは型検査・証明を通りません。末尾が `/` のときは `index.html` を補い、Content-Type を拡張子から推定して `x-content-type-options: nosniff` を付与します。ファイルが存在しない・読めない場合は 404 を返します |
| `static_file(io, prefix, root, req)` | URL パスの `prefix`（例: `"/static/"`）配下を `root` ディレクトリから配信します。パス全体をパーセント復号・正規化して**から** `prefix` と照合するため、`/static/../secret` は `/secret` になり一致せず 404 を返します。GET・HEAD 以外は 405、パーセント復号できないパスや安全にできないパス（NUL・`\` を含むなど）は 400 を返します |
| `query_get(q, key) -> Param` | `application/x-www-form-urlencoded` 形式のクエリ `q` から `key` に一致する最初の値を復号して取り出します（`+` は空白として扱います）。`Found(Str)`・`Missing`・`Malformed` を返すため、不正な入力の見落としを防げます。欠落や不正な入力のときに `default` を返す簡易版 `query_or(q, key, default)` もあります |
| `route(method, pattern, tag)` と `match_route(routes, req) -> Routed<R>` | ルートの表を先頭から照合します。一致したら `Matched(tag, captures)`、パスに一致するパターンがなければ `NoRoute`（404）、パスは一致してもメソッドが合わなければ `NotAllowed(methods)`（405。Allow ヘッダに載せるメソッドの一覧）を返します。HEAD は GET のルートにも一致します。`tag` にはアプリケーションの列挙型を使い、返ったタグを `match` で分岐させると、ルートの処理の書き忘れを網羅性の検査で防げます。405 の応答は `not_allowed(methods)`、またはエラー応答に `allow(resp, methods)` で Allow ヘッダを足して作ります（[ADR 0056](adr/0056-http-router.md)） |
| `security_headers(resp)`・`allow_origin(resp, origin)`・`access_line(req, resp, millis)` | ハンドラの中で呼ぶ補助関数です（隠れたミドルウェアの連鎖はありません）。順に、ブラウザーを厳しくするヘッダ（nosniff・`x-frame-options: DENY`・`referrer-policy: same-origin`）の付与、CORS の許可、アクセスログの 1 行（制御文字や非 ASCII は `%XX` にします）を作ります |
| `route_match(pattern, path) -> Option<[Str]>` | `/users/:id/files/*` のようなパターンで `path` を照合します。`:name` は 1 セグメント、末尾の `*` は残りすべて（空も可）を取り出し、パーセント復号した値の配列を `Some([Str])` で返します。パターンに一致しない場合、取り出した部分の復号に失敗した場合、または `:name` が `/` を含む値に復号される場合は `None` を返します |

```kei fragment
enum Page {
    UserPage,
    NewUser,
}

fn handle(io: Io, req: http.Request) -> http.Response {
    let routes = [http.route("GET", "/users/:id", UserPage), http.route("POST", "/users", NewUser)]
    let found = http.match_route(routes, req)
    match found {
        http.Matched(page, caps) => {
            match page {
                UserPage => {
                    if len(caps) == 1 {
                        return http.text(200, "user " + caps[0])
                    }
                },
                NewUser => { return http.text(201, "created\n") },
            }
        },
        http.NotAllowed(methods) => { return http.not_allowed(methods) },
        http.NoRoute => {},
    }
    return http.static_file(io, "/", "public", req)   // /../ や %2e%2e では外に出られない
}
```

なお、`serve_file`・`static_file` は `root` 内のシンボリックリンクをたどります。`root` の外を指すシンボリックリンクは配置しないでください。リンクをたどらずに配るときは、`fs.read_beneath(io, root, name)` か `fs.open_beneath(io, root, name)` で読みます。

### サーバー

`serve(io, cfg)` → `running` / `next` / `reply` / `error` / `worker`。各接続は一度に 1 リクエストだけ扱い（パイプライン化された後続はバッファで待つ）、
レスポンス送信中は読み込みを止めます（背圧）。

| `Config` の項目 | 既定値 | 超えたとき |
|---|---|---|
| `limits.max_head`（リクエスト行＋ヘッダ） | 16 KiB | 431 |
| `limits.max_headers` | 100 | 431 |
| `limits.max_body` | 1 MiB | 413 |
| `read_timeout_ms`（ヘッダと本文を受け取るまで） | 10 秒 | 408 |
| `idle_timeout_ms`（キープアライブの待ち） | 60 秒 | 切断 |
| `write_timeout_ms` | 30 秒 | 切断 |
| `max_conns`（ワーカーあたり） | 10000 | accept を止める |
| `drain_timeout_ms`（SIGTERM 後の猶予） | 10 秒 | 残りを切断 |
| `workers` | 1 | — |

SIGTERM / SIGINT を受けると listen をやめ、処理中のリクエストを終えてから `running` が false になります（グレースフルシャットダウン）。

#### 大きな本文を少しずつ

`serve` の代わりに `listen` と `accept` を使い、接続ごとにタスクを 1 つ動かす形では、本文を全部メモリに持たずに扱えます（[ADR 0207](adr/0207-server-bodies-in-pieces.md)）。

| 関数 | 内容 |
|---|---|
| `receive_head(io, &c) -> Option<Request>` | リクエストのヘッダ部を受け取ります。`body` は空です |
| `receive_part(io, &c) -> Result<Str, Status>` | 本文の次の部分（64 KiB まで）を返します。`""` は終わりです。`Err` は応答に使うステータスで、400（形が違う・途中で切れた）、408（`read_timeout_ms` の間、何も届かない）、413（`limits.max_body` を超えた）のどれかです |
| `send_head(io, &c, status, headers, length) -> Bool` | 応答を始めます。`length` は、本文の長さが分かっていれば `Some(n)`、分からなければ `None` です |
| `send_part(io, &c, data) -> Bool` | 本文の次の部分を送り、相手が受け取るまで待ちます。送り切れなければ `false` です |
| `send_end(io, &c) -> Bool` | 応答を終えます。`None` で始めたときに必要です。予告した長さに足りなければ、接続を閉じます。応答の全部を送れたときだけ `true` です |

```kei fragment
// ファイルを、大きさに関係なく少ないメモリで送る
fn send_file(io: Io, inout c: http.Conn, f: fs.File, size: Int) -> Bool
    requires 0 <= size
{
    var at = 0
    if http.send_head(io, &c, 200, [], Some(size)) {
        while at < size
            invariant 0 <= at
            decreases size - at
        {
            match fs.read_open(io, f, at, 65536) {
                Ok(p) => {
                    let part = if len(p) > size - at { substr(p, 0, size - at) } else { p }
                    if part == "" { break }
                    if !http.send_part(io, &c, part) { break }
                    at = at + len(part)
                }
                Err(_) => { break }
            }
        }
    }
    return http.send_end(io, &c)
}
```

本文を読み終える前に `send` で答えることもできます。その場合、答えたあとに接続を閉じます。

### クライアント

`get(io, url)` と `fetch(io, method, url, headers, body, opts)` で、新しい接続を使って 1 つのリクエストを送信し、レスポンス全体を読み込みます（`Connection: close`）。いずれも `Result<ClientResponse, Str>` を返し、失敗時は理由の文字列を持つ `Err` になります。

- URL は `http://host[:port][/path][?query]` と `https://host[:port][/path][?query]` を受け付けます（IPv6 アドレスは `[::1]` のように角括弧で囲みます）。ユーザー情報（`user@`）やフラグメント（`#...`）を含む URL や、ほかのスキームでは `Err(理由)` を返します。
- `https://` は `std/tls` で接続し、サーバーの証明書チェーンを `ClientOptions` の `roots` で検証します。`roots` が空（既定）なら OS のルートストア（`tls.system_roots`）を使います。ホスト名が一致しない、期限切れ、信頼できない発行者などの証明書では `Err(理由)` を返し、検証を省く設定はありません。
- メソッドは `token`、ヘッダ名は `token`、ヘッダ値は `field_value` の条件を満たさなければ、何も送信せず `Err(理由)` を返します。Host・Content-Length・Connection は自動で付与し、`headers` 内のこれら（および Transfer-Encoding）は破棄します。
- レスポンスはリクエストパーサと同じ証明済みの `fields`・`meta`・`chunked_body` で解析します。1xx の中間応答（101 を除く）は読み飛ばしますが、大きさはヘッダ部の上限に数えるので、送り続けられても終わります。Content-Length の重複や Transfer-Encoding との矛盾は `Err` として拒否します。
- `ClientOptions` の `timeout_ms`（名前解決を除く処理全体、既定 30 秒）または `limits`（既定はヘッダ部 64 KiB・ヘッダ数 100 個・本文 16 MiB）を超えると `Err(理由)` を返します。
- 呼び出し元のプロセスをブロックします。`http.serve` のハンドラ内から呼ぶと、そのワーカーが扱う全接続が止まります。1 接続 1 タスクのサーバー（`http.listen`）でも、名前解決のあいだ、そのタスクは OS のスレッドを 1 本ふさぎます。ほかのタスクは、別のスレッドが引き継いで進めます。

```kei fragment
let r = http.get(io, "http://127.0.0.1:8080/health")
match r {
    Ok(resp) => { os.print(io, to_str(resp.status) + " " + resp.body) },
    Err(why) => { os.eprint(io, "failed: " + why + "\n") },
}
```

本文が大きいときや、失敗の種類で動きを変えたいときは、`open` を使います。`open` はリクエストを送ってヘッダ部まで読み、`read` が本文を届いた分ずつ返します（[ADR 0201](adr/0201-http-bodies-in-pieces.md)）。

```kei fragment
fn size_of(io: Io, url: Str) -> Result<Int, http.Failure> {
    var a = http.open(io, "GET", url, [], "", http.client_defaults())?
    var n = 0
    while true
        decreases *
    {
        match http.read(io, &a.body)? {
            Some(s) => { n = math.saturating_add(n, len(s)) }
            None => { return Ok(n) }
        }
    }
}
```

- 失敗は `Failure` で返します。`reason` は、何も送っていない `BadRequest`、接続できない `Unreachable`、時間切れの `TimedOut`、応答の途中で切れた `Broken`、HTTP として読めない `NotHttp` の 5 つです。`message` は人が読むための文です。
- `timeout_ms` は、接続を始めてから本文の最後のバイトを受け取るまでの時間です。`limits` の `max_body` は `open` には効きません。
- 接続は、本文を最後まで読んだときと、失敗したときに閉じます。途中でやめるときは `close_body` を呼びます。

## std/net

ノンブロッキングのソケットと、それを待つポーラーです。ハンドルには世代番号が入っていて、`close` 後のハンドルは
OS が同じ番号の fd を再利用していても拒否されます。

`listen` / `accept` / `recv` / `send` / `close` / `peer` / `watch` / `wait` / `workers` / `stopping`、クライアント用の `dial`（タイムアウト付き接続）と `ready`（共有ポーラーを使わない単一ソケットの待機）。`listen` と `dial` は `Result` を返し、失敗時は理由（OS のエラーメッセージ）を持つ `Err` になります。

## 性能の目安

4 コアの Linux で `GET /health`（64 接続、負荷ツール hey を同じマシンで実行）: Kei 1 ワーカー 約 96,000 req/s、
Go net/http 約 77,000 req/s。どちらも負荷ツール側が律速しているので、ほぼ同等と見てください。

## 制限と今後

- HTTPS で待ち受けるには、`tls.identity(cert_pem, key_pem)` で証明書チェーン（葉が先頭）と秘密鍵を読み込み、`http.with_tls(cfg, identity)` を `serve` に渡します。イベントループ・プリフォーク・上限・タイムアウトは HTTP と同じで、TLS のハンドシェイクも読み込みのタイムアウト内に終わる必要があります。接続ごとの TLS の状態は `std/tls` の状態機械が持ち、アプリケーションには復号されたリクエストだけが届きます。平文の HTTP が送られてきた接続は、応答せずに閉じます。`examples/webserver` は、引数に証明書と鍵のファイルを渡すと HTTPS で動きます。`std/http` を使わずに、受け付けた TCP 接続に対して `tls.accept(io, tcp, identity, timeout_ms)` を呼び、TLS 1.3 の接続（`tls.Conn`）にすることもできます。署名は Ed25519 と 3072 ビット以上の RSA-PSS だけです（[ADR 0025](adr/0025-tls-server.md)）。Let's Encrypt の証明書は `certbot --key-type rsa --rsa-key-size 3072` で作ってください。TLS は TLS 1.3 と AEAD のみを採用します（[ADR 0006](adr/0006-tls-and-crypto-policy.md)）。鍵交換は、クライアントが対応していれば耐量子ハイブリッドの X25519MLKEM768 を使い、対応していなければ X25519 にフォールバックします（[ADR 0026](adr/0026-hybrid-key-exchange.md)）
- ハンドラの中で遅い I/O をするとそのワーカーが止まります。構造化並行（タスク・キャンセル・タイムアウト）は次の段階です
- Windows はまだ動きません（ビルドは通り、すべての呼び出しが失敗を返します）
- HTTP/2 は今後
