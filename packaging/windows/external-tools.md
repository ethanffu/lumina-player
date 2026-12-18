# Optional external tools on Windows: ffmpeg and yt-dlp (draft notes)

Status: **DRAFT / UNVERIFIED ON WINDOWS.** No downloads, installers, bundled binaries or release
steps are included. Provision these tools manually on the Windows runner/device and verify the
behaviors below.

## ffmpeg

- **What uses it:** clip/GIF/WebP export, contact-sheet generation, embedded subtitle extraction,
  and the ffmpeg fast path for background video probing (`VideoProbeWorker` falls back to headless
  libmpv when ffmpeg is absent). Playback itself uses libmpv and works without ffmpeg.
- **How the app finds it:** `lumina-core::export::detect_ffmpeg_binary` prefers the explicit
  `[export] ffmpeg_path` value from `config.toml`, otherwise searches `PATH` for `ffmpeg` /
  `ffmpeg.exe` (the Windows branch also accepts `.exe`). It does not search an app-relative
  `tools/` directory in the current code.
- **Manual provisioning (out of tree, pinned + hash-verified):**
  1. Obtain a pinned Windows x64 static ffmpeg build from an upstream provider you trust
     (for example a gyan.dev or BtbN release archive). Record the exact version and SHA-256.
  2. Verify and extract it to a stable path, e.g. `C:\tools\ffmpeg\bin\ffmpeg.exe`:
     ```powershell
     Get-FileHash .\ffmpeg-release-essentials.zip -Algorithm SHA256
     Expand-Archive .\ffmpeg-release-essentials.zip -DestinationPath C:\tools\ffmpeg
     ```
  3. Either add `C:\tools\ffmpeg\bin` to `PATH`, or configure an explicit path in `config.toml`:
     ```toml
     [export]
     ffmpeg_path = "C:\\tools\\ffmpeg\\bin\\ffmpeg.exe"
     ```
     The config directory on Windows is resolved by `directories::BaseDirs` (normally
     `%APPDATA%\lumina-player\config.toml`, or the `LUMINA_CONFIG_DIR` override); verify the exact
     path on the Windows device before editing.
- **Feature checks on Windows:** `ffmpeg -hide_banner -encoders` should list `libx264` for the
  clip-export path (the H.264 fixture/export tests likewise need `libx264`), and FFmpeg builds used
  for subtitle burn-in need `libass` support. If a build lacks these, prefer an explicit path to a
  full build.
- **Packaging policy for this draft:** not bundled in the portable zip, NSIS installer or WiX
  MSI. If a future approved release bundles ffmpeg, pin the exact build/hash, include its license
  notices, and add an app-relative lookup via a Compass-owned core change before promising a
  bundled experience.

## yt-dlp

- **What uses it:** streaming-site resolution (`ytdl_enabled` in `[network]`, Open URL quality
  presets and playlist resolution). Direct HTTP/HLS playback works without it.
- **How the app finds it:** `lumina-core::stream::detect_ytdl_binary` prefers the explicit
  `[network] ytdl_path` value from `config.toml`, otherwise searches `PATH` for `yt-dlp` /
  `youtube-dl` (including `.exe` variants on Windows). A configured non-empty path that does not
  exist returns not found rather than falling back to PATH.
- **Manual provisioning (out of tree, pinned + hash-verified):**
  1. Obtain a pinned `yt-dlp.exe` standalone release manually from upstream. Record version and
     SHA-256.
  2. Verify and place it at a stable path such as `C:\tools\yt-dlp.exe`:
     ```powershell
     Get-FileHash .\yt-dlp.exe -Algorithm SHA256
     ```
  3. Either add `C:\tools` to `PATH`, or set:
     ```toml
     [network]
     ytdl_enabled = true
     ytdl_path = "C:\\tools\\yt-dlp.exe"
     ```
     A bare filename such as `yt-dlp.exe` is also looked up on `PATH`.
- **ffmpeg interaction:** yt-dlp may use ffmpeg for merging separate video/audio streams depending
  on the selected format/quality; install ffmpeg on `PATH` when testing merged stream downloads.
- **Packaging policy for this draft:** not bundled. `yt-dlp` updates frequently and is
  user-provisioned unless a future approved release policy says otherwise.
