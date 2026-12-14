use serde_json::Value;

use super::case::Pattern;

pub fn value_text(value: Option<&Value>) -> String {
    match value {
        None => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

pub fn matches(expected: &Value, actual: Option<&Value>) -> bool {
    match expected {
        Value::Null => matches!(actual, None | Some(Value::Null)),
        Value::Bool(flag) => actual.and_then(Value::as_bool) == Some(*flag),
        Value::Number(number) => {
            actual.and_then(Value::as_f64).is_some()
                && actual.and_then(Value::as_f64) == number.as_f64()
        }
        Value::String(text) => matches_text(text, actual),
        Value::Array(items) => actual.and_then(Value::as_array).is_some_and(|actual| {
            items.iter().all(|item| {
                actual
                    .iter()
                    .any(|candidate| matches(item, Some(candidate)))
            })
        }),
        Value::Object(fields) => fields.iter().all(|(path, value)| match value {
            Value::Array(items) if path == "fields" => {
                matches_each(items, at_path(actual, path).and_then(Value::as_array))
            }
            value => matches(value, at_path(actual, path)),
        }),
    }
}

fn matches_each(expected: &[Value], actual: Option<&Vec<Value>>) -> bool {
    actual.is_some_and(|actual| {
        assign_distinct(expected, actual, |item, candidate| {
            matches(item, Some(candidate))
        })
    })
}

fn matches_text(expected: &str, actual: Option<&Value>) -> bool {
    if let Some(bound) = Bound::parse(expected) {
        return actual
            .and_then(Value::as_f64)
            .is_some_and(|n| bound.holds(n));
    }
    if let Some(needle) = expected.strip_prefix('~') {
        return value_text(actual)
            .to_lowercase()
            .contains(&needle.to_lowercase());
    }
    if let Some(source) = expected.strip_prefix("re:") {
        return Pattern::new(source).is_ok_and(|pattern| pattern.is_match(&value_text(actual)));
    }
    actual.and_then(Value::as_str) == Some(expected)
}

fn at_path<'a>(actual: Option<&'a Value>, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(actual?, |value, key| value.as_object()?.get(key))
}

enum Bound {
    AtMost(f64),
    AtLeast(f64),
}

impl Bound {
    fn parse(text: &str) -> Option<Self> {
        let (make, rest): (fn(f64) -> Self, &str) = if let Some(rest) = text.strip_prefix("<=") {
            (Self::AtMost, rest)
        } else {
            (Self::AtLeast, text.strip_prefix(">=")?)
        };
        let unsigned = rest.strip_prefix('-').unwrap_or(rest);
        let (whole, fraction) = match unsigned.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (unsigned, None),
        };
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if !digits(whole) || fraction.is_some_and(|part| !digits(part)) {
            return None;
        }
        rest.parse().ok().map(make)
    }

    fn holds(&self, value: f64) -> bool {
        match self {
            Self::AtMost(limit) => value <= *limit,
            Self::AtLeast(limit) => value >= *limit,
        }
    }
}

