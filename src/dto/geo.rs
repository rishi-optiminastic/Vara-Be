//! Country codes accepted in targeting: ISO 3166-1 alpha-2, the same list the
//! frontend's country picker offers (Vara/lib/geo/countries.json).

use crate::dto::ensure;
use crate::error::AppResult;

/// Most countries one campaign or ad group may target.
pub const MAX_GEOS: usize = 250;

const COUNTRY_CODES: [&str; 265] = [
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AN", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX",
    "AZ", "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR",
    "BS", "BT", "BU", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL",
    "CM", "CN", "CO", "CR", "CS", "CU", "CV", "CW", "CX", "CY", "CZ", "DD", "DE", "DJ", "DK", "DM",
    "DO", "DY", "DZ", "EC", "EE", "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR",
    "FX", "GA", "GB", "GD", "GE", "GF", "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS",
    "GT", "GU", "GW", "GY", "HK", "HM", "HN", "HR", "HT", "HU", "HV", "ID", "IE", "IL", "IM", "IN",
    "IO", "IQ", "IR", "IS", "IT", "JE", "JM", "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN", "KP",
    "KR", "KW", "KY", "KZ", "LA", "LB", "LC", "LI", "LK", "LR", "LS", "LT", "LU", "LV", "LY", "MA",
    "MC", "MD", "ME", "MF", "MG", "MH", "MK", "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT",
    "MU", "MV", "MW", "MX", "MY", "MZ", "NA", "NC", "NE", "NF", "NG", "NH", "NI", "NL", "NO", "NP",
    "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG", "PH", "PK", "PL", "PM", "PN", "PR", "PS", "PT",
    "PW", "PY", "QA", "RE", "RH", "RO", "RS", "RU", "RW", "SA", "SB", "SC", "SD", "SE", "SG", "SH",
    "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS", "ST", "SU", "SV", "SX", "SY", "SZ", "TC",
    "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO", "TP", "TR", "TT", "TV", "TW", "TZ",
    "UA", "UG", "UK", "UM", "US", "UY", "UZ", "VA", "VC", "VD", "VE", "VG", "VI", "VN", "VU", "WF",
    "WS", "YD", "YE", "YT", "YU", "ZA", "ZM", "ZR", "ZW",
];

pub fn is_country(code: &str) -> bool {
    COUNTRY_CODES.binary_search(&code).is_ok()
}

/// Rejects unknown or duplicate country codes, with a message naming the first bad one.
pub fn check_geos(geos: &[String]) -> AppResult<()> {
    ensure(geos.len() <= MAX_GEOS, "Too many countries")?;
    for (i, g) in geos.iter().enumerate() {
        ensure(is_country(g), &format!("Unknown country code \"{g}\". Pick countries from the list."))?;
        ensure(!geos[..i].contains(g), &format!("Country \"{g}\" is listed twice"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn list_is_sorted_for_binary_search() {
        assert!(COUNTRY_CODES.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn accepts_real_countries() {
        assert!(check_geos(&v(&["IN", "US", "GB"])).is_ok());
        assert!(check_geos(&[]).is_ok());
    }

    #[test]
    fn rejects_unknown_lowercase_and_names() {
        assert!(check_geos(&v(&["ZZ"])).is_err());
        assert!(check_geos(&v(&["in"])).is_err());
        assert!(check_geos(&v(&["india"])).is_err());
    }

    #[test]
    fn rejects_duplicates() {
        assert!(check_geos(&v(&["IN", "IN"])).is_err());
    }
}
