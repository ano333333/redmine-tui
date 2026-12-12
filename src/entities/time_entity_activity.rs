use crate::vos::TimeEntityActivityId;

#[derive(Clone)]
pub struct TimeEntityActivity {
    pub id: TimeEntityActivityId,
    pub name: String,
    pub is_default: bool,
}
