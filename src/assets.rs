use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "web/"]
pub struct Assets;

impl Assets {
    pub fn page(path: &str) -> Option<Vec<u8>> {
        let normalized = path.trim_start_matches('/');
        let key = if normalized.is_empty() || normalized.ends_with('/') {
            "index.html"
        } else {
            normalized
        };
        Self::get(key).map(|file| file.data.into_owned())
    }
}
