use nsh_core::prelude::*;
use s1_protocol::host::HostPressure;

use crate::bridge::Bridge;
use crate::codes::HostPressureKind;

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
