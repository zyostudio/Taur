use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
#[cfg(windows)]
use keyring::Entry;
use reqwest::multipart::{Form, Part};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use tempfile::NamedTempFile;
#[cfg(windows)]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use zeroize::{Zeroize, Zeroizing};

const GROQ_API_ENDPOINT: &str = "https://api.groq.com/openai/v1/audio/transcriptions";
const GROQ_TRANSCRIPTION_MODEL: &str = "whisper-large-v3-turbo";
const GROQ_MAX_AUDIO_BYTES: usize = 25_000_000;
const DICTATION_SIZE_LIMIT_ERROR: &str =
    "Dictation reached the 25 MB safety limit. Cancel and record a shorter clip.";
const GROQ_KEYRING_SERVICE: &str = "Taur";
const GROQ_KEYRING_USER: &str = "groq-api-key";
const DEFAULT_DICTATION_SHORTCUT: &str = "CTRL+ALT+T";
const DICTATION_SHORTCUTS: &[&str] = &[
    DEFAULT_DICTATION_SHORTCUT,
    "CTRL+SHIFT+SPACE",
    "CTRL+ALT+SPACE",
    "ALT+SHIFT+D",
];

struct RecordingState {
    stream_ptr: Option<usize>,
    samples: Arc<Mutex<Vec<i16>>>,
    level: Arc<Mutex<f32>>,
    paused: Arc<Mutex<bool>>,
    error: Arc<Mutex<Option<String>>>,
    sample_rate: u32,
    channels: u16,
    is_dictation: bool,
}

fn validate_dictation_shortcut(shortcut: &str) -> Result<(), String> {
    if DICTATION_SHORTCUTS.contains(&shortcut) {
        Ok(())
    } else {
        Err("Choose one of the supported dictation shortcuts.".into())
    }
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
            is_dictation: false,
        }
    }
}

impl Drop for RecordingState {
    fn drop(&mut self) {
        if let Some(ptr) = self.stream_ptr.take() {
            let stream = ptr as *mut cpal::Stream;
            unsafe {
                drop(Box::from_raw(stream));
            }
        }
    }
}

#[derive(Default)]
struct DictationState {
    target_window: Option<isize>,
    pending_target_window: Option<isize>,
    pending_audio: Option<Vec<u8>>,
    pending_language: Option<String>,
    pending_punctuation: bool,
    pending_auto_insert: bool,
}

