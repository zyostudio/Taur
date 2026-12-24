use std::sync::{Arc, Mutex};
use std::path::{Path, PathBuf};
use std::fs;
use std::io::Cursor;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::{Manager, State};

const GROQ_API_KEY_ACCOUNT: &str = "groq_api_key";
const GROQ_TRANSCRIPTION_URL: &str = "https://api.groq.com/openai/v1/audio/transcriptions";
const GROQ_MODELS_URL: &str = "https://api.groq.com/openai/v1/models";
const MAX_GROQ_FILE_BYTES: u64 = 24 * 1024 * 1024;
const GROQ_CHUNK_BYTES: usize = 16 * 1024 * 1024;

struct RecordingState {
    stream_ptr: Option<usize>,
    samples: Arc<Mutex<Vec<i16>>>,
    level: Arc<Mutex<f32>>,
    paused: Arc<Mutex<bool>>,
    error: Arc<Mutex<Option<String>>>,
    sample_rate: u32,
    channels: u16,
}

impl Default for RecordingState {
    fn default() -> Self {
        Self {
            stream_ptr: None,
            samples: Arc::new(Mutex::new(Vec::new())),
            level: Arc::new(Mutex::new(0.0)),
            paused: Arc::new(Mutex::new(false)),
            error: Arc::new(Mutex::new(None)),
            sample_rate: 48000,
            channels: 1,
        }
    }
}

#[derive(Clone, Serialize)]
struct Recording {
    id: i64,
    name: String,
    file_path: String,
    duration_seconds: f64,
    size_bytes: i64,
    created_at: String,
}

fn app_dirs(app: &tauri::AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let recordings = data.join("recordings");
    fs::create_dir_all(&recordings).map_err(|e| e.to_string())?;
    Ok((data, recordings))
}

fn db(app: &tauri::AppHandle) -> Result<Connection, String> {
    let (data, _) = app_dirs(app)?;
    let conn = Connection::open(data.join("taur.db")).map_err(|e| e.to_string())?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS recordings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            file_path TEXT NOT NULL,
            duration_seconds REAL NOT NULL,
            size_bytes INTEGER NOT NULL,
            created_at TEXT NOT NULL
        );",
    )
    .map_err(|e| e.to_string())?;
    Ok(conn)
}

#[tauri::command]
fn list_audio_devices() -> Result<Vec<String>, String> {
    let host = cpal::default_host();
    let mut names = Vec::new();
    for device in host.input_devices().map_err(|e| e.to_string())? {
        if let Ok(name) = device.name() {
            names.push(name);
        }
    }
    if names.is_empty() {
        return Err("No microphone devices are available.".into());
    }
    Ok(names)
}

