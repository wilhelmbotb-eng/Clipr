import { Check, Download, FolderOpen, LayoutGrid, List, Play, Search, Star, Trash2, Video, X } from 'lucide-react'
import { useCallback, useEffect, useMemo, useState } from 'react'
import { api, emptyQuery, errText, fileUrl, fmtDuration, fmtSize, timeAgo, type Clip, type ClipQuery, type Filters, type Storage } from '../api'
import type { Go } from '../App'
import ClipCard from '../components/ClipCard'
import { useStored, type Toast } from '../components/hooks'
import Player from '../components/Player'
import { ClipSkeletons, Confirm, Empty, NoThumb } from '../components/ui'
import { exportClips } from '../lib/export'

type Props = { toast: Toast; go: Go; initialId: number | null; clearInitial: () => void }

const DAY = 86400
const ranges: { label: string; secs: number | null }[] = [
  { label: 'All time', secs: null },
  { label: 'Today', secs: DAY },
  { label: 'This week', secs: 7 * DAY },
  { label: 'This month', secs: 30 * DAY },
]

export default function Clips({ toast, go, initialId, clearInitial }: Props) {
  const [query, setQuery] = useState<ClipQuery>(emptyQuery)
  const [range, setRange] = useState(0)
  const [clips, setClips] = useState<Clip[] | null>(null)
  const [filters, setFilters] = useState<Filters>({ games: [], tags: [] })
  const [storage, setStorage] = useState<Storage>({ clips: 0, bytes: 0, favorites: 0 })
  const [free, setFree] = useState<{ free: number; total: number } | null>(null)
  const [openId, setOpenId] = useState<number | null>(initialId)
  const [view, setView] = useStored<string>('clipr.view', 'grid')
  const [sel, setSel] = useState<Set<number>>(new Set())
  const [askDelete, setAskDelete] = useState(false)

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
      setSel((p) => new Set([...p].filter((id) => c.some((x) => x.id === id))))
    } catch (e) {
      toast(errText(e), true)
      setClips((c) => c ?? [])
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

  const list = clips ?? []
  const openIdx = list.findIndex((c) => c.id === openId)
  const open = openIdx >= 0 ? list[openIdx] : null
  const set = (patch: Partial<ClipQuery>) => setQuery((p) => ({ ...p, ...patch }))
  const filtering = !!(query.search || query.game || query.tag || query.favorites_only || range !== 0)
  const selecting = sel.size > 0
  const chosen = list.filter((c) => sel.has(c.id))

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (openId != null || askDelete) return
      const typing = (e.target as HTMLElement)?.tagName === 'INPUT'
      if (e.key === 'Escape') setSel(new Set())
      if (!typing && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a' && list.length) { e.preventDefault(); setSel(new Set(list.map((c) => c.id))) }
    }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [openId, askDelete, list])

  const toggle = (id: number) => setSel((p) => { const n = new Set(p); if (n.has(id)) n.delete(id); else n.add(id); return n })
  const fav = (c: Clip) => api.favorite(c.id, !c.favorite).then(load).catch((e) => toast(errText(e), true))
  const reveal = (c: Clip) => api.reveal(c.id).catch((e) => toast(errText(e), true))
  const step = useCallback((dir: -1 | 1) => { const n = list[openIdx + dir]; if (n) setOpenId(n.id) }, [list, openIdx])

  const bulkFavorite = async () => {
    const make = chosen.some((c) => !c.favorite)
    try {
      await Promise.all(chosen.filter((c) => c.favorite !== make).map((c) => api.favorite(c.id, make)))
      toast(make ? 'Added to favorites' : 'Removed from favorites')
      load()
    } catch (e) { toast(errText(e), true) }
  }
  const bulkDelete = async () => {
    setAskDelete(false)
    try {
      for (const c of chosen) await api.remove(c.id)
      toast(chosen.length === 1 ? 'Clip deleted' : `${chosen.length} clips deleted`)
      setSel(new Set())
      load()
    } catch (e) { toast(errText(e), true); load() }
  }

  const allSelected = list.length > 0 && sel.size === list.length

  return (
    <div className={`page${selecting ? ' selecting' : ''}`}>
      <div className="page-head">
        <div>
          <h1>My clips</h1>
          <div className="storage" style={{ marginTop: 4 }}>
            <span>{storage.clips} {storage.clips === 1 ? 'clip' : 'clips'} · {fmtSize(storage.bytes)}</span>
            {free && free.total > 0 && (
              <>
                <span className="meter" aria-hidden="true"><i style={{ ['--w' as string]: `${Math.min(100, (storage.bytes / 1e9 / free.total) * 100 + 1)}%` }} /></span>
                <span>{free.free.toFixed(0)} GB free</span>
              </>
            )}
          </div>
        </div>
        <div className="seg" role="group" aria-label="View">
          <button aria-pressed={view === 'grid'} onClick={() => setView('grid')} aria-label="Grid view" data-tip="Grid" data-tip-pos="bottom"><LayoutGrid size={16} /></button>
          <button aria-pressed={view === 'list'} onClick={() => setView('list')} aria-label="List view" data-tip="List" data-tip-pos="bottom"><List size={16} /></button>
        </div>
      </div>

      <div className="toolbar">
        <div className="searchbox">
          <Search />
          <input className="field" type="search" placeholder="Search by name, game or tag" value={query.search} onChange={(e) => set({ search: e.target.value })} aria-label="Search clips" />
        </div>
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
        <button className="btn" aria-pressed={query.favorites_only} onClick={() => set({ favorites_only: !query.favorites_only })}><Star /> Favorites</button>
      </div>

      {filters.tags.length > 0 && (
        <div className="chips" style={{ marginTop: 12 }}>
          {filters.tags.map((t) => <button key={t} className="chip" aria-pressed={query.tag === t} onClick={() => set({ tag: query.tag === t ? null : t })}>#{t}</button>)}
        </div>
      )}

      <div style={{ height: 20 }} />

      {selecting && (
        <div className="selbar" role="toolbar" aria-label="Selected clips">
          <b>{sel.size} selected</b>
          <button className="btn small" onClick={() => setSel(new Set(list.map((c) => c.id)))} disabled={allSelected}>Select all</button>
          <button className="btn small" onClick={bulkFavorite}><Star /> {chosen.some((c) => !c.favorite) ? 'Favorite' : 'Unfavorite'}</button>
          <button className="btn small" onClick={() => exportClips(chosen.map((c) => c.id), toast)}><Download /> Export</button>
          <button className="btn small danger" onClick={() => setAskDelete(true)}><Trash2 /> Delete</button>
          <button className="btn small ghost icon" aria-label="Clear selection" data-tip="Clear selection" data-tip-pos="bottom" onClick={() => setSel(new Set())}><X /></button>
        </div>
      )}

      {clips === null ? (
        <ClipSkeletons />
      ) : clips.length === 0 ? (
        filtering ? (
          <Empty icon={Search} title="No clips match" action={<button className="btn" onClick={() => { setQuery(emptyQuery); setRange(0) }}>Clear filters</button>}>Try a different search, or clear the filters.</Empty>
        ) : (
          <Empty icon={Video} title="No clips yet" action={<button className="btn" onClick={() => go('home')}>Go to Home</button>}>Start a game and press your hotkey to save the last moments. Your clips show up here.</Empty>
        )
      ) : view === 'grid' ? (
        <div className="grid">
          {clips.map((c) => <ClipCard key={c.id} clip={c} selected={sel.has(c.id)} onSelect={() => toggle(c.id)} onOpen={() => setOpenId(c.id)} onFavorite={() => fav(c)} onReveal={() => reveal(c)} />)}
        </div>
      ) : (
        <div className="rows" role="table" aria-label="Clips">
          <div className="row-head" role="row">
            <button className="check" role="checkbox" aria-checked={allSelected} aria-label="Select all" style={{ position: 'static', opacity: 1 }} onClick={() => setSel(allSelected ? new Set() : new Set(list.map((c) => c.id)))}><Check strokeWidth={3} /></button>
            <span />
            <span>Name</span><span>Game</span><span>Length</span><span>Size</span><span>Recorded</span><span />
          </div>
          {clips.map((c) => (
            <div key={c.id} className={`lrow${sel.has(c.id) ? ' selected' : ''}`} role="row">
              <button className="check" role="checkbox" aria-checked={sel.has(c.id)} aria-label={`Select ${c.name}`} onClick={() => toggle(c.id)}><Check strokeWidth={3} /></button>
              <button className="lthumb" onClick={() => setOpenId(c.id)} aria-label={`Play ${c.name}`}>
                {c.thumb ? <img src={fileUrl(c.thumb)} alt="" loading="lazy" draggable={false} /> : <NoThumb />}
                {c.favorite && <span className="fav-flag" style={{ left: 4, bottom: 4, width: 20, height: 20 }}><Star size={12} /></span>}
              </button>
              <button className="lname" onClick={() => setOpenId(c.id)}>
                <b>{c.name}</b>
                <span>{c.tags.length ? c.tags.map((t) => `#${t}`).join(' ') : c.width ? `${c.width}×${c.height}` : ''}</span>
              </button>
              <span className="lcell" style={{ color: 'var(--accent-2)' }}>{c.game ?? 'Unknown game'}</span>
              <span className="lcell">{fmtDuration(c.duration)}</span>
              <span className="lcell">{fmtSize(c.size)}</span>
              <span className="lcell">{timeAgo(c.created)}</span>
              <div className="lact">
                <button className="mini" aria-pressed={c.favorite} aria-label="Favorite" data-tip="Favorite" onClick={() => fav(c)}><Star /></button>
                <button className="mini" aria-label="Show in folder" data-tip="Show in folder" onClick={() => reveal(c)}><FolderOpen /></button>
                <button className="mini" aria-label="Play" data-tip="Play" onClick={() => setOpenId(c.id)}><Play /></button>
              </div>
            </div>
          ))}
        </div>
      )}

      {open && (
        <Player
          clip={open}
          onClose={() => setOpenId(null)}
          onChanged={load}
          onStep={step}
          hasPrev={openIdx > 0}
          hasNext={openIdx < list.length - 1}
          onExport={(c) => exportClips([c.id], toast)}
          toast={toast}
        />
      )}
      {askDelete && (
        <Confirm
          title={chosen.length === 1 ? 'Delete this clip?' : `Delete ${chosen.length} clips?`}
          body="They will be deleted from your PC. This can't be undone."
          confirm="Delete"
          danger
          onNo={() => setAskDelete(false)}
          onYes={bulkDelete}
        />
      )}
    </div>
  )
}

