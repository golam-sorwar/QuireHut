//! Uses a decoder the computer already has when the bundled engine can't read a video.
//! On macOS this uses AVFoundation, so it works in the worker's sandbox without a system FFmpeg.
//! No program is ever looked up through the search path, and nothing is sent over the network.
use super::{local_input, Kind, Progress, Source};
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

#[cfg(any(target_os = "macos", windows, test))]
fn is_hevc_codec(codec: &str) -> bool {
    matches!(codec, "hevc" | "h265")
}

fn space_needed_bytes(source_bytes: u64, hdr: bool, deep: bool) -> u64 {
    if hdr || deep {
        source_bytes.saturating_mul(12).max(256 * 1024 * 1024)
    } else {
        source_bytes.saturating_mul(4).max(128 * 1024 * 1024)
    }
}

fn progress_permille(out_time_us: u64, duration_seconds: f64) -> Option<u32> {
    if duration_seconds > 0. {
        let fraction = (out_time_us as f64 / (duration_seconds * 1_000_000.)).clamp(0., 1.);
        Some((fraction * 1000.) as u32)
    } else {
        None
    }
}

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
    local_input(&mut c, path).ok()?;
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

fn ffmpeg_can_read(codec: &str) -> bool {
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

/// Whether the computer's own decoder can read this codec.
pub fn can_read(codec: &str) -> bool {
    #[cfg(target_os = "macos")]
    if macos::can_read(codec) {
        return true;
    }
    #[cfg(windows)]
    if windows_mf::can_read(codec) {
        return true;
    }
    ffmpeg_can_read(codec)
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
        Some(s.f_bavail as u64 * block)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let path: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut available = 0u64;
        // SAFETY: `path` is null-terminated and `available` lives for the duration of the call.
        unsafe { GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut available), None, None) }
            .ok()
            .map(|()| available)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = dir;
        None
    }
}