#[tauri::command]
fn start_recording(device_name: Option<String>, state: State<'_, Mutex<RecordingState>>) -> Result<(), String> {
    let host = cpal::default_host();
    let device = match device_name {
        Some(name) => host.input_devices().map_err(|e| e.to_string())?
            .find(|d| d.name().map(|n| n == name).unwrap_or(false))
            .ok_or_else(|| "Selected microphone is no longer available.".to_string())?,
        None => host.default_input_device().ok_or_else(|| "No default microphone is available.".to_string())?,
    };

    let config = device.default_input_config().map_err(|e| e.to_string())?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels();
    let samples = Arc::new(Mutex::new(Vec::<i16>::new()));
    let level = Arc::new(Mutex::new(0.0f32));
    let paused = Arc::new(Mutex::new(false));
    let error = Arc::new(Mutex::new(None));

    let stream_samples = samples.clone();
    let stream_level = level.clone();
    let stream_paused = paused.clone();
    let stream_error = error.clone();
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => {
            let stream_config: cpal::StreamConfig = config.into();
            device.build_input_stream(
                &stream_config,
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    if *stream_paused.lock().unwrap_or_else(|e| e.into_inner()) {
                        return;
                    }
                    let mut peak = 0.0f32;
                    let mut out = stream_samples.lock().unwrap_or_else(|e| e.into_inner());
                    for &sample in data {
                        let value = sample.clamp(-1.0, 1.0);
                        peak = peak.max(value.abs());
                        out.push((value * i16::MAX as f32) as i16);
                    }
                    *stream_level.lock().unwrap_or_else(|e| e.into_inner()) = peak;
                },
                move |err| {
                    *stream_error.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(format!("Microphone error: {err}"));
                },
                None,
            ).map_err(|e| e.to_string())?
        }
        cpal::SampleFormat::I16 => {
            let stream_config: cpal::StreamConfig = config.into();
            device.build_input_stream(
                &stream_config,
                move |data: &[i16], _: &cpal::InputCallbackInfo| {
                    if *stream_paused.lock().unwrap_or_else(|e| e.into_inner()) {
                        return;
                    }
                    let mut peak = 0.0f32;
                    let mut out = stream_samples.lock().unwrap_or_else(|e| e.into_inner());
                    for &sample in data {
                        peak = peak.max((sample as f32 / i16::MAX as f32).abs());
                        out.push(sample);
                    }
                    *stream_level.lock().unwrap_or_else(|e| e.into_inner()) = peak;
                },
                move |err| {
                    *stream_error.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(format!("Microphone error: {err}"));
                },
                None,
            ).map_err(|e| e.to_string())?
        }
        format => return Err(format!("Unsupported microphone sample format: {format:?}")),
    };
    stream.play().map_err(|e| e.to_string())?;

    let mut guard = state.lock().map_err(|e| e.to_string())?;
    let stream_ptr = Box::into_raw(Box::new(stream)) as usize;
    *guard = RecordingState {
        stream_ptr: Some(stream_ptr),
        samples,
        level,
        paused,
        error,
        sample_rate,
        channels,
    };
    Ok(())
}

#[tauri::command]
fn pause_recording(state: State<'_, Mutex<RecordingState>>) -> Result<(), String> {
    let guard = state.lock().map_err(|e| e.to_string())?;
    *guard.paused.lock().unwrap_or_else(|e| e.into_inner()) = true;
    Ok(())
}

#[tauri::command]
fn resume_recording(state: State<'_, Mutex<RecordingState>>) -> Result<(), String> {
    let guard = state.lock().map_err(|e| e.to_string())?;
    *guard.paused.lock().unwrap_or_else(|e| e.into_inner()) = false;
    Ok(())
}

#[tauri::command]
fn recording_status(state: State<'_, Mutex<RecordingState>>) -> Result<serde_json::Value, String> {
    let guard = state.lock().map_err(|e| e.to_string())?;
    let level = *guard.level.lock().unwrap_or_else(|e| e.into_inner());
    let paused = *guard.paused.lock().unwrap_or_else(|e| e.into_inner());
    let error = guard.error.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let sample_count = guard.samples.lock().unwrap_or_else(|e| e.into_inner()).len();
    let effective_samples = if guard.channels > 0 { sample_count as f64 / guard.channels as f64 } else { 0.0 };
    let duration = effective_samples / guard.sample_rate as f64;
    Ok(serde_json::json!({ "level": level, "paused": paused, "duration": duration, "error": error }))
}

#[tauri::command]
fn stop_recording(app: tauri::AppHandle, state: State<'_, Mutex<RecordingState>>) -> Result<Recording, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    if let Some(ptr) = guard.stream_ptr.take() {
        let stream = ptr as *mut cpal::Stream;
        unsafe {
            drop(Box::from_raw(stream));
        }
    }
    let samples = guard.samples.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let duration = if guard.channels > 0 {
        samples.len() as f64 / guard.channels as f64 / guard.sample_rate as f64
    } else { 0.0 };

    let (_, recordings_dir) = app_dirs(&app)?;
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    let file_name = format!("Taur Recording {timestamp}.wav");
    let file_path = recordings_dir.join(file_name);
    let spec = hound::WavSpec {
        channels: guard.channels,
        sample_rate: guard.sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&file_path, spec).map_err(|e| e.to_string())?;
    for sample in &samples {
        writer.write_sample(*sample).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())?;

    let size = fs::metadata(&file_path).map_err(|e| e.to_string())?.len() as i64;
    let created_at: DateTime<Utc> = Utc::now();
    let name = file_path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let conn = db(&app)?;
    conn.execute(
        "INSERT INTO recordings (name, file_path, duration_seconds, size_bytes, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, file_path.to_string_lossy(), duration, size, created_at.to_rfc3339()],
    ).map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();

    guard.samples = Arc::new(Mutex::new(Vec::new()));
    guard.level = Arc::new(Mutex::new(0.0));
    guard.paused = Arc::new(Mutex::new(false));
    guard.error = Arc::new(Mutex::new(None));

    Ok(Recording {
        id,
        name,
        file_path: file_path.to_string_lossy().to_string(),
        duration_seconds: duration,
        size_bytes: size,
        created_at: created_at.to_rfc3339(),
    })
}

