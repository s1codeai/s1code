use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

use s1_provider::json::str_of;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::session::pending_call;

const FINISH: &str = "x.ai/replaySubagentFinish";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Place {
    pub(super) agent: String,
    #[serde(flatten)]
    seen: Seen,
}

impl Place {
    pub(super) fn new(agent: String) -> Self {
        Self {
            agent,
            seen: Seen::default(),
        }
    }

    pub(super) fn parse(native: &str) -> Result<Self, String> {
        serde_json::from_str(native)
            .map_err(|error| format!("The saved cloud agent is unreadable: {error}"))
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", serde_json::json!(self))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool: Option<String>,
    texts: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    open: Vec<String>,
}

struct Text {
    kind: String,
    shown: usize,
}

struct Cursor {
    reached: bool,
    texts: usize,
    text: Option<Text>,
}

impl Cursor {
    fn advance(&mut self, kind: &str, length: usize) -> (usize, usize) {
        match &mut self.text {
            Some(text) if text.kind == kind => {
                let from = text.shown;
                text.shown += length;
                (self.texts, from)
            }
            text => {
                self.texts += usize::from(text.is_some());
                *text = Some(Text {
                    kind: kind.to_owned(),
                    shown: length,
                });
                (self.texts, 0)
            }
        }
    }
}

enum Piece<'a> {
    Text(&'a str, &'a str),
    Tool { id: &'a str, starts: bool },
    Plan,
    User,
    Other,
}

impl<'a> Piece<'a> {
    fn of(update: &'a Value) -> Self {
        let tool = |starts| {
            str_of(update, "toolCallId").map_or(Self::Other, |id| Self::Tool { id, starts })
        };
        match str_of(update, "sessionUpdate") {
            Some(kind @ ("agent_message_chunk" | "agent_thought_chunk")) => {
                str_of(&update["content"], "text")
                    .map_or(Self::Other, |text| Self::Text(kind, text))
            }
            Some("tool_call") => tool(true),
            Some("tool_call_update") => tool(false),
            Some("plan") => Self::Plan,
            Some("user_message_chunk") => Self::User,
            _ => Self::Other,
        }
    }
}

#[derive(Default)]
struct Track {
    seen: Seen,
    text: Option<Text>,
    cursor: Option<Cursor>,
    plan: Option<Value>,
}

impl Track {
    fn rewind(&mut self) {
        self.cursor = Some(Cursor {
            reached: self.seen.tool.is_none(),
            texts: 0,
            text: None,
        });
    }

    fn note(&mut self, update: &Value) {
        match Piece::of(update) {
            Piece::Text(kind, text) => match &mut self.text {
                Some(open) if open.kind == kind => open.shown += text.len(),
                open => {
                    self.seen.texts += usize::from(open.is_some());
                    *open = Some(Text {
                        kind: kind.to_owned(),
                        shown: text.len(),
                    });
                }
            },
            Piece::Tool { id, starts } => {
                let running = update.as_object().is_some_and(pending_call);
                let known = self.seen.tool.as_deref() == Some(id)
                    || self.seen.open.iter().any(|it| it == id);
                if starts && !known {
                    self.seen.tool = Some(id.to_owned());
                    self.seen.texts = 0;
                    self.text = None;
                    if running {
                        self.seen.open.push(id.to_owned());
                    }
                } else if update["status"].is_string() && !running {
                    self.seen.open.retain(|it| it != id);
                }
            }
            Piece::Plan => self.plan = None,
            Piece::User | Piece::Other => {}
        }
    }

