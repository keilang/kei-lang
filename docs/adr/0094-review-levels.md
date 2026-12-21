# 0094. レビューの段階（trust・normal・strict）

## 状態

採用（ロードマップ X16）。関連: [ADR 0090](0090-changes-that-need-approval.md)、[ADR 0093](0093-review-summary-card.md)、[ADR 0005](0005-ai-friendly-accident-resistant.md)

## 背景

X13 で、承認が要る変更は人のラベルを待つようになり、X15 で、人は要約カードを読んで承認すれば済むようになった。しかし、機械がすべて確かめた変更にまで人の確認を求めると手間に見合わない。逆に、大事な変更ではカードの要約だけでは足りない。Kei は機械が確かめた範囲が分かるので、変更の中身とリポジトリの方針に応じて、人の関わり方を変えられる。

## 決定

- レビューの段階を 3 つ設ける。
  - `trust`: 人の確認なしでマージしてよい。
  - `normal`: 人が承認する（ラベル `human-approved`。X15 の要約カードで承認してもよい）。
  - `strict`: 人が差分そのものを読んで承認する。要約カードでの承認は認めない。
- 段階はリポジトリ直下の `kei.review` が決める。`level L` でリポジトリの段階を、`path PREFIX L` でそのパスの下のファイルの段階を書く（いちばん長く一致した行が効く）。`kei.review` がなければ、これまでどおり X13 の判定だけを使う。
- 変更に要る段階は、変えたファイルの段階のうち最も高いものとし、次の場合は `normal` 以上に上げる。
  - X13 の承認が要る変更がある（検証器・seed・CI・公開契約など）。
  - `kei review` に人が読む項目がある（契約の変更、契約が結果を決めない本体の変更、証明されていない変更など）。
  - どの証明にも含まれないファイル（パッケージ外のファイル）を変えていて、`path` の行がその段階を書いていない。
- 個人の設定 `KEI_REVIEW_LEVEL` は段階を上げる方向にだけ効く。ゆるくする方向には効かない。リポジトリの設定が正である。
- `kei review` は段階と理由を Markdown の行 `<!-- review-level: L -->` と JSON の `review_level` に出す。CI（`tools/approval-status.sh`）は、`trust` ならステータス `human-approval` を成功にしてラベル `human-review-skipped` を付け、それ以外ならラベル `human-approved` を待つ。
- `trust` で人の確認を省いた変更は、PR のラベル `human-review-skipped` と、マージコミットのトレーラー `Human-Review: skipped (trust mode)` の両方で記録する。トレーラーはマージする者（AI）が書く。
- `kei.review` と、承認の判定に関わるファイル（`tools/approval-status.sh`・`tools/assurance.py`・`tools/assurance-scope.txt`）の変更は、X13 の種類 `ci` として人の承認が要る。段階をゆるめる変更を AI だけで入れられないようにするためである。

## 結果

- このリポジトリの `kei.review` は `level trust` とし、文書（`docs/`・`site/`・README・CHANGELOG・`bench/README.md`）を `trust` に置いた。文書はマージ前に校正し、人が後から読む。テストなどパッケージ外のほかのファイルは `normal` になる。
- 証明されていても、契約が結果を決めない変更は人が読む項目になるので `trust` にならない。契約を強めるほど `trust` で通る変更が増える。どの理由で `trust` から外れたかは X17 で集計する。
- ラベルを付けたのが人かどうかを GitHub が区別できない点は X13 と同じで、運用の約束に頼る。
