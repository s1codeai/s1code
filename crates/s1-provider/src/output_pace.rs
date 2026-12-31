use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generated {
    pub model: Option<String>,
    pub tokens: u64,
    pub ms: u64,
}

impl Generated {
    pub fn new(model: Option<String>, tokens: u64, ms: u64) -> Option<Self> {
        (tokens > 0 && ms > 0).then_some(Self { model, tokens, ms })
    }
}

#[derive(Debug, Default)]
pub struct OutputPace {
    span: Option<(Instant, Instant)>,
}

impl OutputPace {
    pub fn touch(&mut self, at: Instant) {
        let first = self.span.map_or(at, |(first, _)| first);
        self.span = Some((first, at));
    }

    pub fn reset(&mut self) {
        self.span = None;
    }

    pub fn finish(&mut self, model: Option<String>, tokens: u64) -> Option<Generated> {
        let (first, last) = self.span.take()?;
        let ms = u64::try_from(last.duration_since(first).as_millis()).unwrap_or(u64::MAX);
        Generated::new(model, tokens, ms)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_request_is_timed_from_its_first_to_its_last_output() {
        let mut pace = OutputPace::default();
        let start = Instant::now();
        for offset in [0, 400, 1_500] {
            pace.touch(start + Duration::from_millis(offset));
        }
        assert_eq!(
            pace.finish(Some("m".into()), 300),
            Some(Generated {
                model: Some("m".into()),
                tokens: 300,
                ms: 1_500
            })
        );
        pace.touch(start + Duration::from_secs(60));
        pace.touch(start + Duration::from_secs(61));
        assert_eq!(
            pace.finish(None, 50).map(|generated| generated.ms),
            Some(1_000)
        );
    }

    #[test]
    fn a_request_without_a_measurable_span_has_no_pace() {
        let mut pace = OutputPace::default();
        assert_eq!(pace.finish(None, 10), None);
        let at = Instant::now();
        pace.touch(at);
        assert_eq!(pace.finish(None, 10), None);
        pace.touch(at);
        pace.touch(at + Duration::from_secs(1));
        assert_eq!(pace.finish(None, 0), None);
        pace.touch(at);
        pace.reset();
        pace.touch(at + Duration::from_secs(1));
        assert_eq!(pace.finish(None, 10), None);
    }
}