    fn admit(&mut self, mut update: Value, replayed: bool) -> Option<Value> {
        if !replayed {
            self.cursor = None;
        }
        let Some(cursor) = &mut self.cursor else {
            self.note(&update);
            return Some(update);
        };
        match Piece::of(&update) {
            Piece::Text(..) if !cursor.reached => return None,
            Piece::Text(kind, text) => {
                let (index, from) = cursor.advance(kind, text.len());
                if index < self.seen.texts {
                    return None;
                }
                let shown = match &self.text {
                    Some(open) if open.kind == kind => open.shown.saturating_sub(from),
                    _ => 0,
                };
                let rest = text.get(shown..).filter(|rest| !rest.is_empty())?;
                update["content"]["text"] = rest.into();
            }
            Piece::Tool { id, .. } => {
                let last = self.seen.tool.as_deref() == Some(id);
                if cursor.reached && !last {
                    self.cursor = None;
                } else {
                    cursor.reached |= last;
                    if !self.seen.open.iter().any(|it| it == id) {
                        return None;
                    }
                }
            }
            Piece::Plan => {
                self.plan = Some(update);
                return None;
            }
            Piece::User => {
                self.plan = None;
                return None;
            }
            Piece::Other => {}
        }
        self.note(&update);
        Some(update)
    }
}

pub(crate) struct History {
    agent: String,
    main: Track,
    children: HashMap<String, Track>,
    saved: Seen,
    loading: bool,
    left_open: HashSet<String>,
}

impl History {
    pub(super) fn new(place: Place) -> Self {
        Self {
            agent: place.agent,
            saved: place.seen.clone(),
            main: Track {
                seen: place.seen,
                ..Track::default()
            },
            children: HashMap::new(),
            loading: false,
            left_open: HashSet::new(),
        }
    }

    pub(in crate::grok) fn rewind(&mut self) {
        self.loading = true;
        self.main.rewind();
        self.children.values_mut().for_each(Track::rewind);
    }

    pub(in crate::grok) fn catch_up(&mut self, frames: &VecDeque<Value>) {
        self.loading = false;
        self.main = Track::default();
        for frame in frames {
            let params = &frame["params"];
            if params["sessionId"] == *self.agent {
                self.main.note(&params["update"]);
            }
        }
    }

    pub(in crate::grok) fn settle(&mut self) -> Option<Value> {
        self.loading = false;
        self.main.cursor = None;
        self.main.plan.take()
    }

    pub(crate) fn admit(&mut self, params: &Value) -> Option<Value> {
        let session = str_of(params, "sessionId").unwrap_or_default();
        let update = params["update"].clone();
        if let Piece::Tool { id, starts: false } = Piece::of(&update)
            && self.left_open.contains(id)
        {
            return None;
        }
        if session == self.agent {
            return self.main.admit(update, self.loading || replayed(params));
        }
        self.children
            .entry(session.to_owned())
            .or_default()
            .admit(update, replayed(params))
    }

    pub(in crate::grok) fn end_turn(&mut self) {
        self.left_open.extend(self.main.seen.open.drain(..));
    }

    pub(crate) fn caught_up(&self) -> bool {
        self.main.cursor.is_none()
    }

    pub(crate) fn moved(&mut self) -> Option<String> {
        if self.saved == self.main.seen {
            return None;
        }
        self.saved.clone_from(&self.main.seen);
        let place = Place {
            agent: self.agent.clone(),
            seen: self.saved.clone(),
        };
        Some(place.to_string())
    }
}

pub(crate) fn replayed(params: &Value) -> bool {
    params["_meta"]["isReplay"] == true
}

pub(crate) fn tells_history(frame: &Value) -> bool {
    let params = &frame["params"];
    replayed(params) || !matches!(Piece::of(&params["update"]), Piece::Other)
}

pub(crate) fn in_live_order(frames: VecDeque<Value>) -> VecDeque<Value> {
    let mut ordered = VecDeque::with_capacity(frames.len());
    let mut held: Vec<Value> = Vec::new();
    for frame in frames {
        let update = &frame["params"]["update"];
        if update["sessionUpdate"] == "subagent_spawned" && replayed(&frame["params"]) {
            held.push(frame);
            continue;
        }
        let launches = update["sessionUpdate"] == "tool_call";
        ordered.push_back(frame);
        if launches {
            ordered.extend(held.drain(..).flat_map(with_end));
        }
    }
    ordered.extend(held.into_iter().flat_map(with_end));
    ordered
}

fn with_end(spawned: Value) -> impl Iterator<Item = Value> {
    let ended = &spawned["params"]["_meta"][FINISH];
    let ended = ended
        .is_object()
        .then(|| serde_json::json!({"method": spawned["method"], "params": ended}));
    std::iter::once(spawned).chain(ended)
}
