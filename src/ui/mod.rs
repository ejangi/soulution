pub mod app;
pub mod text_input;
pub mod theme;

use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, ImageSource, Resource, SharedString};

pub struct EmbeddedAssets;

impl EmbeddedAssets {
    /// Construct an `ImageSource` that always resolves via `EmbeddedAssets`
    /// (bypassing GPUI's `From<&str>` URI heuristic).
    pub fn image_source(path: &'static str) -> ImageSource {
        ImageSource::Resource(Resource::Embedded(SharedString::from(path)))
    }
}

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "logo.svg" => Some(include_bytes!("../../assets/logo.svg")),
            "logo-inversed.svg" => Some(include_bytes!("../../assets/logo-inversed.svg")),
            "logo-icon-inversed.svg" => Some(include_bytes!("../../assets/logo-icon-inversed.svg")),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![
            "logo.svg".into(),
            "logo-inversed.svg".into(),
            "logo-icon-inversed.svg".into(),
        ])
    }
}
