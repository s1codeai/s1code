use std::collections::BTreeMap;

use s1_protocol::item::SecretField;
use s1_protocol::ops::SecretReply;

pub const SINGLE_KEY: &str = "";

pub struct SecretInput<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub placeholder: Option<&'a str>,
    pub masked: bool,
    pub optional: bool,
}

pub fn inputs<'a>(
    label: &'a str,
    placeholder: Option<&'a str>,
    fields: Option<&'a [SecretField]>,
) -> Vec<SecretInput<'a>> {
    let Some(fields) = fields else {
        return vec![SecretInput {
            key: SINGLE_KEY,
            label,
            placeholder,
            masked: true,
            optional: false,
        }];
    };
    fields
        .iter()
        .map(|field| SecretInput {
            key: &field.name,
            label: &field.label,
            placeholder: field.placeholder.as_deref(),
            masked: field.secret != Some(false),
            optional: field.optional == Some(true),
        })
        .collect()
}

pub fn page(url: &str) -> Option<(String, String)> {
    let page = url::Url::parse(url.trim()).ok()?;
    let host = page.host_str().filter(|host| !host.is_empty())?.to_owned();
    matches!(page.scheme(), "http" | "https").then(|| (page.into(), host))
}

pub fn reply(
    fields: Option<&[SecretField]>,
    values: &BTreeMap<String, String>,
) -> Option<SecretReply> {
    let mut entries = BTreeMap::new();
    for input in inputs("", None, fields) {
        let value = values.get(input.key).map_or("", |value| value.trim());
        if !value.is_empty() {
            entries.insert(input.key.to_owned(), value.to_owned());
        } else if !input.optional {
            return None;
        }
    }
    if entries.is_empty() {
        return None;
    }
    Some(match fields {
        Some(_) => SecretReply::Save {
            secret: None,
            values: Some(entries),
        },
        None => SecretReply::Save {
            secret: entries.remove(SINGLE_KEY),
            values: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn field(name: &str, secret: Option<bool>, optional: bool) -> SecretField {
        SecretField {
            name: name.into(),
            label: name.into(),
            placeholder: None,
            secret,
            optional: optional.then_some(true),
        }
    }

    #[test]
    fn only_http_pages_open_from_a_card() {
        assert_eq!(
            page("https://github.com/settings/tokens"),
            Some((
                "https://github.com/settings/tokens".into(),
                "github.com".into()
            ))
        );
        assert_eq!(page("javascript:alert(1)"), None);
        assert_eq!(page("file:///etc/passwd"), None);
    }

    #[test]
    fn a_single_card_answers_one_trimmed_secret() {
        assert_eq!(
            reply(None, &values(&[("", " token ")])),
            Some(SecretReply::Save {
                secret: Some("token".into()),
                values: None
            })
        );
        assert_eq!(reply(None, &values(&[("", "  ")])), None);
    }

    #[test]
    fn a_field_card_needs_every_required_value_and_omits_empty_optional_ones() {
        let fields = [
            field("email", Some(false), false),
            field("password", None, false),
            field("otp", None, true),
        ];
        assert_eq!(reply(Some(&fields), &values(&[("email", "a@b.c")])), None);
        assert_eq!(
            reply(
                Some(&fields),
                &values(&[("email", "a@b.c"), ("password", "pw"), ("otp", " ")])
            ),
            Some(SecretReply::Save {
                secret: None,
                values: Some(values(&[("email", "a@b.c"), ("password", "pw")])),
            })
        );
        let shown: Vec<bool> = inputs("", None, Some(&fields))
            .iter()
            .map(|input| input.masked)
            .collect();
        assert_eq!(shown, [false, true, true]);
    }
}
