use std::collections::HashSet;

use s1_protocol::context::ContextReport;
use s1_protocol::event::{DeltaChannel, Usage};
use s1_provider::{EventSink, Generated};
use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) enum TextStream {
    Text,
    Reasoning,
}

impl TextStream {
    pub fn of_part(kind: &str) -> Option<Self> {
        match kind {
            "text" => Some(Self::Text),
            "reasoning" => Some(Self::Reasoning),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Reasoning => "reasoning",
        }
    }

    fn channel(self) -> DeltaChannel {
        match self {
            Self::Text => DeltaChannel::Message,
            Self::Reasoning => DeltaChannel::Thought,
        }
    }
}

#[derive(Default)]
pub(crate) struct TurnState {
    pub total: Usage,
    steps: HashSet<String>,
    model: Option<String>,
    closed_text: HashSet<String>,
    first_token: Option<i64>,
    streamed: Option<i64>,
    cached_tokens: u64,
    last_output: u64,
}

impl TurnState {
    pub fn text_delta(&self, events: &EventSink, data: &Value, stream: TextStream) {
        let key = live_key(data, stream);
        if !self.closed_text.contains(&key)
            && let Some(delta) = data["delta"].as_str()
        {
            events.text(key, stream.channel(), delta);
        }
    }

    pub fn text_ended(&mut self, events: &EventSink, data: &Value, stream: TextStream) {
        self.close_text(events, live_key(data, stream), stream, &data["text"]);
    }

    pub fn close_text(
        &mut self,
        events: &EventSink,
        key: String,
        stream: TextStream,
        text: &Value,
    ) {
        if self.closed_text.insert(key.clone()) {
            events.text_done(key, stream.channel(), text.as_str().map(str::to_owned));
        }
    }

    pub fn select_model(&mut self, model: &Value) {
        self.model = model_key(model);
    }

    pub fn add(&mut self, step: Option<&str>, tokens: &Value, catalog: &Value) {
        let Some(input) = tokens["input"].as_u64() else {
            return;
        };
        let input = input
            .saturating_add(tokens["cache"]["read"].as_u64().unwrap_or(0))
            .saturating_add(tokens["cache"]["write"].as_u64().unwrap_or(0));
        let output = tokens["output"].as_u64().unwrap_or(0);
        let reasoning = tokens["reasoning"].as_u64().unwrap_or(0);
        if step.is_none_or(|step| self.steps.insert(step.to_owned())) {
            self.total.input_tokens =
                Some(self.total.input_tokens.unwrap_or(0).saturating_add(input));
            self.total.output_tokens = Some(
                self.total
                    .output_tokens
                    .unwrap_or(0)
                    .saturating_add(output)
                    .saturating_add(reasoning),
            );
        }
        self.cached_tokens = tokens["cache"]["read"].as_u64().unwrap_or(0);
        self.last_output = output;
        self.total.context_tokens = Some(input.saturating_add(output));
        self.total.context_window = self.context_window(catalog);
    }

    pub fn first_token(&mut self, at: &Value) {
        self.first_token = at.as_i64();
        self.streamed = None;
    }

    pub fn streamed(&mut self, at: &Value) {
        self.streamed = at.as_i64();
    }

    pub fn generated(&mut self, tokens: &Value) -> Option<Generated> {
        let span = self.first_token.take().zip(self.streamed.take());
        let ms = span.and_then(|(first, last)| u64::try_from(last - first).ok())?;
        let count = |key: &str| tokens[key].as_u64().unwrap_or(0);
        Generated::new(
            self.model.clone(),
            count("output").saturating_add(count("reasoning")),
            ms,
        )
    }

    pub fn context_report(&self) -> Option<ContextReport> {
        let used = self.total.context_tokens?;
        ContextReport::from_turn_tokens(
            used,
            self.total.context_window.unwrap_or(0),
            self.cached_tokens,
            used.saturating_sub(self.last_output),
            self.last_output,
            0,
        )
    }

    pub fn context_window(&self, catalog: &Value) -> Option<u64> {
        let selected = self.model.as_ref()?;
        catalog["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|model| model_key(model).as_ref() == Some(selected))
            .and_then(|model| {
                model["limit"]["input"]
                    .as_u64()
                    .or_else(|| model["limit"]["context"].as_u64())
            })
    }
}

pub(crate) fn text_key(message: &str, stream: TextStream, ordinal: u64) -> String {
    format!("{message}:{}:{ordinal}", stream.name())
}

fn live_key(data: &Value, stream: TextStream) -> String {
    let message = data["assistantMessageID"].as_str().unwrap_or("m");
    text_key(message, stream, data["ordinal"].as_u64().unwrap_or(0))
}

fn model_key(model: &Value) -> Option<String> {
    Some(format!(
        "{}/{}",
        model["providerID"].as_str()?,
        model["id"].as_str()?
    ))
}
