use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ItemBody, ItemStatus};
use s1_protocol::message::MessagePhase;
use tokio::sync::mpsc;

use crate::driver::{ApprovalRequest, DriverEvent, Prompt};
use crate::output_pace::Generated;

#[derive(Clone, Debug)]
pub struct EventSink(mpsc::UnboundedSender<DriverEvent>);

impl EventSink {
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<DriverEvent>) {
        let (sender, events) = mpsc::unbounded_channel();
        (Self(sender), events)
    }

    pub fn is_closed(&self) -> bool {
        self.0.is_closed()
    }

    pub fn emit(&self, event: DriverEvent) {
        let _ = self.0.send(event);
    }

    pub fn subagent(&self, key: &str, event: DriverEvent) {
        self.emit(DriverEvent::subagent(key, event));
    }

    pub fn ready(&self, native_id: impl Into<String>) {
        self.emit(DriverEvent::Ready {
            native_id: native_id.into(),
        });
    }

    pub fn resume_failed(&self, detail: impl Into<String>) {
        self.emit(DriverEvent::ResumeFailed {
            detail: detail.into(),
        });
    }

    pub fn text(&self, key: impl Into<String>, channel: DeltaChannel, delta: impl Into<String>) {
        self.emit(DriverEvent::Text {
            key: key.into(),
            channel,
            delta: delta.into(),
        });
    }

    pub fn text_done(&self, key: impl Into<String>, channel: DeltaChannel, text: Option<String>) {
        self.emit(DriverEvent::TextDone {
            key: key.into(),
            channel,
            text,
        });
    }

    pub fn phase(&self, key: impl Into<String>, phase: MessagePhase) {
        self.emit(DriverEvent::Phase {
            key: key.into(),
            phase,
        });
    }

    pub fn tool(&self, key: impl Into<String>, status: ItemStatus, body: ItemBody) {
        self.emit(DriverEvent::tool(key, status, body));
    }

    pub fn tool_progress(&self, key: impl Into<String>, body: ItemBody) {
        self.emit(DriverEvent::tool_progress(key, body));
    }

    pub fn approval(&self, request: ApprovalRequest) {
        self.emit(DriverEvent::Approval(request));
    }

    pub fn approval_withdrawn(&self, request_key: impl Into<String>) {
        self.emit(DriverEvent::ApprovalWithdrawn {
            request_key: request_key.into(),
        });
    }

    pub fn steer_rejected(&self, prompt: Prompt) {
        self.emit(DriverEvent::SteerRejected(prompt));
    }

    pub fn generated(&self, generated: Option<Generated>) {
        if let Some(generated) = generated {
            self.emit(DriverEvent::Generated(generated));
        }
    }

    pub fn turn_ended(&self, stop: StopReason, failure: Option<String>, usage: Usage) {
        self.emit(DriverEvent::turn_ended(stop, failure, usage));
    }

    pub fn exited(&self, detail: impl Into<String>) {
        self.emit(DriverEvent::Exited {
            detail: detail.into(),
        });
    }
}
