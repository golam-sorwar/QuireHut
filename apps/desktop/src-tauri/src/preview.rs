use ff_broker::Broker;
use ff_core::FfError;
use image::{codecs::png, ExtendedColorType, ImageEncoder};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tauri::http::{Request, Response};

const MAX_STILLS: usize = 16;
const MAX_STILL: usize = 128 << 20;

/// Pictures taken for one overlay stay in memory until that overlay closes.
#[derive(Clone, Default)]
pub struct Stills(Arc<Mutex<HashMap<String, Vec<u8>>>>);

impl Stills {
    pub fn remember(&self, png: Vec<u8>) -> Result<String, FfError> {
        if png.len() < 8 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err(FfError::invalid("the still is not a PNG picture"));
        }
        if png.len() > MAX_STILL {
            return Err(FfError::invalid("the still is too large"));
        }
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_STILLS {
            return Err(FfError::invalid("too many still previews are open"));
        }
        let mut raw = [0u8; 16];
        let token = loop {
            getrandom::fill(&mut raw).map_err(|_| FfError::invalid("a preview token could not be made"))?;
            let mut token = String::with_capacity(32);
            const HEX: &[u8; 16] = b"0123456789abcdef";
            for b in raw {
                token.push(HEX[(b >> 4) as usize] as char);
                token.push(HEX[(b & 15) as usize] as char);
            }
            if !map.contains_key(&token) {
                break token;
            }
        };
        map.insert(token.clone(), png);
        Ok(token)
    }

    pub fn forget(&self, token: &str) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(token);
    }

    pub fn forget_all(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    pub fn bytes(&self, token: &str) -> Option<Vec<u8>> {
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(token).cloned()
    }
}

/// Encodes RGBA pixels for a still that is shown at once, so speed matters more than file size.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, FfError> {
    if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
        return Err(FfError::invalid("the screen picture is out of range"));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| FfError::invalid("the screen picture is out of range"))?;
    if rgba.len() != expected {
        return Err(FfError::invalid("the screen picture size is wrong"));
    }
    let mut out = Vec::new();
    png::PngEncoder::new_with_quality(&mut out, png::CompressionType::Fast, png::FilterType::NoFilter)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|_| FfError::invalid("the screen picture could not be encoded"))?;
    Ok(out)
}

fn headers() -> tauri::http::response::Builder {
    Response::builder()
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", "default-src 'none'; sandbox")
}

pub fn serve(broker: &Broker, stills: &Stills, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    serve_parts(Some(broker), stills, request)
}

fn unescaped(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn serve_parts(broker: Option<&Broker>, stills: &Stills, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let response = headers();
    let head = request.method() == "HEAD";
    if !head && request.method() != "GET" {
        return response.status(405).body(vec![]).unwrap();
    }
    let raw = request.uri().path().trim_start_matches('/');
    let decoded = unescaped(raw);
    let handle = decoded.as_deref().unwrap_or(raw);
    if let Some(token) = handle.strip_prefix("still/") {
        let Some(data) = stills.bytes(token) else {
            return response.status(404).body(vec![]).unwrap();
        };
        let response = response
            .header("Content-Type", "image/png")
            .header("Content-Length", data.len());
        return if head {
            response.body(vec![]).unwrap()
        } else {
            response.body(data).unwrap()
        };
    }
    let range = requested(&request);
    let Some(part) = broker.and_then(|b| b.preview(handle, range, head)) else {
        return response.status(404).body(vec![]).unwrap();
    };
    let response = response
        .header("Content-Type", part.mime)
        .header("Accept-Ranges", "bytes");
    let Some((a, b)) = part.range else {
        return response
            .status(416)
            .header("Content-Range", format!("bytes */{}", part.size))
            .body(vec![])
            .unwrap();
    };
    if range.is_none() && (head || b + 1 == part.size) {
        return response.header("Content-Length", part.size).body(part.data).unwrap();
    }
    response
        .status(206)
        .header("Content-Range", format!("bytes {a}-{b}/{}", part.size))
        .header("Content-Length", b - a + 1)
        .body(part.data)
        .unwrap()
}

fn requested(request: &Request<Vec<u8>>) -> Option<&str> {
    request.headers().get("range").and_then(|v| v.to_str().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;
    use tauri::http::Request;

    fn get(path: &str) -> Request<Vec<u8>> {
        Request::builder().uri(path).body(vec![]).unwrap()
    }

    #[test]
    fn a_remembered_still_is_served_then_an_old_token_gives_404() {
        let stills = Stills::default();
        let png = encode_png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let token = stills.remember(png.clone()).unwrap();
        assert_eq!(token.len(), 32);
        let ok = serve_parts(None, &stills, get(&format!("/still/{token}")));
        assert_eq!(ok.status(), 200);
        assert_eq!(ok.headers()["content-type"], "image/png");
        assert_eq!(ok.body().as_slice(), png.as_slice());
        stills.forget(&token);
        let old = serve_parts(None, &stills, get(&format!("/still/{token}")));
        assert_eq!(old.status(), 404);
    }

    #[test]
    fn an_encoded_media_handle_is_read_as_the_same_handle() {
        assert_eq!(unescaped("take%2Fabc%2Fpreview").as_deref(), Some("take/abc/preview"));
        assert_eq!(unescaped("take/abc/preview").as_deref(), Some("take/abc/preview"));
        assert_eq!(unescaped("take%2").as_deref(), None);
        assert_eq!(unescaped("take%zz").as_deref(), None);
    }

    #[test]
    fn fast_png_still_is_a_valid_picture() {
        let png = encode_png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!(decoded.dimensions(), (2, 1));
    }
}
