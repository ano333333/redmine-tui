# redmine-tui へのコントリビュート

この文書はコントリビューター向けです。アプリの利用方法は [README.ja.md](README.ja.md) を参照してください。英語版は [CONTRIBUTING.md](CONTRIBUTING.md) です。

## 開発環境

必要なもの:

- Rust edition 2024 に対応した Rust ツールチェーン
- ローカル Redmine、コンテナ統合テスト、E2E テスト用の Docker と Docker Compose v2
- Nix（任意）

提供されている開発シェルには次のコマンドで入れます。

```sh
nix develop
```

開発シェルには Rust、Cargo、Clippy、`cargo-insta`、LLVM coverage ツール、`cargo-mutants`、Trunk、actionlint が含まれます。

## ローカル Redmine

Compose 構成はローカル開発とテスト専用です。次のコマンドで Redmine を起動します。

```sh
docker compose -f compose.redmine.yml up -d
```

<http://localhost:8080/> を開きます。初期ログイン情報は `admin / admin` です。

停止する場合:

```sh
docker compose -f compose.redmine.yml down
```

データベースとアップロード済みファイルを含むすべてのローカルデータを削除する場合:

```sh
docker compose -f compose.redmine.yml down -v
```

Compose 設定では `REDMINE_IMAGE`（既定値 `redmine:6.1`）、`REDMINE_DB_IMAGE`（既定値 `mysql:8.0`）、`REDMINE_PORT`（既定値 `8080`）、および `compose.redmine.yml` に定義されている `REDMINE_DB_*` と `REDMINE_SECRET_KEY_BASE` を指定できます。例:

```sh
REDMINE_PORT=18080 docker compose -f compose.redmine.yml up -d
```

`datas/` の fixture をローカル Redmine に投入します。

```sh
cargo xtask seed-redmine
```

seed の前にローカルテストデータがリセットされます。データベースを変更せずに生成 SQL を確認する場合:

```sh
cargo xtask seed-redmine --dry-run
```

既定以外の Compose project 名を使う場合は `--project-name <name>` を渡します。互換用ラッパー `scripts/seed-redmine-test-data.sh` も利用できます。

fixture の変更は `datas/`、`xtask/src/seed_redmine.rs`、`docker/redmine/fresh_test_data.sql`、`tests/redmine_seeder_files_test.sh` に影響することがあります。関連ファイルの整合性を保ち、seeder ファイルのチェックを実行してください。

## チェックとテスト

通常のテストを実行します。

```sh
cargo test
```

CI と同じテスト規約の検査を実行します。

```sh
cargo xtask check-test-rules
```

検査は `src/`、`xtask/src/`、`crates/fixture-data/src/` の Rust ファイルを読みます。パスの一部に `datas` を含む文字列リテラルがあると失敗します。サンプル画像の埋め込みと seeder の本番コードでは参照を許可します。Redmine container テスト、E2E、`#[ignore = "fixture consistency"]` を付けた専用検査は対象外です。

E2E は `tests/e2e/support/` を除く `tests/e2e/` 直下のシナリオのファイルを別に検査します。`testty` や PTY への低水準の呼び出しの使用、ループの中での操作があると失敗します。操作は `tests/e2e/support/operations.rs` の trait のメソッドです。規則そのものは [tests/e2e/AGENTS.md](tests/e2e/AGENTS.md) にあります。

期待値の検査は `#[test]`、`#[tokio::test]`、`#[cfg(test)]` のコードと、`tests`、`*_tests`、`*test_support` という名前のファイルやディレクトリに限ります。`assert_eq!` と `assert_ne!` の第 2 引数が小文字で始まる変数や、そのフィールド、添字、メソッド呼び出しの場合は警告が出ます。警告だけなら検査は通ります。マクロの展開やデータフローの追跡は行いません。テスト専用アクセサの有無や、型で保証された性質しか確認していないテストはレビューで確認してください。

設計文書（`docs/architecture` と `docs/adrs/`）を変えたら、CI と同じ検査を実行します。

```sh
cargo xtask check-docs
```

