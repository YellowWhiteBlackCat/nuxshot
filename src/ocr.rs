//! Optional, self-contained RapidOCR backend.
//!
//! The system OCR implementation remains the default. RapidOCR models are
//! downloaded into the user's application data directory and are never
//! required at install time.
use anyhow::{Context, Result, ensure};
use rapidocr_core::{
    RapidOcr,
    model::{ModelCache, ModelDownloadMode, model_set_by_name},
};
use std::{path::PathBuf, sync::Mutex};

pub const MODEL_NAMES: [&str; 4] = [
    "ppocrv5-ch-mobile",
    "ppocrv5-ch-server",
    "ppocrv6-small",
    "ppocrv6-tiny",
];

pub fn model_label(name: &str) -> &'static str {
    match name {
        "ppocrv5-ch-mobile" => "PP-OCRv5 mobile",
        "ppocrv5-ch-server" => "PP-OCRv5 server",
        "ppocrv6-small" => "PP-OCRv6 small",
        "ppocrv6-tiny" => "PP-OCRv6 tiny",
        _ => "RapidOCR",
    }
}

pub fn model_hint(name: &str) -> &'static str {
    match name {
        "ppocrv5-ch-mobile" => "体积略大，识别精度更高，适合复杂截图",
        "ppocrv5-ch-server" => "体积较大，精度最高，适合高质量截图",
        "ppocrv6-small" => "体积适中，速度和精度均衡",
        "ppocrv6-tiny" => "体积更小，速度更快，精度略低",
        _ => "可选的 RapidOCR 模型",
    }
}

fn model_root() -> Result<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .context("未找到 LOCALAPPDATA")?;
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .context("未找到用户数据目录")?;
    Ok(base.join("NuxShot").join("ocr-models"))
}

pub fn model_status(name: &str) -> Result<bool> {
    let spec = model_set_by_name(name).context("未知 OCR 模型")?;
    Ok(ModelCache::new(model_root()?)
        .missing_assets(spec)
        .is_empty())
}

pub fn models() -> Result<serde_json::Value> {
    Ok(serde_json::json!(
        MODEL_NAMES
            .iter()
            .map(|name| serde_json::json!({
                "id": name,
                "label": model_label(name),
                "hint": model_hint(name),
                "installed": model_status(name).unwrap_or(false),
            }))
            .collect::<Vec<_>>()
    ))
}

pub fn download(name: &str) -> Result<()> {
    let spec = model_set_by_name(name).context("未知 OCR 模型")?;
    ModelCache::new(model_root()?)
        .ensure_model_set(spec, ModelDownloadMode::Missing)
        .with_context(|| format!("下载 {} 失败", model_label(name)))
}

pub fn recognize(image: &crate::graphics::Image, name: &str) -> Result<String> {
    let spec = model_set_by_name(name).context("未知 OCR 模型")?;
    let root = model_root()?;
    let cache = ModelCache::new(&root);
    ensure!(
        cache.missing_assets(spec).is_empty(),
        "增强 OCR 模型尚未下载，请先在设置页下载"
    );
    let mut runner = RapidOcr::new(cache.config_for(spec)).context("初始化 RapidOCR 失败")?;
    let mut rgb = image::RgbImage::new(image.w as u32, image.h as u32);
    for (dst, src) in rgb.pixels_mut().zip(image.pixels().chunks_exact(4)) {
        // Both Cairo's ARGB32 memory layout and the Windows drawing buffer are
        // BGRA on little-endian hosts.
        *dst = image::Rgb([src[2], src[1], src[0]]);
    }
    let output = runner.run_image(&rgb).context("RapidOCR 识别失败")?;
    let text = output
        .lines
        .into_iter()
        .map(|line| line.text)
        .collect::<Vec<_>>()
        .join("\n");
    ensure!(!text.trim().is_empty(), "选区内未识别到文字");
    Ok(text)
}

static DOWNLOAD_LOCK: Mutex<()> = Mutex::new(());

pub fn download_serialized(name: &str) -> Result<()> {
    let _guard = DOWNLOAD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    download(name)
}
