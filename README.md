# Taur

Taur is a Windows desktop voice workspace for recording, playback, speech, and (in the current development branch) global voice dictation.

> **Release status:** The public [v0.1.0 Windows release](https://github.com/zyostudio/Taur/releases/tag/v0.1.0) is the local recorder and system-voice version. The Groq dictation work on the development branch is not included in that installer and is not yet a released or fully hardware-verified feature.

## Features

### Local recording

- Detect and select Windows microphones
- Start, pause, resume, and stop recording, with a live level meter and timer
- Save 16-bit PCM WAV files in Taur's application data directory
- Browse, play, search, rename, and delete recordings, with local SQLite history
- Record and browse history without internet access or an API key

### Speech tools

- Read text aloud using voices available through the Windows browser speech engine
- Development branch: optional global dictation with Groq speech-to-text, a secure Windows Credential Manager key prompt, local transcription history, selectable global shortcuts, and optional Windows sign-in startup
- Dictation preferences for language, punctuation guidance, and guarded automatic insertion into the original foreground app
- Dictation requires internet access and a Groq API key. Audio is sent to Groq only after the user stops a dictation; it is not part of public v0.1.0.

## Download and installation

The current public download is [Taur v0.1.0 for Windows x64](https://github.com/zyostudio/Taur/releases/download/v0.1.0/Taur_0.1.0_x64-setup.exe). Run the installer and launch Taur from the Start menu. For recording, open **Recorder**, select a microphone, and press the record button.

The release targets Windows 10/11 x64 and requires Microsoft Edge WebView2 Runtime. `taur.exe` is not a standalone single-file portable application; required companion runtime files and WebView2 must be available.

## Text-to-speech

The Text to Speech page uses Windows voices exposed by the browser speech engine. Available voices and offline behavior depend on the selected system voice.

## Uninstallation

Uninstall Taur through Windows Settings or run the uninstaller in Taur's installation directory. User recordings are stored separately in the Windows application-data directory and are not guaranteed to be removed by uninstalling; remove them yourself if desired.

## Troubleshooting

- **No microphone detected:** check Windows microphone privacy permissions, reconnect or re-enable the device, then restart Taur.
- **Permission denied or no audio:** allow microphone access in Windows Settings, check the selected input and its volume, and close any other active Taur recording.
- **Missing recording:** playback reports an error if its WAV file was moved or deleted; the history entry may remain.
- **Dictation unavailable on the public installer:** Groq dictation is development work and is not included in v0.1.0.
- **App will not start:** install or repair Microsoft Edge WebView2 Runtime.

## Development

```powershell
npm install
npm run tauri:dev
```

Build the frontend and Windows installer with:

```powershell
npm run build
npm run tauri:build -- --bundles nsis
```

Linux builds are **Coming Soon** and are not part of the current release.
