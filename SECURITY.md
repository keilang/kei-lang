# Security Policy

Kei は研究用プロトタイプで、サポート対象のバージョンは最新の `main` だけです。

## 報告してほしいもの

- **健全性のバグ**: 成り立たない契約を `kei verify` が「証明済み」にしてしまう、または証明済みとされたバイナリが契約に反して動く
- パッケージ管理の問題: `kei.sum` の検証をすり抜ける、キャッシュの外にファイルを書く、意図しない URL から取得する
- 生成された C コードやランタイムのメモリ安全性の問題

## 報告の方法

公開 Issue ではなく、GitHub の [Private vulnerability reporting](https://github.com/kunihiko-t/kei-lang/security/advisories/new) から報告してください。
再現できる最小の `.kei` ファイルと、`kei version`、Z3 と C コンパイラのバージョンを添えてもらえると助かります。

健全性のバグは、セキュリティ上の影響がなくても歓迎します（通常の Issue で構いません）。
