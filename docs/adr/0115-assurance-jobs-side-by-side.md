# 0115. assurance の最後のジョブでは、比べることだけをする

## 状態

採用。関連: [ADR 0095](0095-faster-assurance-ci.md)（CI の短縮）、[ADR 0107](0107-certificates-together.md)（証明書をまとめて作る）、[ADR 0108](0108-programs-in-parts.md)（大きなプログラムを分けてコンパイルする）、[ADR 0112](0112-stability-of-what-changed.md)（安定性は証明が変わりうる関数だけを測る）

## 背景

PR の CI でいちばん長い列は、3 つのジョブを順に待つ assurance だった。`assurance-build` が kei を作り、`assurance-cert` の 3 つの組がそれを受け取って証明書を作り、最後の `assurance` が証明書を比べて `kei review` を動かす。

- `assurance-build` を分けたころ、kei を作るには 70 秒かかっていた。今は、分けてコンパイルするので 40 秒で終わる（[ADR 0108](0108-programs-in-parts.md)）。別のジョブが作るのを待つと、マシンの用意と成果物の受け渡しの時間が加わるので、自分で作るほうが早い。
- 最後の `assurance` は、テスト用のプログラムや例など、証明書の組に入らないパッケージの証明書を、`kei review` の中で作っていた。検証器のテストを足した PR 173 では、22 個のプログラムの証明書を新旧のツリーで作り、`kei review` だけで 2 分 37 秒かかった。その間、ほかのジョブはすべて終わっていた。

## 決定

1. **証明書の組は、それぞれ自分で kei を作る。** 組は、証明書と一緒に、使った kei の SHA-256 を渡す。`assurance` は、すべての組が同じ kei を使ったことを確かめる。kei は、同じソースからバイト単位で同じものができる（[ADR 0074](0074-reproducible-signed-releases.md)）。
2. **証明書の組に入らないパッケージの証明書は、`assurance-changed` ジョブで先に作る。** 変わったパッケージの一覧は `kei review --packages` が出す。新しいツリーと古いツリーの両方で作り、`all.json` の後ろに並べて `kei review` に渡す。
3. **証明書を作るときは、`kei cert P1 P2 ...` を 1 回だけ動かす。** `kei review` が自分で作るときも同じである。1 つずつ動かすより速い（[ADR 0107](0107-certificates-together.md)）。読み込めないパッケージがあっても、残りの証明書は作る。
4. **`assurance` は、`assurance-stability` を待たない。** 安定性の結果は、`kei review` にも証明書の比較にも使わない。揺れる関数があれば、`assurance-stability` が失敗する。

## 採らなかった案

- 変わったパッケージの証明書を、3 つの組に分けて入れる案。組ごとの時間がそろわなくなり、いちばん長い組が延びる。
- `kei review` の出力の比較も別のジョブに出す案。[ADR 0113](0113-long-outputs-in-review.md) で短くなったので、マシンを増やすほどの時間は残っていない。

## 結果

- 最後の `assurance` ジョブが動き始めるまでに待つのは、いちばん長い証明書の組と `assurance-changed` だけになる。
