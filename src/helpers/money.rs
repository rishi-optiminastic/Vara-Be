pub fn usd_to_cents(dollars: f64) -> i32 {
    (dollars * 100.0).round() as i32
}