fn check_space(source: &Source, to: &Path) -> Result<()> {
    // ProRes 422 is much larger than H.264; ask for a generous margin.
    let need = space_needed_bytes(source.bytes, source.hdr, source.deep);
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
            if let Some(p) = progress_permille(us, seconds) {
                progress("preparing", p, Some(1000));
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

fn prepare_with_ffmpeg(source: &Source, to: &Path, progress: &Progress<'_>) -> Result<PathBuf> {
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
    cmd.args(["-xerror", "-fflags", "+genpts", "-noautorotate"]);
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

/// A longer audio track can hide an incomplete picture in the container duration.
pub(super) fn video_duration(path: &Path) -> Result<Option<f64>> {
    let mut cmd = super::engine("ffprobe")?;
    cmd.args([
        "-select_streams",
        "V:0",
        "-show_entries",
        "stream=duration",
        "-of",
        "csv=p=0",
    ]);
    local_input(&mut cmd, path)?;
    let output = cmd.output()?;
    if !output.status.success() {
        return Err(FfError::verify("could not check the video duration"));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split([',', '\n', '\r'])
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|t| t.is_finite() && *t > 0.))
}

fn checked(source: &Source, path: &Path) -> Result<()> {
    let made = Source::read(path)?;
    let slack = if source.fps > 0. {
        (1. / source.fps).clamp(0.05, 0.5)
    } else {
        0.1
    };
    if (made.width, made.height) != (source.width, source.height)
        || [Kind::Video, Kind::Audio, Kind::Text, Kind::Cover]
            .iter()
            .any(|&kind| source.count(kind) != made.count(kind))
        || source.chapters.len() != made.chapters.len()
        || source.duration > made.duration + slack
    {
        return Err(FfError::verify(
            "the working copy changed the picture size or lost tracks, chapters or part of the video",
        ));
    }
    if let Some(duration) = video_duration(&source.path)? {
        if video_duration(path)?.is_none_or(|t| t + slack < duration) {
            return Err(FfError::verify("the working copy lost part of the video"));
        }
    }
    Ok(())
}

/// Native decoders supply the picture only. Keep the original sound, text and
/// chapters together so track selections still refer to the same material.
#[cfg(any(target_os = "macos", windows))]
fn with_tracks(source: &Source, video: PathBuf, progress: &Progress<'_>) -> Result<PathBuf> {
    if source.tracks.len() == 1 && source.chapters.is_empty() {
        return Ok(video);
    }
    let (mux, ext) = if source.exact {
        ("mov", "tracks.mov")
    } else {
        ("matroska", "tracks.mkv")
    };
    let path = video.with_extension(ext);
    let result = (|| {
        let mut cmd = super::ffmpeg()?;
        local_input(&mut cmd, &video)?;
        local_input(&mut cmd, &source.path)?;
        cmd.args(["-copyts", "-map", "0:V:0"]);
        for t in &source.tracks {
            if !matches!((t.kind, t.nth), (Kind::Other, _) | (Kind::Video, 0)) {
                cmd.arg("-map").arg(format!("1:{}", t.index));
            }
        }
        cmd.args([
            "-map_metadata",
            "1",
            "-map_chapters",
            "1",
            "-c",
            "copy",
            "-n",
            "-f",
            mux,
        ])
        .arg(&path);
        if !super::execute(cmd, "preparing", source.duration, progress)? {
            return Err(FfError::verify("the working copy could not keep the original tracks"));
        }
        Ok(path.clone())
    })();
    let _ = fs::remove_file(video);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn working_copy(source: &Source, to: &Path, progress: &Progress<'_>) -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    if macos::can_read(source.codec()) {
        if let Ok(path) = macos::prepare(source, to, progress) {
            return with_tracks(source, path, progress);
        }
    }
    #[cfg(windows)]
    if windows_mf::can_read(source.codec()) {
        match windows_mf::prepare(source, to, progress) {
            Ok(path) => return with_tracks(source, path, progress),
            Err(FfError::SystemDecoderMissing) => return Err(FfError::SystemDecoderMissing),
            Err(e) if source.hdr || source.deep => return Err(e),
            Err(_) => {
                // Fall back to a system FFmpeg copy when Media Foundation can't make one.
            }
        }
    }
    prepare_with_ffmpeg(source, to, progress)
}

/// Makes a private working copy the bundled engine can read.
pub fn prepare(source: &Source, to: &Path, progress: &Progress<'_>) -> Result<PathBuf> {
    let path = working_copy(source, to, progress)?;
    checked(source, &path).inspect_err(|_| {
        let _ = fs::remove_file(&path);
    })?;
    Ok(path)
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use objc2::rc::Retained;
    use objc2_av_foundation::{
        AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetWriter, AVAssetWriterInput,
        AVAssetWriterStatus, AVFileTypeMPEG4, AVFileTypeQuickTimeMovie, AVMediaTypeVideo, AVURLAsset, AVVideoCodecKey,
        AVVideoCodecTypeAppleProRes422, AVVideoCodecTypeH264, AVVideoHeightKey, AVVideoWidthKey,
    };
    use objc2_core_media::CMTime;
    use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

    pub fn can_read(codec: &str) -> bool {
        super::is_hevc_codec(codec)
    }

    fn err() -> FfError {
        FfError::invalid("this video could not be prepared for editing on this computer")
    }

    fn seconds(t: CMTime) -> f64 {
        if t.timescale == 0 {
            0.0
        } else {
            t.value as f64 / t.timescale as f64
        }
    }

    fn ns(path: &Path) -> Result<Retained<NSString>> {
        let s = path
            .to_str()
            .ok_or_else(|| FfError::invalid("this file name could not be read"))?;
        Ok(NSString::from_str(s))
    }

    #[allow(deprecated)]
    pub fn prepare(source: &Source, to: &Path, progress: &Progress<'_>) -> Result<PathBuf> {
        check_space(source, to)?;
        let deep = source.hdr || source.deep;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = if deep {
            format!("prepared-{n}.mov")
        } else {
            format!("prepared-{n}.mp4")
        };
        let out = to.join(name);
        let _ = fs::remove_file(&out);

        progress("preparing", 0, None);
        unsafe {
            let in_path = ns(&source.path)?;
            let url = NSURL::fileURLWithPath(&in_path);
            let asset = AVURLAsset::URLAssetWithURL_options(&url, None);

            let video_type = AVMediaTypeVideo.ok_or_else(err)?;
            let video_tracks = asset.tracksWithMediaType(video_type);
            let video_track = video_tracks
                .firstObject()
                .ok_or_else(|| FfError::invalid("no video track"))?;

            let out_path = ns(&out)?;
            let out_url = NSURL::fileURLWithPath(&out_path);
            let file_type = if deep {
                AVFileTypeQuickTimeMovie.ok_or_else(err)?
            } else {
                AVFileTypeMPEG4.ok_or_else(err)?
            };
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&out_url, file_type).map_err(|_| {
                let _ = fs::remove_file(&out);
                FfError::invalid("writer create failed")
            })?;

            // Decoded frames in, encoded working copy out.
            let pixel_key = NSString::from_str("PixelFormatType");
            let pixel_format: u32 = if deep { 2016686640 } else { 875704438 }; // 10-bit 4:2:0 or 8-bit 4:2:0
            let pixel_val = NSNumber::new_u32(pixel_format);
            let v_out_keys = [&*pixel_key];
            let v_out_vals = [&*pixel_val as &objc2::runtime::AnyObject];
            let video_out = NSDictionary::<NSString, objc2::runtime::AnyObject>::from_slices(&v_out_keys, &v_out_vals);
            let reader_video = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                &video_track,
                Some(&video_out),
            );

            let codec_key = AVVideoCodecKey.ok_or_else(err).inspect_err(|_| {
                let _ = fs::remove_file(&out);
            })?;
            let width_key = AVVideoWidthKey.ok_or_else(err).inspect_err(|_| {
                let _ = fs::remove_file(&out);
            })?;
            let height_key = AVVideoHeightKey.ok_or_else(err).inspect_err(|_| {
                let _ = fs::remove_file(&out);
            })?;
            // The track transform below turns the encoded dimensions into display dimensions.
            let natural = video_track.naturalSize();
            let width = NSNumber::new_f64(natural.width);
            let height = NSNumber::new_f64(natural.height);
            let codec = if deep {
                AVVideoCodecTypeAppleProRes422.ok_or_else(err)?
            } else {
                AVVideoCodecTypeH264.ok_or_else(err)?
            };
            let keys = [codec_key, width_key, height_key];
            let values: [&objc2::runtime::AnyObject; 3] = [
                codec as &objc2::runtime::AnyObject,
                &*width as &objc2::runtime::AnyObject,
                &*height as &objc2::runtime::AnyObject,
            ];
            let settings = NSDictionary::<NSString, objc2::runtime::AnyObject>::from_slices(&keys, &values);
            let writer_video =
                AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(video_type, Some(&settings));
            writer_video.setExpectsMediaDataInRealTime(false);
            // Keep the picture turned the same way.
            writer_video.setTransform(video_track.preferredTransform());

            let reader = AVAssetReader::assetReaderWithAsset_error(&asset).map_err(|_| {
                let _ = fs::remove_file(&out);
                err()
            })?;
            if !reader.canAddOutput(&reader_video) || !writer.canAddInput(&writer_video) {
                let _ = fs::remove_file(&out);
                return Err(FfError::invalid("cannot add video"));
            }
            reader.addOutput(&reader_video);
            writer.addInput(&writer_video);

            if !writer.startWriting() {
                let _ = fs::remove_file(&out);
                return Err(FfError::invalid("startWriting failed"));
            }
            writer.startSessionAtSourceTime(CMTime::new(0, 1));
            if !reader.startReading() {
                writer.cancelWriting();
                let _ = fs::remove_file(&out);
                return Err(FfError::invalid("startReading failed"));
            }

            let mut last = 0u32;
            while reader.status() == AVAssetReaderStatus::Reading {
                if !writer_video.isReadyForMoreMediaData() {
                    if writer.status() != AVAssetWriterStatus::Writing {
                        reader.cancelReading();
                        let _ = fs::remove_file(&out);
                        return Err(err());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    continue;
                }
                let Some(sample) = reader_video.copyNextSampleBuffer() else {
                    break;
                };
                let t = seconds(sample.presentation_time_stamp());
                if source.duration > 0.0 {
                    let p = ((t / source.duration).clamp(0.0, 1.0) * 1000.0) as u32;
                    if p != last {
                        last = p;
                        progress("preparing", p, Some(1000));
                    }
                }
                if !writer_video.appendSampleBuffer(&sample) {
                    reader.cancelReading();
                    writer.cancelWriting();
                    let _ = fs::remove_file(&out);
                    return Err(FfError::invalid("append video failed"));
                }
            }
            if reader.status() != AVAssetReaderStatus::Completed {
                writer.cancelWriting();
                let _ = fs::remove_file(&out);
                return Err(FfError::damaged("the video could not be read to the end"));
            }
            writer_video.markAsFinished();
            // Drain status.
            let ok = writer.finishWriting();
            if !ok || writer.status() != AVAssetWriterStatus::Completed {
                let _ = fs::remove_file(&out);
                return Err(FfError::invalid("finishWriting failed"));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::{is_hevc_codec, progress_permille, space_needed_bytes};

    #[test]
    fn hevc_codec_choice() {
        assert!(is_hevc_codec("hevc"));
        assert!(is_hevc_codec("h265"));
        assert!(!is_hevc_codec("h264"));
        assert!(!is_hevc_codec("av1"));
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn decoder_choice_accepts_hevc() {
        assert!(super::can_read("hevc"));
        assert!(super::can_read("h265"));
    }

    #[test]
    fn space_needed_uses_margin_for_deep_video() {
        assert_eq!(space_needed_bytes(10, false, false), 128 * 1024 * 1024);
        assert_eq!(space_needed_bytes(100 * 1024 * 1024, false, false), 400 * 1024 * 1024);
        assert_eq!(space_needed_bytes(100 * 1024 * 1024, true, false), 1200 * 1024 * 1024);
        assert_eq!(space_needed_bytes(100 * 1024 * 1024, false, true), 1200 * 1024 * 1024);
    }

    #[test]
    fn progress_permille_from_times() {
        assert_eq!(progress_permille(0, 10.0), Some(0));
        assert_eq!(progress_permille(5_000_000, 10.0), Some(500));
        assert_eq!(progress_permille(20_000_000, 10.0), Some(1000));
        assert_eq!(progress_permille(1_000_000, 0.0), None);
    }
}

#[cfg(windows)]
mod windows_mf {
    use super::*;
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    pub fn can_read(codec: &str) -> bool {
        is_hevc_codec(codec)
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn to_wide(path: &Path) -> Result<Vec<u16>> {
        let s = path
            .to_str()
            .ok_or_else(|| FfError::invalid("this file name could not be read"))?;
        Ok(wide(s))
    }

    fn is_missing_hevc_decoder(e: &windows::core::Error, codec: &str) -> bool {
        if !is_hevc_codec(codec) {
            return false;
        }
        let h = e.code();
        h == MF_E_UNSUPPORTED_BYTESTREAM_TYPE
            || h == MF_E_TOPO_CODEC_NOT_FOUND
            || h == MF_E_INVALIDMEDIATYPE
            || h == windows::Win32::Foundation::E_NOTIMPL
    }

    fn map_err(e: windows::core::Error, codec: &str) -> FfError {
        if is_missing_hevc_decoder(&e, codec) {
            FfError::SystemDecoderMissing
        } else {
            FfError::invalid("this video could not be prepared for editing on this computer")
        }
    }

    fn pack_u64(hi: u32, lo: u32) -> u64 {
        ((hi as u64) << 32) | lo as u64
    }

    fn unpack_u64(v: u64) -> (u32, u32) {
        ((v >> 32) as u32, v as u32)
    }

    fn video_bitrate(width: u32, height: u32, fps: f64) -> u32 {
        let rate = if fps > 0.0 && fps.is_finite() { fps } else { 30.0 };
        let bits = (width as f64) * (height as f64) * rate * 0.2;
        bits.round().clamp(12_000_000.0, 120_000_000.0) as u32
    }

    unsafe fn set_attr_size(attrs: &IMFAttributes, key: *const GUID, w: u32, h: u32) -> windows::core::Result<()> {
        attrs.SetUINT64(key, pack_u64(w, h))
    }

    unsafe fn set_attr_ratio(attrs: &IMFAttributes, key: *const GUID, num: u32, den: u32) -> windows::core::Result<()> {
        attrs.SetUINT64(key, pack_u64(num, den))
    }

    unsafe fn make_video_output_type(
        width: u32,
        height: u32,
        fps_num: u32,
        fps_den: u32,
        fps: f64,
        rotation: Option<u32>,
    ) -> windows::core::Result<IMFMediaType> {
        let ty: IMFMediaType = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        ty.SetUINT32(&MF_MT_AVG_BITRATE, video_bitrate(width, height, fps))?;
        ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        set_attr_size(&ty, &MF_MT_FRAME_SIZE, width.max(2), height.max(2))?;
        set_attr_ratio(&ty, &MF_MT_FRAME_RATE, fps_num.max(1), fps_den.max(1))?;
        set_attr_ratio(&ty, &MF_MT_PIXEL_ASPECT_RATIO, 1, 1)?;
        if let Some(deg) = rotation {
            ty.SetUINT32(&MF_MT_VIDEO_ROTATION, deg)?;
        }
        Ok(ty)
    }

    unsafe fn make_video_input_type(
        width: u32,
        height: u32,
        fps_num: u32,
        fps_den: u32,
    ) -> windows::core::Result<IMFMediaType> {
        let ty: IMFMediaType = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        set_attr_size(&ty, &MF_MT_FRAME_SIZE, width.max(2), height.max(2))?;
        set_attr_ratio(&ty, &MF_MT_FRAME_RATE, fps_num.max(1), fps_den.max(1))?;
        set_attr_ratio(&ty, &MF_MT_PIXEL_ASPECT_RATIO, 1, 1)?;
        Ok(ty)
    }

    fn frame_rate(source: &Source) -> (u32, u32) {
        let fps = source.fps;
        if fps > 0.0 && fps.is_finite() {
            let den = 1001u32;
            let num = (fps * den as f64).round().max(1.0) as u32;
            (num, den)
        } else {
            (30, 1)
        }
    }

    pub fn prepare(source: &Source, to: &Path, progress: &Progress<'_>) -> Result<PathBuf> {
        if source.hdr || source.deep {
            return Err(FfError::invalid(
                "This HDR video can’t be converted on Windows yet. Choose Original as the quality.",
            ));
        }
        check_space(source, to)?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let out = to.join(format!("prepared-{n}.mp4"));
        let _ = fs::remove_file(&out);
        progress("preparing", 0, None);
        let codec = source.codec().to_owned();

        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_err() {
            return Err(FfError::invalid(
                "this video could not be prepared for editing on this computer",
            ));
        }
        struct ComGuard;
        impl Drop for ComGuard {
            fn drop(&mut self) {
                unsafe { CoUninitialize() }
            }
        }
        let _com = ComGuard;

        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).map_err(|e| map_err(e, &codec))?;
            struct MfGuard;
            impl Drop for MfGuard {
                fn drop(&mut self) {
                    unsafe {
                        let _ = MFShutdown();
                    }
                }
            }
            let _mf = MfGuard;

            let in_path = to_wide(&source.path)?;
            let out_path = to_wide(&out)?;

            let mut reader_attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut reader_attrs, 1).map_err(|e| map_err(e, &codec))?;
            let reader_attrs = reader_attrs
                .ok_or_else(|| FfError::invalid("this video could not be prepared for editing on this computer"))?;
            reader_attrs
                .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                .map_err(|e| map_err(e, &codec))?;
            let reader: IMFSourceReader = MFCreateSourceReaderFromURL(PCWSTR(in_path.as_ptr()), Some(&reader_attrs))
                .map_err(|e| map_err(e, &codec))?;

            // Leave no unread sound samples queued while reading only the picture.
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(|e| map_err(e, &codec))?;
            reader
                .SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true)
                .map_err(|e| map_err(e, &codec))?;
            let native_video = reader
                .GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0)
                .ok();
            let rotation = native_video
                .as_ref()
                .and_then(|native| native.GetUINT32(&MF_MT_VIDEO_ROTATION).ok())
                .filter(|&deg| matches!(deg, 90 | 180 | 270));
            let (width, height) = native_video
                .as_ref()
                .and_then(|native| native.GetUINT64(&MF_MT_FRAME_SIZE).ok())
                .map(unpack_u64)
                .filter(|&(w, h)| w > 0 && h > 0)
                .unwrap_or({
                    if matches!(rotation, Some(90 | 270)) {
                        (source.height as u32, source.width as u32)
                    } else {
                        (source.width as u32, source.height as u32)
                    }
                });

            let (fps_num, fps_den) = frame_rate(source);
            let v_in = make_video_input_type(width, height, fps_num, fps_den).map_err(|e| map_err(e, &codec))?;
            reader
                .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &v_in)
                .map_err(|e| map_err(e, &codec))?;

            let writer: IMFSinkWriter =
                MFCreateSinkWriterFromURL(PCWSTR(out_path.as_ptr()), None, None).map_err(|e| {
                    let _ = fs::remove_file(&out);
                    map_err(e, &codec)
                })?;

            let v_out = make_video_output_type(width, height, fps_num, fps_den, source.fps, rotation).map_err(|e| {
                let _ = fs::remove_file(&out);
                map_err(e, &codec)
            })?;
            let v_stream = writer.AddStream(&v_out).map_err(|e| {
                let _ = fs::remove_file(&out);
                map_err(e, &codec)
            })?;
            writer.SetInputMediaType(v_stream, &v_in, None).map_err(|e| {
                let _ = fs::remove_file(&out);
                map_err(e, &codec)
            })?;

            writer.BeginWriting().map_err(|e| {
                let _ = fs::remove_file(&out);
                map_err(e, &codec)
            })?;

            loop {
                let mut flags: u32 = 0;
                let mut timestamp: i64 = 0;
                let mut sample: Option<IMFSample> = None;
                reader
                    .ReadSample(
                        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut timestamp),
                        Some(&mut sample),
                    )
                    .map_err(|e| {
                        let _ = writer.Finalize();
                        let _ = fs::remove_file(&out);
                        map_err(e, &codec)
                    })?;

                if (flags as i32 & MF_SOURCE_READERF_ERROR.0) != 0 {
                    let _ = fs::remove_file(&out);
                    return Err(FfError::damaged("the video could not be read to the end"));
                }
                if let Some(s) = sample {
                    // Media Foundation timestamps are in 100 ns units; progress expects microseconds.
                    if let Some(p) = progress_permille(timestamp.max(0) as u64 / 10, source.duration) {
                        progress("preparing", p, Some(1000));
                    }
                    writer.WriteSample(v_stream, &s).map_err(|e| {
                        let _ = writer.Finalize();
                        let _ = fs::remove_file(&out);
                        map_err(e, &codec)
                    })?;
                }
                if (flags as i32 & MF_SOURCE_READERF_ENDOFSTREAM.0) != 0 {
                    break;
                }
            }

            writer.Finalize().map_err(|e| {
                let _ = fs::remove_file(&out);
                map_err(e, &codec)
            })?;
        }

        Ok(out)
    }
}
