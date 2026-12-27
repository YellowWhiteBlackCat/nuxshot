//! Optional high-accuracy OCR backend.
//!
//! PaddleOCR is intentionally launched as an external Python runtime. Bundling
//! Paddle and its models into the Rust binary would make every platform
//! package very large and would still require downloading model files. The
//! adapter accepts both PaddleOCR 2.x and 3.x result shapes and quietly lets
//! the platform-specific OCR implementation handle the request when Paddle is
//! unavailable.

use crate::graphics::Image;
use anyhow::{Context, Result, ensure};
use std::process::Command;
use tempfile::Builder;

const PADDLE_SCRIPT: &str = r#"
import json
import sys

from paddleocr import PaddleOCR

path, language = sys.argv[1], sys.argv[2]
lang = {
    "eng": "en",
    "chi_tra": "chinese_cht",
    "chi_sim": "ch",
    "auto": "ch",
}.get(language, "ch")

try:
    ocr = PaddleOCR(
        lang=lang,
        use_doc_orientation_classify=False,
        use_doc_unwarping=False,
        use_textline_orientation=False,
    )
except TypeError:
    ocr = PaddleOCR(lang=lang, use_angle_cls=True)

if hasattr(ocr, "predict"):
    results = ocr.predict(path)
else:
    results = ocr.ocr(path, cls=True)

texts = []

def add_text(value):
    if isinstance(value, str) and value.strip():
        texts.append(value.strip())

def read_result(result):
    data = getattr(result, "json", None)
    if callable(data):
        data = data()
    if isinstance(data, str):
        try:
            data = json.loads(data)
        except json.JSONDecodeError:
            data = None
    if data is None and isinstance(result, dict):
        data = result

    if isinstance(data, dict):
        for key in ("rec_texts", "rec_text"):
            value = data.get(key)
            if isinstance(value, (list, tuple)):
                for item in value:
                    add_text(item)
                return
            add_text(value)
        return

    # PaddleOCR 2.x returns [[box, (text, score)], ...].
    if isinstance(result, (list, tuple)):
        for item in result:
            if isinstance(item, (list, tuple)) and len(item) > 1:
                pair = item[1]
                if isinstance(pair, (list, tuple)) and pair:
                    add_text(pair[0])
            elif isinstance(item, str):
                add_text(item)

for result in results or []:
    read_result(result)

print(json.dumps({"text": "\n".join(texts)}, ensure_ascii=False))
"#;

pub fn try_paddle(image: &Image) -> Result<Option<String>> {
    if std::env::var_os("NUXSHOT_OCR_BACKEND").is_some_and(|value| value == "system") {
        return Ok(None);
    }

    let file = Builder::new().suffix(".png").tempfile()?;
    #[cfg(target_os = "linux")]
    image.save(file.path())?;
    #[cfg(windows)]
    crate::platform::image::save_png(&image.rgba(), file.path())
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    let language = crate::preferences::current().language.as_str();

    for (program, prefix) in [
        ("python", Vec::<&str>::new()),
        ("python3", Vec::<&str>::new()),
        ("py", vec!["-3"]),
    ] {
        let mut command = Command::new(program);
        command.args(prefix).args(["-c", PADDLE_SCRIPT]);
        command.arg(file.path()).arg(language);
        let result = match command.output() {
            Ok(result) => result,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| format!("无法启动 {program}")),
        };
        if !result.status.success() {
            continue;
        }
        let stdout = String::from_utf8_lossy(&result.stdout);
        let Some(line) = stdout
            .lines()
            .rev()
            .find(|line| line.trim_start().starts_with('{'))
        else {
            continue;
        };
        let value: serde_json::Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let text = value
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim();
        if text.is_empty() {
            continue;
        }
        ensure!(text.chars().count() < 1_000_000, "PaddleOCR 返回结果过大");
        return Ok(Some(text.to_owned()));
    }
    Ok(None)
}
