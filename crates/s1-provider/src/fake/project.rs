use serde_json::{Value, json};

use crate::text::{Searched, TextRequest};

const TITLE: usize = 120;

pub(super) fn answer(request: &TextRequest) -> Option<Value> {
    let has = |name: &str| request.schema["properties"][name].is_object();
    let prompt = &request.prompt;
    Some(match () {
        () if has("notes") => digest(prompt),
        () if has("fields") => followed(prompt),
        () if has("findings") => found(prompt),
        () if has("fits") => written(prompt),
        () if has("action") => learned(prompt),
        () if has("same") => json!({ "same": forgotten(prompt), "line": "" }),
        () if has("peers") => chosen(prompt),
        () if has("alike") => json!({ "alike": [1] }),
        () if has("posts") => screened(prompt),
        () if has("summary") => {
            let updates = listed(prompt, "Updates:").count();
            json!({ "summary": format!("Finished {updates} pieces of work") })
        }
        () if has("drop") => json!({ "drop": [1] }),
        () => return None,
    })
}

fn section<'a>(prompt: &'a str, name: &str) -> &'a str {
    prompt
        .rsplit_once(&format!("\n\n{name}\n"))
        .map_or("", |(_, rest)| rest.split("\n\n").next().unwrap_or(rest))
}

fn listed<'a>(prompt: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    section(prompt, name)
        .lines()
        .filter_map(|line| line.strip_prefix("- "))
}

fn numbered<'a>(prompt: &'a str, name: &str) -> Vec<(u64, String, &'a str)> {
    let mut items: Vec<(u64, String, &str)> = Vec::new();
    for line in section(prompt, name).lines() {
        let head = line
            .split_once(". ")
            .and_then(|(number, text)| Some((number.parse().ok()?, text)));
        match (head, items.last_mut()) {
            (Some((number, text)), _) => items.push((number, text.to_owned(), text)),
            (None, Some((_, whole, _))) => {
                whole.push('\n');
                whole.push_str(line);
            }
            (None, None) => (),
        }
    }
    items
}

fn cut(text: &str) -> String {
    text.chars().take(TITLE).collect()
}

fn digest(prompt: &str) -> Value {
    let chat = prompt
        .rsplit_once("\n\nChat:\n")
        .map_or("", |(_, chat)| chat);
    let last = |who: &str| {
        chat.split("\n\n")
            .filter_map(|line| line.strip_prefix(who))
            .last()
    };
    let headline = if prompt.contains("headline and detail: leave both empty") {
        ""
    } else {
        last("Agent: ")
            .and_then(|text| text.lines().next())
            .unwrap_or_default()
    };
    let notes = last("User: ")
        .and_then(|text| text.strip_prefix("From now on "))
        .map(|rule| {
            vec![
                json!({ "text": format!("Rule: {rule}"), "quote": rule }),
                json!({ "text": "Made up", "quote": "nobody said this" }),
            ]
        })
        .unwrap_or_default();
    json!({ "headline": headline, "detail": "", "notes": notes })
}

fn written(prompt: &str) -> Value {
    let joins = section(prompt, "The inside thing it touches:");
    let event = section(prompt, "The event:");
    let title = event.lines().next().unwrap_or_default();
    let title = title.split_once("] ").map_or(title, |(_, title)| title);
    json!({
        "fits": !event.contains("changes nothing"),
        "headline": cut(&format!("{title}: {joins}")),
        "detail": ""
    })
}

fn learned(prompt: &str) -> Value {
    let field = |name: &str| {
        prompt
            .rsplit_once(name)
            .and_then(|(_, rest)| rest.lines().next())
            .unwrap_or_default()
    };
    let word = field("headline: ").split(' ').next().unwrap_or_default();
    let (mine, other) = (format!("More about {word}"), format!("Less about {word}"));
    let (mine, other) = match field("The press: thumbs ") {
        "up" => (mine, other),
        _ => (other, mine),
    };
    let known = |text: &str| listed(prompt, "Learned so far:").any(|line| line == text);
    let answer =
        |action: &str, text: &str, old: &str| json!({ "action": action, "text": text, "old": old });
    match field("The user's reply: ") {
        "none" if known(&mine) => answer("same", "", &mine),
        "none" if known(&other) => answer("refine", &mine, &other),
        "none" => answer("add", &mine, ""),
        reply => answer("add", &format!("Told: {reply}"), ""),
    }
}

