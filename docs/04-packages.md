# 04. パッケージとモジュール

Kei のパッケージ管理は Go modules と同じ考え方で、コンパイラ `kei` に最初から組み込まれています。
中央レジストリは持たず、**モジュールのパスがそのまま git の取得先**になります。

| 用語 | 意味 |
|---|---|
| モジュール | ルートに `kei.mod` を持つディレクトリツリー。パス（例 `github.com/alice/geom`）が名前であり取得先 |
| パッケージ | モジュール内の 1 ディレクトリの `*.kei` 全体。`import "モジュールパス/サブディレクトリ"` で取り込む |
| `kei.mod` | モジュールのパスと、依存モジュールの**正確な**バージョン |
| `kei.sum` | 取得した各モジュールのソースの SHA-256。改ざんやタグの付け替えを検出する |

## はじめる

```console
$ kei new hello            # kei.mod と main.kei を作る
$ cd hello && kei run
hello, kei
7
```

既存のディレクトリでは `kei mod init github.com/you/project` を使います。

## import

```kei fragment
import "std/math"                          // 標準ライブラリ（コンパイラに同梱）
import "github.com/you/project/geom"       // 同じモジュール内のパッケージ
import v "github.com/alice/vec/simd"       // 外部モジュールのパッケージに別名を付ける

fn main(io: Io) {
    println(io, math.max(geom.area(3, 4), v.width()))
}
```

規則:

- import はファイルの先頭にまとめて書きます。別名を省略するとパスの最後の要素（`-` は `_` に置換）になります。
- 他のパッケージの名前は必ず `別名.名前` で参照します。見えるのは `pub` を付けた宣言だけです。
- **使っていない import はエラー**です（K0223）。依存はすべて意図したものだけ、という状態を言語が保証します。
- **循環 import はエラー**です（K0221）。
- 型、構造体、列挙型とその variant、関数、`spec fn` を公開できます。構造体リテラル `geom.Point { x: 1, y: 2 }` や variant `shapes.Circle(3)` もそのまま書けます。
- import したパッケージの契約もすべて証明の対象になります。呼び出し側の検証は、相手の `requires` / `ensures` だけを使うモジュラー検証です。

## kei.mod

```
module example.com/app

kei 0.1

require (
	github.com/alice/vec v1.4.2
	github.com/bob/units v0.0.0-3f2a9c1d0e4b
)

replace github.com/alice/vec => ../vec
```

- `kei 0.4` のような行は、モジュールが対象とする言語の版です。`kei new` と `kei mod init` は、その `kei` の版を書きます。自分より新しい版を指定するモジュールは、`kei` が読みません（[互換性の約束](07-compatibility.md)）。
- `require` は正確なバージョンです。範囲指定はありません。
- バージョンは git の semver タグ（`v1.4.2`）か、タグのないリポジトリの疑似バージョン（`v0.0.0-<コミット12桁>`）です。
- 開発中の依存を試すときなどに、`replace` でローカルディレクトリを使えます。
- 依存の依存も含めた最終的なバージョンは **Minimal Version Selection** で決まります。各モジュールについて、要求されたバージョンのうち最大のものを選びます。最新版を勝手に拾わないので、同じ `kei.mod` からは常に同じビルドになります。

## コマンド

| コマンド | 内容 |
|---|---|
| `kei new <dir>` | 新しいモジュールを作る |
| `kei mod init <path>` | カレントディレクトリに `kei.mod` を作る |
| `kei get <module>` | 依存を追加。最新の semver タグ（なければ既定ブランチの先頭）を選ぶ |
| `kei get <module>@v1.2.0` / `@latest` / `@<commit>` | 指定バージョンに上げる/下げる |
| `kei mod tidy` | ソースの import を走査し、足りない依存を追加して使っていない依存を削除し、`kei.sum` を更新 |
| `kei mod download` | 依存をすべてキャッシュに取得 |
| `kei mod verify` | キャッシュの内容が `kei.sum` と一致するか確認 |
| `kei mod graph` | 依存グラフを表示 |

`kei build` / `kei run` / `kei verify` などは**ネットワークにアクセスしません**。依存がキャッシュにないときは `kei mod tidy` か `kei get` を促すエラー（K0222 / K0224）を出します。`kei.sum` と一致しないモジュールは使いません。

## キャッシュと取得先

- 取得したモジュールは `$KEI_HOME/pkg/mod/<module>@<version>` に置かれます（既定は `~/.kei`）。
- 取得は `git fetch --depth 1` です。URL は `$KEI_GIT_BASE` + モジュールパス（既定 `https://`）。社内ミラーやテストでは `KEI_GIT_BASE=file:///srv/git/` のように差し替えられます。

## パッケージ単位の検証とテスト

```console
$ kei verify ./geom        # パッケージを 1 つ
$ kei test ./...           # 配下のすべてのパッケージ
$ kei cert ./geom          # パッケージの検証証明書
```

`kei test` と `kei cert` は、対象パッケージ自身の関数だけを扱います（import したパッケージはそのパッケージ側で検証・テストします）。

## 今後

- 公開前に `kei cert` を実行し、証明書を `kei.sum` と並べて配布する仕組み（依存先がどこまで証明済みかを利用者が確認可能に）
- モジュールプロキシ/チェックサムデータベース
- `internal/` による可視性の制限
