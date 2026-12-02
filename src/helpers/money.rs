/// Convert a rupee amount (as entered by the user, e.g. `1499.50`) to INR
/// micros, the integer unit every amount is stored in (1 ₹ = 1,000,000).
pub fn inr_to_micros(inr: f64) -> i64 {
    (inr * 1_000_000.0).round() as i64
}

#[cfg(test)]
mod tests {
    use super::inr_to_micros;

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
