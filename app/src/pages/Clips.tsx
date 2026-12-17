import { useCallback, useEffect, useMemo, useState } from 'react'
import { api, emptyQuery, errText, fmtSize, type Clip, type ClipQuery, type Filters, type Storage } from '../api'
import ClipCard from '../components/ClipCard'
import type { Toast } from '../components/hooks'
import Player from '../components/Player'

type Props = { toast: Toast; initialId: number | null; clearInitial: () => void }

const DAY = 86400
const ranges: { label: string; secs: number | null }[] = [
  { label: 'All time', secs: null },
  { label: 'Today', secs: DAY },
  { label: 'This week', secs: 7 * DAY },
  { label: 'This month', secs: 30 * DAY },
]

export default function Clips({ toast, initialId, clearInitial }: Props) {
  const [query, setQuery] = useState<ClipQuery>(emptyQuery)
  const [range, setRange] = useState(0)
  const [clips, setClips] = useState<Clip[] | null>(null)
  const [filters, setFilters] = useState<Filters>({ games: [], tags: [] })
  const [storage, setStorage] = useState<Storage>({ clips: 0, bytes: 0, favorites: 0 })
  const [free, setFree] = useState<{ free: number; total: number } | null>(null)
  const [openId, setOpenId] = useState<number | null>(initialId)

  const q = useMemo<ClipQuery>(() => {
    const secs = ranges[range].secs
    return { ...query, since: secs ? Math.floor(Date.now() / 1000) - secs : null }
  }, [query, range])

  const load = useCallback(async () => {
    try {
      const [c, f, s] = await Promise.all([api.clips(q), api.filters(), api.storage()])
      setClips(c)
      setFilters(f)
      setStorage(s)
    } catch (e) {
      toast(errText(e), true)
    }
  }, [q, toast])

  useEffect(() => { load() }, [load])

  // New clips appear on their own: rescan the folder every few seconds.
  useEffect(() => {
    const t = setInterval(async () => {
      try {
        const r = await api.scan()
        if (r.added || r.removed) load()
      } catch { /* ignore */ }
    }, 5000)
    api.scan().then((r) => { if (r.added || r.removed) load() }).catch(() => undefined)
    return () => clearInterval(t)
  }, [load])

  useEffect(() => {
    api.snapshot().then((s) => setFree({ free: s.telemetry.disk_free_gb, total: s.telemetry.disk_total_gb })).catch(() => undefined)
  }, [])

  useEffect(() => { if (initialId != null) clearInitial() }, [initialId, clearInitial])

  const open = clips?.find((c) => c.id === openId) ?? null
  const set = (patch: Partial<ClipQuery>) => setQuery((p) => ({ ...p, ...patch }))
  const filtering = query.search || query.game || query.tag || query.favorites_only || range !== 0

  return (
    <div className="page">
      <h1>My clips</h1>
      <div className="storage">
        <span>{storage.clips} {storage.clips === 1 ? 'clip' : 'clips'}, {fmtSize(storage.bytes)}</span>
        {free && free.total > 0 && (
          <>
            <span className="meter" aria-hidden="true"><i style={{ width: `${Math.min(100, (storage.bytes / 1e9 / free.total) * 100 + 1)}%` }} /></span>
            <span>{free.free.toFixed(0)} GB free on this drive</span>
          </>
        )}
      </div>

      <div className="toolbar">
        <input className="field search" type="search" placeholder="Search by name, game or tag" value={query.search} onChange={(e) => set({ search: e.target.value })} aria-label="Search clips" />
        <select className="select" value={query.game ?? ''} onChange={(e) => set({ game: e.target.value || null })} aria-label="Game">
          <option value="">All games</option>
          {filters.games.map((g) => <option key={g}>{g}</option>)}
        </select>
        <select className="select" value={range} onChange={(e) => setRange(Number(e.target.value))} aria-label="Date">
          {ranges.map((r, i) => <option key={r.label} value={i}>{r.label}</option>)}
        </select>
        <select className="select" value={query.sort} onChange={(e) => set({ sort: e.target.value })} aria-label="Sort">
          <option value="newest">Newest first</option>
          <option value="oldest">Oldest first</option>
          <option value="longest">Longest first</option>
          <option value="largest">Largest first</option>
          <option value="name">Name</option>
        </select>
        <button className="toggle-chip" aria-pressed={query.favorites_only} onClick={() => set({ favorites_only: !query.favorites_only })}>Favorites</button>
      </div>

      {filters.tags.length > 0 && (
        <div className="chips" style={{ marginBottom: 18 }}>
          {filters.tags.map((t) => (
            <button key={t} className="chip" aria-pressed={query.tag === t} onClick={() => set({ tag: query.tag === t ? null : t })}>#{t}</button>
          ))}
        </div>
      )}

      {clips === null ? null : clips.length === 0 ? (
        <div className="empty">
          <h3>{filtering ? 'No clips match' : 'No clips yet'}</h3>
          {filtering ? 'Try clearing a filter or the search.' : 'Start a game and press your hotkey to save the last moments.'}
        </div>
      ) : (
        <div className="grid">
          {clips.map((c) => <ClipCard key={c.id} clip={c} onOpen={() => setOpenId(c.id)} />)}
        </div>
      )}

      {open && <Player clip={open} onClose={() => setOpenId(null)} onChanged={load} toast={toast} />}
    </div>
  )
}
