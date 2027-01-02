# Video, audio and screen capture

[Features](../tools.md) / **Video, audio & capture** · Windows, macOS & Linux · On this computer

Take screenshots or guided scrolling captures, record walkthrough videos, trim unwanted parts from clips, convert video formats, manage subtitles and extract soundtracks without installing extra media tools.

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

## Video Studio {#video-studio}

<AvailabilityNotice min="1.10.0" />

Choose **Video Studio** on Home and add a clip. Zoom in on the timeline and move the playhead to the first cut. Mark the start and end, or type the times for a precise trim. Use split points to select a section. You can undo an edit without opening the file again.

![Video Studio showing the preview, filmstrip and framing controls](../screenshots/video-studio.webp)

Use **Framing** to choose 16:9, 9:16 or 1:1. When cropping, adjust the horizontal and vertical position to keep the subject in view. **Original** copies the streams. If it would leave out a change, pick an encoding quality to keep the edit. Try a short sample and review what will happen to each track before processing.

## Audio Studio {#audio-studio}

<AvailabilityNotice min="1.10.0" />

Choose **Audio Studio** on Home and open a recording or a video with sound. Zoom into the waveform, mark a range and listen on repeat. Silencing a range preserves its length. Removing it brings everything that follows forward.

![Audio Studio showing a recording, its waveform and sound controls](../screenshots/audio-studio.webp)

Try **Speech** for a voice recording. Reduce steady background noise gently and listen for changes to the voice. The loudness target applies to the whole result. To adjust the gain yourself, turn off loudness adjustment first. Open **Review quiet parts** to choose how much space to leave around words. Check quiet speech before removing a pause.

Choose **Try 5 seconds** and compare the processed sample with the original at a similar listening level. The sample meter shows peaks in this excerpt. A quiet sample cannot rule out clipping elsewhere in a recording.

If you started in **Video Studio** with one sound track, choose **Edit in Audio Studio**. Make your sound changes there and choose **Apply sound to video**. Leave the trim and playback speed unchanged so the sound stays in time. If you changed the video in the meantime, start the sound edit again.

### Keep a project

With one saved source open, choose **Project → Save project**. Give the file a new name ending in `.qhstudio`. To continue, open the unchanged source and choose **Project → Open project**. The project keeps settings and marks. It does not contain the recording or separate album art. Export a copy for playback or sharing.

## Convert, cut and join video or extract audio {#convert-video-or-extract-audio}

- **Tool:** **Video Studio** or **Audio Studio** on Home
- **Supported formats:** MP4, MOV, MKV, WebM, AVI, M4V, MPEG, TS, FLV, GIF, MP3, WAV, FLAC, AIFF, AAC, M4A, OGG and Opus

1. Open **Video Studio** (or **Audio Studio** to pull the soundtrack from a video) and add your file.
2. Mark any unwanted ranges to remove on the timeline, then pick your output format or quality preset under **Save as**.
3. Review the track summary (copied vs converted) and use **Try 5 seconds** to preview quality and estimated size.
4. Choose **Process video** or **Process audio**, save a copy and play it back to confirm audio sync.

Other built-in tools under **Video Tools** and **Audio Tools**: **Split video / Split audio**, **Join videos / Join audio**, **Add sound to a video**, **Subtitles** (SRT/WebVTT/ASS/SSA), **Pictures from a video**, **Watermark video**, **Replace a green screen** and **Repair video or audio**.

**Important limitation:** Videos from newer phones encoded in **HEVC** can be copied with **Original** or have their audio extracted, but cannot be transcoded or trimmed yet.

---

**Related guides:** [Supported video & audio formats](../formats.md#video-and-sound) · [Video limitations](../limitations.md#video-sound-and-recording) · [Full capture manual](../help.md#capture-and-record)
