import { useEffect, useState } from 'react'
import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import {
  Archive, ChevronRight, FileAudio, FolderOpen, Home, Mic, Pause,
  Play, RotateCcw, Settings, Square, Trash2, Volume2,
  Search, Pencil,
} from 'lucide-react'
import './App.css'

type Page = 'Home' | 'Recorder' | 'Text to Speech' | 'History' | 'Settings'
type Recording = { id: number; name: string; file_path: string; duration_seconds: number; size_bytes: number; created_at: string }

const pages: { name: Page; icon: typeof Home }[] = [
  { name: 'Home', icon: Home },
  { name: 'Recorder', icon: Mic },
  { name: 'Text to Speech', icon: Volume2 },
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
    try {
      setRecordings(await invoke<Recording[]>('list_recordings'))
    } catch (e) {
      setError(`Could not load recording history: ${String(e)}`)
    }
  }

  useEffect(() => {
    void refreshRecordings()
    invoke<string[]>('list_audio_devices').then(items => {
      setDevices(items)
      setDevice(items[0] ?? '')
    }).catch(e => setError(`Microphone unavailable: ${String(e)}`))
  }, [])

  useEffect(() => {
    if (!recording) return
    const timer = window.setInterval(async () => {
      try {
        const status = await invoke<{ level: number; paused: boolean; duration: number; error: string | null }>('recording_status')
        setLevel(status.level)
        setPaused(status.paused)
        setDuration(status.duration)
        if (status.error) setError(status.error)
      } catch (e) {
        setError(`Recording status unavailable: ${String(e)}`)
      }
    }, 100)
    return () => window.clearInterval(timer)
  }, [recording])

  const start = async () => {
    setError('')
    try {
      await invoke('start_recording', { deviceName: device || null })
      setRecording(true)
      setPaused(false)
      setDuration(0)
      setLevel(0)
    } catch (e) {
      setError(`Could not start recording: ${String(e)}`)
    }
  }

  const pause = async () => {
    try {
      await invoke(paused ? 'resume_recording' : 'pause_recording')
      setPaused(!paused)
    } catch (e) {
      setError(`Could not change recording state: ${String(e)}`)
    }
  }

  const stop = async () => {
    try {
      await invoke<Recording>('stop_recording')
      setRecording(false)
      setPaused(false)
      setDuration(0)
      setLevel(0)
      await refreshRecordings()
    } catch (e) {
      setError(`Could not save recording: ${String(e)}`)
      setRecording(false)
    }
  }

  const deleteRecording = async (id: number) => {
    try {
      await invoke('delete_recording', { id })
      await refreshRecordings()
    } catch (e) {
      setError(`Could not delete recording: ${String(e)}`)
    }
  }

  const renameRecording = async (recording: Recording) => {
    const name = window.prompt('Rename recording', recording.name)
    if (!name || !name.trim() || name.trim() === recording.name) return
    const bannedNameCharacters = new Set(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
    const safeName = Array.from(name.trim())
      .map(character => bannedNameCharacters.has(character) || character.charCodeAt(0) < 32 ? '-' : character)
      .join('')
      .slice(0, 120)
    if (!safeName) return
    try {
      await invoke('rename_recording', { id: recording.id, name: safeName })
      await refreshRecordings()
    } catch (e) {
      setError(`Could not rename recording: ${String(e)}`)
    }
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
        <div className="engine-status"><span className="status-dot" />Local recording ready</div>
      </aside>

      <main>
        {error && <div className="error-banner">{error}<button onClick={() => setError('')} aria-label="Dismiss error">×</button></div>}
        {page === 'Home' && <HomePage recordings={recordings} setPage={setPage} start={start} recording={recording} />}
        {page === 'Recorder' && <RecorderPage devices={devices} device={device} setDevice={setDevice} recording={recording} paused={paused} duration={duration} level={level} start={start} pause={pause} stop={stop} />}
        {page === 'Text to Speech' && <TtsPage />}
        {page === 'History' && <HistoryPage recordings={recordings} refresh={refreshRecordings} remove={deleteRecording} rename={renameRecording} />}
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
        <div className="hero-copy"><span className="pill"><span />SYSTEM READY</span><h2>Turn your voice<br />into action.</h2><p>Record and manage clear audio locally, with no account or internet required.</p></div>
        <button className="record-orb" onClick={() => setPage('Recorder')} aria-label="Open recorder"><Mic size={28} /></button>
        <div className="platform-note">Windows <strong>· Linux — Coming Soon</strong></div>
      </section>
      <section className="panel">
        <div className="panel-title"><div><span>QUICK ACTIONS</span><h3>Start creating</h3></div></div>
        <button className="quick-row" onClick={() => setPage('Recorder')}><span className="quick-icon blue"><Mic size={19}/></span><div><strong>Record audio</strong><small>Capture from your microphone</small></div><ChevronRight size={17}/></button>
        <button className="quick-row" onClick={() => setPage('Text to Speech')}><span className="quick-icon gold"><Volume2 size={19}/></span><div><strong>Create speech</strong><small>Play text with system voices</small></div><ChevronRight size={17}/></button>
      </section>
      <section className="panel recent">
        <div className="panel-title"><div><span>LIBRARY</span><h3>Recent recordings</h3></div><button className="text-button" onClick={() => setPage('History')}>View all</button></div>
        {recordings.slice(0, 4).map(r => <div className="recording-row" key={r.id}><button className="mini-play" onClick={() => { const audio = new Audio(convertFileSrc(r.file_path)); audio.onerror = () => window.alert('This recording file is missing or cannot be played.'); void audio.play().catch(() => window.alert('This recording file is missing or cannot be played.')) }}><Play size={14}/></button><div><strong>{r.name}</strong><small>{formatTime(r.duration_seconds)} · {new Date(r.created_at).toLocaleDateString()}</small></div></div>)}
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
        <div className="timer" role="timer">{formatTime(props.duration)}</div>
        <div className="meter" aria-label="Live microphone input level">{bars}</div>
        <div className="transport">
          {!props.recording ? <button className="transport-main" onClick={props.start} aria-label="Start recording"><Mic size={22}/></button> :
            <>
              <button className="transport-secondary" onClick={props.pause} aria-label={props.paused ? 'Resume recording' : 'Pause recording'}>{props.paused ? <RotateCcw size={20}/> : <Pause size={20}/>}</button>
              <button className="transport-main stop" onClick={props.stop} aria-label="Stop and save recording"><Square size={18} fill="currentColor"/></button>
            </>}
        </div>
      </div>
      <aside className="settings-card">
        <h3>Recording setup</h3>
        <label>Microphone<select value={props.device} onChange={e => props.setDevice(e.target.value)} disabled={props.recording}><option value="">Default microphone</option>{props.devices.map(d => <option key={d}>{d}</option>)}</select></label>
        <label>Save location<button className="location" disabled><FolderOpen size={16}/><span>App data / Recordings</span></button></label>
        <div className="format-row"><span>FORMAT</span><strong>WAV · 16-bit PCM</strong></div>
      </aside>
    </section>
  </>
}

function TtsPage() {
  const [text, setText] = useState('')
  const [speaking, setSpeaking] = useState(false)
  const [rate, setRate] = useState(1)
  const [voiceName, setVoiceName] = useState('')
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([])

  useEffect(() => {
    const loadVoices = () => setVoices(window.speechSynthesis?.getVoices() ?? [])
    loadVoices()
    window.speechSynthesis?.addEventListener('voiceschanged', loadVoices)
    return () => window.speechSynthesis?.removeEventListener('voiceschanged', loadVoices)
  }, [])

  const speak = () => {
    if (!text.trim()) return
    const utterance = new SpeechSynthesisUtterance(text)
    utterance.rate = rate
    const voice = voices.find(item => item.name === voiceName)
    if (voice) utterance.voice = voice
    utterance.onend = () => setSpeaking(false)
    utterance.onerror = () => setSpeaking(false)
    setSpeaking(true)
    window.speechSynthesis.speak(utterance)
  }

  const stop = () => {
    window.speechSynthesis.cancel()
    setSpeaking(false)
  }

  return <>
    <Header eyebrow="System voices" title="Text to Speech" />
    <div className="work-grid">
      <section className="panel form-panel">
        <h3>Text</h3>
        <textarea className="tts-text" value={text} onChange={e => setText(e.target.value)} placeholder="Enter text to read aloud…"/>
        <button className="primary full" onClick={speaking ? stop : speak}>{speaking ? <Square size={16}/> : <Play size={16}/>} {speaking ? 'Stop speech' : 'Play speech'}</button>
      </section>
      <section className="panel form-panel">
        <h3>Voice settings</h3>
        <label>Voice<select value={voiceName} onChange={e => setVoiceName(e.target.value)}><option value="">System default</option>{voices.map(voice => <option value={voice.name} key={`${voice.name}-${voice.lang}`}>{voice.name} ({voice.lang})</option>)}</select></label>
        <label>Speed <input type="range" min="0.5" max="2" step="0.1" value={rate} onChange={e => setRate(Number(e.target.value))}/><strong>{rate.toFixed(1)}×</strong></label>
        <small className="progress-text">Uses voices installed by Windows and available in the browser engine. Offline availability depends on the selected voice.</small>
      </section>
    </div>
  </>
}

function HistoryPage({ recordings, refresh, remove, rename }: { recordings: Recording[]; refresh: () => void; remove: (id: number) => void; rename: (recording: Recording) => void }) {
  const [search, setSearch] = useState('')
  const filtered = recordings.filter(r => r.name.toLowerCase().includes(search.toLowerCase()))
  const play = (recording: Recording) => {
    const audio = new Audio(convertFileSrc(recording.file_path))
    audio.onerror = () => window.alert('The recording file is missing or cannot be played.')
    void audio.play().catch(() => window.alert('The recording file is missing or cannot be played.'))
  }
  return <>
    <Header eyebrow="Audio library" title="Recording history" action={<button className="icon-button" onClick={refresh} title="Refresh"><RotateCcw size={16}/></button>}/>
    <div className="search-box"><Search size={17}/><input value={search} onChange={e => setSearch(e.target.value)} placeholder="Search recordings"/></div>
    <section className="history-list">
      {filtered.map(r => <div className="history-row" key={r.id}>
        <button className="mini-play" onClick={() => play(r)} aria-label={`Play ${r.name}`}><Play size={14}/></button>
        <div className="history-name"><strong>{r.name}</strong><small>{new Date(r.created_at).toLocaleString()}</small></div>
        <span>{formatTime(r.duration_seconds)}</span><span>{(r.size_bytes / 1024 / 1024).toFixed(1)} MB</span>
        <div className="history-actions"><button className="icon-button" onClick={() => rename(r)} title="Rename recording"><Pencil size={16}/></button><button className="icon-button danger" onClick={() => { if (window.confirm(`Delete "${r.name}"?`)) remove(r.id) }} title="Delete recording"><Trash2 size={16}/></button></div>
      </div>)}
      {filtered.length === 0 && <div className="empty-state large"><FileAudio size={34}/><span>{recordings.length ? 'No matching recordings' : 'No recordings yet'}</span></div>}
    </section>
  </>
}

function SettingsPage({ devices, device, setDevice }: { devices: string[]; device: string; setDevice: (d: string) => void }) {
  return <>
    <Header eyebrow="Preferences" title="Settings"/>
    <div className="settings-grid">
      <section className="panel form-panel"><h3>Audio</h3><label>Microphone<select value={device} onChange={e => setDevice(e.target.value)}><option value="">Default microphone</option>{devices.map(d => <option key={d}>{d}</option>)}</select></label><label>Recording location<button className="location" disabled><FolderOpen size={16}/><span>App data / Recordings</span></button></label></section>
      <section className="panel form-panel"><h3>Privacy</h3><p className="muted">Taur records locally and does not require an account or internet connection for recording.</p></section>
      <section className="panel form-panel"><h3>About Taur</h3><p className="muted">Taur 0.1.0</p><p className="muted">Windows application · Linux — Coming Soon</p></section>
    </div>
  </>
}

export default App
