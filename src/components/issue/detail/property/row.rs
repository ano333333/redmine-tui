//! Propertyに並べる行の種類と、画面ごとの並び。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyRow {
    Author,
    CreatedOn,
    UpdatedOn,
    Status,
    Tracker,
    Priority,
    Project,
    AssignedTo,
    TargetVersion,
    StartDate,
    DueDate,
    DoneRatio,
    EstimatedHours,
    SpentHours,
    Category,
}

pub const DETAIL_ROWS: &[PropertyRow] = &[
    PropertyRow::Author,
    PropertyRow::CreatedOn,
    PropertyRow::UpdatedOn,
    PropertyRow::Status,
    PropertyRow::Tracker,
    PropertyRow::Priority,
    PropertyRow::Project,
    PropertyRow::AssignedTo,
    PropertyRow::TargetVersion,
    PropertyRow::StartDate,
    PropertyRow::DueDate,
    PropertyRow::DoneRatio,
    PropertyRow::EstimatedHours,
    PropertyRow::SpentHours,
    PropertyRow::Category,
];

/// Redmineの作成要求で指定できない行（作成者・作成日・更新日・作業時間）を除いた並び。
// FIXME: 新規作成画面が使うまではテストからだけ参照する。
#[cfg(test)]
pub const DRAFT_ROWS: &[PropertyRow] = &[
    PropertyRow::Status,
    PropertyRow::Tracker,
    PropertyRow::Priority,
    PropertyRow::Project,
    PropertyRow::AssignedTo,
    PropertyRow::TargetVersion,
    PropertyRow::StartDate,
    PropertyRow::DueDate,
    PropertyRow::DoneRatio,
    PropertyRow::EstimatedHours,
    PropertyRow::Category,
];