pub fn assign_distinct<E, C>(
    expected: &[E],
    candidates: &[C],
    fits: impl Fn(&E, &C) -> bool,
) -> bool {
    fn search<E, C>(
        expected: &[E],
        candidates: &[C],
        taken: &mut [bool],
        fits: &impl Fn(&E, &C) -> bool,
    ) -> bool {
        let Some((first, rest)) = expected.split_first() else {
            return true;
        };
        for (index, candidate) in candidates.iter().enumerate() {
            if taken[index] || !fits(first, candidate) {
                continue;
            }
            taken[index] = true;
            if search(rest, candidates, taken, fits) {
                return true;
            }
            taken[index] = false;
        }
        false
    }
    search(
        expected,
        candidates,
        &mut vec![false; candidates.len()],
        &fits,
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn hit(expected: Value, actual: Value) -> bool {
        matches(&expected, Some(&actual))
    }

    #[test]
    fn objects_match_partially_by_dotted_path() {
        let call = json!({ "target": { "model": "gpt-6.1-sol", "options": { "effort": "max" } }, "task": "Review" });
        assert!(hit(json!({ "target.model": "gpt-6.1-sol" }), call.clone()));
        assert!(hit(
            json!({ "target": { "options.effort": "max" } }),
            call.clone()
        ));
        assert!(!hit(
            json!({ "target.model": "claude-opus-5-5" }),
            call.clone()
        ));
        assert!(!hit(json!({ "target.model.id": "x" }), call));
    }

    #[test]
    fn tilde_is_a_case_insensitive_substring() {
        assert!(hit(json!("~CSV"), json!("Fix the csv export")));
        assert!(hit(json!("~\"effort\""), json!({ "effort": "max" })));
        assert!(!hit(json!("~stripe"), json!("Fix the csv export")));
    }

    #[test]
    fn re_is_a_case_sensitive_regex_with_lookaround() {
        assert!(hit(
            json!("re:(payments|refunds)"),
            json!("split refunds.ts")
        ));
        assert!(!hit(json!("re:Payments"), json!("payments")));
        let both = json!("re:^(?=[\\s\\S]*payments)(?=[\\s\\S]*refunds)");
        assert!(hit(both.clone(), json!("refunds\nthen payments")));
        assert!(!hit(both, json!("only payments")));
    }

    #[test]
    fn bounds_compare_numbers_only() {
        assert!(hit(json!("<=2"), json!(2)));
        assert!(hit(json!(">=1.5"), json!(3)));
        assert!(!hit(json!("<=2"), json!(3)));
        assert!(!hit(json!("<=2"), json!("1")));
        assert!(hit(json!(">=-1"), json!(0)));
        assert!(!hit(json!("<=1e3"), json!(5)));
    }

    #[test]
    fn null_matches_a_missing_or_null_key() {
        assert!(hit(
            json!({ "environmentId": null }),
            json!({ "threadId": "t" })
        ));
        assert!(hit(
            json!({ "environmentId": null }),
            json!({ "environmentId": null })
        ));
        assert!(!hit(
            json!({ "environmentId": null }),
            json!({ "environmentId": "vps" })
        ));
    }

    #[test]
    fn arrays_need_every_expected_item_somewhere() {
        assert!(hit(
            json!({ "taskIds": ["b"] }),
            json!({ "taskIds": ["a", "b"] })
        ));
        assert!(!hit(
            json!({ "taskIds": ["c"] }),
            json!({ "taskIds": ["a", "b"] })
        ));
        assert!(!hit(json!({ "taskIds": ["a"] }), json!({ "taskIds": "a" })));
    }

    #[test]
    fn each_expected_field_needs_its_own_field() {
        let card = json!({ "fields": [{ "name": "email" }, { "name": "password" }] });
        assert!(hit(
            json!({ "fields": [{ "name": "~pass" }, { "name": "email" }] }),
            card.clone()
        ));
        assert!(!hit(
            json!({ "fields": [{ "name": "~a" }, { "name": "~a" }, { "name": "~a" }] }),
            card
        ));
        assert!(!hit(json!({ "fields": [{ "name": "x" }] }), json!({})));
    }

    #[test]
    fn scalars_compare_strictly() {
        assert!(hit(json!(1), json!(1.0)));
        assert!(hit(json!(true), json!(true)));
        assert!(!hit(json!(true), json!("true")));
        assert!(!hit(json!("1"), json!(1)));
    }

    #[test]
    fn distinct_assignment_backtracks() {
        let fits = |expected: &&str, candidate: &&str| candidate.contains(expected);
        assert!(assign_distinct(&["a", "ab"], &["ab", "a"], fits));
        assert!(!assign_distinct(&["a", "a"], &["a", "b"], fits));
        assert!(assign_distinct::<&str, &str>(&[], &[], fits));
    }
}
