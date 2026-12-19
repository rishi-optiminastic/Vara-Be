//! An ad set's full Meta targeting as readable rows, kept next to Meta's own
//! JSON. Varaads delivers by country and device only; the rest is kept so the
//! advertiser sees exactly what the Meta ad set targeted.

use serde_json::{json, Value};

use super::{locations, num, s};

/// "work_positions" -> "Work positions"
fn label(key: &str) -> String {
    let words = key.replace('_', " ");
    let mut chars = words.chars();
    chars.next().map(|f| f.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn names(v: &Value) -> Vec<String> {
    let one = |x: &Value| s(x, "name").or_else(|| x.as_str().map(str::to_string)).or_else(|| num(x, "id").map(|i| i.to_string()));
    match v {
        Value::Array(a) => a.iter().filter_map(|x| one(x).or_else(|| x.as_i64().map(|i| i.to_string()))).collect(),
        Value::Object(_) => one(v).into_iter().collect(),
        _ => Vec::new(),
    }
}

fn row(rows: &mut Vec<Value>, label: &str, values: Vec<String>) {
    if !values.is_empty() {
        rows.push(json!({ "label": label, "values": values }));
    }
}

fn audience(t: &Value, rows: &mut Vec<Value>) {
    let (min, max) = (num(t, "age_min").unwrap_or(18), num(t, "age_max").unwrap_or(65));
    row(rows, "Age", vec![if max >= 65 { format!("{min}–65+") } else { format!("{min}–{max}") }]);
    let genders: Vec<i64> = t.get("genders").and_then(Value::as_array).map(|g| g.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    let gender = match genders.as_slice() {
        [1] => "Men",
        [2] => "Women",
        _ => "All",
    };
    row(rows, "Gender", vec![gender.into()]);
    let place = |neg: bool| locations(t).iter().filter(|l| l["negative"].as_bool() == Some(neg)).filter_map(|l| s(l, "name")).map(|n| n.replace(',', ", ")).collect();
    row(rows, "Locations", place(false));
    row(rows, "Excluded locations", place(true));
    row(rows, "Location type", names(t.pointer("/geo_locations/location_types").unwrap_or(&Value::Null)));
    row(rows, "Languages (Meta IDs)", names(t.get("locales").unwrap_or(&Value::Null)));
}

/// Interests, behaviours, demographics...: one row per kind, per group.
fn detailed(t: &Value, rows: &mut Vec<Value>) {
    let groups: Vec<&Value> = t.get("flexible_spec").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    for (i, g) in groups.iter().enumerate() {
        let prefix = if i == 0 { String::new() } else { format!("And also ({}) · ", i + 1) };
        for (k, v) in g.as_object().into_iter().flatten() {
            row(rows, &format!("{prefix}{}", label(k)), names(v));
        }
    }
    for k in ["interests", "behaviors", "life_events", "family_statuses", "industries", "income", "work_positions", "work_employers"] {
        row(rows, &label(k), names(t.get(k).unwrap_or(&Value::Null)));
    }
    for (k, v) in t.get("exclusions").and_then(Value::as_object).into_iter().flatten() {
        row(rows, &format!("Excluded · {}", label(k)), names(v));
    }
    row(rows, "Custom audiences", names(t.get("custom_audiences").unwrap_or(&Value::Null)));
    row(rows, "Excluded custom audiences", names(t.get("excluded_custom_audiences").unwrap_or(&Value::Null)));
    if num(t.get("targeting_automation").unwrap_or(&Value::Null), "advantage_audience") == Some(1) {
        row(rows, "Advantage+ audience", vec!["On".into()]);
    }
}

fn placements(t: &Value, rows: &mut Vec<Value>) {
    let platforms = names(t.get("publisher_platforms").unwrap_or(&Value::Null));
    if platforms.is_empty() {
        row(rows, "Placements", vec!["Advantage+ placements (automatic)".into()]);
    } else {
        row(rows, "Platforms", platforms.iter().map(|p| label(p)).collect());
    }
    for k in ["facebook_positions", "instagram_positions", "audience_network_positions", "messenger_positions", "threads_positions"] {
        row(rows, &label(k), names(t.get(k).unwrap_or(&Value::Null)).iter().map(|p| label(p)).collect());
    }
    row(rows, "Devices", names(t.get("device_platforms").unwrap_or(&Value::Null)).iter().map(|p| label(p)).collect());
    row(rows, "Operating systems", names(t.get("user_os").unwrap_or(&Value::Null)));
}

/// {"rows": [{"label", "values"}], "raw": Meta's targeting}
pub fn targeting_summary(t: &Value) -> Value {
    let mut rows = Vec::new();
    if t.is_object() {
        audience(t, &mut rows);
        detailed(t, &mut rows);
        placements(t, &mut rows);
    }
    json!({ "rows": rows, "raw": t })
}