`docs/assets/` を除く `docs/` の Markdown と HTML について、同名のもう一方があるか、見出しのレベルと文字列が同じ順序で並ぶか、ローカルリンクの参照先があるかを確認します。HTML には `docs/assets/doc.css` の読み込みを求め、`<style>` 要素があると失敗します。`<script>` を含むすべての要素の `href` と `src` を確かめます。HTML はスクリプト無効の HTML5 として読むため、`<template>` の中身は数えず、`<noscript>` の中身はほかの要素と同じく確かめます。`disabled` や `alternate` を付けた `<link>`、`type` が `text/css` 以外の `<link>`、`<noscript>` の中の `<link>` は CSS の読み込みとみなしません。リンクはファイルの場所を起点に確かめるため、`href` を持つ `<base>` 要素がある HTML は失敗します。Markdown は CommonMark として読み、見出しは表示される文字列で比べ、リンクは参照形式の定義も確かめます。Markdown にコメント以外の生の HTML を書くと失敗します。リポジトリの外を指すローカルリンクと `/` で始まるリンクは失敗します。外部 URL とページ内アンカーの参照先は確認しません。リンクのパスはパーセントエンコードをデコードしてから確かめ、`/` で終わるパスはディレクトリでなければ失敗します。`<link>` の `media` は見ません。`docs/` の書き方の規約は [AGENTS.md](AGENTS.md) にあります。

CI と同じ層の依存方向の検査を実行します。

```sh
cargo xtask check-architecture
```

検査は `src/` の Rust ファイルを読み、[docs/architecture.md](docs/architecture.md) の「層と依存」に反する依存と、`widget.rs`・`src/widgets/` と `focus_state.rs` に入れてはいけない依存（[src/components/AGENTS.md](src/components/AGENTS.md)）を、ファイル位置と規則つきで報告して失敗します。規則と例外は `xtask/src/check_architecture.rs` にあります。`#[test]`、`#[tokio::test]`、`#[cfg(test)]` を付けたか、`container-tests` と `e2e-tests` の feature に限った item、`impl` と trait のメンバー、field、variant、match の arm、文、式と、`#[cfg(test)]` で宣言したファイルは対象外です。その他の feature 条件のコードは検査します。

共通層は client の実装（HTTP client、native のファイル client、デモの client）を使わず、`clients` の trait を使います。Widget は、`src/` のどこかで `Widget`・`StatefulWidget`・`WidgetRef`・`StatefulWidgetRef` を実装している型です。`focus_state.rs` では、Widget の struct literal と tuple constructor、`default` の呼び出し、receiver を取らずに `Self` かその型を返す関連関数の呼び出しを報告します。Widget と FocusState のファイルでは、receiver が何であっても `dispatch` という名前のメソッドと関連関数を呼べません。Widget のファイルは `clients` に依存できず、`std::io::stdin`・`stdout`・`stderr` とそれらの handle の型、`print!`・`println!`・`eprint!`・`eprintln!`・`dbg!` も使えません。`ratatui` が再 export した `crossterm` と、crossterm で端末を初期化する `ratatui` の関数は crossterm として、`std::os::*::net` の socket はネットワークとして、`std::env::set_current_dir`・`set_var`・`remove_var` は process として扱います。環境変数の読み取りは許します。例外は並べた path と完全に一致するものだけを許します。そのため `stores/terminal_image.rs` は画像の型とメモリ上で decode・encode する関数を使えますが、`image::open` や `Picker::from_query_stdio` は使えません。

名前解決はしません。`use` の別名（`use crate as x`、`use std as x`、`extern crate x as y` を含む）・入れ子と `super`・`self` はファイルの位置から展開しますが、再 export は元の定義まで辿りません。そのため規則には `DefaultRedmineClient` のような再 export した名前も別に並べています。glob はどの名前を取り込むかが分かりません。2つ以上の segment からなる path はファイル内の各 glob の下でも試すので、`use crate::*;` のあとの `components::App` は報告しますが、glob で取り込んだ1語の名前は glob そのものでしか検査しません。Widget と FocusState のファイルでは、`Dispatcher` と `RequestSink` はどこから来たかによらず名前で判定します。Widget は型名の最後の segment で判定するので、同じ名前の別の型も Widget とみなします。`#[path]` で置いたファイルの `super` はファイルの位置で解決します。`use` で取り込んだ名前はファイル内の scope を区別しません。`r#components` のような raw identifier は `r#` を除いた名前として読みます。`format!` や `vec!` のように `,` か `;` で区切った式だけからなるマクロの本体は、マクロの外と同じく検査します。それ以外のマクロの本体は `a::b` の並びだけを拾い、展開はしません。`#[serde(...)]` では、`with`・`serialize_with`・`deserialize_with`・`default`・`skip_serializing_if`・`getter`・`from`・`try_from`・`into`・`remote` に文字列で書いた path を検査します。`use` を介さずに呼ぶマクロや、`Path` の値に対する `exists()` の呼び出し、`image::DynamicImage` の値に対する `save()` の呼び出し、Widget のファイルに型を書いていない値に対する client の trait のメソッド呼び出し、Widget を返す関数を FocusState から呼ぶことのように型推論で決まる依存は検出できないため、レビューで確認してください。

