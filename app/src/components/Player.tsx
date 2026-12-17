import { useEffect, useState } from 'react'
import { api, errText, fileUrl, fmtDuration, fmtSize, type Clip } from '../api'
import type { Toast } from './hooks'
import { StarIcon } from './Icons'

type Props = { clip: Clip; onClose: () => void; onChanged: () => void; toast: Toast }

export default function Player({ clip, onClose, onChanged, toast }: Props) {
  const [name, setName] = useState(clip.name)
  const [tag, setTag] = useState('')
  const [confirm, setConfirm] = useState(false)

  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === 'Escape' && onClose()
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [onClose])

  const run = async (fn: () => Promise<unknown>, ok?: string) => {
    try {
      await fn()
      if (ok) toast(ok)
      onChanged()
    } catch (e) {
      toast(errText(e), true)
    }
  }
  const addTag = () => {
    const t = tag.trim().replace(/^#/, '')
    if (!t || clip.tags.includes(t.toLowerCase())) return setTag('')
    setTag('')
    run(() => api.tags(clip.id, [...clip.tags, t]))
  }

  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal" role="dialog" aria-label={clip.name}>
        <video src={fileUrl(clip.path)} controls autoPlay />
        <div className="side">
          <div>
            <h2>{clip.name}</h2>
            <p className="sub">{clip.game ?? 'Unknown game'}</p>
          </div>

          <div className="row">
            <button className="btn" onClick={() => run(() => api.favorite(clip.id, !clip.favorite))} aria-pressed={clip.favorite}>
              <StarIcon filled={clip.favorite} /> {clip.favorite ? 'Favorited' : 'Favorite'}
            </button>
            <button className="btn" onClick={() => run(() => api.reveal(clip.id))}>Show in folder</button>
          </div>

          <div>
            <h3>Rename</h3>
            <div className="row" style={{ marginTop: 8 }}>
              <input className="field" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && name !== clip.name && run(() => api.rename(clip.id, name), 'Renamed')} />
              <button className="btn" disabled={!name.trim() || name === clip.name} onClick={() => run(() => api.rename(clip.id, name), 'Renamed')}>Save</button>
            </div>
          </div>

          <div>
            <h3>Tags</h3>
            <div className="chips" style={{ margin: '8px 0' }}>
              {clip.tags.map((t) => (
                <span className="chip" key={t}>
                  #{t}
                  <button aria-label={`Remove ${t}`} onClick={() => run(() => api.tags(clip.id, clip.tags.filter((x) => x !== t)))}>×</button>
                </span>
              ))}
            </div>
            <input className="field" placeholder="Add a tag and press Enter" value={tag} onChange={(e) => setTag(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && addTag()} />
          </div>

          <dl>
            <dt>Length</dt><dd>{fmtDuration(clip.duration)}</dd>
            <dt>Resolution</dt><dd>{clip.width && clip.height ? `${clip.width}×${clip.height}` : 'Unknown'}</dd>
            <dt>Size</dt><dd>{fmtSize(clip.size)}</dd>
            <dt>Recorded</dt><dd>{new Date(clip.created * 1000).toLocaleString()}</dd>
            <dt>File</dt><dd>{clip.path}</dd>
          </dl>

          <div style={{ marginTop: 'auto' }}>
            {confirm ? (
              <div className="row">
                <button className="btn danger" onClick={() => run(async () => { await api.remove(clip.id); onClose() }, 'Clip deleted')}>Delete permanently</button>
                <button className="btn" onClick={() => setConfirm(false)}>Keep it</button>
              </div>
            ) : (
              <button className="btn danger" onClick={() => setConfirm(true)}>Delete clip</button>
            )}
          </div>
        </div>
      </div>
    </div>
  )
}
