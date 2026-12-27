//! Swift's Files wording and number formats, prepared on the FilesWorker so frames only borrow
//! finished strings (WaveFilesViews: byteLabel, "%d:%02d", relative scan ages, source stats).

pub(super) fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.bytes().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(char::from(digit));
    }
    grouped
}

/// "%.1f GB" from one GiB, else "%.1f MB" (Swift byteLabel).
pub(super) fn bytes(count: i64) -> String {
    if count >= 1 << 30 {
        format!("{:.1} GB", count as f64 / f64::from(1 << 30))
    } else {
        megabytes(count)
    }
}

/// "%.1f MB" (a file's Size cell).
pub(super) fn megabytes(count: i64) -> String {
    format!("{:.1} MB", count as f64 / f64::from(1 << 20))
}

/// "%d:%02d" with whole minutes, so an hour reads "75:02" as in Swift.
pub(super) fn duration(seconds: f64) -> String {
    let whole = seconds as i64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

pub(super) fn folder_minutes(seconds: f64) -> String {
    format!("{} min", (seconds / 60.0).round() as u64)
}

/// "2 kept offline · 6 in cloud", each part only when nonzero.
pub(super) fn stats(pinned: usize, cloud: usize) -> String {
    match (pinned, cloud) {
        (0, 0) => String::new(),
        (0, _) => format!("{cloud} in cloud"),
        (_, 0) => format!("{pinned} kept offline"),
        _ => format!("{pinned} kept offline · {cloud} in cloud"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_durations_and_stats_follow_swift_formats() {
        assert_eq!(grouped(1_500), "1,500");
        assert_eq!(grouped(12_345_678), "12,345,678");
        assert_eq!(bytes(21_265_280), "20.3 MB");
        assert_eq!(bytes(0), "0.0 MB");
        assert_eq!(bytes((1 << 30) - 1), "1024.0 MB");
        assert_eq!(bytes(3 << 29), "1.5 GB");
        assert_eq!(megabytes(325_976_064), "310.9 MB");
        assert_eq!(duration(149.9), "2:29");
        assert_eq!(duration(4_322.0), "72:02");
        assert_eq!(folder_minutes(149.9), "2 min");
        assert_eq!(folder_minutes(150.0), "3 min");
        assert_eq!(stats(0, 0), "");
        assert_eq!(stats(0, 6), "6 in cloud");
        assert_eq!(stats(10, 6), "10 kept offline · 6 in cloud");
        assert_eq!(stats(10, 0), "10 kept offline");
    }
}