#[tauri::command]
fn list_recordings(app: tauri::AppHandle) -> Result<Vec<Recording>, String> {
    let conn = db(&app)?;
    let mut stmt = conn.prepare(
        "SELECT id, name, file_path, duration_seconds, size_bytes, created_at FROM recordings ORDER BY id DESC"
    ).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |row| Ok(Recording {
        id: row.get(0)?,
        name: row.get(1)?,
        file_path: row.get(2)?,
        duration_seconds: row.get(3)?,
        size_bytes: row.get(4)?,
        created_at: row.get(5)?,
    })).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_recording(app: tauri::AppHandle, id: i64, name: String) -> Result<(), String> {
    let conn = db(&app)?;
    conn.execute("UPDATE recordings SET name = ?1 WHERE id = ?2", params![name, id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn delete_recording(app: tauri::AppHandle, id: i64) -> Result<(), String> {
    let conn = db(&app)?;
    let path: String = conn.query_row(
        "SELECT file_path FROM recordings WHERE id = ?1",
        params![id],
        |row| row.get(0),
    ).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM recordings WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    if Path::new(&path).exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn groq_api_key() -> Result<String, String> {
    keyring::Entry::new("taur", GROQ_API_KEY_ACCOUNT)
        .map_err(|e| e.to_string())?
        .get_password()
        .map_err(|error| match error {
            keyring::Error::NoEntry => "Add your Groq API key in Settings first.".to_string(),
            other => format!("Could not access the saved Groq API key: {other}"),
        })
}

fn groq_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|_| "Could not initialize the secure Groq connection.".to_string())
}

fn map_groq_status(status: reqwest::StatusCode) -> String {
    match status.as_u16() {
        400 => "Groq rejected the audio or request settings. Check the audio format and language.".into(),
        401 | 403 => "Groq rejected the API key. Check it in Settings.".into(),
        413 => "The audio exceeds Groq's upload limit.".into(),
        429 => "Groq rate limit reached. Wait a little and try again.".into(),
        500..=599 => "Groq is temporarily unavailable. Try again later.".into(),
        _ => format!("Groq request failed (HTTP {}).", status.as_u16()),
    }
}

fn audio_content_type(file_name: &str) -> Result<&'static str, String> {
    let extension = Path::new(file_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "wav" => Ok("audio/wav"),
        "mp3" | "mpeg" | "mpga" => Ok("audio/mpeg"),
        "m4a" | "mp4" => Ok("audio/mp4"),
        "ogg" | "oga" | "opus" => Ok("audio/ogg"),
        "flac" => Ok("audio/flac"),
        "webm" => Ok("audio/webm"),
        "aac" => Ok("audio/aac"),
        _ => Err("Unsupported audio type. Use WAV, MP3, M4A, MP4, OGG, OPUS, FLAC, WEBM, or AAC.".into()),
    }
}

fn groq_transcribe_bytes(
    client: &reqwest::blocking::Client,
    api_key: &str,
    model: &str,
    language: Option<&str>,
    file_name: &str,
    bytes: Vec<u8>,
) -> Result<String, String> {
    let mime = audio_content_type(file_name)?;

    let file = reqwest::blocking::multipart::Part::bytes(bytes)
        .file_name(file_name.to_string())
        .mime_str(mime)
        .map_err(|_| "Could not prepare the audio file for upload.".to_string())?;
    let mut form = reqwest::blocking::multipart::Form::new()
        .text("model", model.to_string())
        .part("file", file);
    if let Some(language) = language.filter(|value| !value.is_empty()) {
        form = form.text("language", language.to_string());
    }

    let response = client
        .post(GROQ_TRANSCRIPTION_URL)
        .bearer_auth(api_key)
        .multipart(form)
        .send()
        .map_err(|error| {
            if error.is_timeout() {
                "Groq transcription timed out. Check your connection and try again.".to_string()
            } else {
                "Could not reach Groq. Check your internet connection and try again.".to_string()
            }
        })?;

    if !response.status().is_success() {
        return Err(map_groq_status(response.status()));
    }
    let result: serde_json::Value = response
        .json()
        .map_err(|_| "Groq returned an unreadable transcription response.".to_string())?;
    result
        .get("text")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "Groq response did not contain a transcription.".to_string())
}