impl Drop for DictationState {
    fn drop(&mut self) {
        if let Some(audio) = self.pending_audio.as_mut() {
            audio.zeroize();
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

#[derive(Clone, Serialize)]
struct Transcription {
    id: i64,
    title: String,
    text: String,
    language: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct DictationResult {
    id: i64,
    text: String,
    inserted: bool,
    insertion_warning: Option<String>,
}

struct CapturedAudio {
    samples: Vec<i16>,
    sample_rate: u32,
    channels: u16,
    error: Option<String>,
}

impl Drop for CapturedAudio {
    fn drop(&mut self) {
        self.samples.zeroize();
    }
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
        );
        CREATE TABLE IF NOT EXISTS transcriptions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            text TEXT NOT NULL,
            language TEXT,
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
fn start_recording(
    device_name: Option<String>,
    state: State<'_, Mutex<RecordingState>>,
) -> Result<(), String> {
    start_recording_inner(device_name, state.inner(), None)
}

fn start_recording_inner(
    device_name: Option<String>,
    state: &Mutex<RecordingState>,
    max_samples: Option<usize>,
) -> Result<(), String> {
    {
        let guard = state.lock().map_err(|e| e.to_string())?;
        if guard.stream_ptr.is_some() {
            return Err("A recording or dictation is already active.".into());
        }
    }

    let host = cpal::default_host();
    let device = match device_name {
        Some(name) => host
            .input_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.name().map(|n| n == name).unwrap_or(false))
            .ok_or_else(|| "Selected microphone is no longer available.".to_string())?,
        None => host
            .default_input_device()
            .ok_or_else(|| "No default microphone is available.".to_string())?,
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
            let callback_error = stream_error.clone();
            device
                .build_input_stream(
                    &stream_config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        if *stream_paused.lock().unwrap_or_else(|e| e.into_inner()) {
                            return;
                        }
                        let mut peak = 0.0f32;
                        let mut out = stream_samples.lock().unwrap_or_else(|e| e.into_inner());
                        for &sample in data {
                            if max_samples
                                .map(|maximum| out.len() >= maximum)
                                .unwrap_or(false)
                            {
                                let mut error =
                                    callback_error.lock().unwrap_or_else(|e| e.into_inner());
                                if error.is_none() {
                                    *error = Some(DICTATION_SIZE_LIMIT_ERROR.into());
                                }
                                break;
                            }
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
                )
                .map_err(|e| e.to_string())?
        }
        cpal::SampleFormat::I16 => {
            let stream_config: cpal::StreamConfig = config.into();
            let callback_error = stream_error.clone();
            device
                .build_input_stream(
                    &stream_config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        if *stream_paused.lock().unwrap_or_else(|e| e.into_inner()) {
                            return;
                        }
                        let mut peak = 0.0f32;
                        let mut out = stream_samples.lock().unwrap_or_else(|e| e.into_inner());
                        for &sample in data {
                            if max_samples
                                .map(|maximum| out.len() >= maximum)
                                .unwrap_or(false)
                            {
                                let mut error =
                                    callback_error.lock().unwrap_or_else(|e| e.into_inner());
                                if error.is_none() {
                                    *error = Some(DICTATION_SIZE_LIMIT_ERROR.into());
                                }
                                break;
                            }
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
                )
                .map_err(|e| e.to_string())?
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
        is_dictation: false,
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
    let error = guard
        .error
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let sample_count = guard
        .samples
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len();
    let effective_samples = if guard.channels > 0 {
        sample_count as f64 / guard.channels as f64
    } else {
        0.0
    };
    let duration = effective_samples / guard.sample_rate as f64;
    Ok(
        serde_json::json!({ "level": level, "paused": paused, "duration": duration, "error": error }),
    )
}

fn take_capture(guard: &mut RecordingState) -> Result<CapturedAudio, String> {
    let ptr = guard
        .stream_ptr
        .take()
        .ok_or_else(|| "No active capture is running.".to_string())?;
    let stream = ptr as *mut cpal::Stream;
    unsafe {
        drop(Box::from_raw(stream));
    }

    let samples = std::mem::take(&mut *guard.samples.lock().unwrap_or_else(|e| e.into_inner()));
    let error = guard.error.lock().unwrap_or_else(|e| e.into_inner()).take();
    let captured = CapturedAudio {
        samples,
        sample_rate: guard.sample_rate,
        channels: guard.channels,
        error,
    };

    guard.samples = Arc::new(Mutex::new(Vec::new()));
    guard.level = Arc::new(Mutex::new(0.0));
    guard.paused = Arc::new(Mutex::new(false));
    guard.error = Arc::new(Mutex::new(None));
    guard.is_dictation = false;

    Ok(captured)
}

#[tauri::command]
fn stop_recording(
    app: tauri::AppHandle,
    state: State<'_, Mutex<RecordingState>>,
) -> Result<Recording, String> {
    let captured = {
        let mut guard = state.lock().map_err(|e| e.to_string())?;
        if guard.is_dictation {
            return Err("Finish or cancel the active dictation from its floating widget.".into());
        }
        take_capture(&mut guard)?
    };
    if let Some(error) = captured.error.clone() {
        return Err(error);
    }
    if captured.samples.is_empty() {
        return Err("No microphone audio was captured. Check the microphone, permission, or selected device, then try again.".into());
    }
    let duration = if captured.channels > 0 {
        captured.samples.len() as f64 / captured.channels as f64 / captured.sample_rate as f64
    } else {
        0.0
    };

    let (_, recordings_dir) = app_dirs(&app)?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let file_name = format!("Taur Recording {timestamp}.wav");
    let file_path = recordings_dir.join(file_name);
    let spec = hound::WavSpec {
        channels: captured.channels,
        sample_rate: captured.sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&file_path, spec).map_err(|e| e.to_string())?;
    for sample in &captured.samples {
        writer.write_sample(*sample).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())?;

    let size = fs::metadata(&file_path).map_err(|e| e.to_string())?.len() as i64;
    let created_at: DateTime<Utc> = Utc::now();
    let name = file_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let conn = db(&app)?;
    conn.execute(
        "INSERT INTO recordings (name, file_path, duration_seconds, size_bytes, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, file_path.to_string_lossy(), duration, size, created_at.to_rfc3339()],
    ).map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();

    Ok(Recording {
        id,
        name,
        file_path: file_path.to_string_lossy().to_string(),
        duration_seconds: duration,
        size_bytes: size,
        created_at: created_at.to_rfc3339(),
    })
}

fn validate_api_key(api_key: &str) -> Result<(), String> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() || trimmed.len() > 512 || trimmed.chars().any(char::is_control) {
        return Err("Enter a valid Groq API key.".into());
    }
    Ok(())
}

fn validate_language(language: Option<String>) -> Result<Option<String>, String> {
    let Some(language) = language else {
        return Ok(None);
    };
    let language = language.trim();
    if language.is_empty() {
        return Ok(None);
    }
    if language.len() != 2 || !language.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(
            "Choose a two-letter ISO language code or leave language detection on Auto.".into(),
        );
    }
    Ok(Some(language.to_ascii_lowercase()))
}

#[cfg(windows)]
fn read_groq_api_key() -> Result<Option<Zeroizing<String>>, String> {
    let entry = Entry::new(GROQ_KEYRING_SERVICE, GROQ_KEYRING_USER)
        .map_err(|_| "Windows Credential Manager could not be accessed.".to_string())?;
    match entry.get_password() {
        Ok(api_key) => Ok(Some(Zeroizing::new(api_key))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("Windows Credential Manager could not read Taur's Groq credential.".into()),
    }
}

#[cfg(not(windows))]
fn read_groq_api_key() -> Result<Option<Zeroizing<String>>, String> {
    Err("Groq dictation is supported only in the Windows release.".into())
}

#[cfg(windows)]
fn store_groq_api_key(api_key: &str) -> Result<(), String> {
    let entry = Entry::new(GROQ_KEYRING_SERVICE, GROQ_KEYRING_USER)
        .map_err(|_| "Windows Credential Manager could not be accessed.".to_string())?;
    entry
        .set_password(api_key)
        .map_err(|_| "Taur could not save the Groq API key to Windows Credential Manager.".into())
}

#[cfg(not(windows))]
fn store_groq_api_key(_api_key: &str) -> Result<(), String> {
    Err("Groq dictation is supported only in the Windows release.".into())
}

#[cfg(windows)]
fn remove_groq_api_key() -> Result<(), String> {
    let entry = Entry::new(GROQ_KEYRING_SERVICE, GROQ_KEYRING_USER)
        .map_err(|_| "Windows Credential Manager could not be accessed.".to_string())?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => {
            Err("Taur could not remove the Groq API key from Windows Credential Manager.".into())
        }
    }
}

#[cfg(not(windows))]
fn remove_groq_api_key() -> Result<(), String> {
    Err("Groq dictation is supported only in the Windows release.".into())
}

#[cfg(windows)]
fn prompt_and_store_groq_api_key() -> Result<bool, String> {
    use windows_sys::Win32::Foundation::ERROR_CANCELLED;
    use windows_sys::Win32::Security::Credentials::{
        CredUIPromptForCredentialsW, CREDUI_FLAGS_ALWAYS_SHOW_UI, CREDUI_FLAGS_DO_NOT_PERSIST,
        CREDUI_FLAGS_GENERIC_CREDENTIALS, CREDUI_INFOW,
    };

    let target: Vec<u16> = "Taur Groq API key\0".encode_utf16().collect();
    let caption: Vec<u16> = "Taur — Groq setup\0".encode_utf16().collect();
    let message: Vec<u16> = "Paste your Groq API key into the Password field; leave Username blank. The key is stored in Windows Credential Manager and sent only when you finish a dictation.\0"
        .encode_utf16()
        .collect();
    let mut username = [0u16; 256];
    let mut password = [0u16; 1024];
    let mut save = 0i32;
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: unsafe { GetForegroundWindow() },
        pszMessageText: message.as_ptr(),
        pszCaptionText: caption.as_ptr(),
        hbmBanner: std::ptr::null_mut(),
    };
    let result = unsafe {
        CredUIPromptForCredentialsW(
            &info,
            target.as_ptr(),
            std::ptr::null(),
            0,
            username.as_mut_ptr(),
            username.len() as u32,
            password.as_mut_ptr(),
            password.len() as u32,
            &mut save,
            CREDUI_FLAGS_GENERIC_CREDENTIALS
                | CREDUI_FLAGS_ALWAYS_SHOW_UI
                | CREDUI_FLAGS_DO_NOT_PERSIST,
        )
    };
    username.fill(0);
    if result == ERROR_CANCELLED {
        password.fill(0);
        return Ok(false);
    }
    if result != 0 {
        password.fill(0);
        return Err("Windows could not open the secure Groq credential prompt.".into());
    }

    let key_length = password
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(password.len());
    let key = Zeroizing::new(String::from_utf16_lossy(&password[..key_length]));
    password.fill(0);
    validate_api_key(&key)?;
    store_groq_api_key(key.trim())?;
    Ok(true)
}

#[cfg(not(windows))]
fn prompt_and_store_groq_api_key() -> Result<bool, String> {
    Err("Groq dictation is supported only in the Windows release.".into())
}

#[tauri::command]
fn has_groq_api_key() -> Result<bool, String> {
    Ok(read_groq_api_key()?.is_some())
}

#[tauri::command]
fn save_groq_api_key() -> Result<bool, String> {
    prompt_and_store_groq_api_key()
}

#[tauri::command]
fn remove_groq_api_key_command() -> Result<(), String> {
    remove_groq_api_key()
}

#[tauri::command]
fn is_start_on_login_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    app.autolaunch()
        .is_enabled()
        .map_err(|e| format!("Could not read the Windows startup setting: {e}"))
}

#[tauri::command]
fn set_start_on_login_enabled(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|e| format!("Could not update the Windows startup setting: {e}"))
}

#[tauri::command]
fn set_dictation_shortcut(
    app: tauri::AppHandle,
    shortcut: String,
    current: State<'_, Mutex<Option<String>>>,
) -> Result<(), String> {
    validate_dictation_shortcut(&shortcut)?;

    let mut current = current.lock().map_err(|e| e.to_string())?;
    if current.as_deref() == Some(shortcut.as_str()) {
        return Ok(());
    }

    let manager = app.global_shortcut();
    if let Some(previous) = current.as_deref() {
        manager
            .unregister(previous)
            .map_err(|e| format!("Could not release the current dictation shortcut: {e}"))?;
    }
    if let Err(error) = manager.register(shortcut.as_str()) {
        if let Some(previous) = current.as_ref().cloned() {
            return match manager.register(previous.as_str()) {
                Ok(()) => Err(format!("Could not register that shortcut: {error}")),
                Err(restore_error) => {
                    *current = None;
                    Err(format!(
                        "Could not register that shortcut ({error}) or restore the previous shortcut ({restore_error})."
                    ))
                }
            };
        }
        return Err(format!("Could not register that shortcut: {error}"));
    }

    *current = Some(shortcut);
    Ok(())
}

#[derive(Deserialize)]
struct GroqTranscriptionResponse {
    text: String,
}

async fn transcribe_with_groq(
    audio: Vec<u8>,
    language: Option<String>,
    punctuation: bool,
) -> Result<String, String> {
    if audio.is_empty() {
        return Err("The captured audio is empty; nothing was sent.".into());
    }
    if audio.len() > GROQ_MAX_AUDIO_BYTES {
        return Err("This recording exceeds Groq's documented 25 MB upload limit. Record a shorter dictation.".into());
    }

    let api_key = read_groq_api_key()?
        .ok_or_else(|| "Add a Groq API key in Settings before dictating.".to_string())?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| "Could not initialize the secure Groq connection.".to_string())?;
    let file = Part::bytes(audio)
        .file_name("taur-dictation.wav")
        .mime_str("audio/wav")
        .map_err(|_| "Could not prepare the recorded WAV for transcription.".to_string())?;
    let mut form = Form::new()
        .text("model", GROQ_TRANSCRIPTION_MODEL)
        .text("response_format", "json")
        .part("file", file);
    if punctuation {
        form = form.text("prompt", "Use natural punctuation and capitalization.");
    }
    if let Some(language) = language {
        form = form.text("language", language);
    }

