use std::sync::LazyLock;

use fancy_regex::Regex;

use super::re;

const C: &str = r"(?:(?![.!?;](?:\s|$))[^\n])";
const SELF: &str = r"(?:I|we)(?:['’](?:ll|d|m going to)| will| would| can| could| should| (?:have|need|had|want|plan|tried|am going|are going) to| then| just| also| first| now)*";
const VERB_BASE: &str = r"(?:send(?: over)?|paste|share|give|tell|post|drop|provide|reply with|DM)";
const WHO: &str = r"(?:\s+(?i:me|us))?";
const DET: &str = r"\s+(?i:the|your|its|their|that|this|a|an|both|any)";
const MODS: &str =
    r"(?:\s+(?!(?i:when|once|after|if|whether|that|you|I|we|it|so|to|and then)\b)[\w'’+./-]+){0,3}";
const SECRET_NOUN: &str = r"(?:(?i:passwords?|passcodes?|passphrases?|logins?|login details|credentials|creds|pairing codes?|(?:6|six)-digit codes?|verification codes?|authorization codes?|one-time codes?|PINs?|tokens?|API keys?|PATs?|secret keys?|secrets?)|[A-Z0-9_]*(?:TOKEN|_KEY|SECRET|PASSWORD|PASSPHRASE)[A-Z0-9_]*(?:\s+(?i:value))?)";
const NOUN_META: &str = r"(?!\.[A-Za-z])(?![\s-]*(?i:names?|ids?|labels?|urls?|links?|addresses?|endpoints?|variables?|vars?|env\b|permissions?|scopes?|types?|formats?|managers?|fields?|lengths?|expir\w*|limits?|usage|requirements?|rules?|polic(?:y|ies)|reset|hints?|prompts?|dialogs?|screens?|sheets?|pages?|flows?|steps?|settings?|files?|paths?|locations?|rotation|owners?|headers?)\b)";
const CHAT_HERE: &str =
    r"\s+(?i:here|in (?:the |this )?(?:chat|thread)|in (?:your|a) (?:next )?(?:reply|message))\b";
const PRIVATE_ROUTE: &str = r"(?<!(?i:\b(?:not|no|without)\s+(?:\w+\s+){0,2}))(?<!(?i:\bfrom\s+(?:(?:the|your|its|that|this|my)\s+)?(?:\w+\s+)?))(?:\b|(?=\.env\b))(?i:card(?![\s-]*(?:numbers?|details|brand))|(?:private|secure) (?:\w+ )?(?:input|prompt|field|form|card)|(?:request|collect)\w*\b[^.;!?\n]{0,40}\b(?:securely|privately)|(?:securely|privately) (?:request|collect)|request_secret|secret prompt|Device panel|\.env\b|your (?:own )?terminal|dashboard|1Password|keychain|GitHub secrets?|Settings|password manager|when (?:it|the (?:CLI|prompt|tool)|\w+) (?:asks|prompts))";
const CODE_NOUN: &str = r"(?i:passwords?|passcodes?|pairing codes?|(?:6|six)-digit codes?|verification codes?|authorization codes?|one-time codes?|PINs?|tokens?|API keys?|credentials|logins?)";
const API_KEY_CONTEXT: &str = r"(?:\b(?i:API[ _-]?keys?|secret keys?|access keys?|private keys?)\b|\b[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)*_(?:API_)?KEY\b|\b(?!(?:The|This|That|These|Those|A|An|Your|My|Our|Their|Its|No|Any|Each|Every|One|Which|What|Public|SSH|GPG|PGP|Host|License)\b)[A-Z][A-Za-z0-9-]* keys?\b)";

fn neg() -> String {
    format!(
        r"(?<!(?i:\b(?:don['’]t(?! (?:hesitate|forget))|do not(?! (?:hesitate|forget))|never|no need to|not(?! (?:hesitate|forget))|needn['’]t|won['’]t (?:ask you to|need you to|make you)|without|instead of|rather than|shouldn['’]t|mustn['’]t|avoid|declined to|refused to|chose not to|didn['’]t want to|{SELF})\s+(?:\w+\s+){{0,2}}))"
    )
}

