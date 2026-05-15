use chrono::{DateTime, TimeZone, Utc};

const CHROME_EPOCH_UNIX_SECONDS: i64 = -11_644_473_600;

pub fn chrome_time_to_utc(value: i64) -> DateTime<Utc> {
    let seconds = CHROME_EPOCH_UNIX_SECONDS + value.div_euclid(1_000_000);
    let nanos = (value.rem_euclid(1_000_000) as u32) * 1_000;

    Utc.timestamp_opt(seconds, nanos)
        .single()
        .unwrap_or_else(|| Utc.timestamp_opt(0, 0).single().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_chrome_epoch_zero() {
        let converted = chrome_time_to_utc(0);

        assert_eq!(converted.to_rfc3339(), "1601-01-01T00:00:00+00:00");
    }
}
