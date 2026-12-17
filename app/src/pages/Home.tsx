import { Save, TriangleAlert, Video } from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { api, emptyQuery, errText, type Clip, type DiscordUser, type Snapshot } from '../api'
import type { Go } from '../App'
import ClipCard from '../components/ClipCard'
import type { Toast } from '../components/hooks'
import Timeline from '../components/Timeline'
import { ClipSkeletons, Empty } from '../components/ui'

type Props = { toast: Toast; go: Go; user: DiscordUser | null; snap: Snapshot | null }

function describe(s: Snapshot | null) {
  if (!s) return { pill: 'Connecting', kind: '', text: 'Checking the recorder…' }
  const st = s.status
  if (!st) return { pill: 'Not running', kind: 'err', text: 'The recorder is not running.' }
  if (st.state === 'recording') return { pill: 'Recording', kind: 'rec', text: st.game ? `Recording ${st.game}` : 'Recording your screen' }
  if (st.state === 'paused') return { pill: 'Paused', kind: 'paused', text: 'Recording is paused.' }
  if (st.state === 'error') return { pill: 'Stopped', kind: 'err', text: st.message || 'Recording stopped.' }
  return { pill: 'Waiting', kind: '', text: st.message || 'Waiting for a game.' }
}

export default function Home({ toast, go, user, snap }: Props) {
  const [recent, setRecent] = useState<Clip[] | null>(null)
  const load = useCallback(async () => {
    try {
      await api.scan()
      setRecent((await api.clips(emptyQuery)).slice(0, 4))
    } catch {
      setRecent((r) => r ?? [])
    }
  }, [])
  useEffect(() => {
    load()
    const t = setInterval(load, 4000)
    return () => clearInterval(t)
  }, [load])

  const st = snap?.status ?? null
  const recording = st?.state === 'recording'
  const d = describe(snap)
  const clipSeconds = snap?.clip_seconds ?? 30
  const hotkey = st?.hotkey ?? ''

  const save = async () => {
    try {
      await api.command('save')
    } catch (e) {
      toast(errText(e), true)
    }
  }

  return (
    <div className="page">
      <div className="page-head">
        <div>
          <h1>{user ? `Welcome back, ${user.display_name}` : 'Clipr'}</h1>
          <p className="sub">{recording ? `Press ${hotkey || 'your hotkey'} to save the last ${clipSeconds} seconds.` : d.text}</p>
        </div>
        <button className="btn primary bigsave" disabled={!recording} onClick={save}>
          <Save /> Save clip {hotkey && <span className="kbd">{hotkey}</span>}
        </button>
      </div>

      {st?.hotkey_error && (
        <div className="alert" role="alert">
          <TriangleAlert />
          <p>{st.hotkey_error}</p>
          <button className="btn small" onClick={() => go('settings')}>Change hotkey</button>
        </div>
      )}
      {!st && snap && (
        <div className="alert" role="alert">
          <TriangleAlert />
          <p>The recorder is not running, so nothing can be saved.</p>
          <button className="btn small" onClick={() => api.launchRecorder().then(() => toast('Starting the recorder')).catch((e) => toast(errText(e), true))}>Start recorder</button>
        </div>
      )}

      <section className="card rec-panel" aria-label="Recording">
        <div className="rec-top">
          <div className="game"><div><b>{d.text}</b><span>{recording && st?.encoder ? `Encoding with ${st.encoder}` : ''}</span></div></div>
          <span className={`pill ${d.kind}`}><i className="dot" />{d.pill}</span>
        </div>
        <Timeline buffer={snap?.buffer ?? []} clipSeconds={clipSeconds} recording={recording} emptyText={st?.state === 'paused' ? 'Paused' : st ? 'Starting…' : 'Recorder is off'} />
      </section>

      <div className="section-head">
        <h2>Recent clips</h2>
        {recent && recent.length > 0 && <button className="linkbtn" onClick={() => go('clips')}>See all</button>}
      </div>
      {recent === null ? (
        <ClipSkeletons n={4} />
      ) : recent.length === 0 ? (
        <Empty icon={Video} title="No clips yet">Press {hotkey || 'your hotkey'} and your clip appears here a few seconds later.</Empty>
      ) : (
        <div className="grid four">
          {recent.map((c) => <ClipCard key={c.id} clip={c} onOpen={() => go('clips', { open: c.id })} onFavorite={() => api.favorite(c.id, !c.favorite).then(load)} onReveal={() => api.reveal(c.id)} />)}
        </div>
      )}
    </div>
  )
}