#[tauri::command]
fn groq_key_status() -> Result<bool, String> {
    match keyring::Entry::new("taur", GROQ_API_KEY_ACCOUNT)
        .map_err(|e| e.to_string())?
        .get_password()
    {
        Ok(_) => Ok(true),
        Err(keyring::Error::NoEntry) => Ok(false),
        Err(error) => Err(format!("Could not access the system credential store: {error}")),
    }
}

#[tauri::command]
fn save_groq_api_key(value: String) -> Result<(), String> {
    let value = value.trim();
    if !value.starts_with("gsk_") || value.len() < 20 {
        return Err("That does not look like a Groq API key.".into());
    }
    keyring::Entry::new("taur", GROQ_API_KEY_ACCOUNT)
        .map_err(|e| e.to_string())?
        .set_password(value)
        .map_err(|e| format!("Could not save the Groq API key: {e}"))
}

#[tauri::command]
fn delete_groq_api_key() -> Result<(), String> {
    match keyring::Entry::new("taur", GROQ_API_KEY_ACCOUNT)
        .map_err(|e| e.to_string())?
        .delete_credential()
    {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("Could not remove the Groq API key: {error}")),
    }
}

#[tauri::command]
fn validate_groq_connection() -> Result<String, String> {
    let api_key = groq_api_key()?;
    let response = groq_client()?
        .get(GROQ_MODELS_URL)
        .bearer_auth(api_key)
        .send()
        .map_err(|error| {
            if error.is_timeout() {
                "Groq connection timed out. Check your internet connection.".to_string()
            } else {
                "Could not reach Groq. Check your internet connection.".to_string()
            }
        })?;
    if !response.status().is_success() {
        return Err(map_groq_status(response.status()));
    }
    Ok("Groq connection verified.".into())
}

fn wav_chunk(samples: &[i16], spec: hound::WavSpec) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    {
        let cursor = Cursor::new(&mut bytes);
        let mut writer = hound::WavWriter::new(cursor, spec)
            .map_err(|_| "Could not create a WAV audio chunk.".to_string())?;
        for sample in samples {
            writer
                .write_sample(*sample)
                .map_err(|_| "Could not write a WAV audio chunk.".to_string())?;
        }
        writer
            .finalize()
            .map_err(|_| "Could not finalize a WAV audio chunk.".to_string())?;
    }
    Ok(bytes)
}

fn transcribe_large_wav(
    client: &reqwest::blocking::Client,
    api_key: &str,
    model: &str,
    language: Option<&str>,
    path: &Path,
) -> Result<String, String> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|_| "Large audio can only be split when it is a valid WAV file.".to_string())?;
    let spec = reader.spec();
    if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 || spec.channels == 0 {
        return Err("Audio over 24 MB must be 16-bit PCM WAV to split safely. Convert it to that format or choose a smaller file.".into());
    }

    let channel_count = usize::from(spec.channels);
    let chunk_samples = (GROQ_CHUNK_BYTES / std::mem::size_of::<i16>() / channel_count) * channel_count;
    let mut samples = Vec::with_capacity(chunk_samples);
    let mut transcripts = Vec::new();
    for sample in reader.samples::<i16>() {
        samples.push(sample.map_err(|_| "The WAV file contains invalid audio samples.".to_string())?);
        if samples.len() == chunk_samples {
            let chunk = wav_chunk(&samples, spec)?;
            transcripts.push(groq_transcribe_bytes(
                client,
                api_key,
                model,
                language,
                "audio-chunk.wav",
                chunk,
            )?);
            samples.clear();
        }
    }
    if !samples.is_empty() {
        let chunk = wav_chunk(&samples, spec)?;
        transcripts.push(groq_transcribe_bytes(
            client,
            api_key,
            model,
            language,
            "audio-chunk.wav",
            chunk,
        )?);
    }
    Ok(transcripts.join(" "))
}

