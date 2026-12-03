//! Pengambil gambar (avatar, emote) di latar belakang: unduh -> decode -> kecilkan.

use std::sync::Arc;
use std::time::Duration;

use crate::events::{AppEvent, DecodedImage};
use crate::hub::Hub;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MAX_BYTES: usize = 3_000_000;

pub async fn load(hub: Arc<Hub>, url: String) {
    let Ok(_permit) = hub.img_limit.acquire().await else {
        return;
    };
    match fetch(&hub.http, &url).await {
        Ok(img) => hub.emit(AppEvent::Image(img)),
        Err(_) => hub.emit(AppEvent::ImageFailed(url)),
    }
}

async fn fetch(http: &reqwest::Client, url: &str) -> Result<DecodedImage, String> {
    if !url.starts_with("http") {
        return Err("bukan URL".into());
    }
    let resp = http
        .get(url)
        .header("User-Agent", UA)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err("gambar terlalu besar".into());
    }
    let url = url.to_string();
    tokio::task::spawn_blocking(move || {
        let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        // Kecilkan: tekstur kecil = RAM kecil.
        let img = img.thumbnail(96, 96).to_rgba8();
        Ok(DecodedImage {
            url,
            size: [img.width() as usize, img.height() as usize],
            rgba: img.into_raw(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
