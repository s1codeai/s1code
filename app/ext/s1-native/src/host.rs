use nsh_core::prelude::*;
use s1_protocol::host::{HostPressure, HostSpace};
use s1_protocol::ops::{Empty, HostLoadGet};

use crate::bridge::Bridge;
use crate::codes::{HostPressureKind, HostPressureLevel};
use crate::rpc;

#[derive(Debug, Clone, JsObject)]
pub struct HostWarningView {
    pub kind: HostPressureKind,
    pub since: Option<f64>,
}

#[derive(Debug, Clone, JsObject)]
pub struct HostPressureView {
    pub warnings: Vec<HostWarningView>,
    pub disk_free_bytes: Option<f64>,
    pub agent_bytes: Option<f64>,
}

pub fn view(pressure: &HostPressure) -> Option<HostPressureView> {
    let warnings: Vec<HostWarningView> = pressure
        .warnings()
        .into_iter()
        .map(|kind| HostWarningView {
            kind: kind.bridge(),
            since: pressure.episode(kind).bridge(),
        })
        .collect();
    (!warnings.is_empty()).then(|| HostPressureView {
        warnings,
        disk_free_bytes: pressure.disk_free_bytes.bridge(),
        agent_bytes: pressure.agent_bytes().bridge(),
    })
}

#[derive(Debug, Clone, JsObject)]
pub struct HostCpuView {
    pub percent: u32,
    pub level: HostPressureLevel,
}

#[derive(Debug, Clone, JsObject)]
pub struct HostSpaceView {
    pub free_bytes: f64,
    pub total_bytes: f64,
    pub level: HostPressureLevel,
}

#[derive(Debug, Clone, JsObject)]
pub struct HostLoadView {
    pub cpu: Option<HostCpuView>,
    pub memory: Option<HostSpaceView>,
    pub disk: Option<HostSpaceView>,
}

fn space(space: HostSpace) -> HostSpaceView {
    HostSpaceView {
        free_bytes: space.free_bytes.bridge(),
        total_bytes: space.total_bytes.bridge(),
        level: space.level.bridge(),
    }
}

pub async fn load(env_id: &str) -> Option<HostLoadView> {
    let load = rpc::call::<HostLoadGet>(env_id, &Empty {}).await.ok()?;
    Some(HostLoadView {
        cpu: load.cpu.map(|cpu| HostCpuView {
            percent: cpu.percent.into(),
            level: cpu.level.bridge(),
        }),
        memory: load.memory.map(space),
        disk: load.disk.map(space),
    })
}
