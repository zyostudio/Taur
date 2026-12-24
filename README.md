# Taur for Windows

Taur is a lightweight Windows desktop application for microphone recording and system voice playback. It works locally for recording and history without an account, API key, or internet connection.

[Download Taur v0.1.0 for Windows x64](https://github.com/zyostudio/Taur/releases/download/v0.1.0/Taur_0.1.0_x64-setup.exe) · [Release notes](https://github.com/zyostudio/Taur/releases/tag/v0.1.0)

## Features

- Detect and select Windows microphones
- Start, pause, resume, and stop recording
- Live input level and recording timer
- 16-bit PCM WAV recording
- SQLite recording history with persistence
- Playback, rename, search, and safe delete
- Browser-based text-to-speech using voices installed by Windows
- Official Taur branding

Taur does not provide AI transcription, AI providers, AI models, or system-wide dictation.

## System requirements

- Windows 10 or Windows 11, 64-bit
- A working microphone and Windows microphone permission
- Microsoft Edge WebView2 Runtime

## Installation

1. [Download `Taur_0.1.0_x64-setup.exe`](https://github.com/zyostudio/Taur/releases/download/v0.1.0/Taur_0.1.0_x64-setup.exe).
2. Run the installer.
3. Launch Taur from the Start menu.
4. Open **Recorder**, choose a microphone, and select the record button.

The `taur.exe` was verified launching with `WebView2Loader.dll` beside it. It is not a single-file portable build, and portable use outside this setup is not guaranteed. WebView2 Runtime is also required.

## Recording and playback

Recordings are saved in the application data directory under `recordings` and represented in a local SQLite database. Taur does not require network access for this workflow.

If a recording file is missing or was moved outside Taur's recordings directory, playback reports an error and history remains available.

## Text-to-speech

The Text to Speech page uses the voices registered with Windows through the browser speech engine. Voice availability and offline behavior depend on the selected Windows voice.

## Uninstallation

Run Taur's uninstaller from Windows Settings or the application installation directory. Uninstalling the app removes the executable and companion runtime files, but it does not promise to erase user recordings; recording data remains in the Windows application-data location unless manually removed.

## Troubleshooting

- **No microphone detected:** confirm Windows Privacy & security microphone access and reconnect or re-enable the device.
- **Permission denied:** allow microphone access for Taur and restart the application.
- **No audio captured:** choose another microphone, confirm Windows input volume, and stop the existing recording before starting another.
- **Missing recording:** verify that the WAV file was not moved or deleted.
- **App will not start:** install or repair Microsoft Edge WebView2 Runtime.

## Development

```powershell
npm install
npm run tauri:dev
```

## Production build

```powershell
npm run build
npm run tauri:build -- --bundles nsis
```

Linux builds are **Coming Soon** and are not part of this Windows release.
