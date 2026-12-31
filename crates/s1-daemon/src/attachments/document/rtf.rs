use std::path::Path;

use encoding_rs::Encoding;

use super::Text;

#[derive(Clone, Copy)]
struct Group {
    hidden: bool,
    skip: usize,
}

struct Reader<'a> {
    text: &'a mut Text,
    groups: Vec<Group>,
    encoding: &'static Encoding,
    pending: Vec<u8>,
    high: Option<u16>,
    swallow: usize,
}

pub(super) fn document(path: &Path, text: &mut Text) -> Option<()> {
    let bytes = std::fs::read(path).ok()?;
    if !bytes.starts_with(b"{\\rtf") {
        return None;
    }
    let mut reader = Reader {
        text,
        groups: vec![Group {
            hidden: false,
            skip: 1,
        }],
        encoding: encoding_rs::WINDOWS_1252,
        pending: Vec::new(),
        high: None,
        swallow: 0,
    };
    let mut at = 0;
    while at < bytes.len() && !reader.text.cut {
        at = reader.step(&bytes, at);
    }
    reader.flush();
    Some(())
}

impl Reader<'_> {
    fn group(&mut self) -> &mut Group {
        if self.groups.is_empty() {
            self.groups.push(Group {
                hidden: false,
                skip: 1,
            });
        }
        let last = self.groups.len() - 1;
        &mut self.groups[last]
    }

    fn flush(&mut self) {
        if !self.pending.is_empty() {
            let bytes = std::mem::take(&mut self.pending);
            let (decoded, _) = self.encoding.decode_without_bom_handling(&bytes);
            self.text.push(&decoded);
        }
    }

    fn byte(&mut self, byte: u8) {
        if self.swallow > 0 {
            self.swallow -= 1;
        } else if !self.group().hidden {
            self.pending.push(byte);
        }
    }

    fn say(&mut self, text: &str) {
        if self.swallow > 0 {
            self.swallow -= 1;
        } else if !self.group().hidden {
            self.flush();
            self.text.push(text);
        }
    }

    fn step(&mut self, bytes: &[u8], at: usize) -> usize {
        match bytes[at] {
            b'{' => {
                self.swallow = 0;
                let group = *self.group();
                self.groups.push(group);
                at + 1
            }
            b'}' => {
                self.flush();
                self.swallow = 0;
                self.groups.pop();
                at + 1
            }
            b'\\' => self.control(bytes, at + 1),
            b'\r' | b'\n' => at + 1,
            byte => {
                self.byte(byte);
                at + 1
            }
        }
    }

    fn control(&mut self, bytes: &[u8], at: usize) -> usize {
        let Some(first) = bytes.get(at).copied() else {
            return at;
        };
        if !first.is_ascii_alphabetic() {
            match first {
                b'\'' => {
                    let hex = bytes.get(at + 1..at + 3);
                    let code = hex
                        .and_then(|hex| std::str::from_utf8(hex).ok())
                        .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                    if let Some(code) = code {
                        self.byte(code);
                    }
                    return at + 3;
                }
                b'*' => self.group().hidden = true,
                b'~' => self.say(" "),
                b'_' => self.say("-"),
                b'\\' | b'{' | b'}' => self.byte(first),
                b'\r' | b'\n' => self.say("\n"),
                _symbol => {}
            }
            return at + 1;
        }
        let word_end = end_of(bytes, at, u8::is_ascii_alphabetic);
        let signed = usize::from(bytes.get(word_end) == Some(&b'-'));
        let end = end_of(bytes, word_end + signed, u8::is_ascii_digit);
        let number = std::str::from_utf8(&bytes[word_end..end])
            .ok()
            .and_then(|digits| digits.parse().ok());
        let next = end + usize::from(bytes.get(end) == Some(&b' '));
        let word = std::str::from_utf8(&bytes[at..word_end]).unwrap_or_default();
        self.word(word, number);
        if word == "bin" {
            let length = number.and_then(|length: i64| usize::try_from(length).ok());
            return next.saturating_add(length.unwrap_or_default());
        }
        next
    }

    fn word(&mut self, word: &str, number: Option<i64>) {
        match word {
            "par" | "line" | "sect" | "page" | "row" => self.say("\n"),
            "tab" | "cell" => self.say("\t"),
            "emdash" => self.say("—"),
            "endash" => self.say("–"),
            "bullet" => self.say("•"),
            "lquote" => self.say("‘"),
            "rquote" => self.say("’"),
            "ldblquote" => self.say("“"),
            "rdblquote" => self.say("”"),
            "uc" => {
                self.group().skip = number.and_then(|n| usize::try_from(n).ok()).unwrap_or(1);
            }
            "u" => self.unicode(number),
            "ansicpg" => self.encoding = codepage(number),
            "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "object" | "fldinst"
            | "header" | "footer" | "headerl" | "headerr" | "headerf" | "footerl" | "footerr"
            | "footerf" | "themedata" | "listtable" => self.group().hidden = true,
            _formatting => {}
        }
    }

    fn unicode(&mut self, number: Option<i64>) {
        let Some(unit) = number.and_then(|n| u16::try_from(n.rem_euclid(65_536)).ok()) else {
            return;
        };
        self.swallow = 0;
        let units: Vec<u16> = self.high.take().into_iter().chain([unit]).collect();
        if (0xd800..0xdc00).contains(&unit) {
            self.high = Some(unit);
        } else {
            self.say(&String::from_utf16_lossy(&units));
        }
        self.swallow = self.group().skip;
    }
}

fn end_of(bytes: &[u8], from: usize, belongs: fn(&u8) -> bool) -> usize {
    let rest = bytes.get(from..).unwrap_or_default();
    from + rest.iter().take_while(|byte| belongs(byte)).count()
}

fn codepage(number: Option<i64>) -> &'static Encoding {
    match number {
        Some(932) => encoding_rs::SHIFT_JIS,
        Some(936) => encoding_rs::GBK,
        Some(949) => encoding_rs::EUC_KR,
        Some(950) => encoding_rs::BIG5,
        Some(65_001) => encoding_rs::UTF_8,
        Some(page @ 1250..=1258) => Encoding::for_label(format!("windows-{page}").as_bytes())
            .unwrap_or(encoding_rs::WINDOWS_1252),
        Some(_) | None => encoding_rs::WINDOWS_1252,
    }
}
