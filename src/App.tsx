import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { convertFileSrc } from '@tauri-apps/api/core'
import { open as openFileDialog } from '@tauri-apps/plugin-dialog'
import {
  Archive, ChevronRight, Download, FileAudio, FolderOpen, Home,
  Mic, Mic2, Pause, Play, RotateCcw, Settings, Square, Trash2,
  Volume2, WandSparkles, Languages, Cpu, Search, Copy, Upload,
} from 'lucide-react'
import './App.css'

type Page = 'Home' | 'Recorder' | 'Speech to Text' | 'Text to Speech' | 'Dictation' | 'AI Models' | 'History' | 'Settings'
type Recording = { id: number; name: string; file_path: string; duration_seconds: number; size_bytes: number; created_at: string }

const pages: { name: Page; icon: typeof Home }[] = [
  { name: 'Home', icon: Home },
  { name: 'Recorder', icon: Mic },
  { name: 'Speech to Text', icon: Languages },
  { name: 'Text to Speech', icon: Volume2 },
  { name: 'Dictation', icon: Mic2 },
  { name: 'AI Models', icon: Cpu },
  { name: 'History', icon: Archive },
  { name: 'Settings', icon: Settings },
]

const formatTime = (seconds: number) => {
  const s = Math.max(0, Math.floor(seconds))
  return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`
}

function App() {
  const [page, setPage] = useState<Page>('Home')
  const [devices, setDevices] = useState<string[]>([])
  const [device, setDevice] = useState('')
  const [recordings, setRecordings] = useState<Recording[]>([])
  const [recording, setRecording] = useState(false)
  const [paused, setPaused] = useState(false)
  const [duration, setDuration] = useState(0)
  const [level, setLevel] = useState(0)
  const [error, setError] = useState('')

  const refreshRecordings = async () => {
    try { setRecordings(await invoke<Recording[]>('list_recordings')) } catch (e) { setError(String(e)) }
  }

  useEffect(() => {
    refreshRecordings()
    invoke<string[]>('list_audio_devices').then((items) => {
      setDevices(items); setDevice(items[0] ?? '')
    }).catch((e) => setError(String(e)))
  }, [])

  useEffect(() => {
    if (!recording) return
    const timer = window.setInterval(async () => {
      try {
        const status = await invoke<{ level: number; paused: boolean; duration: number; error: string | null }>('recording_status')
        setLevel(status.level); setPaused(status.paused); setDuration(status.duration)
        if (status.error) setError(status.error)
      } catch (e) { setError(String(e)) }
    }, 100)
    return () => window.clearInterval(timer)
  }, [recording])

  const start = async () => {
    setError('')
    try {
      await invoke('start_recording', { deviceName: device || null })
      setRecording(true); setPaused(false); setDuration(0)
    } catch (e) { setError(String(e)) }
  }
  const pause = async () => {
    await invoke(paused ? 'resume_recording' : 'pause_recording'); setPaused(!paused)
  }
  const stop = async () => {
    try {
      await invoke<Recording>('stop_recording')
      setRecording(false); setPaused(false); setDuration(0); setLevel(0)
      await refreshRecordings()
    } catch (e) { setError(String(e)) }
  }

  const deleteRecording = async (id: number) => {
    await invoke('delete_recording', { id }); await refreshRecordings()
  }

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <img src="/taur-icon.png" alt="Taur" />
          <div><strong>Taur</strong><span>Voice Studio</span></div>
        </div>
        <nav>
          {pages.map(({ name, icon: Icon }) => (
            <button key={name} className={page === name ? 'active' : ''} onClick={() => setPage(name)}>
              <Icon size={18} /><span>{name}</span>
            </button>
          ))}
        </nav>
        <div className="engine-status"><span className="status-dot" />Offline recording ready</div>
      </aside>

      <main>
        {error && <div className="error-banner">{error}<button onClick={() => setError('')}>×</button></div>}
        {page === 'Home' && <HomePage recordings={recordings} setPage={setPage} start={start} recording={recording} />}
        {page === 'Recorder' && <RecorderPage devices={devices} device={device} setDevice={setDevice} recording={recording} paused={paused} duration={duration} level={level} start={start} pause={pause} stop={stop} />}
        {page === 'Speech to Text' && <SpeechPage recordings={recordings} setPage={setPage} />}
        {page === 'Text to Speech' && <TtsPage />}
        {page === 'Dictation' && <DictationPage />}
        {page === 'AI Models' && <ModelsPage />}
        {page === 'History' && <HistoryPage recordings={recordings} refresh={refreshRecordings} remove={deleteRecording} />}
        {page === 'Settings' && <SettingsPage devices={devices} device={device} setDevice={setDevice} />}
      </main>
    </div>
  )
}

function Header({ eyebrow, title, action }: { eyebrow: string; title: string; action?: React.ReactNode }) {
  return <header className="page-header"><div><span>{eyebrow}</span><h1>{title}</h1></div>{action}</header>
}

function HomePage({ recordings, setPage, start, recording }: { recordings: Recording[]; setPage: (p: Page) => void; start: () => void; recording: boolean }) {
  return <>
    <Header eyebrow="Good to see you" title="Voice workspace" action={<button className="primary" onClick={start}><Mic size={17} />{recording ? 'Recording…' : 'Quick record'}</button>} />
    <div className="dashboard-grid">
      <section className="hero-card">
        <div className="hero-copy"><span className="pill"><span />SYSTEM READY</span><h2>Turn your voice<br />into action.</h2><p>Record, transcribe and create speech from one focused workspace.</p></div>
        <button className="record-orb" onClick={() => setPage('Recorder')}><Mic size={28} /></button>
        <div className="platform-note">Windows available <strong>· Linux — Coming Soon</strong></div>
      </section>
      <section className="panel">
        <div className="panel-title"><div><span>QUICK ACTIONS</span><h3>Start creating</h3></div></div>
        <button className="quick-row" onClick={() => setPage('Speech to Text')}><span className="quick-icon blue"><Languages size={19}/></span><div><strong>Transcribe audio</strong><small>Convert speech to text</small></div><ChevronRight size={17}/></button>
        <button className="quick-row" onClick={() => setPage('Dictation')}><span className="quick-icon purple"><Mic2 size={19}/></span><div><strong>Start dictation</strong><small>Type with your voice</small></div><ChevronRight size={17}/></button>
        <button className="quick-row" onClick={() => setPage('Text to Speech')}><span className="quick-icon gold"><Volume2 size={19}/></span><div><strong>Create speech</strong><small>Generate voice audio</small></div><ChevronRight size={17}/></button>
      </section>
      <section className="panel recent">
        <div className="panel-title"><div><span>LIBRARY</span><h3>Recent recordings</h3></div><button className="text-button" onClick={() => setPage('History')}>View all</button></div>
        {recordings.slice(0, 4).map(r => <div className="recording-row" key={r.id}><button className="mini-play" onClick={() => { const audio = new Audio(convertFileSrc(r.file_path)); void audio.play() }}><Play size={14}/></button><div><strong>{r.name}</strong><small>{formatTime(r.duration_seconds)} · {new Date(r.created_at).toLocaleDateString()}</small></div></div>)}
        {recordings.length === 0 && <div className="empty-state"><FileAudio size={28}/><span>No recordings yet</span></div>}
      </section>
    </div>
  </>
}

function RecorderPage(props: { devices: string[]; device: string; setDevice: (d: string) => void; recording: boolean; paused: boolean; duration: number; level: number; start: () => void; pause: () => void; stop: () => void }) {
  const bars = Array.from({ length: 44 }, (_, i) => {
    const active = props.level > (44 - i) / 44 * 0.42
    const height = 8 + (i % 9) * 3
    return <span key={i} className={active ? 'bar active' : 'bar'} style={{ height }} />
  })
  return <>
    <Header eyebrow="Audio capture" title="Recorder" />
    <section className="recorder-layout">
      <div className="meter-card">
        <div className="recorder-status"><span className={props.recording ? 'live-dot' : 'idle-dot'} />{props.recording ? (props.paused ? 'PAUSED' : 'RECORDING') : 'READY'}</div>
        <div className="timer">{formatTime(props.duration)}</div>
        <div className="meter">{bars}</div>
        <div className="transport">
          {!props.recording ? <button className="transport-main" onClick={props.start}><Mic size={22}/></button> :
            <>
              <button className="transport-secondary" onClick={props.pause}>{props.paused ? <RotateCcw size={20}/> : <Pause size={20}/>}</button>
              <button className="transport-main stop" onClick={props.stop}><Square size={18} fill="currentColor"/></button>
            </>}
        </div>
      </div>
      <aside className="settings-card">
        <h3>Recording setup</h3>
        <label>Microphone<select value={props.device} onChange={e => props.setDevice(e.target.value)}><option value="">Default microphone</option>{props.devices.map(d => <option key={d}>{d}</option>)}</select></label>
        <label>Save location<button className="location"><FolderOpen size={16}/><span>App data / Recordings</span></button></label>
        <div className="format-row"><span>FORMAT</span><strong>WAV · 16-bit</strong></div>
      </aside>
    </section>
  </>
}

function SpeechPage({ recordings, setPage }: { recordings: Recording[]; setPage: (page: Page) => void }) {
  const [text, setText] = useState('')
  const [progress, setProgress] = useState('')
  const [selected, setSelected] = useState('')
  const [model, setModel] = useState('whisper-large-v3-turbo')
  const [language, setLanguage] = useState('')
  const [busy, setBusy] = useState(false)
  const [keyConfigured, setKeyConfigured] = useState<boolean | null>(null)

  useEffect(() => {
    invoke<boolean>('groq_key_status')
      .then(setKeyConfigured)
      .catch(error => setProgress(`Could not access the credential store: ${String(error)}`))
  }, [])

  const importAudio = async () => {
    try {
      const path = await openFileDialog({
        multiple: false,
        directory: false,
        filters: [{ name: 'Audio files', extensions: ['wav', 'mp3', 'm4a', 'mp4', 'ogg', 'oga', 'opus', 'flac', 'webm', 'aac'] }],
      })
      if (typeof path === 'string') setSelected(path)
    } catch (error) {
      setProgress(`Could not open the audio file picker: ${String(error)}`)
    }
  }

  const transcribe = async () => {
    if (!selected) { setProgress('Select a recording or import an audio file first.'); return }
    if (keyConfigured === false) { setProgress('Add your Groq API key in Settings before transcribing.'); return }
    setBusy(true)
    setProgress('Uploading audio to Groq…')
    try {
      const result = await invoke<string>('transcribe_audio', {
        filePath: selected,
        model,
        language: language || null,
      })
      setText(result)
      setProgress('Transcription complete.')
    } catch (error) {
      setProgress(String(error))
    } finally {
      setBusy(false)
    }
  }

  const copyText = async () => {
    try {
      await navigator.clipboard.writeText(text)
      setProgress('Transcript copied to clipboard.')
    } catch (error) {
      setProgress(`Could not copy transcript: ${String(error)}`)
    }
  }

  const exportText = () => {
    const url = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }))
    const link = document.createElement('a')
    link.href = url
    link.download = 'Taur-transcription.txt'
    link.click()
    URL.revokeObjectURL(url)
  }

  const selectedName = selected.split(/[\\/]/).pop()

  return <>
    <Header eyebrow="Convert speech" title="Speech to Text" />
    <div className="work-grid">
      <section className="panel form-panel">
        <h3>Source audio</h3>
        <select value={selected} onChange={e => setSelected(e.target.value)}>
          <option value="">Choose a recording</option>
          {recordings.map(recording => <option value={recording.file_path} key={recording.id}>{recording.name}</option>)}
        </select>
        <button className="location import-audio" onClick={importAudio}><Upload size={16}/><span>{selectedName || 'Import an audio file'}</span></button>
        <label>Model<select value={model} onChange={e => setModel(e.target.value)}>
          <option value="whisper-large-v3-turbo">Whisper Large v3 Turbo</option>
          <option value="whisper-large-v3">Whisper Large v3</option>
        </select></label>
        <label>Language<select value={language} onChange={e => setLanguage(e.target.value)}>
          <option value="">Auto-detect</option>
          <option value="en">English</option><option value="es">Spanish</option><option value="fr">French</option>
          <option value="de">German</option><option value="it">Italian</option><option value="ja">Japanese</option>
          <option value="pt">Portuguese</option><option value="zh">Chinese</option><option value="hi">Hindi</option>
        </select></label>
        <button className="primary full" onClick={transcribe} disabled={busy || keyConfigured === null}>
          <WandSparkles size={17}/>{busy ? 'Transcribing…' : 'Transcribe with Groq'}
        </button>
        {keyConfigured === false && <small className="progress-text">Groq API key required. <button className="inline-link" onClick={() => setPage('Settings')}>Open Settings</button></small>}
        {progress && <small className="progress-text" role="status">{progress}</small>}
        <small className="progress-text">Online transcription uses your Groq account and is subject to its limits.</small>
      </section>
      <section className="panel transcription">
        <div className="panel-title"><div><span>RESULT</span><h3>Transcript</h3></div><div className="result-actions">
          <button className="icon-button" onClick={copyText} disabled={!text} title="Copy transcript"><Copy size={16}/></button>
          <button className="icon-button" onClick={exportText} disabled={!text} title="Export as TXT"><Download size={16}/></button>
        </div></div>
        <textarea value={text} onChange={e => setText(e.target.value)} placeholder="Transcribed text will appear here…"/>
      </section>
    </div>
  </>
}

function TtsPage() {
  const [text, setText] = useState('')
  const [speaking, setSpeaking] = useState(false)
  const speak = () => {
    if (!text.trim()) return
    const utterance = new SpeechSynthesisUtterance(text)
    utterance.onend = () => setSpeaking(false)
    setSpeaking(true); window.speechSynthesis.speak(utterance)
  }
  return <>
    <Header eyebrow="Create voice" title="Text to Speech" />
    <div className="work-grid">
      <section className="panel form-panel"><h3>Text</h3><textarea className="tts-text" value={text} onChange={e => setText(e.target.value)} placeholder="Enter the text you want to turn into speech…"/><button className="primary full" onClick={speaking ? () => window.speechSynthesis.cancel() : speak}>{speaking ? <Square size={16}/> : <Play size={16}/>} {speaking ? 'Stop speech' : 'Generate & play'}</button></section>
      <section className="panel form-panel"><h3>Voice settings</h3><label>Voice<select><option>System default</option></select></label><label>Language<select><option>Auto detect</option><option>English</option></select></label><label>Speed <input type="range" min="0.5" max="2" step="0.1" defaultValue="1"/></label></section>
    </div>
  </>
}

function DictationPage() {
  return <>
    <Header eyebrow="System-wide input" title="Dictation" />
    <section className="dictation-card"><div className="dictation-icon"><Mic2 size={34}/></div><h2>Voice dictation</h2><p>Global dictation requires native global-shortcut and text insertion permissions.</p><div className="shortcut"><span>Start / stop</span><kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>Space</kbd></div><button className="primary" disabled><Mic size={16}/>Unavailable until platform integration is configured</button></section>
  </>
}

function ModelsPage() {
  const models = [
    { name: 'Whisper.cpp', type: 'Offline Speech to Text', size: 'Model download not available yet', status: 'Coming soon' },
    { name: 'Piper', type: 'Offline Text to Speech', size: 'Voice download not available yet', status: 'Coming soon' },
  ]
  return <><Header eyebrow="Local engines" title="AI Models"/><section className="models-list">{models.map(m => <div className="model-row" key={m.name}><div className="model-icon"><Cpu size={20}/></div><div><strong>{m.name}</strong><small>{m.type} · {m.size}</small></div><span className="model-status">{m.status}</span><button className="icon-button" title="Model downloads are not available yet" disabled><Download size={17}/></button></div>)}</section></>
}

function HistoryPage({ recordings, refresh, remove }: { recordings: Recording[]; refresh: () => void; remove: (id: number) => void }) {
  const [search, setSearch] = useState('')
  const filtered = recordings.filter(r => r.name.toLowerCase().includes(search.toLowerCase())
  )
  return <>
    <Header eyebrow="Audio library" title="Recording history" action={<button className="icon-button" onClick={refresh} title="Refresh"><RotateCcw size={16}/></button>}/>
    <div className="search-box"><Search size={17}/><input value={search} onChange={e => setSearch(e.target.value)} placeholder="Search recordings"/></div>
    <section className="history-list">{filtered.map(r => <div className="history-row" key={r.id}><button className="mini-play" onClick={() => { const audio = new Audio(convertFileSrc(r.file_path)); void audio.play() }}><Play size={14}/></button><div className="history-name"><strong>{r.name}</strong><small>{new Date(r.created_at).toLocaleString()}</small></div><span>{formatTime(r.duration_seconds)}</span><span>{(r.size_bytes / 1024 / 1024).toFixed(1)} MB</span><button className="icon-button danger" onClick={() => remove(r.id)}><Trash2 size={16}/></button></div>)}{filtered.length === 0 && <div className="empty-state large"><FileAudio size={34}/><span>No matching recordings</span></div>}</section>
  </>
}

function SettingsPage({ devices, device, setDevice }: { devices: string[]; device: string; setDevice: (d: string) => void }) {
  const [key, setKey] = useState('')
  const [keyConfigured, setKeyConfigured] = useState<boolean | null>(null)
  const [providerStatus, setProviderStatus] = useState('')
  const [providerBusy, setProviderBusy] = useState(false)

  const refreshKeyStatus = async () => {
    try {
      setKeyConfigured(await invoke<boolean>('groq_key_status'))
    } catch (error) {
      setProviderStatus(`Could not access the credential store: ${String(error)}`)
    }
  }

  useEffect(() => { void refreshKeyStatus() }, [])

  const saveKey = async () => {
    if (!key.trim()) {
      setProviderStatus('Enter a Groq API key before saving.')
      return
    }
    try {
      await invoke('save_groq_api_key', { value: key.trim() })
      setKey('')
      setKeyConfigured(true)
      setProviderStatus('Groq API key saved securely.')
    } catch (error) {
      setProviderStatus(String(error))
    }
  }

  const testConnection = async () => {
    setProviderBusy(true)
    setProviderStatus('Checking Groq connection…')
    try {
      setProviderStatus(await invoke<string>('validate_groq_connection'))
    } catch (error) {
      setProviderStatus(String(error))
    } finally {
      setProviderBusy(false)
    }
  }

  const removeKey = async () => {
    try {
      await invoke('delete_groq_api_key')
      setKeyConfigured(false)
      setProviderStatus('Groq API key removed.')
    } catch (error) {
      setProviderStatus(String(error))
    }
  }

  return <>
    <Header eyebrow="Preferences" title="Settings"/>
    <div className="settings-grid">
      <section className="panel form-panel"><h3>Audio</h3><label>Microphone<select value={device} onChange={e => setDevice(e.target.value)}><option value="">Default microphone</option>{devices.map(d => <option key={d}>{d}</option>)}</select></label><label>Recording location<button className="location"><FolderOpen size={16}/><span>App data / Recordings</span></button></label></section>
      <section className="panel form-panel">
        <h3>Groq speech-to-text</h3>
        <p className="muted">Taur is free. Groq API usage is subject to Groq account pricing and limits.</p>
        <label>Groq API key<input type="password" value={key} onChange={e => setKey(e.target.value)} placeholder="gsk_…" autoComplete="new-password"/></label>
        <div className="provider-actions">
          <button className="primary" onClick={saveKey} disabled={!key.trim()}>Save securely</button>
          <button className="secondary-button" onClick={testConnection} disabled={providerBusy || !keyConfigured}>{providerBusy ? 'Checking…' : 'Test connection'}</button>
          <button className="secondary-button" onClick={removeKey} disabled={!keyConfigured}>Remove key</button>
        </div>
        <small className="progress-text" role="status">{providerStatus || (keyConfigured ? 'API key saved in the OS credential manager.' : keyConfigured === false ? 'No Groq API key saved.' : 'Checking saved key…')}</small>
      </section>
      <section className="panel form-panel"><h3>Privacy</h3><p className="muted">Taur does not require an API key for local recording. Online transcription is sent only when you explicitly use it.</p></section>
      <section className="panel form-panel"><h3>About Taur</h3><p className="muted">Taur 0.1.0</p><p className="muted">Windows available · Linux — Coming Soon</p></section>
    </div>
  </>
}

export default App
