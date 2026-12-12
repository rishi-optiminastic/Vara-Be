/// Convert a rupee amount (as entered by the user, e.g. `1499.50`) to INR
/// micros, the integer unit every amount is stored in (1 ₹ = 1,000,000).
pub fn inr_to_micros(inr: f64) -> i64 {
    (inr * 1_000_000.0).round() as i64
}

/// INR micros as the user sees money everywhere else: `₹25,000.00`,
/// `₹1,00,000.00` (Indian grouping, like the frontend's `formatInr`).
pub fn format_inr(micros: i64) -> String {
    let paise = (micros as i128 + if micros < 0 { -5_000 } else { 5_000 }) / 10_000;
    let sign = if paise < 0 { "-" } else { "" };
    let paise = paise.unsigned_abs();
    let (rupees, rest) = (paise / 100, paise % 100);
    format!("{sign}₹{}.{rest:02}", group_indian(&rupees.to_string()))
}

/// `1234567` -> `12,34,567`: the last three digits, then pairs.
fn group_indian(digits: &str) -> String {
    if digits.len() <= 3 {
        return digits.to_string();
    }
    let (head, tail) = digits.split_at(digits.len() - 3);
    let mut groups: Vec<&str> = Vec::new();
    let mut end = head.len();
    while end > 0 {
        let start = end.saturating_sub(2);
        groups.push(&head[start..end]);
        end = start;
    }
    groups.reverse();
    format!("{},{tail}", groups.join(","))
}

#[cfg(test)]
mod tests {
    use super::{format_inr, inr_to_micros};

    #[test]
    fn formats_like_the_app() {
        assert_eq!(format_inr(25_000_000_000), "₹25,000.00");
        assert_eq!(format_inr(0), "₹0.00");
        assert_eq!(format_inr(500_000_000), "₹500.00");
        assert_eq!(format_inr(1_499_990_000), "₹1,499.99");
        assert_eq!(format_inr(100_000_000_000), "₹1,00,000.00");
        assert_eq!(format_inr(123_456_780_000), "₹1,23,456.78");
        assert_eq!(format_inr(100_000_000_000_000), "₹10,00,00,000.00");
        assert_eq!(format_inr(4_995_000), "₹5.00");
        assert_eq!(format_inr(-2_500_000), "-₹2.50");
    }

    #[test]
    fn converts_whole_and_fractional_rupees() {
        assert_eq!(inr_to_micros(0.0), 0);
        assert_eq!(inr_to_micros(1.0), 1_000_000);
        assert_eq!(inr_to_micros(500.0), 500_000_000);
        assert_eq!(inr_to_micros(0.01), 10_000);
        assert_eq!(inr_to_micros(1499.99), 1_499_990_000);
        assert_eq!(inr_to_micros(100_000_000.0), 100_000_000_000_000);
    }

    #[test]
    fn rounds_to_nearest_micro() {
        assert_eq!(inr_to_micros(0.000_000_4), 0);
        assert_eq!(inr_to_micros(0.000_000_6), 1);
        assert_eq!(inr_to_micros(0.1 + 0.2), 300_000);
    }
}