Snapshot テストには `cargo-insta` を使います。

```sh
cargo insta test
```

Snapshot の差分を確認してから採用してください。fixture の整合性チェック:

```sh
bash tests/redmine_seeder_files_test.sh
```

このスクリプトは `#[ignore = "fixture consistency"]` を付けた Web デモの埋め込みデータと seed SQL の検査を実行します。Docker を起動せずに生成 SQL を確認できます。

### Redmine client 統合テスト

実際の Redmine に接続する client テストは `src/clients/redmine/default_tests/container/` にあります。Docker が必要で、`xtask` から実行します。

```sh
cargo xtask test-redmine-client
```

このタスクはランダムなホスト側 port を使う一時的な Redmine Compose project を起動し、各テストの前に seed を入れ直して、テストを直列に実行します。終了時にコンテナと volume を削除します。接続情報として `REDMINE_TUI_TEST_BASE_URL` と `REDMINE_TUI_TEST_PROJECT_NAME` を設定します。Cargo から feature テストを直接実行することは意図的に拒否されます。実際の Redmine で起こしにくい応答を検証する `wiremock` テストは通常の `cargo test` で実行します。

### E2E テスト

E2E シナリオは `tests/e2e/` にあります。Docker が必要です。

```sh
cargo xtask test-e2e
```

このタスクは Redmine を起動し、各シナリオの前に seed を入れ直して、native アプリを PTY 上で実行します。画面表示と Redmine API の両方を確認します。テキスト編集には `VISUAL` で指定した偽の editor を使います。

### カバレッジ

単体テストと E2E のカバレッジをまとめたレポートを作成します。Docker が必要です。

```sh
cargo xtask coverage
```

HTML レポートは `target/llvm-cov-target/llvm-cov/html` に出力されます。引数は `cargo llvm-cov report` にそのまま渡します（例: `cargo xtask coverage --summary-only`）。E2E のアプリはシグナルで終了するため、LLVM の continuous mode で計測します。

### ミューテーションテスト

`cargo-mutants` は、コードに小さな変更を加えたときに単体テストが失敗するかを確認します。全体の実行には時間がかかるため、変更したファイルに絞って実行します。

```sh
cargo mutants -j 4 --file src/stores/issue_journals.rs
```

結果は `mutants.out/` に出力されます。どのテストにも検出されなかった変更は `missed.txt` に記録されます。

結果の集計と前回結果との比較には `cargo xtask mutants-report` を使います。mutant は行番号を除いたファイルと変更内容で照合します。

```sh
# 初回は --previous を省略します。
cargo xtask mutants-report mutants.out
# 2回目以降は、cargo-mutants が移動した前回結果を指定します。
cargo xtask mutants-report mutants.out --previous mutants.out.old
```

`Mutation testing` workflow は毎週全 mutant を実行し、前回結果と比較したレポートを job summary に出力します。

### Web build とデモ

Web build は wasm32 と Trunk を使います。デモをローカルで起動する場合:

```sh
nix develop -c trunk serve --port 8081
```

デモは fixture を埋め込んだ `DemoRedmineClient` を使い、編集内容はメモリ上に保持します。実際の Redmine には接続しません。

## プロジェクト構成

- `src/`: Rust アプリケーション
- `tests/e2e/`: PTY 上で操作する E2E シナリオ
- `xtask/`: 開発用コマンド、fixture seeding、Pages build
- `datas/`: ローカル YAML fixture
- `compose.redmine.yml`: ローカル Redmine 構成
- `docker/redmine/fresh_test_data.sql`: テストデータベースのリセット SQL
- `.github/workflows/`: CI と GitHub Pages の workflow
- `docs/architecture.md` と `docs/adrs/`: アーキテクチャガイドと意思決定記録

アーキテクチャを変更する前に [docs/architecture.md](docs/architecture.md) と関連 ADR を確認してください。既存 ADR は過去の判断を記録したものです。新しいアーキテクチャ判断は、過去の記録を書き換えるのではなく新しい ADR として追加してください。

## CI

`.github/workflows/ci.yml` は unit/build チェック、Redmine client 統合テスト、E2E テスト、Web build を別々の job で実行します。unit job には format、workspace build と test、fixture チェックが含まれます。