    let response = client
        .post(GROQ_API_ENDPOINT)
        .bearer_auth(api_key.as_str())
        .multipart(form)
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                "Groq transcription timed out. Check your connection and retry.".to_string()
            } else {
                "Could not connect to Groq. Check your internet connection and retry.".to_string()
            }
        })?;

    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Groq rejected the API key. Check it in Settings.".into());
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err(
            "Groq denied this request. Check the key's permissions and account status.".into(),
        );
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err("Groq rate limit reached. Wait briefly before retrying.".into());
    }
    if status == reqwest::StatusCode::PAYLOAD_TOO_LARGE {
        return Err("Groq rejected the audio because it exceeds the upload limit.".into());
    }
    if !status.is_success() {
        return Err(format!(
            "Groq transcription failed (HTTP {}). Try again later.",
            status.as_u16()
        ));
    }

    let response = response
        .json::<GroqTranscriptionResponse>()
        .await
        .map_err(|_| "Groq returned an unreadable transcription response.".to_string())?;
    let text = response.text.trim().to_string();
    if text.is_empty() {
        return Err("Groq returned no text for this recording.".into());
    }
    Ok(text)
}

fn create_temporary_wav(captured: &CapturedAudio) -> Result<NamedTempFile, String> {
    if captured.samples.is_empty() {
        return Err("No microphone audio was captured. Check the microphone and permission, then try again.".into());
    }
    if captured.channels == 0 || captured.sample_rate == 0 {
        return Err("The microphone returned an invalid audio format.".into());
    }

    let temporary_file =
        NamedTempFile::new().map_err(|_| "Could not create a temporary audio file.".to_string())?;
    let file = temporary_file
        .reopen()
        .map_err(|_| "Could not open the temporary audio file.".to_string())?;
    let spec = hound::WavSpec {
        channels: captured.channels,
        sample_rate: captured.sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(file, spec)
        .map_err(|_| "Could not encode the captured audio as WAV.".to_string())?;
    for sample in &captured.samples {
        writer
            .write_sample(*sample)
            .map_err(|_| "Could not encode the captured audio as WAV.".to_string())?;
    }
    writer
        .finalize()
        .map_err(|_| "Could not finalize the temporary WAV file.".to_string())?;

    let size = temporary_file
        .as_file()
        .metadata()
        .map_err(|_| "Could not inspect the temporary audio file.".to_string())?
        .len();
    if size as usize > GROQ_MAX_AUDIO_BYTES {
        return Err("This recording exceeds Groq's documented 25 MB upload limit. Record a shorter dictation.".into());
    }
    Ok(temporary_file)
}

#[tauri::command]
fn start_dictation(
    device_name: Option<String>,
    state: State<'_, Mutex<RecordingState>>,
    dictation: State<'_, Mutex<DictationState>>,
) -> Result<(), String> {
    if !has_groq_api_key()? {
        return Err("Add a Groq API key in Settings before dictating.".into());
    }
    start_recording_inner(
        device_name,
        state.inner(),
        Some((GROQ_MAX_AUDIO_BYTES - 1024) / std::mem::size_of::<i16>()),
    )?;
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.is_dictation = true;
    drop(guard);
    let mut dictation = dictation.lock().map_err(|e| e.to_string())?;
    if let Some(audio) = dictation.pending_audio.as_mut() {
        audio.zeroize();
    }
    dictation.pending_audio = None;
    dictation.pending_language = None;
    dictation.pending_target_window = None;
    dictation.pending_punctuation = false;
    dictation.pending_auto_insert = false;
    Ok(())
}

#[tauri::command]
fn cancel_dictation(
    state: State<'_, Mutex<RecordingState>>,
    dictation: State<'_, Mutex<DictationState>>,
) -> Result<(), String> {
    {
        let mut guard = state.lock().map_err(|e| e.to_string())?;
        if !guard.is_dictation {
            return Err("No dictation is active.".into());
        }
        let _discarded = take_capture(&mut guard)?;
    }
    let mut dictation = dictation.lock().map_err(|e| e.to_string())?;
    dictation.target_window = None;
    dictation.pending_target_window = None;
    if let Some(audio) = dictation.pending_audio.as_mut() {
        audio.zeroize();
    }
    dictation.pending_audio = None;
    dictation.pending_language = None;
    dictation.pending_punctuation = false;
    dictation.pending_auto_insert = false;
    Ok(())
}

#[tauri::command]
async fn finish_dictation(
    app: tauri::AppHandle,
    state: State<'_, Mutex<RecordingState>>,
    dictation: State<'_, Mutex<DictationState>>,
    language: Option<String>,
    punctuation: bool,
    auto_insert: bool,
) -> Result<DictationResult, String> {
    let language = validate_language(language)?;
    let captured = {
        let mut guard = state.lock().map_err(|e| e.to_string())?;
        if !guard.is_dictation {
            return Err("No dictation is active.".into());
        }
        take_capture(&mut guard)?
    };
    if let Some(error) = captured.error.clone() {
        return Err(error);
    }

    let temporary_file = create_temporary_wav(&captured)?;
    let mut audio = Zeroizing::new(
        fs::read(temporary_file.path())
            .map_err(|_| "Could not read the temporary audio for transcription.".to_string())?,
    );
    let target_window = dictation.lock().map_err(|e| e.to_string())?.target_window;
    let text = match transcribe_with_groq(audio.to_vec(), language.clone(), punctuation).await {
        Ok(text) => text,
        Err(error) => {
            let mut dictation = dictation.lock().map_err(|e| e.to_string())?;
            dictation.pending_audio = Some(std::mem::take(&mut *audio));
            dictation.pending_language = language;
            dictation.pending_target_window = dictation.target_window.take();
            dictation.pending_punctuation = punctuation;
            dictation.pending_auto_insert = auto_insert;
            return Err(error);
        }
    };
    audio.zeroize();
    let id = save_transcription(&app, &text, language.as_deref())?;
    let result = make_dictation_result(id, text, target_window, auto_insert);
    let mut dictation = dictation.lock().map_err(|e| e.to_string())?;
    dictation.target_window = None;
    dictation.pending_target_window = None;
    dictation.pending_language = None;
    dictation.pending_punctuation = false;
    dictation.pending_auto_insert = false;
    if let Some(audio) = dictation.pending_audio.as_mut() {
        audio.zeroize();
    }
    dictation.pending_audio = None;
    Ok(result)
}

#[tauri::command]
fn has_pending_dictation(dictation: State<'_, Mutex<DictationState>>) -> Result<bool, String> {
    Ok(dictation
        .lock()
        .map_err(|e| e.to_string())?
        .pending_audio
        .is_some())
}

#[tauri::command]
async fn retry_dictation(
    app: tauri::AppHandle,
    dictation: State<'_, Mutex<DictationState>>,
) -> Result<DictationResult, String> {
    let (audio, language, target_window, punctuation, auto_insert) = {
        let state = dictation.lock().map_err(|e| e.to_string())?;
        let audio = state
            .pending_audio
            .clone()
            .ok_or_else(|| "No failed dictation is available to retry.".to_string())?;
        (
            audio,
            state.pending_language.clone(),
            state.pending_target_window,
            state.pending_punctuation,
            state.pending_auto_insert,
        )
    };
    let mut audio = Zeroizing::new(audio);
    let text = transcribe_with_groq(audio.to_vec(), language.clone(), punctuation).await?;
    audio.zeroize();
    let id = save_transcription(&app, &text, language.as_deref())?;
    let result = make_dictation_result(id, text, target_window, auto_insert);
    let mut dictation = dictation.lock().map_err(|e| e.to_string())?;
    dictation.target_window = None;
    dictation.pending_target_window = None;
    dictation.pending_language = None;
    dictation.pending_punctuation = false;
    dictation.pending_auto_insert = false;
    if let Some(audio) = dictation.pending_audio.as_mut() {
        audio.zeroize();
    }
    dictation.pending_audio = None;
    Ok(result)
}

#[tauri::command]
fn discard_pending_dictation(dictation: State<'_, Mutex<DictationState>>) -> Result<(), String> {
    let mut dictation = dictation.lock().map_err(|e| e.to_string())?;
    if let Some(audio) = dictation.pending_audio.as_mut() {
        audio.zeroize();
    }
    dictation.pending_audio = None;
    dictation.pending_language = None;
    dictation.pending_target_window = None;
    dictation.pending_punctuation = false;
    dictation.pending_auto_insert = false;
    Ok(())
}

fn save_transcription(
    app: &tauri::AppHandle,
    text: &str,
    language: Option<&str>,
) -> Result<i64, String> {
    let created_at = Utc::now().to_rfc3339();
    let title = text
        .lines()
        .next()
        .unwrap_or("Transcription")
        .trim()
        .chars()
        .take(80)
        .collect::<String>();
    let title = if title.is_empty() {
        "Transcription".to_string()
    } else {
        title
    };
    let conn = db(app)?;
    conn.execute(
        "INSERT INTO transcriptions (title, text, language, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![title, text, language, created_at],
    )
    .map_err(|e| format!("Could not save transcription history: {e}"))?;
    Ok(conn.last_insert_rowid())
}

fn make_dictation_result(
    id: i64,
    text: String,
    target_window: Option<isize>,
    auto_insert: bool,
) -> DictationResult {
    let inserted = auto_insert && insert_text_into_target(&text, target_window).unwrap_or(false);
    let insertion_warning = if inserted {
        None
    } else if !auto_insert {
        Some("Transcription saved. Automatic insertion is disabled; copy it from this widget and paste it into the target app.".into())
    } else {
        Some("Text was transcribed and saved, but could not be safely inserted into the original app. Copy it from this widget and paste it manually.".into())
    };
    DictationResult {
        id,
        text,
        inserted,
        insertion_warning,
    }
}

#[cfg(windows)]
fn current_foreground_window() -> Option<isize> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_null() {
        None
    } else {
        Some(window as isize)
    }
}

