//! PTY上でnativeバイナリを起動し、`cargo xtask test-e2e`が用意したRedmine containerへ接続して操作する。

mod attachment;
mod children;
mod conflict;
mod create;
mod custom_field_edit;
mod editing;
mod issue_fetch;
mod issue_select_popup;
mod journal_delete;
mod markdown;
mod property_edit;
mod startup;
mod support;
mod upload;
