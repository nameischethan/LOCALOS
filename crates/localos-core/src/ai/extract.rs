//! Turn a local file into plain text. Everything happens on this machine.

use std::path::Path;

const MAX_BYTES: u64 = 50 * 1024 * 1024;

pub fn extract_text(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot read file: {e}"))?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    if meta.len() > MAX_BYTES {
        return Err("file is larger than 50 MB".into());
    }

    let is_pdf = path
        .extension()
        .map(|e| e.to_string_lossy().eq_ignore_ascii_case("pdf"))
        .unwrap_or(false);

    let text = if is_pdf {
        // pdf-extract can panic on malformed files; never let that take the app down.
        let owned = path.to_path_buf();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pdf_extract::extract_text(&owned)
        }));
        match result {
            Ok(Ok(text)) => text,
            Ok(Err(e)) => return Err(format!("could not read PDF: {e}")),
            Err(_) => return Err("the PDF parser failed on this file".into()),
        }
    } else {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read file: {e}"))?;
        if bytes.iter().take(8000).any(|b| *b == 0) {
            return Err("this looks like a binary file; use PDF or text documents".into());
        }
        String::from_utf8_lossy(&bytes).into_owned()
    };

    let cleaned = text.replace('\r', "");
    if cleaned.trim().is_empty() {
        return Err(if is_pdf {
            "no readable text found (scanned PDFs need OCR, which is not supported yet)".into()
        } else {
            "the file is empty".into()
        });
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_and_rejects_binary_and_empty() {
        let dir = std::env::temp_dir().join(format!("localos-extract-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        std::fs::write(dir.join("a.txt"), "Hello\r\nworld").unwrap();
        assert_eq!(extract_text(&dir.join("a.txt")).unwrap(), "Hello\nworld");

        std::fs::write(dir.join("b.bin"), [0u8, 1, 2, 3]).unwrap();
        assert!(extract_text(&dir.join("b.bin")).is_err());

        std::fs::write(dir.join("empty.txt"), "   \n").unwrap();
        assert!(extract_text(&dir.join("empty.txt")).is_err());

        assert!(extract_text(&dir.join("missing.txt")).is_err());
        assert!(extract_text(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
