# 0096. trust で通る変更の割合を測る

## 状態

採用（ロードマップ X17 の計測部分）。関連: [ADR 0090](0090-changes-that-need-approval.md)、[ADR 0094](0094-review-levels.md)

## 背景

`kei review` の `reasons` は、段階を上げた理由だけを示す。たとえば承認が要る変更で既に `normal` に上がっていると、証明の及ばないファイルも変えたことは分からない。何を満たせば人の確認を省けるかを調べるには、同じ PR で重なっている理由も要る。

## 決定

- `kei review --json` の `trust_blockers` に、該当する種別を重複なく辞書順で出す。`trust` なら空配列になる。種別があれば Markdown にも `<!-- trust-blockers: KIND ... -->` を出す。段階と承認要否の判定は変えない。
- 承認項目の種別は、`public_contract` を `contract_changed`、`capability` を `capability_added` とし、`frozen_spec`、`extern`、`trusted_base`、`ci` はそのまま使う。
- 読む項目は次のように分ける。関数や例の追加は `contract_added`、契約や例の変更は `contract_changed`、未証明の変更（証明済みから下がったものを含む）は `unproved_obligation`（未証明の追加や契約変更には `contract_added`・`contract_changed` と併せて付ける）、結果が一意に決まらない関数は `behavior_open`、その補助関数は `helper_open`、入出力を伴う本体の変更は `io_changed`、新しい外部関数は `extern`。どれにも当たらず、承認項目とも重ならないものは `read_item` とする。証明済みのまま保証の段階だけが下がった項目も `read_item` になる。
- `kei.review` があれば、次の種別も記録する。リポジトリやパスの指定で段階が上がった `policy_level`、パスの指定がなく証明も及ばないファイルの `uncovered_file`、個人設定で段階を上げた `personal_level`。設定ファイルがなければ、承認項目と読む項目だけを扱う。
- `python3 tools/trust_rate.py` は、マージ済みの PR ごとに、`github-actions[bot]` が書いた `<!-- kei-review -->` で始まるコメントのうち、最終更新が最も新しいものを集計する。該当するコメントがない PR は分母に入れない。理由ごとに PR を数えるので、件数の合計は PR 数を超えることがある。
- `review-level` が記録された PR では、`trust` の割合を求める。記録がない PR は、`needs-approval` 行も「Read these」節もなければ適格と推定し、別に集計する。`trust-blockers` がなければ、承認項目の種別、読む項目の見出し、段階の説明から理由を推定する。段階が trust でないのに理由が読み取れない PR は `unknown` とする。

## 結果

週次ジョブは [PR ごとの集計](../trust-rate.md) と両方の README の表を作り直し、main では更新をコミットする（`spec-strength.yml` と同じ方式）。

古いコメントからはパスの指定や証明の範囲を復元できず、X13 より前のものは承認項目も分からない。そのため推定値は適格率を高く見積もることがある。X14 の保守作業ベンチでの計測と、上位の理由を減らす変更およびその効果の確認は、この後に行う。