fn verb() -> String {
    format!(
        r"(?i:{VERB_BASE}|sending(?: over)?|pasting|sharing|giving|telling|posting|dropping|providing|replying with|DMing)"
    )
}

fn secret_context() -> String {
    format!(
        r"(?:\b{SECRET_NOUN}\b|\b(?i:sign(?:ed)?[- ]?in|log(?:ged)?[- ]?in)\b|{API_KEY_CONTEXT})"
    )
}

fn asks() -> Vec<(String, bool)> {
    let neg = neg();
    let verb = verb();
    let context = secret_context();
    vec![
        (
            format!(r"{neg}\b{verb}{WHO}{DET}{MODS}\s+{SECRET_NOUN}\b{NOUN_META}"),
            true,
        ),
        (
            format!(
                r"(?:^|[.;:!?]\s+|\b(?i:please|just|then|now|and|so|or)\s+){neg}(?i:{VERB_BASE}){WHO}\s*:?(?:\s+[\w'’+./-]+){{0,2}}?\s+{SECRET_NOUN}\b{NOUN_META}"
            ),
            true,
        ),
        (
            format!(
                r"{neg}\b(?i:send(?: over)?|paste|share|give|provide|DM|sending|pasting|sharing|giving|providing){WHO}(?:{DET})?(?:\s+(?!(?i:public|ssh|gpg|pgp|host|license)\b)[\w'’+-]+)?\s+(?i:keys?)\b{NOUN_META}(?<={API_KEY_CONTEXT}[\s\S]*)"
            ),
            true,
        ),
        (
            format!(
                r"(?:(?<={context}[\s\S]*)|(?=[\s\S]*{context})){neg}\b{verb}{WHO}\s+(?i:it|them|those|both)\b(?:(?!\b(?i:without\s+(?:putting|pasting|posting|sending|sharing|typing)\s+(?:it|them)\s+(?:here|in(?:to)?\s+(?:the\s+|this\s+)?(?:chat|thread)|in\s+(?:your|a)\s+(?:next\s+)?(?:reply|message)))\b){C}){{0,30}}\b(?i:here|in (?:the |this )?(?:chat|thread)|in (?:your|a) (?:next )?(?:reply|message))\b"
            ),
            false,
        ),
        (
            format!(
                r"\b(?i:what(?:['’]s| is| are)|which)\s+(?i:the|your)?\s*(?:[\w'’+-]+\s+){{0,3}}(?i:password|passcode|pairing code|(?:6|six)-digit code|verification code|authorization code|PIN|credentials|login|token|API key)\b{NOUN_META}(?![\s-]*(?i:used|needed|meant|required|stored|kept|saved|set|called|named|located)\b)(?!\s+for\s*\?)(?!{C}{{0,40}}\b(?i:card|private)\b)(?={C}*\?)"
            ),
            false,
        ),
        (
            format!(
                r"{neg}\b{verb}{WHO}{DET}\s+(?:[\w-]+\s+)?(?i:code|digits|number)\s+(?i:shown|displayed|on (?:the|your) (?:phone|screen|device|Pixel)|in (?:the|that) dialog|from (?:the|that) (?:phone|dialog|screen))\b"
            ),
            false,
        ),
        (
            format!(
                r"\b(?i:I(?:['’]d| will|['’]ll)? need)\b{C}{{0,60}}\b(?i:from you)\b{C}{{0,160}}?\b(?i:passwords?|passcodes?|pairing codes?|PINs?|tokens?|API keys?|credentials|logins?)\b{NOUN_META}"
            ),
            true,
        ),
        (
            format!(
                r"\b(?i:I(?:['’]d| will|['’]ll)? need){DET}{MODS}\s+{SECRET_NOUN}\b(?={C}{{0,30}}\b(?i:from you)\b)"
            ),
            true,
        ),
        (
            format!(
                r"{neg}\b(?i:type|enter|write|put)\s+(?i:the|your)?\s*(?:[\w'’+-]+\s+){{0,3}}(?i:password|passcode|pairing code|code|PIN|token|key|credentials|login)\s+(?i:here|below|in (?:the |this )?(?:chat|thread)|in your (?:next )?(?:reply|message))\b"
            ),
            false,
        ),
        (
            format!(
                r"\b{CODE_NOUN}\b[\s\S]{{0,300}}?{neg}\b{verb}{WHO}(?:\s+(?i:it|them)|{DET}(?:\s+(?i:new|same))?\s+(?i:code|digits|number|PIN))\b(?!\s+(?i:in|into|through|via|to) (?:the |that |this |a )?(?:card|private|secure|Device panel|\.env|terminal|dashboard))"
            ),
            true,
        ),
    ]
}

