# Taur

Taur is a Windows-first desktop voice app built with Tauri 2, React, TypeScript, and Rust. Local microphone recording works without an API key or an internet connection.

## Windows installation

1. Download `Taur_0.1.0_x64-setup.exe` from `release\windows`.
2. Run the installer and launch Taur from the Start menu.
3. Windows WebView2 Runtime is required. The installer will offer to install it if needed.
4. Open **Recorder** to capture audio offline, or follow the [Groq setup guide](docs/GROQ_SETUP.md) to enable online transcription.

For a portable folder, keep `taur.exe` and `WebView2Loader.dll` together. The WebView2 Runtime must also be installed on Windows.

## Groq transcription

Taur sends audio to Groq only when you choose **Transcribe with Groq**. Provide your own Groq API key in **Settings → Groq speech-to-text**. The key is stored in the operating system credential manager, not in application settings files or the frontend bundle.

Groq API usage is subject to your Groq account pricing, rate limits, and terms. Taur does not provide unlimited API access.

See [Groq setup and troubleshooting](docs/GROQ_SETUP.md).

## Development

```powershell
npm install
npm run tauri:dev
```

## Production builds

```powershell
npm run build
npm run tauri:build -- --bundles nsis
```

Linux is **Coming Soon**. Linux packages are not currently provided or verified.

## Current limitations

- Online transcription requires a Groq API key and network access.
- Audio over 24 MB is split only for valid 16-bit PCM WAV files; larger non-WAV audio must be converted to WAV first.
- Offline Whisper/Piper models and system-wide dictation are not implemented yet.
- Text-to-speech currently uses the browser's installed system voices and does not export generated audio.
- Linux and hardware-dependent recording behavior need testing on their target platforms.
