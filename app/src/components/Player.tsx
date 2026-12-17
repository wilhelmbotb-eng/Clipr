import { ChevronLeft, ChevronRight, Download, FolderOpen, MessageCircle, Star, Trash2, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, errText, fileUrl, fmtDuration, fmtSize, type Clip } from '../api'
import type { Toast } from './hooks'
import { Confirm } from './ui'

type Props = {
  clip: Clip
  onClose: () => void
  onChanged: () => void
  onStep: (dir: -1 | 1) => void
  hasPrev: boolean
  hasNext: boolean
  onExport: (c: Clip) => void
  toast: Toast
}

export default function Player({ clip, onClose, onChanged, onStep, hasPrev, hasNext, onExport, toast }: Props) {
  const [name, setName] = useState(clip.name)
  const [tag, setTag] = useState('')
  const [confirm, setConfirm] = useState(false)
  const [shrinking, setShrinking] = useState(0)

  useEffect(() => setName(clip.name), [clip.id, clip.name])

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement)?.tagName === 'INPUT'
      if (e.key === 'Escape') onClose()
      else if (!typing && e.key === 'ArrowLeft' && hasPrev) onStep(-1)
      else if (!typing && e.key === 'ArrowRight' && hasNext) onStep(1)
    }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [onClose, onStep, hasPrev, hasNext])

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
    const t = tag.trim().replace(/^#/, '').toLowerCase()
    setTag('')
    if (!t || clip.tags.includes(t)) return
    run(() => api.tags(clip.id, [...clip.tags, t]))
  }
  const shrink = async (mb: number) => {
    setShrinking(mb)
    try {
      await api.shrink(clip.id, mb)
      toast(`Made a ${mb} MB copy next to the original`)
      onChanged()
    } catch (e) {
      toast(errText(e), true)
    }
    setShrinking(0)
  }
  const rename = () => name.trim() && name !== clip.name && run(() => api.rename(clip.id, name), 'Renamed')

  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal" role="dialog" aria-label={clip.name}>
        <div className="stage">
          <video key={clip.id} src={fileUrl(clip.path)} controls autoPlay />
          {hasPrev && <button className="btn icon navbtn prev" aria-label="Previous clip" onClick={() => onStep(-1)}><ChevronLeft /></button>}
          {hasNext && <button className="btn icon navbtn next" aria-label="Next clip" onClick={() => onStep(1)}><ChevronRight /></button>}
        </div>
        <div className="side-panel">
          <div className="title">
            <div>
              <h2>{clip.name}</h2>
              <p className="sub small" style={{ marginTop: 2 }}>{clip.game ?? 'Unknown game'}</p>
            </div>
            <button className="btn ghost icon small" onClick={onClose} aria-label="Close"><X /></button>
          </div>

          <div className="acts">
            <button className="btn" aria-pressed={clip.favorite} onClick={() => run(() => api.favorite(clip.id, !clip.favorite))}><Star fill={clip.favorite ? 'currentColor' : 'none'} /> {clip.favorite ? 'Favorited' : 'Favorite'}</button>
            <button className="btn" onClick={() => onExport(clip)}><Download /> Export</button>
            <button className="btn" onClick={() => run(() => api.reveal(clip.id))}><FolderOpen /> Show in folder</button>
          </div>

          <div>
            <span className="label-sm">Make a copy for Discord</span>
            <div className="acts">
              {[10, 25].map((mb) => (
                <button key={mb} className="btn" disabled={shrinking > 0} onClick={() => shrink(mb)}>
                  <MessageCircle /> {shrinking === mb ? 'Working…' : `Under ${mb} MB`}
                </button>
              ))}
            </div>
          </div>

          <div>
            <label className="label-sm" htmlFor="rename">Name</label>
            <div style={{ display: 'flex', gap: 8 }}>
              <input id="rename" className="field" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && rename()} />
              <button className="btn" disabled={!name.trim() || name === clip.name} onClick={rename}>Save</button>
            </div>
          </div>

          <div>
            <label className="label-sm" htmlFor="tag">Tags</label>
            {clip.tags.length > 0 && (
              <div className="chips" style={{ marginBottom: 8 }}>
                {clip.tags.map((t) => (
                  <span className="chip" key={t}>#{t}<button aria-label={`Remove ${t}`} onClick={() => run(() => api.tags(clip.id, clip.tags.filter((x) => x !== t)))}><X /></button></span>
                ))}
              </div>
            )}
            <input id="tag" className="field" placeholder="Add a tag and press Enter" value={tag} onChange={(e) => setTag(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && addTag()} />
          </div>

          <dl className="meta">
            <dt>Length</dt><dd>{fmtDuration(clip.duration)}</dd>
            <dt>Resolution</dt><dd>{clip.width && clip.height ? `${clip.width}×${clip.height}` : 'Unknown'}</dd>
            <dt>Size</dt><dd>{fmtSize(clip.size)}</dd>
            <dt>Recorded</dt><dd>{new Date(clip.created * 1000).toLocaleString()}</dd>
          </dl>

          <button className="btn danger" style={{ marginTop: 'auto' }} onClick={() => setConfirm(true)}><Trash2 /> Delete clip</button>
        </div>
      </div>
      {confirm && (
        <Confirm
          title="Delete this clip?"
          body={`“${clip.name}” will be deleted from your PC. This can't be undone.`}
          confirm="Delete clip"
          danger
          onNo={() => setConfirm(false)}
          onYes={() => { setConfirm(false); run(async () => { await api.remove(clip.id); onClose() }, 'Clip deleted') }}
        />
      )}
    </div>
  )
}