#[cfg(not(windows))]
fn current_foreground_window() -> Option<isize> {
    None
}

#[cfg(windows)]
fn insert_text_into_target(text: &str, target_window: Option<isize>) -> Result<bool, String> {
    use windows_sys::Win32::Foundation::HWND;

    let Some(target) = target_window else {
        return Ok(false);
    };
    if text.is_empty() || text.encode_utf16().count() > 10_000 {
        return Ok(false);
    }

    let target = target as HWND;
    if current_foreground_window() != Some(target as isize) {
        return Ok(false);
    }
    let mut process_id = 0u32;
    unsafe {
        GetWindowThreadProcessId(target, &mut process_id);
    }
    if process_id == std::process::id() {
        return Ok(false);
    }

    for chunk in text.encode_utf16().collect::<Vec<_>>().chunks(500) {
        if current_foreground_window() != Some(target as isize) {
            return Ok(false);
        }
        let mut inputs = Vec::with_capacity(chunk.len() * 2);
        for unit in chunk {
            for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: 0,
                            wScan: *unit,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }
        }
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if sent != inputs.len() as u32 {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(not(windows))]
fn insert_text_into_target(_text: &str, _target_window: Option<isize>) -> Result<bool, String> {
    Ok(false)
}

#[tauri::command]
fn list_transcriptions(app: tauri::AppHandle) -> Result<Vec<Transcription>, String> {
    let conn = db(&app)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, title, text, language, created_at FROM transcriptions ORDER BY id DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Transcription {
                id: row.get(0)?,
                title: row.get(1)?,
                text: row.get(2)?,
                language: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_transcription(app: tauri::AppHandle, id: i64, title: String) -> Result<(), String> {
    let title = title.trim();
    validate_recording_name(title)?;
    let conn = db(&app)?;
    let changed = conn
        .execute(
            "UPDATE transcriptions SET title = ?1 WHERE id = ?2",
            params![title, id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("Transcription was not found.".into());
    }
    Ok(())
}

#[tauri::command]
fn delete_transcription(app: tauri::AppHandle, id: i64) -> Result<(), String> {
    let conn = db(&app)?;
    let changed = conn
        .execute("DELETE FROM transcriptions WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("Transcription was not found.".into());
    }
    Ok(())
}

#[tauri::command]
fn clear_transcriptions(app: tauri::AppHandle) -> Result<(), String> {
    db(&app)?
        .execute("DELETE FROM transcriptions", [])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn list_recordings(app: tauri::AppHandle) -> Result<Vec<Recording>, String> {
    let conn = db(&app)?;
    let mut stmt = conn.prepare(
        "SELECT id, name, file_path, duration_seconds, size_bytes, created_at FROM recordings ORDER BY id DESC"
    ).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Recording {
                id: row.get(0)?,
                name: row.get(1)?,
                file_path: row.get(2)?,
                duration_seconds: row.get(3)?,
                size_bytes: row.get(4)?,
                created_at: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_recording(app: tauri::AppHandle, id: i64, name: String) -> Result<(), String> {
    let name = name.trim();
    validate_recording_name(name)?;
    let conn = db(&app)?;
    conn.execute(
        "UPDATE recordings SET name = ?1 WHERE id = ?2",
        params![name, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn delete_recording(app: tauri::AppHandle, id: i64) -> Result<(), String> {
    let conn = db(&app)?;
    let path: String = conn
        .query_row(
            "SELECT file_path FROM recordings WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let (_, recordings_dir) = app_dirs(&app)?;
    let selected = PathBuf::from(&path);
    let selected = fs::canonicalize(&selected).unwrap_or(selected);
    let recordings_dir = fs::canonicalize(&recordings_dir).unwrap_or(recordings_dir);
    if !selected.starts_with(&recordings_dir) {
        return Err("Refusing to delete a file outside Taur's recordings directory.".into());
    }
    conn.execute("DELETE FROM recordings WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    if selected.exists() {
        fs::remove_file(selected).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn position_dictation_widget(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
) -> tauri::Result<()> {
    if let Some(monitor) = app.primary_monitor()? {
        let monitor_position = monitor.position();
        let monitor_size = monitor.size();
        let window_size = window.outer_size()?;
        let margin = (24.0 * monitor.scale_factor()) as i32;
        let x =
            monitor_position.x + (monitor_size.width.saturating_sub(window_size.width) / 2) as i32;
        let y = monitor_position.y + monitor_size.height.saturating_sub(window_size.height) as i32
            - margin;
        window.set_position(tauri::PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

pub fn run() {
    let global_shortcuts = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, event| {
            if event.state != tauri_plugin_global_shortcut::ShortcutState::Pressed {
                return;
            }
            if let Ok(mut dictation) = app.state::<Mutex<DictationState>>().lock() {
                if dictation.pending_audio.is_none() {
                    dictation.target_window = current_foreground_window();
                }
            }
            if let Some(window) = app.get_webview_window("dictation-widget") {
                let is_visible = window.is_visible().unwrap_or(false);
                if is_visible {
                    if let Err(error) = window.hide() {
                        let _ = app.emit("dictation:error", error.to_string());
                    }
                } else {
                    if let Err(error) = position_dictation_widget(app, &window) {
                        eprintln!("Could not position dictation widget: {error}");
                    }
                    if let Err(error) = window.show() {
                        let _ = app.emit("dictation:error", error.to_string());
                    } else {
                        let _ = app.emit("dictation:show", ());
                    }
                }
            }
        })
        .build();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                if let Err(error) = window.show() {
                    eprintln!("Could not show the existing Taur window: {error}");
                } else if let Err(error) = window.set_focus() {
                    eprintln!("Could not focus the existing Taur window: {error}");
                }
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(global_shortcuts)
        .manage(Mutex::new(RecordingState::default()))
        .manage(Mutex::new(DictationState::default()))
        .manage(Mutex::new(None::<String>))
        .setup(|app| {
            if let Err(error) = app.global_shortcut().register(DEFAULT_DICTATION_SHORTCUT) {
                eprintln!("Could not register the default dictation shortcut: {error}");
            } else {
                match app.state::<Mutex<Option<String>>>().lock() {
                    Ok(mut shortcut) => *shortcut = Some(DEFAULT_DICTATION_SHORTCUT.to_string()),
                    Err(error) => {
                        eprintln!("Could not store the registered dictation shortcut: {error}")
                    }
                }
            }
            WebviewWindowBuilder::new(
                app,
                "dictation-widget",
                WebviewUrl::App("index.html".into()),
            )
            .title("Taur Dictation")
            .inner_size(360.0, 390.0)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .shadow(true)
            .focusable(false)
            .visible(false)
            .build()?;
            Ok(())
        })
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
            has_groq_api_key,
            save_groq_api_key,
            remove_groq_api_key_command,
            is_start_on_login_enabled,
            set_start_on_login_enabled,
            set_dictation_shortcut,
            start_dictation,
            cancel_dictation,
            finish_dictation,
            has_pending_dictation,
            retry_dictation,
            discard_pending_dictation,
            list_transcriptions,
            rename_transcription,
            delete_transcription,
            clear_transcriptions
        ])
        .run(tauri::generate_context!())
        .expect("error while running Taur");
}

fn validate_recording_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 120 {
        return Err("Recording name must contain between 1 and 120 characters.".into());
    }
    if name.chars().any(|character| {
        matches!(
            character,
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'..='\u{001F}'
        )
    }) {
        return Err("Recording name contains unsupported characters.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_normal_recording_names() {
        assert!(validate_recording_name("Morning interview").is_ok());
        assert!(validate_recording_name("Take 02").is_ok());
    }

    #[test]
    fn rejects_empty_long_or_unsafe_recording_names() {
        assert!(validate_recording_name("").is_err());
        assert!(validate_recording_name(&"a".repeat(121)).is_err());
        assert!(validate_recording_name("../outside").is_err());
        assert!(validate_recording_name("bad:name").is_err());
    }

    #[test]
    fn validates_groq_key_and_language_inputs() {
        assert!(validate_api_key("gsk-example").is_ok());
        assert!(validate_api_key("  ").is_err());
        assert!(validate_api_key("key\ninjected").is_err());
        assert_eq!(
            validate_language(Some("EN".into())).unwrap(),
            Some("en".into())
        );
        assert_eq!(validate_language(None).unwrap(), None);
        assert!(validate_language(Some("english".into())).is_err());
        assert!(validate_dictation_shortcut("CTRL+ALT+T").is_ok());
        assert!(validate_dictation_shortcut("CTRL+SHIFT+SPACE").is_ok());
        assert!(validate_dictation_shortcut("CTRL+ALT+DELETE").is_err());
    }

    #[test]
    fn dictation_wav_is_pcm16_and_decodable() {
        let captured = CapturedAudio {
            samples: vec![0, 1000, -1000],
            sample_rate: 16_000,
            channels: 1,
            error: None,
        };
        let temporary = create_temporary_wav(&captured).unwrap();
        let mut reader = hound::WavReader::open(temporary.path()).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.sample_rate, 16_000);
        assert_eq!(spec.bits_per_sample, 16);
        assert_eq!(spec.sample_format, hound::SampleFormat::Int);
        assert_eq!(
            reader
                .samples::<i16>()
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
            captured.samples
        );
    }
}
