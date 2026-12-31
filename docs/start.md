# Download and install QuireHut {#install-quirehut}

Choose your computer. After installation, tools work without the internet unless connecting is their purpose.

**[Before upgrading from 1.3.0 or 1.3.1](help.md#browser-and-writing-assistant)**, copy the addresses you need, save drafts and articles as files, then close Browser. Public releases after 1.3.1 disable Browser and Reader Mode on every system.

<Downloads />

## Install steps

### Install on Windows {#install-on-windows}

1. Choose your Windows installer above and [check the file](#check-the-download).
2. Double-click the `.exe` file. If SmartScreen shows an unknown publisher warning, follow the [Windows safety steps](download-safety.md#open-on-windows-smartscreen).
3. Follow setup and open **QuireHut** from the Start menu.

### Install on macOS {#install-on-macos}

1. Check **Apple menu → About This Mac** to pick **Apple silicon** (M1 or later) or **Intel** above.
2. [Check the download](#check-the-download), open the `.dmg` and drag **QuireHut** into **Applications**.
3. Open it from **Applications**. For Gatekeeper warnings, follow the [Mac safety steps](download-safety.md#open-on-macos-sequoia-and-tahoe).

Optional: read the [Mac terminal installer](https://github.com/golam-sorwar/QuireHut/blob/main/packaging/install-mac.sh) before running it if you prefer a scripted install.

### Install on Linux {#install-on-linux}

1. Pick `.deb` (Ubuntu 24.04+ / Debian 13+), **AppImage** (other recent x64 distributions) or the optional graphical `.tar.gz` setup above, and [check the download](#check-the-download).
2. Install `.deb` with your package installer, or allow execution in **Properties** for the AppImage.
3. Optional hardware tools on Linux: direct scanning uses **SANE** and screen recording uses **GStreamer “bad” and “libav”** plug-ins. See [Linux troubleshooting](troubleshooting.md#linux-cannot-open-the-package).

## Does this work on my computer? {#compatibility}

<PlatformMatrix />

## First-start warnings {#first-start-warnings}

Installers are not code-signed yet, so Windows and macOS may show an unknown publisher warning. Keep device protections on, verify the official GitHub source and checksum, and read the [download safety guide](download-safety.md). Stop immediately on a checksum mismatch, unfamiliar download site or malware alert.

## Check the download {#check-the-download}

Download [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/latest/download/SHA256SUMS.txt) (or from the [matching release](https://github.com/golam-sorwar/QuireHut/releases)), open a terminal in your downloads folder and compare the full output with the matching filename:

```powershell
# Windows PowerShell
Get-FileHash .\QuireHut-windows-x64-setup.exe -Algorithm SHA256
```

```sh
# macOS
shasum -a 256 QuireHut-macos-apple-silicon.dmg

# Linux
sha256sum QuireHut-linux-x64.deb
```

If the checksum differs, stop and [report it privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new).

## Make a first copy {#make-a-first-copy}

1. On Home, choose **Open files…** and select a sample PDF.
2. Make a small edit, choose **Save a copy**, pick a folder and reopen the copy to check it.
3. Press **Ctrl+K** (**⌘K** on Mac) to jump to another tool such as **Compress PDF**. See [Features](tools.md).

## Update and restart {#update-and-restart}

Open **Settings → Updates → Check for updates**. Automatic checks and background downloads start off. Review release notes before choosing **Install and restart**. [Full update guide](help.md#updates) · [What’s new](whats-new.md)

## Send feedback (no GitHub account needed) {#send-feedback-no-github-account-needed}

Email [info@golamsorwar.com](mailto:info@golamsorwar.com), open a [GitHub Issue](https://github.com/golam-sorwar/QuireHut/issues/new/choose), join [GitHub Discussions](https://github.com/golam-sorwar/QuireHut/discussions), or use [private security reporting](https://github.com/golam-sorwar/QuireHut/security/advisories/new). Share made-up example files only — never private documents or credentials.
