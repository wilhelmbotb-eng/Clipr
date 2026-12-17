import { useEffect, useState } from 'react'
import { api, errText, type Clip, type Snapshot } from '../api'
import ClipCard from '../components/ClipCard'
import { usePoll, type Toast } from '../components/hooks'
import Ribbon from '../components/Ribbon'

type Props = { toast: Toast; openClip: (id: number) => void; go: (p: 'clips') => void }

function headline(s: Snapshot | null) {
  if (!s) return { text: 'Connecting…', state: 'idle', sub: '' }
  const st = s.status
  if (!st) return { text: 'Recorder is off', state: 'error', sub: 'Start it to begin keeping a replay buffer.' }
  const sub = `Keeps the last ${st.clip_seconds} seconds. Press your hotkey to save them.`
  switch (st.state) {
    case 'recording': return { text: st.game ? `Recording ${st.game}` : 'Recording', state: 'recording', sub }
    case 'paused': return { text: 'Paused', state: 'paused', sub: 'Recording is paused. Nothing is being kept.' }
    case 'error': return { text: 'Recorder stopped', state: 'error', sub: st.message }
    default: return { text: 'Waiting for a game', state: 'idle', sub: 'Recording starts when a game is in the foreground, so nothing runs on the desktop.' }
  }
}

export default function Home({ toast, openClip, go }: Props) {
  const snap = usePoll(api.snapshot, 1000)
  const [recent, setRecent] = useState<Clip[]>([])

  useEffect(() => {
    let live = true
    const load = async () => {
      try {
        await api.scan()
        const c = await api.clips({ search: '', game: null, tag: null, favorites_only: false, since: null, sort: 'newest' })
        if (live) setRecent(c.slice(0, 4))
      } catch {
        /* shown on the clips page */
      }
    }
    load()
    const t = setInterval(load, 5000)
    return () => {
      live = false
      clearInterval(t)
    }
  }, [])

  const h = headline(snap)
  const st = snap?.status ?? null
  const recording = st?.state === 'recording'
  const t = snap?.telemetry
  const enc = snap?.encode

  const send = async (name: 'save' | 'pause', ok: string) => {
    try {
      await api.command(name)
      toast(ok)
    } catch (e) {
      toast(errText(e), true)
    }
  }

  return (
    <div className="page">
      <div className="hero">
        <div>
          <h1><span className={`dot ${h.state}`} />{h.text}</h1>
          <p className="sub">{h.sub}{recording && st?.encoder ? ` Encoding with ${st.encoder}.` : ''}</p>
        </div>
        <div className="actions">
          {!st && <button className="btn primary" onClick={() => api.launchRecorder().then(() => toast('Starting the recorder')).catch((e) => toast(errText(e), true))}>Start recorder</button>}
          {st && <button className="btn" onClick={() => send('pause', st.state === 'paused' ? 'Resuming' : 'Pausing')}>{st.state === 'paused' ? 'Resume' : 'Pause'}</button>}
          <button className="btn primary" disabled={!recording} onClick={() => send('save', 'Saving your clip')}>Save clip</button>
        </div>
      </div>

      <Ribbon buffer={snap?.buffer ?? []} clipSeconds={snap?.clip_seconds ?? 30} recording={recording} emptyText={st?.state === 'paused' ? 'Paused' : st ? 'The buffer fills while a game is running' : 'Recorder is off'} />

      <div className="stats">
        <div className="stat"><b>{enc ? enc.fps.toFixed(0) : '–'}<small>/ {snap?.fps ?? 60} fps</small></b><span>Frame rate</span></div>
        <div className="stat"><b>{enc && enc.bitrate_kbps ? (enc.bitrate_kbps / 1000).toFixed(1) : '–'}<small>Mbps</small></b><span>Bitrate</span></div>
        <div className="stat"><b>{enc ? enc.dropped : '–'}</b><span>Dropped frames</span></div>
        <div className="stat"><b>{t?.gpu != null ? t.gpu : 'n/a'}{t?.gpu != null && <small>%</small>}</b><span>{t?.gpu != null ? `GPU, encoder ${t.gpu_encoder}%` : 'GPU (NVIDIA only)'}</span></div>
        <div className="stat"><b>{t ? t.clipr_cpu.toFixed(1) : '–'}<small>%</small></b><span>CPU used by Clipr</span></div>
        <div className="stat"><b>{t ? t.clipr_mem_mb.toFixed(0) : '–'}<small>MB</small></b><span>Memory used by Clipr</span></div>
        <div className="stat"><b>{t ? t.disk_free_gb.toFixed(0) : '–'}<small>GB</small></b><span>Free on the clips drive</span></div>
      </div>

      <div className="section-head">
        <h2>Recently recorded</h2>
        {recent.length > 0 && <button className="linkbtn" onClick={() => go('clips')}>See all clips</button>}
      </div>
      {recent.length === 0 ? (
        <div className="empty">
          <h3>No clips yet</h3>
          Start a game and press your hotkey. Your clips show up here a few seconds later.
        </div>
      ) : (
        <div className="grid row">
          {recent.map((c) => <ClipCard key={c.id} clip={c} onOpen={() => openClip(c.id)} />)}
        </div>
      )}
    </div>
  )
}
