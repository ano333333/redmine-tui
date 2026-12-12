pub mod base;
#[cfg(feature = "native")]
pub mod default;
#[cfg(any(feature = "web-demo", test))]
pub mod demo;
mod journal_detail_conversion;
mod value_conversion;

pub use base::{IssueUpdate, NewIssue, RedmineClient, RedmineClientError, RedmineHttpError};
#[cfg(feature = "native")]
pub use default::DefaultRedmineClient;