fn forgotten(prompt: &str) -> bool {
    listed(prompt, "New:").any(|new| listed(prompt, "Forgotten:").any(|old| old == new))
}

fn chosen(prompt: &str) -> Value {
    let peers: Vec<u64> = numbered(prompt, "Repositories:")
        .into_iter()
        .filter(|(_, whole, _)| whole.to_lowercase().contains("compare with"))
        .map(|(number, ..)| number)
        .collect();
    let waits: Vec<Value> = numbered(prompt, "Issues:")
        .into_iter()
        .filter(|(_, whole, _)| whole.contains("until"))
        .map(|(number, _, head)| {
            let title = head.split_once("] ").map_or(head, |(_, title)| title);
            json!({ "item": number, "text": format!("Waits for {title}") })
        })
        .collect();
    json!({ "peers": peers, "waits": waits })
}

const FOLLOW: &str = "Follow: ";

fn followed(prompt: &str) -> Value {
    let split = |text: &str| -> Vec<String> {
        text.split(',')
            .map(|word| word.trim().to_owned())
            .filter(|word| !word.is_empty())
            .collect()
    };
    let fields: Vec<Value> = prompt
        .lines()
        .filter_map(|line| line.trim().strip_prefix(FOLLOW))
        .filter_map(|line| {
            let mut parts = line.split('|').map(str::trim);
            let (id, name) = (parts.next()?, parts.next()?);
            let words = split(parts.next().unwrap_or_default());
            let sources = split(parts.next().unwrap_or_default());
            Some(json!({ "id": id, "name": name, "words": words, "sources": sources }))
        })
        .collect();
    json!({ "fields": fields, "kind": ["coding-agent"], "talk": [] })
}

fn found(prompt: &str) -> Value {
    let findings: Vec<Value> = numbered(prompt, "Tasks:")
        .into_iter()
        .filter(|(_, whole, _)| whole.contains("ready now"))
        .map(|(number, _, head)| {
            json!({
                "kind": "next", "headline": cut(&format!("Time for {head}")), "detail": "",
                "points": ["Start it"], "stands_on": [number], "numbers": []
            })
        })
        .collect();
    json!({ "findings": findings })
}

pub(super) fn online(prompt: &str) -> Searched {
    let fields: Vec<&str> = section(prompt, "Fields:")
        .lines()
        .filter_map(|line| line.strip_prefix("- ")?.split(':').next())
        .collect();
    let day = prompt
        .rsplit_once("\n\nToday: ")
        .and_then(|(_, rest)| rest.lines().next())
        .unwrap_or_default();
    let items: Vec<Value> = fields
        .iter()
        .map(|field| {
            json!({
                "topic": field, "url": format!("https://{field}.example/{day}"),
                "title": format!("Useful news about {field}"), "text": "Something new."
            })
        })
        .collect();
    Searched {
        value: json!({ "items": items, "sites": [] }),
        searches: fields.iter().map(|field| format!("{field} news")).collect(),
        opened: Vec::new(),
        tokens: 1_000,
    }
}

fn screened(prompt: &str) -> Value {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.len() >= 6)
            .map(str::to_owned)
            .collect()
    };
    let inside = numbered(prompt, "Inside:");
    let posts: Vec<Value> = numbered(prompt, "New events:")
        .into_iter()
        .filter_map(|(number, _, event)| {
            let (from, title) = event.split_once("] ")?;
            if title.starts_with("Useful ") {
                return Some(
                    json!({ "events": [number], "joins": 0, "act": false, "asked": false }),
                );
            }
            let title = words(title);
            let joins = inside
                .iter()
                .find(|(_, whole, _)| words(whole).iter().any(|word| title.contains(word)))
                .map(|(number, ..)| *number)
                .or_else(|| from.contains("our own repository").then_some(0))?;
            Some(json!({ "events": [number], "joins": joins, "act": true, "asked": false }))
        })
        .collect();
    json!({ "posts": posts })
}