#[tauri::command]
fn transcribe_audio(file_path: String, model: String, language: Option<String>) -> Result<String, String> {
    if !matches!(model.as_str(), "whisper-large-v3-turbo" | "whisper-large-v3") {
        return Err("Choose a supported Groq transcription model.".into());
    }
    if let Some(value) = language.as_ref() {
        if !value.is_empty()
            && (value.len() > 8 || !value.chars().all(|character| character.is_ascii_alphabetic() || character == '-'))
        {
            return Err("Choose a valid language code or leave language on auto-detect.".into());
        }
    }

    let path = PathBuf::from(file_path);
    let metadata = fs::metadata(&path).map_err(|_| "Could not access the selected audio file.".to_string())?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err("The selected audio file is empty or unavailable.".into());
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "The selected audio file has an invalid name.".to_string())?;
    let api_key = groq_api_key()?;
    let client = groq_client()?;

    if metadata.len() > MAX_GROQ_FILE_BYTES {
        if path.extension().and_then(|ext| ext.to_str()).map(|ext| ext.eq_ignore_ascii_case("wav")) != Some(true) {
            return Err("Audio files over 24 MB must be WAV so Taur can split them without losing audio. Convert this file to WAV first.".into());
        }
        return transcribe_large_wav(&client, &api_key, &model, language.as_deref(), &path);
    }

    let bytes = fs::read(&path).map_err(|_| "Could not read the selected audio file.".to_string())?;
    groq_transcribe_bytes(&client, &api_key, &model, language.as_deref(), file_name, bytes)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(RecordingState::default()))
        .invoke_handler(tauri::generate_handler![
            list_audio_devices,
            start_recording,
            pause_recording,
            resume_recording,
            recording_status,
            stop_recording,
            list_recordings,
            rename_recording,
            delete_recording,
            groq_key_status,
            save_groq_api_key,
            delete_groq_api_key,
            validate_groq_connection,
            transcribe_audio
        ])
        .run(tauri::generate_context!())
        .expect("error while running Taur");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_supported_audio_types_case_insensitively() {
        assert_eq!(audio_content_type("sample.WAV").unwrap(), "audio/wav");
        assert_eq!(audio_content_type("sample.mp3").unwrap(), "audio/mpeg");
        assert_eq!(audio_content_type("sample.m4a").unwrap(), "audio/mp4");
    }

    #[test]
    fn rejects_unsupported_audio_types() {
        assert!(audio_content_type("sample.txt").is_err());
        assert!(audio_content_type("recording").is_err());
    }

    #[test]
    fn maps_provider_auth_and_rate_limit_errors_without_response_body() {
        assert!(map_groq_status(reqwest::StatusCode::UNAUTHORIZED).contains("API key"));
        assert!(map_groq_status(reqwest::StatusCode::TOO_MANY_REQUESTS).to_lowercase().contains("rate limit"));
        assert!(map_groq_status(reqwest::StatusCode::PAYLOAD_TOO_LARGE).contains("upload limit"));
    }

    #[test]
    fn writes_valid_wav_chunks_with_all_samples() {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let samples = [-1200, 0, 1200];
        let bytes = wav_chunk(&samples, spec).unwrap();
        let mut reader = hound::WavReader::new(Cursor::new(bytes)).unwrap();
        assert_eq!(reader.spec(), spec);
        assert_eq!(reader.samples::<i16>().collect::<Result<Vec<_>, _>>().unwrap(), samples);
    }
}
