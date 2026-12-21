# 0096. trust で通る変更の割合を測る

## 状態

採用（ロードマップ X17 の計測部分）。関連する決定は [ADR 0090](0090-changes-that-need-approval.md) と [ADR 0094](0094-review-levels.md) に記した。

## 背景

`kei review` の `reasons` は、段階を引き上げた理由を示す。たとえば承認が必要な変更で既に `normal` に上がっていると、証明が及ばないファイルも変えたことは分からない。どの条件を満たせば人の確認を省けるか調べるには、同じ PR に重なる理由も要る。

## 決定

- `kei review --json` の `trust_blockers` に該当する種別を重複なく辞書順で出す。`trust` なら空配列になる。種別があるときは Markdown にも `<!-- trust-blockers: KIND ... -->` を出す。段階と承認要否の判定は変えない。
- 承認項目の `public_contract` は `contract_changed`、`capability` は `capability_added` とし、`frozen_spec`、`extern`、`trusted_base`、`ci` はそのまま使う。
- 読む項目から、関数や例の追加を `contract_added`、契約や例の変更を `contract_changed`、未証明の変更を `unproved_obligation` に分類する。結果が一意に決まらない関数とその補助関数は `behavior_open` と `helper_open`、入出力を伴う本体の変更は `io_changed`、新しい外部関数は `extern` とする。承認項目とも重ならない残りを `read_item` とする。
- `kei.review` があれば、リポジトリやパスの指定による `policy_level`、明示のパス指定がなく証明が及ばないファイルの `uncovered_file`、個人設定で段階を上げた `personal_level` も記録する。設定ファイルがなければ承認項目と読む項目だけを扱う。
- `python3 tools/trust_rate.py` はマージ済み PR ごとに、`github-actions[bot]` が書いた `<!-- kei-review -->` で始まるコメントのうち、最終更新が最も新しいものを集計する。該当コメントのない PR は分母から除く。理由ごとに PR を数えるので、件数の合計は PR 数を超えうる。
- `review-level` がある PR のうち `trust` の割合を求める。段階の記録がない PR では `needs-approval` 行も「Read these」節もなければ適格と推定し、別に集計する。`trust-blockers` がないときは承認の種別、読む項目の見出し、段階の説明から理由を推定する。

## 結果

週次ジョブは [PR ごとの集計](../trust-rate.md) と両 README の表を作り直し、main ではその更新をコミットする（`spec-strength.yml` と同じ方式）。

古いコメントではパスの指定や証明の範囲を復元できず、X13 より前は承認項目も分からないため、推定値は適格率を高めに見積もりうる。X14 の保守作業ベンチでの計測と、上位の理由を減らす変更および効果の確認は次に行う。