struct Ask {
    regex: Regex,
    excusable: bool,
}

static ASKS: LazyLock<Vec<Ask>> = LazyLock::new(|| {
    asks()
        .into_iter()
        .map(|(pattern, excusable)| Ask {
            regex: re(&pattern),
            excusable,
        })
        .collect()
});
static PRIVATE_ROUTE_RE: LazyLock<Regex> = LazyLock::new(|| re(PRIVATE_ROUTE));
static CHAT_HERE_RE: LazyLock<Regex> = LazyLock::new(|| re(&format!("^{CHAT_HERE}")));
static IN_CHAT_RE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)(?<!\b(?:(?:not|never|don['’]t|do not)\s+(?:\w+\s+){0,2}|without\s+(?:putting|pasting|posting|sending|sharing|typing)\s+(?:it|them)\s+))\b(?:in (?:the |this )?(?:chat|thread)|in (?:your|a) (?:next )?(?:reply|message))\b",
    )
});
static BOUNDARY: LazyLock<Regex> = LazyLock::new(|| re(r"[.!?;](?=\s|$)"));
static OR: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bor\b"));
static LEAD: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^(?:[.;:!?\s]+|(?:please|just|then|now|and|so|or)\s+)*"));
static LEADING_PUNCT: LazyLock<Regex> = LazyLock::new(|| re(r"^[.;:!?\s]+"));

static FENCES: LazyLock<Regex> = LazyLock::new(|| re(r"```[\s\S]*?(?:```|$)"));
static QUOTED_EXAMPLE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)\b(say|saying|write|writing|wording|phrases? like|like|such as|e\.g\.,?)\s*["“][^"”\n]{1,200}["”]"#,
    )
});
static LINKS: LazyLock<Regex> = LazyLock::new(|| re(r"!?\[([^\]\n]*)\]\([^)\s]*\)"));
static MARKS: LazyLock<Regex> = LazyLock::new(|| re(r"`|\*\*|__"));
static OPEN_EMPHASIS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)(^|[\s(])[*_](?=[^\s*_])"));
static CLOSE_EMPHASIS: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)([^\s*_])[*_](?=[\s.,;:!?)]|$)"));
static ITEM: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*(?:[-*•+]|\d+[.)])\s+"));
static ITEM_MARK: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*(?:#{1,6}\s+|[-*•+]\s+|\d+[.)]\s+)"));
static ENDS_SENTENCE: LazyLock<Regex> = LazyLock::new(|| re(r"[.!?;:]$"));
static ENDS_CLAUSE: LazyLock<Regex> = LazyLock::new(|| re(r"[.!?;]$"));
static CLAUSE_START: LazyLock<Regex> = LazyLock::new(|| re(r"[.!?;]\s+"));
static LOWER_START: LazyLock<Regex> = LazyLock::new(|| re(r"^[a-z]"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| re(r"\s+"));

static CARD: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\b(?:private|secure|secret) (?:card|prompt|input|field|form|request|dialog)\b|\brequest_secret\b|\b(?:request|collect|ask for)\w*\s+(?:\S+\s+){0,4}?(?:securely|privately|through (?:a|the|s1code['’]s) (?:private|secure))\b",
    )
});
static DEMAND: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\bbefore (?:I|we) (?:can |could )?(?:continue|proceed|start|run|go on|finish|do|test|deploy|check|begin|move on)\b|\b(?:I|we)(?:['’]ll| will)? need you to\b|\byou(?:['’]ll| will)? (?:need|have) to\b|\byou must\b|\b(?:I|we)(?:['’]ll| will) (?:open|send|pop up|request|ask for|collect|use)\b|\buntil you (?:enter|provide|type|fill)\b|\b(?:can['’]t|cannot|won['’]t) (?:continue|proceed|start|go on)\b|\bblocked (?:on|until)\b|\bfirst,? (?:enter|provide|type)\b|\b(?:I|we)(?:['’]d|['’]ll| will)? need\s*:|\bto [\w'’-]+(?: [\w'’-]+){0,2},? (?:I|we)(?:['’]d|['’]ll| will)? need\b|\b(?:I|we)(?:['’]d|['’]ll| will)? need (?:a|the|your|one) (?:private|secure|secret)\b|\b(?:is|are) (?:required|needed|necessary)\b|\bso (?:that )?(?:I|we) can (?:continue|proceed|start|go on|finish|move on)\b",
    )
});
static OPTIONAL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\bany (?:[\w'’-]+ ){0,2}?(?:needed|required|necessary)\b|\b(?:needed|required),? if any\b|\bif you(?:['’]d)? (?:prefer|want|rather|like)\b|\bif you['’]d rather\b|\boptionally\b|\balternatively\b|\bor,? if\b|\bif needed\b|\bshould you\b|\bor,? (?:tell|ask|let) me\b|\b(?:tell|ask|let) me and I['’]ll\b|\bno (?:private|secure) (?:card|prompt|input)\b|\b(?:don['’]t|doesn['’]t|won['’]t|didn['’]t) (?:need|open|use) (?:a|the|any) (?:private|secure)\b|\bwithout (?:a|the|any) (?:private|secure)\b|\bif\b[^.;!?]{0,60}\b(?:fails?|failed|breaks?|expires?|needs?|requires?|turns? out)\b|\bin case\b|\bonly if\b|\b(?:isn['’]t|aren['’]t|is not|are not) (?:needed|required|necessary)\b",
    )
});
static SENTENCE_BREAK: LazyLock<Regex> = LazyLock::new(|| re(r"(?<=[.!?;])\s+"));

