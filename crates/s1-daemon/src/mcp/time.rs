use s1_protocol::model::Timestamp;
use serde::{Serialize, Serializer};
use time::OffsetDateTime;
use time::format_description::BorrowedFormatItem;
use time::macros::format_description;

const ISO_8601: &[BorrowedFormatItem<'_>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IsoTime(pub Timestamp);

impl IsoTime {
    pub fn format(self) -> String {
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(self.0) * 1_000_000)
            .ok()
            .and_then(|at| at.format(ISO_8601).ok())
            .unwrap_or_default()
    }
}

impl Serialize for IsoTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.format())
    }
}

#[cfg(test)]
mod tests {
    use super::IsoTime;

    #[test]
    fn formats_like_javascript_to_iso_string() {
        assert_eq!(IsoTime(0).format(), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            IsoTime(1_796_000_000_123).format(),
            "2026-11-30T00:53:20.123Z"
        );
        assert_eq!(
            IsoTime(951_782_400_000).format(),
            "2000-02-29T00:00:00.000Z"
        );
    }
}
