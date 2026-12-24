import { useEffect, useRef, useState } from 'react'
import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  Archive, ChevronRight, FileAudio, FolderOpen, Home, Mic, Pause,
  Play, RotateCcw, Settings, Square, Trash2, Volume2,
  Search, Pencil, FileText, ClipboardCopy, X, Check,
} from 'lucide-react'
import './App.css'

type Page = 'Home' | 'Recorder' | 'Dictation' | 'Text to Speech' | 'History' | 'Transcription History' | 'Settings'
type Recording = { id: number; name: string; file_path: string; duration_seconds: number; size_bytes: number; created_at: string }
type Transcription = { id: number; title: string; text: string; language: string | null; created_at: string }
type DictationResult = { id: number; text: string; inserted: boolean; insertion_warning: string | null }

const pages: { name: Page; icon: typeof Home }[] = [
  { name: 'Home', icon: Home },
  { name: 'Recorder', icon: Mic },
  { name: 'Dictation', icon: FileText },
  { name: 'Text to Speech', icon: Volume2 },
  { name: 'History', icon: Archive },
  { name: 'Transcription History', icon: FileText },
  { name: 'Settings', icon: Settings },
]

const formatTime = (seconds: number) => {
  const s = Math.max(0, Math.floor(seconds))
  return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`
}
const shortcutLabels: Record<string, string> = {
  'CTRL+ALT+T': 'Ctrl + Alt + T',
  'CTRL+SHIFT+SPACE': 'Ctrl + Shift + Space',
  'CTRL+ALT+SPACE': 'Ctrl + Alt + Space',
  'ALT+SHIFT+D': 'Alt + Shift + D',
}
const formatShortcut = (shortcut: string) => shortcutLabels[shortcut] ?? 'Ctrl + Alt + T'

function App() {
  return getCurrentWindow().label === 'dictation-widget' ? <DictationWidget /> : <MainApp />
}

function MainApp() {
  const [page, setPage] = useState<Page>('Home')
  const [devices, setDevices] = useState<string[]>([])
  const [device, setDevice] = useState('')
  const [recordings, setRecordings] = useState<Recording[]>([])
  const [hasGroqKey, setHasGroqKey] = useState(false)
  const [startOnLogin, setStartOnLogin] = useState(false)
  const [dictationShortcut, setDictationShortcut] = useState(() => localStorage.getItem('taur.dictationShortcut') ?? 'CTRL+ALT+T')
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

  const refreshGroqKey = async () => {
    try {
      setHasGroqKey(await invoke<boolean>('has_groq_api_key'))
    } catch (e) {
      setError(`Could not check Groq credential status: ${String(e)}`)
    }
  }

  const selectDevice = (name: string) => {
    setDevice(name)
    localStorage.setItem('taur.microphone', name)
  }

  useEffect(() => {
    void refreshRecordings()
    void refreshGroqKey()
    invoke<boolean>('is_start_on_login_enabled').then(setStartOnLogin).catch(e => setError(`Could not check the Windows startup setting: ${String(e)}`))
    const savedShortcut = localStorage.getItem('taur.dictationShortcut') ?? 'CTRL+ALT+T'
    invoke('set_dictation_shortcut', { shortcut: savedShortcut }).catch(e => setError(`Could not restore the dictation shortcut: ${String(e)}`))
    invoke<string[]>('list_audio_devices').then(items => {
      const saved = localStorage.getItem('taur.microphone') ?? ''
      const selected = items.includes(saved) ? saved : (items[0] ?? '')
      localStorage.setItem('taur.microphone', selected)
      setDevices(items)
      setDevice(selected)
    }).catch(e => setError(`Microphone unavailable: ${String(e)}`))
  }, [])

  const updateStartup = async (enabled: boolean) => {
    await invoke('set_start_on_login_enabled', { enabled })
    setStartOnLogin(enabled)
  }

  const updateShortcut = async (shortcut: string) => {
    await invoke('set_dictation_shortcut', { shortcut })
    localStorage.setItem('taur.dictationShortcut', shortcut)
    setDictationShortcut(shortcut)
  }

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
        <div className="engine-status"><span className="status-dot" />{formatShortcut(dictationShortcut)} · Dictation</div>
      </aside>

      <main>
        {error && <div className="error-banner">{error}<button onClick={() => setError('')} aria-label="Dismiss error">×</button></div>}
        {page === 'Home' && <HomePage recordings={recordings} setPage={setPage} start={start} recording={recording} dictationShortcut={formatShortcut(dictationShortcut)} />}
        {page === 'Recorder' && <RecorderPage devices={devices} device={device} setDevice={selectDevice} recording={recording} paused={paused} duration={duration} level={level} start={start} pause={pause} stop={stop} />}
        {page === 'Dictation' && <DictationPage hasGroqKey={hasGroqKey} openSettings={() => setPage('Settings')} shortcut={formatShortcut(dictationShortcut)} />}
        {page === 'Text to Speech' && <TtsPage />}
        {page === 'History' && <HistoryPage recordings={recordings} refresh={refreshRecordings} remove={deleteRecording} rename={renameRecording} />}
        {page === 'Transcription History' && <TranscriptionHistoryPage reportError={setError} />}
        {page === 'Settings' && <SettingsPage devices={devices} device={device} setDevice={selectDevice} hasGroqKey={hasGroqKey} refreshGroqKey={refreshGroqKey} startOnLogin={startOnLogin} updateStartup={updateStartup} dictationShortcut={dictationShortcut} updateShortcut={updateShortcut} reportError={setError} />}
      </main>
    </div>
  )
}

function Header({ eyebrow, title, action }: { eyebrow: string; title: string; action?: React.ReactNode }) {
  return <header className="page-header"><div><span>{eyebrow}</span><h1>{title}</h1></div>{action}</header>
}

function HomePage({ recordings, setPage, start, recording, dictationShortcut }: { recordings: Recording[]; setPage: (p: Page) => void; start: () => void; recording: boolean; dictationShortcut: string }) {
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
        <button className="quick-row" onClick={() => setPage('Dictation')}><span className="quick-icon blue"><FileText size={19}/></span><div><strong>Voice dictation</strong><small>Press {dictationShortcut} from any app</small></div><ChevronRight size={17}/></button>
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

function DictationPage({ hasGroqKey, openSettings, shortcut }: { hasGroqKey: boolean; openSettings: () => void; shortcut: string }) {
  return <>
    <Header eyebrow="Global voice typing" title="Dictation" />
    <section className="dictation-page">
      <div className="dictation-page-icon"><Mic size={30}/></div>
      <h2>Speak into any app</h2>
      <p>Press the shortcut, explicitly start recording in the floating widget, then stop to transcribe. Taur inserts the result only when enabled and the original app remains active.</p>
      <div className="shortcut">{shortcut.split(' + ').map(key => <kbd key={key}>{key}</kbd>)}</div>
      <div className={hasGroqKey ? 'credential-state ready' : 'credential-state'}>
        <span className="status-dot" />{hasGroqKey ? 'Groq key saved in Windows Credential Manager' : 'Groq API key setup required'}
      </div>
      {!hasGroqKey && <button className="primary" onClick={openSettings}>Set up Groq</button>}
      <small>Audio is not sent until you stop a recording. Cancel discards it locally.</small>
    </section>
  </>
}

function DictationWidget() {
  const [recording, setRecording] = useState(false)
  const [processing, setProcessing] = useState(false)
  const [paused, setPaused] = useState(false)
  const [duration, setDuration] = useState(0)
  const [level, setLevel] = useState(0)
  const [error, setError] = useState('')
  const [result, setResult] = useState<DictationResult | null>(null)
  const [canRetry, setCanRetry] = useState(false)
  const orbRef = useRef<HTMLCanvasElement>(null)
  const levelRef = useRef(0)

  useEffect(() => {
    levelRef.current = level
  }, [level])

  useEffect(() => {
    let unlisten: (() => void) | undefined
    let disposed = false
    void listen('dictation:show', () => {
      setError('')
      setResult(null)
      setProcessing(false)
      void invoke<boolean>('has_pending_dictation').then(setCanRetry).catch(e => setError(String(e)))
    }).then(stopListening => {
      if (disposed) stopListening()
      else unlisten = stopListening
    }).catch(e => setError(`Dictation widget event unavailable: ${String(e)}`))
    return () => {
      disposed = true
      unlisten?.()
    }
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
    }, 150)
    return () => window.clearInterval(timer)
  }, [recording])

  useEffect(() => {
    const canvas = orbRef.current
    if (!canvas) return
    const context = canvas.getContext('2d')
    if (!context) return

    let frame = 0
    let phase = 0
    let smoothLevel = 0.15
    const state = processing ? 'processing' : recording ? 'listening' : 'idle'
    const themes = {
      idle: ['#6366f1', '#38bdf8', '#a855f7', 'rgba(99,102,241,.45)', '#818cf8'],
      listening: ['#10b981', '#06b6d4', '#3b82f6', 'rgba(16,185,129,.55)', '#34d399'],
      processing: ['#f59e0b', '#ec4899', '#8b5cf6', 'rgba(236,72,153,.55)', '#f472b6'],
    }

    const draw = () => {
      const targetLevel = recording ? Math.min(1, levelRef.current) : processing ? 0.5 : 0.12
      smoothLevel += (targetLevel - smoothLevel) * 0.14
      phase += processing ? 0.085 : recording ? 0.05 : 0.035
      const w = canvas.width
      const h = canvas.height
      const cx = w / 2
      const cy = h / 2
      context.clearRect(0, 0, w, h)
      const palette = themes[state]
      const baseRadius = 105 + smoothLevel * 28

      for (let layer = 0; layer < 3; layer++) {
        context.beginPath()
        const points = 90
        for (let i = 0; i <= points; i++) {
          const angle = (i / points) * Math.PI * 2
          const wobble =
            Math.sin(angle * 3 + phase * (1.2 + layer * 0.4) + layer) * (8 + smoothLevel * 22) +
            Math.cos(angle * 5 - phase * 1.5) * (4 + smoothLevel * 12)
          const radius = baseRadius - layer * 10 + wobble
          const x = cx + Math.cos(angle) * radius
          const y = cy + Math.sin(angle) * radius
          if (i === 0) context.moveTo(x, y)
          else context.lineTo(x, y)
        }
        context.closePath()
        const gradient = context.createRadialGradient(
          cx - 30 + Math.sin(phase + layer) * 20,
          cy - 30 + Math.cos(phase + layer) * 20,
          15,
          cx,
          cy,
          baseRadius + 30,
        )
        gradient.addColorStop(0, '#ffffff')
        gradient.addColorStop(0.35, palette[layer])
        gradient.addColorStop(1, 'rgba(15,23,42,0)')
        context.globalCompositeOperation = layer === 0 ? 'source-over' : 'screen'
        context.globalAlpha = layer === 0 ? 0.92 : 0.55
        context.fillStyle = gradient
        context.fill()
      }

      context.globalCompositeOperation = 'source-over'
      context.globalAlpha = 0.35
      const shine = context.createRadialGradient(cx - 32, cy - 38, 4, cx - 25, cy - 30, 65)
      shine.addColorStop(0, '#ffffff')
      shine.addColorStop(1, 'rgba(255,255,255,0)')
      context.fillStyle = shine
      context.beginPath()
      context.arc(cx, cy, baseRadius * 0.85, 0, Math.PI * 2)
      context.fill()
      context.globalAlpha = 1
      frame = window.requestAnimationFrame(draw)
    }

    draw()
    return () => window.cancelAnimationFrame(frame)
  }, [recording, processing])

  const begin = async () => {
    setError('')
    setResult(null)
    setCanRetry(false)
    try {
      const savedDevice = localStorage.getItem('taur.microphone')
      await invoke('start_dictation', { deviceName: savedDevice || null })
      setDuration(0)
      setLevel(0)
      setRecording(true)
    } catch (e) {
      setError(String(e))
    }
  }

  const finish = async () => {
    setRecording(false)
    setProcessing(true)
    setError('')
    try {
      const language = localStorage.getItem('taur.dictationLanguage') || null
      const punctuation = localStorage.getItem('taur.dictationPunctuation') !== 'false'
      const autoInsert = localStorage.getItem('taur.autoInsert') !== 'false'
      const transcription = await invoke<DictationResult>('finish_dictation', { language, punctuation, autoInsert })
      setResult(transcription)
      if (transcription.insertion_warning) setError(transcription.insertion_warning)
    } catch (e) {
      setError(String(e))
      try {
        setCanRetry(await invoke<boolean>('has_pending_dictation'))
      } catch (pendingError) {
        setError(`${String(e)} ${String(pendingError)}`)
      }
    } finally {
      setProcessing(false)
    }
  }

  const retry = async () => {
    setProcessing(true)
    setError('')
    try {
      const transcription = await invoke<DictationResult>('retry_dictation')
      setResult(transcription)
      setCanRetry(false)
      if (transcription.insertion_warning) setError(transcription.insertion_warning)
    } catch (e) {
      setError(String(e))
    } finally {
      setProcessing(false)
    }
  }

  const discardRetry = async () => {
    try {
      await invoke('discard_pending_dictation')
      setCanRetry(false)
      setError('')
    } catch (e) {
      setError(`Could not discard pending audio: ${String(e)}`)
    }
  }

  const cancel = async () => {
    try {
      await invoke('cancel_dictation')
      setRecording(false)
      setResult(null)
      setError('')
      await getCurrentWindow().hide()
    } catch (e) {
      setError(`Could not cancel dictation: ${String(e)}`)
    }
  }

  const copyResult = async () => {
    if (!result) return
    try {
      await navigator.clipboard.writeText(result.text)
      setError('Transcription copied. Paste it into the target app.')
    } catch (e) {
      setError(`Could not copy transcription: ${String(e)}`)
    }
  }

  const visualState = processing ? 'processing' : recording ? 'listening' : 'idle'
  const statusLabel = processing
    ? 'Processing…'
    : recording
      ? `${paused ? 'Paused' : 'Listening'} · ${formatTime(duration)}`
      : 'Idle — Drag to move'

  return <div className={`widget-shell orb-widget ${visualState}`} onMouseDown={() => { void getCurrentWindow().startDragging().catch(e => setError(String(e))) }}>
    <button className="widget-close" aria-label="Hide widget" onMouseDown={event => event.stopPropagation()} onClick={event => { event.stopPropagation(); void getCurrentWindow().hide() }}><X size={14}/></button>
    {result ? <div className="orb-result">
      <div className="widget-success"><Check size={16}/><span>{result.inserted ? 'Inserted into the active app' : 'Transcription ready'}</span></div>
      <textarea className="widget-result" readOnly value={result.text} aria-label="Transcription result" />
      <div className="orb-dock">
        <button className="orb-dock-button" onClick={event => { event.stopPropagation(); void copyResult() }}><ClipboardCopy size={15}/>Copy text</button>
        <button className="orb-dock-button" onClick={event => { event.stopPropagation(); void getCurrentWindow().hide() }}>Close</button>
      </div>
    </div> : <>
      <canvas ref={orbRef} className="orb-canvas" width={360} height={360} aria-label="Voice dictation visualizer" />
      <div className="status-pill"><span className="status-dot"/><span>{statusLabel}</span></div>
      {error && <div className="widget-error">{error}</div>}
      <div className="orb-dock" onMouseDown={event => event.stopPropagation()}>
        {!recording && !processing && <button className="orb-dock-button" onClick={() => { void begin() }}><Mic size={15}/>Start</button>}
        {recording && <>
          <button className="orb-dock-button stop" onClick={() => { void finish() }}><Square size={13} fill="currentColor"/>Stop</button>
          <button className="orb-dock-button" onClick={() => { void cancel() }}>Cancel</button>
        </>}
        {canRetry && !processing && <>
          <button className="orb-dock-button" onClick={() => { void retry() }}><RotateCcw size={14}/>Retry</button>
          <button className="orb-dock-button" onClick={() => { void discardRetry() }}>Discard</button>
        </>}
        {processing && <span className="orb-processing">Transcribing…</span>}
      </div>
    </>}
  </div>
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

function TranscriptionHistoryPage({ reportError }: { reportError: (message: string) => void }) {
  const [items, setItems] = useState<Transcription[]>([])
  const [search, setSearch] = useState('')

  const refresh = async () => {
    try {
      setItems(await invoke<Transcription[]>('list_transcriptions'))
    } catch (e) {
      reportError(`Could not load transcription history: ${String(e)}`)
    }
  }

  useEffect(() => {
    let active = true
    invoke<Transcription[]>('list_transcriptions').then(items => {
      if (active) setItems(items)
    }).catch(e => {
      if (active) reportError(`Could not load transcription history: ${String(e)}`)
    })
    return () => { active = false }
  }, [reportError])

  const filtered = items.filter(item =>
    item.title.toLowerCase().includes(search.toLowerCase()) ||
    item.text.toLowerCase().includes(search.toLowerCase()),
  )

  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text)
    } catch (e) {
      reportError(`Could not copy transcription: ${String(e)}`)
    }
  }

  const rename = async (item: Transcription) => {
    const title = window.prompt('Rename transcription', item.title)
    if (!title?.trim() || title.trim() === item.title) return
    try {
      await invoke('rename_transcription', { id: item.id, title: title.trim() })
      await refresh()
    } catch (e) {
      reportError(`Could not rename transcription: ${String(e)}`)
    }
  }

  const remove = async (item: Transcription) => {
    if (!window.confirm(`Delete “${item.title}” from transcription history?`)) return
    try {
      await invoke('delete_transcription', { id: item.id })
      await refresh()
    } catch (e) {
      reportError(`Could not delete transcription: ${String(e)}`)
    }
  }

  const clear = async () => {
    if (!items.length || !window.confirm('Clear all saved transcriptions? This cannot be undone.')) return
    try {
      await invoke('clear_transcriptions')
      await refresh()
    } catch (e) {
      reportError(`Could not clear transcription history: ${String(e)}`)
    }
  }

  return <>
    <Header eyebrow="Private local library" title="Dictation history" action={<button className="secondary-button" onClick={() => { void clear() }} disabled={!items.length}>Clear history</button>} />
    <div className="search-box"><Search size={17}/><input value={search} onChange={e => setSearch(e.target.value)} placeholder="Search transcriptions"/></div>
    <section className="transcription-history">
      {filtered.map(item => <article className="transcription-row" key={item.id}>
        <div className="transcription-row-head">
          <div><strong>{item.title}</strong><small>{new Date(item.created_at).toLocaleString()}{item.language ? ` · ${item.language}` : ''}</small></div>
          <div className="history-actions">
            <button className="icon-button" onClick={() => { void copy(item.text) }} title="Copy transcription"><ClipboardCopy size={15}/></button>
            <button className="icon-button" onClick={() => { void rename(item) }} title="Rename transcription"><Pencil size={15}/></button>
            <button className="icon-button danger" onClick={() => { void remove(item) }} title="Delete transcription"><Trash2 size={15}/></button>
          </div>
        </div>
        <p>{item.text}</p>
      </article>)}
      {!filtered.length && <div className="empty-state large"><FileText size={34}/><span>{items.length ? 'No matching transcriptions' : 'No dictations yet'}</span></div>}
    </section>
  </>
}

function SettingsPage({ devices, device, setDevice, hasGroqKey, refreshGroqKey, startOnLogin, updateStartup, dictationShortcut, updateShortcut, reportError }: {
  devices: string[]
  device: string
  setDevice: (d: string) => void
  hasGroqKey: boolean
  refreshGroqKey: () => Promise<void>
  startOnLogin: boolean
  updateStartup: (enabled: boolean) => Promise<void>
  dictationShortcut: string
  updateShortcut: (shortcut: string) => Promise<void>
  reportError: (message: string) => void
}) {
  const [keyAction, setKeyAction] = useState(false)
  const [startupAction, setStartupAction] = useState(false)
  const [keyMessage, setKeyMessage] = useState('')
  const [language, setLanguage] = useState(() => localStorage.getItem('taur.dictationLanguage') ?? '')
  const [punctuation, setPunctuation] = useState(() => localStorage.getItem('taur.dictationPunctuation') !== 'false')
  const [autoInsert, setAutoInsert] = useState(() => localStorage.getItem('taur.autoInsert') !== 'false')

  const setupKey = async () => {
    setKeyAction(true)
    setKeyMessage('')
    try {
      const saved = await invoke<boolean>('save_groq_api_key')
      if (saved) {
        await refreshGroqKey()
        setKeyMessage('Groq key saved securely.')
      } else {
        setKeyMessage('Credential setup cancelled.')
      }
    } catch (e) {
      reportError(`Could not save Groq API key: ${String(e)}`)
    } finally {
      setKeyAction(false)
    }
  }

  const removeKey = async () => {
    setKeyAction(true)
    setKeyMessage('')
    try {
      await invoke('remove_groq_api_key_command')
      await refreshGroqKey()
      setKeyMessage('Groq key removed.')
    } catch (e) {
      reportError(`Could not remove Groq API key: ${String(e)}`)
    } finally {
      setKeyAction(false)
    }
  }

  const changeLanguage = (value: string) => {
    setLanguage(value)
    localStorage.setItem('taur.dictationLanguage', value)
  }

  const changeStartup = async (enabled: boolean) => {
    setStartupAction(true)
    try {
      await updateStartup(enabled)
    } catch (e) {
      reportError(`Could not update the Windows startup setting: ${String(e)}`)
    } finally {
      setStartupAction(false)
    }
  }

  const changeShortcut = async (shortcut: string) => {
    try {
      await updateShortcut(shortcut)
    } catch (e) {
      reportError(`Could not change the dictation shortcut: ${String(e)}`)
    }
  }

  const changePunctuation = (enabled: boolean) => {
    setPunctuation(enabled)
    localStorage.setItem('taur.dictationPunctuation', String(enabled))
  }

  const changeAutoInsert = (enabled: boolean) => {
    setAutoInsert(enabled)
    localStorage.setItem('taur.autoInsert', String(enabled))
  }

  return <>
    <Header eyebrow="Preferences" title="Settings"/>
    <div className="settings-grid">
      <section className="panel form-panel"><h3>Audio</h3><label>Microphone<select value={device} onChange={e => setDevice(e.target.value)}><option value="">Default microphone</option>{devices.map(d => <option key={d}>{d}</option>)}</select></label><label>Recording location<button className="location" disabled><FolderOpen size={16}/><span>App data / Recordings</span></button></label></section>
      <section className="panel form-panel"><h3>Groq speech-to-text</h3><p className="muted">{hasGroqKey ? 'A key is stored in Windows Credential Manager. Taur never returns it to the UI.' : 'Set your own Groq API key to enable cloud transcription.'}</p><div className="provider-actions"><button className="secondary-button" disabled={keyAction} onClick={() => { void setupKey() }}>{hasGroqKey ? 'Update key…' : 'Set up key…'}</button>{hasGroqKey && <button className="secondary-button" disabled={keyAction} onClick={() => { void removeKey() }}>Remove key</button>}</div>{keyMessage && <small className="progress-text">{keyMessage}</small>}</section>
      <section className="panel form-panel"><h3>Dictation preferences</h3><label>Spoken language<select value={language} onChange={e => changeLanguage(e.target.value)}><option value="">Auto-detect</option><option value="en">English</option><option value="es">Spanish</option><option value="fr">French</option><option value="de">German</option><option value="it">Italian</option><option value="pt">Portuguese</option><option value="ja">Japanese</option><option value="ko">Korean</option><option value="zh">Chinese</option><option value="hi">Hindi</option><option value="tr">Turkish</option></select></label><label>Global shortcut<select value={dictationShortcut} onChange={e => { void changeShortcut(e.target.value) }}><option value="CTRL+ALT+T">Ctrl + Alt + T</option><option value="CTRL+SHIFT+SPACE">Ctrl + Shift + Space</option><option value="CTRL+ALT+SPACE">Ctrl + Alt + Space</option><option value="ALT+SHIFT+D">Alt + Shift + D</option></select></label><label className="settings-toggle"><span>Request natural punctuation</span><input type="checkbox" checked={punctuation} onChange={e => changePunctuation(e.target.checked)}/></label><label className="settings-toggle"><span>Insert into the original app when safe</span><input type="checkbox" checked={autoInsert} onChange={e => changeAutoInsert(e.target.checked)}/></label><p className="muted">Language is sent as an ISO code when selected; otherwise Groq auto-detects. Automatic insertion is attempted only if the original app remains foreground.</p></section>
      <section className="panel form-panel"><h3>Windows</h3><label className="settings-toggle"><span>Launch Taur when I sign in</span><input type="checkbox" checked={startOnLogin} disabled={startupAction} onChange={e => { void changeStartup(e.target.checked) }}/></label><p className="muted">This is off by default and registers Taur for the current Windows user only.</p></section>
      <section className="panel form-panel"><h3>Privacy</h3><p className="muted">Microphone capture starts only after you press Start in the floating widget. Audio is sent to Groq only after you stop dictation. Transcription text is stored in local SQLite history.</p></section>
      <section className="panel form-panel"><h3>About Taur</h3><p className="muted">Taur 0.1.0</p><p className="muted">Windows application · Linux — Coming Soon</p></section>
    </div>
  </>
}

export default App
