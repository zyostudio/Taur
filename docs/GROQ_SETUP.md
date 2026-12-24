# Groq speech-to-text setup

1. Create a Groq account and generate an API key in the Groq Console.
2. In Taur, open **Settings → Groq speech-to-text**.
3. Paste the key and select **Save securely**. Taur stores it in the Windows credential manager; it is not shown again after saving.
4. Select **Test connection** to verify the saved key.
5. Open **Speech to Text**, select a saved recording or choose an audio file, select a model and optional language, then select **Transcribe with Groq**.
6. Edit the result, copy it, or export it as a TXT file.

Taur supports Groq's `whisper-large-v3-turbo` and `whisper-large-v3` transcription models. Audio is sent to Groq only after you explicitly start transcription. Your account's pricing, rate limits, and service terms apply.

## Privacy and troubleshooting

- The API key remains in the operating system credential manager. Taur does not read it into the interface; it is used by the native backend for the connection test and transcription request.
- **Invalid key:** replace it in Settings and test the connection again.
- **Rate limited:** wait and retry; usage limits are controlled by Groq.
- **Connection failed:** check internet access and Groq service availability.
- **Unsupported audio:** use WAV, MP3, M4A, MP4, OGG, OPUS, FLAC, WEBM, or AAC.
- **Audio larger than 24 MB:** Taur safely splits 16-bit PCM WAV into sequential chunks. Convert other large formats to 16-bit PCM WAV first. Every chunk must succeed for Taur to return a transcript.

Never paste API keys into issue reports, screenshots, logs, or source code.
