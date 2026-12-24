use std::sync::{Arc, Mutex};
use std::path::PathBuf;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::{Manager, State};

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
    if samples.is_empty() {
        guard.samples = Arc::new(Mutex::new(Vec::new()));
        guard.level = Arc::new(Mutex::new(0.0));
        guard.paused = Arc::new(Mutex::new(false));
        guard.error = Arc::new(Mutex::new(None));
        return Err("No microphone audio was captured. Check the microphone, permission, or selected device, then try again.".into());
    }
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
    let name = name.trim();
    validate_recording_name(name)?;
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

pub fn run() {
    tauri::Builder::default()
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
            delete_recording
        ])
        .run(tauri::generate_context!())
        .expect("error while running Taur");
}

fn validate_recording_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 120 {
        return Err("Recording name must contain between 1 and 120 characters.".into());
    }
    if name.chars().any(|character| matches!(character, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'..='\u{001F}')) {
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
}