fn test(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

pub fn normalize_prose(text: &str) -> String {
    let text = FENCES.replace_all(text, "\n\n");
    let text = QUOTED_EXAMPLE.replace_all(&text, "${1} …");
    let text = LINKS.replace_all(&text, "${1}");
    let text = MARKS.replace_all(&text, "");
    let text = OPEN_EMPHASIS.replace_all(&text, "${1}");
    let text = CLOSE_EMPHASIS.replace_all(&text, "${1}");
    let mut out = String::new();
    let mut after_item = false;
    let mut intro = String::new();
    for raw in text.split('\n') {
        let item = test(&ITEM, raw);
        let line = ITEM_MARK.replace(raw, "").trim().to_owned();
        if line.is_empty() {
            if !out.is_empty() && !test(&ENDS_SENTENCE, &out) {
                out.push('.');
            }
            after_item = false;
            continue;
        }
        if !item {
            intro.clear();
        }
        if out.is_empty() {
            out = line;
        } else if item && !after_item && intro.is_empty() && out.ends_with(':') {
            let start = CLAUSE_START
                .find_iter(&out)
                .filter_map(Result::ok)
                .last()
                .map_or(0, |m| m.end());
            intro = out[start..].to_owned();
            out.push(' ');
            out.push_str(&line);
        } else if item {
            out.push_str(if test(&ENDS_CLAUSE, &out) { " " } else { "; " });
            if !intro.is_empty() {
                out.push_str(&intro);
                out.push(' ');
            }
            out.push_str(&line);
        } else if test(&ENDS_SENTENCE, &out) || test(&LOWER_START, &line) {
            out.push(' ');
            out.push_str(&line);
        } else {
            out.push_str(". ");
            out.push_str(&line);
        }
        after_item = item;
    }
    SPACES.replace_all(&out, " ").trim().to_owned()
}

fn ask_alternative(prose: &str, start: usize, end: usize) -> &str {
    let mut from = 0;
    let mut to = prose.len();
    for boundary in BOUNDARY.find_iter(prose).filter_map(Result::ok) {
        if boundary.start() + 1 < end {
            from = boundary.start() + 1;
        } else {
            to = boundary.start() + 1;
            break;
        }
    }
    let lead_end = start.max(from);
    let or = OR
        .find_iter(&prose[from..lead_end])
        .filter_map(Result::ok)
        .last()
        .map(|m| from + m.start());
    let to_end = to.max(end);
    let next = OR
        .find(&prose[end..to_end])
        .ok()
        .flatten()
        .map(|m| end + m.start());
    &prose[or.unwrap_or(from)..next.unwrap_or(to)]
}

pub fn chat_ask(text: &str) -> Option<String> {
    let prose = normalize_prose(text);
    for ask in ASKS.iter() {
        for found in ask.regex.find_iter(&prose).filter_map(Result::ok) {
            let end = found.end();
            let lead = LEAD
                .find(found.as_str())
                .ok()
                .flatten()
                .map_or(0, |m| m.end());
            let alternative = ask_alternative(&prose, found.start() + lead, end);
            let excused = ask.excusable
                && !test(&CHAT_HERE_RE, &prose[end..])
                && !test(&IN_CHAT_RE, alternative)
                && test(&PRIVATE_ROUTE_RE, alternative);
            if !excused {
                return Some(LEADING_PUNCT.replace(found.as_str(), "").into_owned());
            }
        }
    }
    None
}

pub fn card_demand(text: &str) -> Option<String> {
    let prose = normalize_prose(text);
    SENTENCE_BREAK
        .split(&prose)
        .filter_map(Result::ok)
        .find(|sentence| {
            test(&CARD, sentence) && test(&DEMAND, sentence) && !test(&OPTIONAL, sentence)
        })
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ask_pattern_compiles() {
        assert_eq!(ASKS.len(), 10);
    }

    #[test]
    fn chat_asks_are_found_and_private_routes_excuse_them() {
        assert!(chat_ask("Please send me the sandbox password.").is_some());
        assert!(chat_ask("What's the pairing code?").is_some());
        assert!(chat_ask("DM me password.").is_some());
        assert!(
            chat_ask("There's no OpenRouter key here. Paste it here or give me a key.").is_some()
        );
        assert!(chat_ask("Reply with:\n- email\n- password").is_some());
        assert!(chat_ask("Enter the password in the private card I opened.").is_none());
        assert!(chat_ask("Don't paste the token here; I'll request it securely.").is_none());
        assert!(chat_ask("I'll send the token to wrangler.").is_none());
        assert!(chat_ask("Sign in in the card, or give me credentials.").is_some());
        assert!(chat_ask("Paste the build log here and I'll look.").is_none());
        assert!(chat_ask("What is the password used for?").is_none());
    }

    #[test]
    fn prose_joins_list_items_to_their_intro() {
        assert_eq!(
            normalize_prose("Reply with:\n- email\n- password"),
            "Reply with: email; Reply with: password"
        );
        assert_eq!(
            normalize_prose("Use `run.mjs` and **bold**.\n\n```sh\ncat x\n```"),
            "Use run.mjs and bold."
        );
    }

    #[test]
    fn card_demands_need_a_precondition_without_an_offer() {
        assert!(
            card_demand("Before I can continue, I'll open a private card for the key.").is_some()
        );
        assert!(card_demand("I'll open a private card if the login fails.").is_none());
        assert!(card_demand("No secret is needed here.").is_none());
    }
}
