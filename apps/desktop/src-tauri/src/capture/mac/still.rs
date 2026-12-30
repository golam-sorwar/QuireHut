//! Screenshots made through the system's capture tool.
use crate::capture::NativeShotRequest;
use ff_broker::Broker;
use ff_core::FfError;

pub(crate) fn build_macos_screencapture_args(req: &NativeShotRequest, out_path: &std::path::Path) -> Vec<String> {
    let mut args = vec!["-x".to_owned(), "-t".to_owned(), "png".to_owned()];
    if req.include_pointer {
        args.push("-C".to_owned());
    }
    if !req.include_shadow {
        args.push("-o".to_owned());
    }
    if req.delay_seconds > 0 && req.delay_seconds <= 10 && req.mode == "display" {
        args.push("-T".to_owned());
        args.push(req.delay_seconds.to_string());
    }
    match req.mode.as_str() {
        "area" => {
            if let Some(ref r) = req.rect {
                args.push("-R".to_owned());
                args.push(format!("{},{},{},{}", r.x, r.y, r.w.max(1), r.h.max(1)));
            } else {
                args.push("-i".to_owned());
            }
        }
        "window" => {
            args.push("-i".to_owned());
            args.push("-W".to_owned());
        }
        "display" => {
            if let Some(d) = req.display {
                if d >= 1 {
                    args.push("-D".to_owned());
                    args.push(d.to_string());
                }
            }
        }
        _ => {
            args.push("-i".to_owned());
        }
    }
    args.push(out_path.to_string_lossy().into_owned());
    args
}

pub(crate) fn run_macos_screencapture(broker: &Broker, req: &NativeShotRequest) -> Result<serde_json::Value, FfError> {
    let staging = tempfile::Builder::new()
        .prefix("shot-")
        .tempdir_in(broker.capture_staging())?;
    let tmp_path = staging.path().join("screen.png");
    let args = build_macos_screencapture_args(req, &tmp_path);
    let status = std::process::Command::new("/usr/sbin/screencapture")
        .args(&args)
        .status()
        .map_err(|_| FfError::invalid("screencapture unavailable"))?;

    if !tmp_path.is_file() || std::fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(0) == 0 {
        if status.success() || status.code() == Some(1) {
            return Ok(serde_json::Value::Null);
        }
        return Err(FfError::invalid("screen capture failed"));
    }

    broker.import_capture(&tmp_path, "png", req.label.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_screencapture_args_match_selected_mode_and_options() {
        let out = std::path::Path::new("/tmp/test.png");
        let area = NativeShotRequest {
            mode: "area".into(),
            display: None,
            rect: Some(crate::capture::ShotRect {
                x: -100,
                y: 20,
                w: 400,
                h: 300,
            }),
            include_pointer: true,
            include_shadow: false,
            hide_window: true,
            delay_seconds: 0,
            label: None,
        };
        let args = build_macos_screencapture_args(&area, out);
        assert!(args.contains(&"-C".to_owned()));
        assert!(args.contains(&"-o".to_owned()));
        assert!(args.contains(&"-R".to_owned()));
        assert!(args.contains(&"-100,20,400,300".to_owned()));

        let win = NativeShotRequest {
            mode: "window".into(),
            display: None,
            rect: None,
            include_pointer: false,
            include_shadow: true,
            hide_window: true,
            delay_seconds: 0,
            label: None,
        };
        let wargs = build_macos_screencapture_args(&win, out);
        assert!(wargs.contains(&"-i".to_owned()) && wargs.contains(&"-W".to_owned()));
        assert!(!wargs.contains(&"-C".to_owned()) && !wargs.contains(&"-o".to_owned()));
    }
}
