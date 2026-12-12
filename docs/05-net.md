# 05. ネットワークと Web サーバー

`std/net`（TCP とポーラー）と `std/http`（HTTP/1.1 のパーサとサーバー）で、証明済みの Web サーバーを書けます。
最初の目標は「堅牢な Web サーバー」です。設計の経緯は [設計メモ](https://claude.ai/artifact/Q2JAH3F3AZvcVhvkDNNp27) を参照してください。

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

完全な例は [examples/webserver](../examples/webserver/main.kei) です（`kei build examples/webserver -o ws && ./ws 8080 4`）。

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
`Io` を受け取る関数の中だけで使えます（それ以外は K0218）。`Io` を取る関数は仕様から呼べないので、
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

危ない書き方がそもそもできない API にしています。

| 関数 | 内容 |
|---|---|
| `path_clean(p) -> Clean` | パーセント復号済みのパスを正規化します。`.`・`..`（ルートより上には出ない）・重複 `/` を解決し、末尾の `/` は 1 つ残します。結果は `Cleaned(SafePath)` か、NUL・バックスラッシュの位置を持つ `Unsafe(Int)` |
| `SafePath` | 篩型 `Str where safe_path(self)`。`/` で始まり、空・`.`・`..` のセグメントと NUL・`\` を含まないことが型で保証されます |
| `serve_file(io, root, path: SafePath)` | `root` の下のファイルを返します。`SafePath` しか受け取らないので、ディレクトリトラバーサルを起こすコードは型検査・証明を通りません。末尾 `/` には `index.html`、Content-Type は拡張子から推定、`x-content-type-options: nosniff` を付けます。読めなければ 404 |
| `static_file(io, prefix, root, req)` | URL の `prefix`（例 `"/static/"`）の下を `root` から配信します。パス全体を復号・正規化して**から** prefix と照合するので、`/static/../secret` は `/secret` になり一致しません（404）。GET・HEAD 以外は 405、復号できない・安全にできないパスは 400 |
| `query_get(q, key) -> Param` | `application/x-www-form-urlencoded` のクエリから最初の値を取り出します（`+` は空白）。`Found(Str)`・`Missing`・`Malformed` を返すので、壊れた入力を見落とせません。`query_or(q, key, default)` は簡易版 |
| `route_match(pattern, path) -> Route` | `/users/:id/files/*` のようなパターン照合。`:name` は 1 セグメント、末尾の `*` は残り全部を取り出し、パーセント復号した値を `Matched([Str])` で返します。`:name` が `/` を含む値に復号される場合は不一致 |

```kei
fn handle(io: Io, req: http.Request) -> http.Response {
    let m = http.route_match("/users/:id", req.path)
    match m {
        http.Matched(caps) => {
            if len(caps) == 1 {
                return http.text(200, "user " + caps[0])
            }
        },
        http.NoMatch => {},
    }
    return http.static_file(io, "/", "public", req)   // /../ や %2e%2e では外に出られない
}
```

`root` の中にあるシンボリックリンクはたどります。`root` の外を指すリンクは置かないでください。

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

## std/net

ノンブロッキングのソケットと、それを待つポーラーです。ハンドルには世代番号が入っていて、`close` 後のハンドルは
OS が同じ番号の fd を再利用していても拒否されます。

`listen` / `accept` / `recv` / `send` / `close` / `peer` / `watch` / `wait` / `now_ms` / `unix_time` / `workers` / `stopping`。

## 性能の目安

4 コアの Linux で `GET /health`（64 接続、負荷ツール hey を同じマシンで実行）: Kei 1 ワーカー 約 96,000 req/s、
Go net/http 約 77,000 req/s。どちらも負荷ツール側が律速しているので、ほぼ同等と見てください。

## 制限と今後

- TLS は未対応です。当面はリバースプロキシ（Caddy・nginx など）の後ろで使ってください
- ハンドラの中で遅い I/O をするとそのワーカーが止まります。構造化並行（タスク・キャンセル・タイムアウト）は次の段階です
- Windows はまだ動きません（ビルドは通り、すべての呼び出しが失敗を返します）
- HTTP クライアント、URL のパーセントデコード、HTTP/2 は今後
