# e2e

このファイルのスコープは `tests/e2e/` です。

- シナリオはテスト関数ごとに固定し、`// Scenario:`、`// Given`、`// When`、`// Then` をコメントで書いてください。
- シナリオ固有のデータは、GivenでRedmine APIを使って追加してください。他の利用者による更新や競合も、APIによる更新として書いてください。
- 結果は画面表示と、Redmine APIで取得し直した状態で確認してください。リクエスト回数は確認しないでください。
- editorは `VISUAL` に指定した `FakeEditor` で置き換えてください。
- 画面の要素は `support` の Locator で探し、`ui.expect(...)` で確かめてください。Locator は画面に見えている文字、枠のタイトル、フォーカスの表示で探し、キーヒントの文字列やアプリのソースに依存させないでください。
- 操作は `UiOperations` と `Operation` で行い、キーの文字列は `support/operations.rs` にだけ書いてください。シナリオのファイルでは `testty` と PTY への低水準の呼び出しを使わないでください（`cargo xtask check-test-rules` が検査します）。
- 目的の要素へは、押す回数を数えずに向きを与えて `focus` で移ってください。ループの中で操作を呼ばないでください（xtask が検査します）。
- Given で `focus` などで操作の前の状態を整え、When で試す操作をし、Then では確認だけをしてください。移動そのものを確かめる When では、`focus` ではなく1歩の `step` を使ってください。
