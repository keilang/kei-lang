# 0090. 人の承認が要る変更を CI で止める

## 状態

採用（ロードマップ X13）。関連: [ADR 0011](0011-kei-review-what-humans-read.md)、[ADR 0042](0042-frozen-contracts.md)、[ADR 0005](0005-ai-friendly-accident-resistant.md)

## 背景

`kei review` は、契約の変更など人が読むべき変更を PR の先頭に示す。しかし、AI が CI の成功を見て PR を自分でマージする運用では、示すだけでは止められない。仕様や公開契約の変更は人が決めることで、検証器・ランタイム・seed・CI の設定は証明が前提にする信頼の根である。このままでは、こうした変更もほかの変更と同じように自動でマージされてしまう。

## 決定

- 承認が要る変更を `kei review` が見分け、Markdown の先頭の「Needs a person's approval」節と、JSON の `needs_approval`（`kind` と `what`）に出す。種類は次の 6 つとする。
  - `frozen_spec`: `kei.spec`・`NAME.spec` の追加・変更・削除
  - `public_contract`: 公開関数の契約（シグネチャを含む）と `example` の変更
  - `extern`: `extern fn` を宣言しているファイル（変更の前か後に宣言があるもの）の変更。`extern` は std にしか置けず、その契約は証明されずに信頼されるので、ファイル単位で見る
  - `capability`: 関数が受け取るケイパビリティの追加
  - `trusted_base`: 検証器（`compiler/verify/`）、ランタイム（`runtime/`・`compiler/genrt/`）、seed（`compiler/seed/`）、`tools/bootstrap.sh`
  - `ci`: `.github/` の下のファイル
- `kei review --require-approval` は、承認が要る変更があれば終了コード 3 で終わる。
- 承認はラベル `human-approved` で示す。CI の assurance ジョブが `kei review` を実行し、承認が要る変更があってラベルがなければ、コミットのステータス `human-approval` を失敗にする。`approval.yml` は、ラベルの付け外しでステータスを付け直し、push のたびにラベルを外す（承認したのは前の内容だからである）。
- `kei review` の結果は、CI が 1 つのコメントに書く。GitHub のコメントの上限（65536 文字）を超える結果は、丸ごと断られる。そのときは `tools/fit-comment.sh` が、機械が確かめた変更の表、項目の詳しい説明、一覧の終わりの順に省き、全文がある実行のページを示す。コメントがない PR は、ラベルを付け外ししても承認済みにならない。
- AI はラベルを付けない（X15 で、人が確認カードで承認を選んだときだけ AI がラベルを付けるように改めた。[ADR 0093](0093-review-summary-card.md)）。AI が PR を自分でマージするのは、`human-approval` を含むすべてのチェックが成功したときだけとする。
- 同じ GitHub アカウントの操作は区別できない。このプロジェクトでは、AI の PR 作成やマージも人のアカウントで行われるため、ラベルを付けたのが人かどうかを CI は確かめられない。ここは運用の約束（AI はラベルを付けない）に頼る。偽装できない承認が要るなら、AI 専用のアカウントを作り、人のアカウントによるレビュー承認を必須にする方式に移行できる。そのときも、`kei review` の判定と終了コードはそのまま使える。

## 結果

- 種類ごとに 1 つずつ変更を含む PR を模したテスト（`tests/cases/x13.json`）で、該当するものだけが承認待ちになる。契約を変えない本体の変更と、非公開の補助関数の契約の変更は承認待ちにならない。
- 検証器・seed・CI を触るロードマップの PR は、ほぼすべてが承認待ちになる。人は `kei review` の先頭の節を読み、ラベルを付けてからマージを任せる。
- ステータスを必須にするかどうか（ブランチ保護）はリポジトリの設定で、この変更には含めない。
