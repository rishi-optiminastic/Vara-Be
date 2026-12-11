use crate::enums::CreativeFormat;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dims {
    pub width: i32,
    pub height: i32,
}

/// The size used when a request doesn't name one (older clients).
pub fn format_dims(format: CreativeFormat) -> Dims {
    match format {
        CreativeFormat::Banner => Dims { width: 728, height: 90 },
        CreativeFormat::Native => Dims { width: 300, height: 250 },
        CreativeFormat::Video => Dims { width: 1280, height: 720 },
        CreativeFormat::Html5 => Dims { width: 300, height: 250 },
    }
}

/// Standard sizes offered per format (audit #24). Keep in step with
/// `lib/creatives.ts` FORMAT_SIZES in the frontend.
pub fn allowed_sizes(format: CreativeFormat) -> &'static [(i32, i32)] {
    match format {
        CreativeFormat::Banner => &[(728, 90), (300, 250), (320, 50), (160, 600), (300, 600), (970, 250)],
        CreativeFormat::Native => &[(1200, 628), (1200, 1200), (300, 250)],
        CreativeFormat::Video => &[(1280, 720), (1920, 1080)],
        CreativeFormat::Html5 => &[(300, 250), (728, 90), (160, 600), (320, 50)],
    }
}

/// `"300x250"` → the size, if it's one this format offers; no size → the default.
pub fn size_for(format: CreativeFormat, size: Option<&str>) -> AppResult<Dims> {
    let Some(raw) = size.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(format_dims(format));
    };
    let parsed = raw
        .split_once(['x', '×'])
        .and_then(|(w, h)| Some((w.trim().parse::<i32>().ok()?, h.trim().parse::<i32>().ok()?)));
    match parsed {
        Some((w, h)) if allowed_sizes(format).contains(&(w, h)) => Ok(Dims { width: w, height: h }),
        _ => Err(AppError::Validation(format!("{raw} isn't a size offered for this format"))),
    }
}

/// An image fits a slot when it has the same shape (within 1%) and is at
/// least as large, so 2× "retina" files are accepted (audit #25).
pub fn fits(actual: Dims, slot: Dims) -> bool {
    if actual.width < slot.width || actual.height < slot.height {
        return false;
    }
    let a = f64::from(actual.width) / f64::from(actual.height);
    let s = f64::from(slot.width) / f64::from(slot.height);
    ((a - s) / s).abs() <= 0.01
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: fn(i32, i32) -> Dims = |width, height| Dims { width, height };

    #[test]
    fn sizes_parse_and_must_be_offered() {
        assert_eq!(size_for(CreativeFormat::Banner, Some("300x250")).unwrap(), D(300, 250));
        assert_eq!(size_for(CreativeFormat::Banner, Some("320×50")).unwrap(), D(320, 50));
        assert_eq!(size_for(CreativeFormat::Banner, None).unwrap(), D(728, 90));
        assert!(size_for(CreativeFormat::Banner, Some("1200x628")).is_err());
        assert!(size_for(CreativeFormat::Video, Some("abc")).is_err());
    }

    #[test]
    fn fit_allows_same_shape_and_larger_only() {
        assert!(fits(D(728, 90), D(728, 90)));
        assert!(fits(D(1456, 180), D(728, 90)));
        assert!(!fits(D(600, 500), D(728, 90)));
        assert!(!fits(D(364, 45), D(728, 90)));
        assert!(!fits(D(300, 260), D(300, 250)));
    }
}
