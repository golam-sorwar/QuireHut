# Video, audio and screen capture

[Features](../tools.md) / **Video, audio & capture** · Windows, macOS & Linux · 100% offline

Take screenshots or guided scrolling captures, record walkthrough videos, trim unwanted parts from clips, convert video formats, manage subtitles and extract soundtracks locally without installing extra media tools.

![Captures of a made-up garden shop with one picture chosen](../screenshots/capture.webp)

## Capture screenshots and record your screen {#capture-screenshots-and-record-your-screen}

- **Tool:** **All tools → Capture and record**
- **Outputs:** PNG, JPG or WebP screenshots; screen recordings that are saved piece by piece

1. Open **Capture and record**. For a still image, choose **Take a screen picture** (Area, Window, Display or **Guided scrolling capture** for tall pages). On a Mac you select an area directly on the screen, or on a still picture of it with **Capture → Capture area**. On Windows and Linux you pick a window or screen first, then cut out the area.
2. For video, turn on **Record the microphone** if you want narration, pick a preset and choose **Start recording**.
3. Make a short 5-second test first. Recordings are saved as MP4 where your system allows it, otherwise as WebM. Use **Pause**, **Mute mic** or **Stop** from the recording bar.
4. Wait for saving to finish, play back your test to check framing and sound, then save a copy.

### Platform recording differences {#platform-recording-differences}

| Capability | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Screenshots & scrolling capture | Supported | Native live Area, Window & Display capture, and the screen overlay | Supported via desktop portal |
| Screen recording + microphone | Supported | Supported (grant Screen & Microphone in **System Settings → Privacy & Security**) | Requires **GStreamer “bad” and “libav”** plug-ins + screen sharing; run **Repair video or audio** before editing |
| Record computer sound / region only | Offered in Windows builds *(untested on real Windows hardware)* | **Not available** | **Not available** |

## Convert, cut and join video or extract audio {#convert-video-or-extract-audio}

- **Tool:** **All tools → Video Tools → Convert and compress video** or **Audio Tools → Convert and extract audio**
- **Supported formats:** MP4, MOV, MKV, WebM, AVI, M4V, MPEG, TS, FLV, GIF, MP3, WAV, FLAC, AIFF, AAC, M4A, OGG and Opus

1. Open **Convert and compress video** (or **Convert and extract audio** to pull the soundtrack from a video) and add your file.
2. Mark any unwanted ranges to remove on the timeline, then pick your output format or quality preset under **Save as**.
3. Review the track summary (copied vs converted) and use **Try 5 seconds** to preview quality and estimated size.
4. Choose **Process video** or **Process audio**, save a copy and play it back to confirm audio sync.

Other built-in tools under **Video Tools** and **Audio Tools**: **Split video / Split audio**, **Join videos / Join audio**, **Add sound to a video**, **Subtitles** (SRT/WebVTT/ASS/SSA), **Pictures from a video**, **Watermark video**, **Replace a green screen** and **Repair video or audio**.

**Important limitation:** Videos from newer phones encoded in **HEVC** can be copied with **Original** or have their audio extracted, but cannot be transcoded or trimmed yet.

---

**Related guides:** [Supported video & audio formats](../formats.md#video-and-sound) · [Video limitations](../limitations.md#video-sound-and-recording) · [Full capture manual](../help.md#capture-and-record)
