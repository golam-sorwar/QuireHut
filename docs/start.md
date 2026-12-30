# Download and install QuireHut {#install-quirehut}

Free, open-source desktop tools for Windows, macOS and Linux. Choose your system below, verify the download if you wish, and follow the short setup steps.

<Downloads />

## Does this work on my computer? {#compatibility}

Check operating system, processor, installer choice and features that differ by platform before downloading.

<PlatformMatrix />

## First-start warnings

Windows and macOS may warn about an unknown publisher because installers are not code-signed yet. Before you continue, [check the download](#check-the-download) and read the [download safety guide](download-safety.md). Keep your device protections on. Never override a malware or damaged-file alert.

Stop immediately if a checksum does not match, the file came from an unfamiliar site, unexpected prompts appear, or your work or school device policy forbids unsigned software. If installation is blocked or confusing, [report the problem](https://github.com/golam-sorwar/QuireHut/issues/new/choose) using made-up example files only — never private documents.

## Install on Windows

1. Download the 64-bit Windows installer above. The current public release ships one **Full offline** installer (`QuireHut-windows-x64-setup.exe`) that includes everything needed without an internet connection. *(A smaller **Standard** installer that uses existing Microsoft WebView2 is planned from version 1.3.0.)*
2. [Check the file](#check-the-download), then double-click it. If Windows shows an unknown publisher warning, follow the [Windows safety steps](download-safety.md#open-on-windows-smartscreen).
3. Follow the installer and open **QuireHut** from the Start menu.

## Install on macOS

1. Open **Apple menu → About This Mac**. Look for **Chip** (choose **Apple silicon** for M1 or later) or **Processor** (choose **Intel**).
2. [Check the download](#check-the-download), open the disk image and drag **QuireHut** into **Applications**.
3. Open it from **Applications**. If you see an unidentified developer warning, follow the [Mac safety steps](download-safety.md#open-on-macos-sequoia-and-tahoe).

The [Mac terminal installer](https://github.com/golam-sorwar/QuireHut/blob/main/packaging/install-mac.sh) can also choose the disk image and check the download for you. Read the script before running it.

## Install on Linux

All three Linux downloads require a 64-bit Intel or AMD processor (x64).

1. Choose the **Debian package** (`.deb`) for Ubuntu 24.04 or Debian 13 and later, the **AppImage** for other recent Linux distributions, or the **optional graphical setup** (`.tar.gz`, requires GTK 3 and Python 3 with PyGObject). [Check the download](#check-the-download).
2. Open the `.deb` package with your software installer. For an AppImage, open **Properties** and allow the file to run as a program.
3. Launch QuireHut from your applications menu or double-click the AppImage.

Before scanning or recording on Linux, note two optional system requirements: direct hardware scanning uses **SANE**, and screen recording uses the **GStreamer “bad” and “libav”** plug-ins. See [troubleshooting](troubleshooting.md#linux-cannot-open-the-package) if a package or AppImage does not start.

## Check the download

This check confirms that the file arrived exactly as published. It uses a terminal, so ask your IT support if that is new to you.

1. Download [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/latest/download/SHA256SUMS.txt) for the latest release. For an older installer, get the checksum file from [the same release](https://github.com/golam-sorwar/QuireHut/releases).
2. Open a terminal in your downloads folder. Run the command for your system below, replacing the example filename with the exact name of your installer.
3. Compare the full result with the line for that filename in the checksum file. Ignore differences in capitalisation.

**Windows PowerShell**

```powershell
Get-FileHash .\QuireHut-windows-x64-setup.exe -Algorithm SHA256
```

**macOS**

```sh
shasum -a 256 QuireHut-macos-apple-silicon.dmg
```

**Linux**

```sh
sha256sum QuireHut-linux-x64.deb
```

A matching checksum checks consistency with the published file. It cannot establish the publisher's identity. If the values differ or the source is unfamiliar, stop and [report the problem privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new).

## Make a first copy

1. On Home, choose **Open files…** and select a sample PDF.
2. In the editor, choose **Save a copy**. Pick a folder and enter a new filename.
3. Reopen the copy from that folder. Compare it with the original before you share it.

::: tip Where did my file go?
Look in the folder you chose when saving. In tools that show a saved result, use **Show in folder** when available. In the PDF editor, **Undo** (**Ctrl+Z** or **⌘Z**) reverses the last edit in the open document. A copy already on disk stays as you saved it.
:::

![The PDF editor showing a document and the selected paragraph](screenshots/edit-pdf.webp)

To try another task, press **Ctrl+K** or **⌘K** and search for a tool such as **Compress PDF**. See the [features and step-by-step guides](tools.md).

## Update and restart

Save unfinished work. Open **Settings → Updates → Check for updates**. Automatic checks and background downloads start off. Review the release notes before choosing **Install and restart**. You can also [download a new installer](#install-quirehut).

If two copies appear, [check which version you opened](troubleshooting.md). See the [update guide](help.md#updates). Guides on this site clearly mark features that are still in development for the next release.

## Send feedback (no GitHub account needed)

You can email [info@golamsorwar.com](mailto:info@golamsorwar.com) with feedback or questions without creating a GitHub account. Use the copy button above or in the footer if you prefer to paste the address into your mail app.

- **Email (`info@golamsorwar.com`):** feedback, installation help or general questions without a GitHub account.
- **[GitHub Issues](https://github.com/golam-sorwar/QuireHut/issues/new/choose):** repeatable bugs and feature ideas.
- **[GitHub Discussions](https://github.com/golam-sorwar/QuireHut/discussions):** public questions, answers and tips.
- **[Private security advisory](https://github.com/golam-sorwar/QuireHut/security/advisories/new):** suspected security problems, reported privately rather than by public issue or email.

If it helps, you can answer any of these five optional questions:

1. What were you trying to do?
2. Which operating system and QuireHut version did you use?
3. What happened?
4. What did you expect?
5. What would make the experience easier?

Please never send confidential documents, passwords, credentials or sensitive personal information. If a file helps explain a problem, create a small made-up example instead.
