use serde::{Deserialize, Serialize};

use crate::model_selection::ModelSelection;
use crate::string_enum;

string_enum! {
    #[derive(PartialOrd, Ord)]
    pub enum Weight {
        Light => "light",
        Standard => "standard",
        Heavy => "heavy",
    }
}

string_enum! {
    pub enum WorkRow {
        Light => "light",
        Standard => "standard",
        Heavy => "heavy",
        Review => "review",
        Stronger => "stronger",
    }
}

string_enum! {
    pub enum WorkReason {
        Named => "named",
        ProjectRow => "project_row",
        ProjectModel => "project_model",
        MachineRow => "machine_row",
        MainModel => "main_model",
        OtherVendor => "other_vendor",
        Quota => "quota",
        Raised => "raised",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkPick {
    pub row: WorkRow,
    pub reason: WorkReason,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkModels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heavy: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stronger: Option<ModelSelection>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkModelChange {
    pub row: WorkRow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelSelection>,
}

impl From<Weight> for WorkRow {
    fn from(weight: Weight) -> Self {
        match weight {
            Weight::Light => Self::Light,
            Weight::Standard => Self::Standard,
            Weight::Heavy => Self::Heavy,
        }
    }
}

impl WorkRow {
    pub fn weight(self) -> Option<Weight> {
        match self {
            Self::Light => Some(Weight::Light),
            Self::Standard => Some(Weight::Standard),
            Self::Heavy | Self::Stronger => Some(Weight::Heavy),
            Self::Review => None,
        }
    }
}

impl WorkModels {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn get(&self, row: WorkRow) -> Option<&ModelSelection> {
        match row {
            WorkRow::Light => self.light.as_ref(),
            WorkRow::Standard => self.standard.as_ref(),
            WorkRow::Heavy => self.heavy.as_ref(),
            WorkRow::Review => self.review.as_ref(),
            WorkRow::Stronger => self.stronger.as_ref(),
        }
    }

    pub fn apply(&mut self, change: WorkModelChange) {
        let place = match change.row {
            WorkRow::Light => &mut self.light,
            WorkRow::Standard => &mut self.standard,
            WorkRow::Heavy => &mut self.heavy,
            WorkRow::Review => &mut self.review,
            WorkRow::Stronger => &mut self.stronger,
        };
        *place = change.model;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_change_touches_only_its_own_row() {
        for row in WorkRow::ALL {
            let model = ModelSelection {
                agent_id: row.as_str().into(),
                ..Default::default()
            };
            let mut table = WorkModels::default();
            table.apply(WorkModelChange {
                row: *row,
                model: Some(model.clone()),
            });
            for other in WorkRow::ALL {
                assert_eq!(table.get(*other), (other == row).then_some(&model));
            }
            table.apply(WorkModelChange {
                row: *row,
                model: None,
            });
            assert!(table.is_empty());
        }
    }

    #[test]
    fn an_unknown_row_weight_or_reason_is_an_error() {
        assert!(serde_json::from_value::<WorkModelChange>(json!({"row": "heavy"})).is_ok());
        assert!(serde_json::from_value::<WorkModelChange>(json!({"row": "huge"})).is_err());
        assert!(serde_json::from_value::<Weight>(json!("huge")).is_err());
        let pick = |reason| json!({"row": "heavy", "reason": reason});
        assert!(serde_json::from_value::<WorkPick>(pick("raised")).is_ok());
        assert!(serde_json::from_value::<WorkPick>(pick("mood")).is_err());
    }
}
