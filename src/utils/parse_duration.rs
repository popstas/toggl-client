use chrono::Duration;

/// Toggl's own limit; it also keeps `now - duration` from overflowing.
const MAX_SECONDS: u64 = 999 * 3600;

/// Parse a typed duration the way the Toggl Track extension does:
/// `45`, `123`, `1:23`, `0:05:30`, `1h 23m`. `None` for zero or garbage.
pub fn parse_duration(input: &str) -> Option<Duration> {
    let input = input.trim().to_lowercase();
    let seconds = if input.contains(':') {
        let parts: Vec<_> =
            input.split(':').map(number).collect::<Option<_>>()?;
        match parts[..] {
            [h, m] => seconds(h, m, 0)?,
            [h, m, s] => seconds(h, m, s)?,
            _ => return None,
        }
    } else if let Some(n) = number(&input) {
        match input.len() {
            1 | 2 => seconds(0, n, 0)?,
            3 | 4 => seconds(n / 100, n % 100, 0)?,
            _ => return None,
        }
    } else {
        with_units(&input)?
    };
    if !(1..=MAX_SECONDS).contains(&seconds) {
        return None;
    }
    i64::try_from(seconds).ok().map(Duration::seconds)
}

/// `1h23m`, `2h`, `90m`, also with Cyrillic units.
fn with_units(input: &str) -> Option<u64> {
    let (hours, rest) = match input.split_once(['h', 'ч']) {
        Some((h, rest)) => (number(h.trim_end())?, rest.trim_start()),
        None => (0, input),
    };
    let minutes = if rest.is_empty() {
        0
    } else {
        number(rest.strip_suffix(['m', 'м'])?.trim_end())?
    };
    seconds(hours, minutes, 0)
}

/// Digits only: `u64::from_str` alone would also accept `+5`.
fn number(s: &str) -> Option<u64> {
    if s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse().ok()
    } else {
        None
    }
}

fn seconds(h: u64, m: u64, s: u64) -> Option<u64> {
    h.checked_mul(3600)?
        .checked_add(m.checked_mul(60)?)?
        .checked_add(s)
}

#[cfg(test)]
mod test {
    use chrono::Duration;

    use super::parse_duration;

    fn check(input: &str, h: i64, m: i64, s: i64) {
        assert_eq!(
            parse_duration(input),
            Some(Duration::seconds(h * 3600 + m * 60 + s)),
            "{input:?}"
        );
    }

    #[test]
    fn one_or_two_digits_are_minutes() {
        check("5", 0, 5, 0);
        check("45", 0, 45, 0);
        check("90", 1, 30, 0);
    }

    #[test]
    fn three_or_four_digits_are_hours_and_minutes() {
        check("123", 1, 23, 0);
        check("1230", 12, 30, 0);
        check("005", 0, 5, 0);
        check("190", 2, 30, 0);
    }

    #[test]
    fn clock_notation() {
        check("1:23", 1, 23, 0);
        check("0:05:30", 0, 5, 30);
        check("123:00:00", 123, 0, 0);
        check("1:90", 2, 30, 0);
    }

    #[test]
    fn unit_notation() {
        check("1h23m", 1, 23, 0);
        check("1h 23m", 1, 23, 0);
        check("90m", 1, 30, 0);
        check("2h", 2, 0, 0);
        check("1ч23м", 1, 23, 0);
        check("1Ч 23М", 1, 23, 0);
        check("90м", 1, 30, 0);
    }

    #[test]
    fn surrounding_spaces_are_ignored() {
        check("  123 \t", 1, 23, 0);
    }

    #[test]
    fn rejects_empty_zero_and_garbage() {
        for input in [
            "", "   ", "0", "000", "0:00", "0:00:00", "0h0m", "abc", "-5",
            "+5", "1.5", "1:", ":30", "1:2:3:4", "h", "m", "23m1h", "1h23",
            "1 23", "12345",
        ] {
            assert_eq!(parse_duration(input), None, "{input:?}");
        }
    }

    #[test]
    fn huge_input_is_rejected_without_panic() {
        for input in [
            "99999999999999999999999999",
            "18446744073709551615h",
            "18446744073709551615m",
            "18446744073709551615:00",
            "0:00:18446744073709551615",
            "1000h",
        ] {
            assert_eq!(parse_duration(input), None, "{input:?}");
        }
        check("999h", 999, 0, 0);
    }
}
