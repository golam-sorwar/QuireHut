//! Uses a decoder the computer already has when the bundled engine can't read a video.
//! No program is ever looked up through the search path, and nothing is sent over the network.
use super::{local_input, Progress, Source};
use ff_core::{FfError, Result};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU32, Ordering},
        OnceLock,
    },
};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn system_ffmpeg() -> Option<PathBuf> {
    let end = std::env::consts::EXE_SUFFIX;
    [
        "/usr/bin",
        "/opt/homebrew/bin",
        "/usr/local/bin",
        r"C:\Program Files\FFmpeg\bin",
    ]
    .into_iter()
    .map(Path::new)
    .map(|dir| dir.join(format!("ffmpeg{end}")))
    .find(|p| p.is_file())
}

fn system_rotation(path: &Path) -> Option<String> {
    let end = std::env::consts::EXE_SUFFIX;
    let bin = [
        "/usr/bin",
        "/opt/homebrew/bin",
        "/usr/local/bin",
        r"C:\Program Files\FFmpeg\bin",
    ]
    .into_iter()
    .map(Path::new)
    .map(|dir| dir.join(format!("ffprobe{end}")))
    .find(|p| p.is_file())?;
    let mut c = Command::new(bin);
    c.env_clear()
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    c.args([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream_tags=rotate:stream_side_data=rotation",
        "-of",
        "default=nw=1:nk=0",
    ]);
    c.arg(std::path::absolute(path).ok()?);
    let out = c.output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    for line in s.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("TAG:rotate=") {
            let v = v.trim();
            if !v.is_empty() && v != "0" {
                return Some(v.to_owned());
            }
        }
        if let Some(v) = line.strip_prefix("rotation=") {
            let v = v.trim();
            if let Ok(n) = v.parse::<f64>() {
                let n = n.round() as i64;
                if n != 0 {
                    return Some(n.to_string());
                }
            }
        }
    }
    None
}

fn system_command() -> Option<Command> {
    let bin = system_ffmpeg()?;
    let mut c = Command::new(bin);
    c.env_clear()
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .args(["-hide_banner", "-v", "error"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.env("SystemRoot", std::env::var_os("SystemRoot").unwrap_or_default())
            .creation_flags(0x0800_0000);
    }
    Some(c)
}

/// Whether the computer's own FFmpeg can decode this codec.
pub fn can_read(codec: &str) -> bool {
    static KNOWN: OnceLock<Vec<String>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let Some(mut c) = system_command() else {
            return vec![];
        };
        let Ok(data) = c.arg("-codecs").output() else {
            return vec![];
        };
        String::from_utf8_lossy(&data.stdout)
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                words.next().filter(|kind| kind.starts_with('D'))?;
                Some(words.next()?.to_owned())
            })
            .collect()
    });
    known.iter().any(|k| k == codec)
}

fn available_bytes(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let c = CString::new(dir.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        let block = if s.f_frsize > 0 {
            s.f_frsize as u64
        } else {
            s.f_bsize as u64
        };
        return Some(s.f_bavail as u64 * block);
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        None
    }
}

fn check_space(source: &Source, to: &Path) -> Result<()> {
    // ProRes 422 is much larger than H.264; ask for a generous margin.
    let need = if source.hdr || source.deep {
        source.bytes.saturating_mul(12).max(256 * 1024 * 1024)
    } else {
        source.bytes.saturating_mul(4).max(128 * 1024 * 1024)
    };
    if let Some(free) = available_bytes(to) {
        if free < need {
            return Err(FfError::invalid(
                "there is not enough free space to make a working copy of this video",
            ));
        }
    }
    Ok(())
}

fn run_prepare(mut cmd: Command, seconds: f64, progress: &Progress<'_>) -> Result<()> {
    progress("preparing", 0, None);
    cmd.args(["-nostdin", "-nostats", "-progress", "pipe:1"]);
    let mut child = cmd.stdout(Stdio::piped()).spawn()?;
    let output = child.stdout.take().ok_or(FfError::WorkerCrashed)?;
    let said = child.stderr.take().map(|e| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = e.take(8 << 20).read_to_end(&mut b);
            String::from_utf8_lossy(&b).into_owned()
        })
    });
    for line in BufReader::new(output).lines() {
        let Ok(line) = line else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(FfError::WorkerCrashed);
        };
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<u64>().ok()) {
            if seconds > 0. {
                let fraction = (us as f64 / (seconds * 1_000_000.)).clamp(0., 1.);
                progress("preparing", (fraction * 1000.) as u32, Some(1000));
            } else {
                progress("preparing", (us / 1_000_000) as u32, None);
            }
        }
    }
    let fine = child.wait()?.success();
    let _said = said.and_then(|t| t.join().ok()).unwrap_or_default();
    if !fine {
        return Err(FfError::invalid(
            "this video could not be prepared for editing on this computer",
        ));
    }
    Ok(())
}

/// Makes a private working copy the bundled engine can read.
pub fn prepare(source: &Source, to: &Path, progress: &Progress<'_>) -> Result<PathBuf> {
    let Some(mut cmd) = system_command() else {
        return Err(FfError::invalid(
            "this video needs a decoder that is not on this computer. Install FFmpeg, or choose Original as the quality",
        ));
    };
    check_space(source, to)?;
    let deep = source.hdr || source.deep;
    let rotation = system_rotation(&source.path);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = if deep {
        format!("prepared-{n}.mov")
    } else {
        format!("prepared-{n}.mp4")
    };
    let out = to.join(name);
    let _ = fs::remove_file(&out);
    cmd.args(["-fflags", "+genpts", "-noautorotate"]);
    local_input(&mut cmd, &source.path)?;
    cmd.args([
        "-copyts",
        "-map",
        "0",
        "-map_metadata",
        "0",
        "-map_metadata:s:v:0",
        "0:s:v:0",
        "-map_chapters",
        "0",
    ]);
    // Keep picture times as they are.
    cmd.args(["-fps_mode", "passthrough"]);
    if deep {
        // ProRes 422 keeps 10-bit and HDR colour without loss of bit depth.
        cmd.args([
            "-c:v",
            "prores_ks",
            "-profile:v",
            "2",
            "-qscale:v",
            "4",
            "-vendor",
            "apl0",
            "-pix_fmt",
            "yuv422p10le",
        ]);
    } else {
        // H.264, visually lossless, preserves times and colours.
        cmd.args([
            "-c:v", "libx264", "-crf", "1", "-preset", "veryfast", "-pix_fmt", "yuv420p",
        ]);
        // Keep colour tags when present.
        if source.hdr {
            cmd.args([
                "-colorspace",
                "bt2020nc",
                "-color_primaries",
                "bt2020",
                "-color_trc",
                "smpte2084",
            ]);
        }
    }
    // Keep sound and subtitles as they are.
    cmd.args(["-c:a", "copy", "-c:s", "copy"]);
    if let Some(r) = rotation {
        cmd.args(["-metadata:s:v:0", &format!("rotate={r}")]);
    }
    if deep {
        cmd.args(["-f", "mov"]);
    } else {
        cmd.args(["-movflags", "+faststart", "-f", "mp4"]);
    }
    cmd.arg(&out);
    match run_prepare(cmd, source.duration, progress) {
        Ok(()) => Ok(out),
        Err(e) => {
            let _ = fs::remove_file(&out);
            Err(e)
        }
    }
}
