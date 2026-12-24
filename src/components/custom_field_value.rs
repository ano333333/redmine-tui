//! カスタムフィールドの編集で決まった値を、入力の種類によらず同じ方法でStoreに積む。

use crate::stores::{Dispatcher, IssueAction};
use crate::vos::{CustomFieldId, IssueId};

/// `values`が空なら値を消す。
pub fn write_custom_field_value(
    dispatcher: &mut Dispatcher,
    issue_id: IssueId,
    id: CustomFieldId,
    values: impl IntoIterator<Item = String>,
) {
    dispatcher.dispatch(IssueAction::UpdateCustomField {
        id: issue_id,
        custom_field_id: id,
        values: values.into_iter().collect(),
    });
}
