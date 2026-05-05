use crate::enums::CreativeFormat;

pub struct Dims {
    pub width: i32,
    pub height: i32,
}

pub fn format_dims(format: CreativeFormat) -> Dims {
    match format {
        CreativeFormat::Banner => Dims { width: 728, height: 90 },
        CreativeFormat::Native => Dims { width: 300, height: 250 },
        CreativeFormat::Video => Dims { width: 1280, height: 720 },
        CreativeFormat::Html5 => Dims { width: 300, height: 250 },
    }
}
