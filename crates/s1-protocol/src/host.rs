use serde::{Deserialize, Serialize};

use crate::model::Timestamp;

crate::string_enum! {
    #[derive(Default)]
    pub enum HostPressureLevel {
        #[default]
        None => "none",
        Elevated => "elevated",
        Severe => "severe",
    }
}

crate::string_enum! {
    pub enum HostPressureKind {
        Memory => "memory",
        Disk => "disk",
        Cpu => "cpu",
        Io => "io",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostPressure {
    pub memory: HostPressureLevel,
    pub cpu: HostPressureLevel,
    pub io: HostPressureLevel,
    pub disk: HostPressureLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_free_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac_memory: Option<MacMemoryPressure>,
    #[serde(default, skip_serializing_if = "SevereSince::is_empty")]
    pub severe_since: SevereSince,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacMemoryPressure {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<MacMemoryWarning>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacMemoryWarning {
    pub since: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SevereSince {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io: Option<Timestamp>,
}

impl SevereSince {
    pub fn get(&self, kind: HostPressureKind) -> Option<Timestamp> {
        match kind {
            HostPressureKind::Memory => self.memory,
            HostPressureKind::Disk => self.disk,
            HostPressureKind::Cpu => self.cpu,
            HostPressureKind::Io => self.io,
        }
    }

    pub fn slot(&mut self, kind: HostPressureKind) -> &mut Option<Timestamp> {
        match kind {
            HostPressureKind::Memory => &mut self.memory,
            HostPressureKind::Disk => &mut self.disk,
            HostPressureKind::Cpu => &mut self.cpu,
            HostPressureKind::Io => &mut self.io,
        }
    }

    pub fn is_empty(&self) -> bool {
        HostPressureKind::ALL
            .iter()
            .all(|kind| self.get(*kind).is_none())
    }
}

impl HostPressure {
    pub fn level(&self, kind: HostPressureKind) -> HostPressureLevel {
        match kind {
            HostPressureKind::Memory => self.memory,
            HostPressureKind::Disk => self.disk,
            HostPressureKind::Cpu => self.cpu,
            HostPressureKind::Io => self.io,
        }
    }

    pub fn warnings(&self) -> Vec<HostPressureKind> {
        let severe = HostPressureKind::ALL
            .iter()
            .copied()
            .filter(|kind| self.level(*kind) == HostPressureLevel::Severe);
        match &self.mac_memory {
            Some(MacMemoryPressure { warning: None }) => severe
                .filter(|kind| *kind != HostPressureKind::Memory)
                .collect(),
            Some(MacMemoryPressure { warning: Some(_) })
                if self.memory == HostPressureLevel::Elevated =>
            {
                std::iter::once(HostPressureKind::Memory)
                    .chain(severe)
                    .collect()
            }
            Some(MacMemoryPressure { warning: Some(_) }) | None => severe.collect(),
        }
    }

    pub fn episode(&self, kind: HostPressureKind) -> Option<Timestamp> {
        match (kind, &self.mac_memory) {
            (
                HostPressureKind::Memory,
                Some(MacMemoryPressure {
                    warning: Some(warning),
                }),
            ) => Some(warning.since),
            _ => self.severe_since.get(kind),
        }
    }

    pub fn agent_bytes(&self) -> Option<u64> {
        self.mac_memory
            .as_ref()
            .and_then(|memory| memory.warning.as_ref())
            .and_then(|warning| warning.agent_bytes)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostLoad {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<HostCpuLoad>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<HostSpace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<HostSpace>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCpuLoad {
    pub percent: u8,
    pub level: HostPressureLevel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSpace {
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub level: HostPressureLevel,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressure(memory: HostPressureLevel, disk: HostPressureLevel) -> HostPressure {
        HostPressure {
            memory,
            disk,
            ..HostPressure::default()
        }
    }

    #[test]
    fn only_severe_kinds_warn_in_a_fixed_order() {
        let mut current = pressure(HostPressureLevel::Severe, HostPressureLevel::Severe);
        current.cpu = HostPressureLevel::Elevated;
        current.io = HostPressureLevel::Severe;
        assert_eq!(
            current.warnings(),
            [
                HostPressureKind::Memory,
                HostPressureKind::Disk,
                HostPressureKind::Io
            ]
        );
    }

    #[test]
    fn mac_memory_warns_only_when_attributed_and_from_elevated() {
        let mut current = pressure(HostPressureLevel::Severe, HostPressureLevel::None);
        current.mac_memory = Some(MacMemoryPressure { warning: None });
        assert!(current.warnings().is_empty());

        current.memory = HostPressureLevel::Elevated;
        current.mac_memory = Some(MacMemoryPressure {
            warning: Some(MacMemoryWarning {
                since: 7,
                agent_bytes: Some(9),
            }),
        });
        assert_eq!(current.warnings(), [HostPressureKind::Memory]);
        assert_eq!(current.episode(HostPressureKind::Memory), Some(7));
        assert_eq!(current.agent_bytes(), Some(9));
    }

    #[test]
    fn calm_pressure_serializes_to_levels_only() {
        let value = serde_json::to_value(HostPressure::default()).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"memory": "none", "cpu": "none", "io": "none", "disk": "none"})
        );
    }
}
