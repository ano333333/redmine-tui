mod component;
mod detail;
mod widget;

pub use component::{EventProcessResult, IssueComponent};
pub(crate) use detail::EventProcessResult as IssueDetailEventProcessResult;
pub(crate) use widget::IssueWidget;
