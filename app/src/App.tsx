import { listen } from '@tauri-apps/api/event'
import { ArrowUpCircle, Film, Home as HomeIcon, PanelLeftClose, PanelLeftOpen, Settings as SettingsIcon, type LucideIcon } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { api, errText, inTauri, type Config, type DiscordUser, type UpdateInfo } from './api'
import { Logo } from './components/Icons'
import { usePoll, useStored, useToast } from './components/hooks'
import { Toasts } from './components/ui'
import Clips from './pages/Clips'
import Home from './pages/Home'
import Settings from './pages/Settings'

export type Page = 'home' | 'clips' | 'settings'
export type Go = (p: Page, o?: { open?: number }) => void

const mix = (c: number, t: number) => Math.round(c + (255 - c) * t)

/** Applies the accent colour. The default blue uses the exact brand pair; custom colours get a lighter partner. */
export function applyAccent(a: Config['accent']) {
  const r = document.documentElement.style
  const def = a[0] === 40 && a[1] === 120 && a[2] === 255
  const [r2, g2, b2] = def ? [85, 160, 255] : [mix(a[0], 0.3), mix(a[1], 0.3), mix(a[2], 0.3)]
  r.setProperty('--accent', `rgb(${a[0]} ${a[1]} ${a[2]})`)
  r.setProperty('--accent-2', `rgb(${r2} ${g2} ${b2})`)
  r.setProperty('--accent-hover', `rgb(${mix(a[0], 0.12)} ${mix(a[1], 0.12)} ${mix(a[2], 0.12)})`)
  r.setProperty('--accent-soft', `rgb(${a[0]} ${a[1]} ${a[2]} / 0.14)`)
  const lum = (0.299 * a[0] + 0.587 * a[1] + 0.114 * a[2]) / 255
  r.setProperty('--accent-ink', lum > 0.62 ? '#0b0d10' : '#ffffff')
}

const nav: [Page, string, LucideIcon][] = [
  ['home', 'Home', HomeIcon],
  ['clips', 'My clips', Film],
  ['settings', 'Settings', SettingsIcon],
]

export default function App() {
  const [page, setPage] = useState<Page>('home')
  const [openId, setOpenId] = useState<number | null>(null)
  const [collapsed, setCollapsed] = useStored('clipr.sidebar.collapsed', typeof window !== 'undefined' && window.innerWidth < 1100)
  const { toasts, show } = useToast()
  const snap = usePoll(api.snapshot, 1000)
  // Tell the person when a clip is saved, wherever they are in the app.
  const seen = useRef<{ count: number; err: string | null } | null>(null)
  useEffect(() => {
    const st = snap?.status
    if (!st) return
    const prev = seen.current
    seen.current = { count: st.saved_count, err: st.save_error }
    if (!prev) return
    if (st.saved_count > prev.count && st.last_saved) show(`Clip saved: ${st.last_saved}`)
    else if (st.save_error && st.save_error !== prev.err) show(st.save_error, true)
  }, [snap, show])
  const [user, setUser] = useState<DiscordUser | null>(null)
  const [update, setUpdate] = useState<UpdateInfo | null>(null)
  const [updating, setUpdating] = useState<number | null>(null)
  const [version, setVersion] = useState('')

  const checkUpdate = useCallback(async (manual: boolean) => {
    try {
      const u = await api.checkUpdate()
      setUpdate(u)
      if (manual && !u) show('You are on the latest version')
    } catch (e) {
      if (manual) show(errText(e), true)
    }
  }, [show])

  useEffect(() => {
    api.config().then((c) => {
      applyAccent(c.accent)
      if (c.auto_update_check) checkUpdate(false)
    }).catch(() => undefined)
    api.discordUser().then(setUser).catch(() => undefined)
    api.appVersion().then(setVersion).catch(() => undefined)
  }, [checkUpdate])

  useEffect(() => {
    if (!inTauri) return
    const un = listen<number>('update-progress', (e) => setUpdating(e.payload))
    return () => { un.then((f) => f()) }
  }, [])

  const install = async () => {
    if (!update) return
    setUpdating(0)
    try {
      await api.installUpdate(update)
    } catch (e) {
      setUpdating(null)
      show(errText(e), true)
    }
  }

  const go = useCallback<Go>((p, o) => {
    if (o?.open != null) setOpenId(o.open)
    setPage(p)
  }, [])
  const clearOpen = useCallback(() => setOpenId(null), [])

  return (
    <div className="shell">
      <aside className={`side${collapsed ? ' collapsed' : ''}`}>
        <div className="brand"><Logo /></div>
        <nav className="nav" aria-label="Main">
          {nav.map(([id, label, Icon]) => (
            <button key={id} className="nav-btn" aria-current={page === id ? 'page' : undefined} onClick={() => go(id)} data-tip={label} data-tip-pos="right" data-tip-collapsed>
              <Icon />
              <span className="label">{label}</span>
              {id === 'settings' && update && <i className="nav-dot" aria-label="Update available" />}
            </button>
          ))}
        </nav>
        <div className="side-spacer" />
        <div className="side-foot">
          <button className="nav-btn profile" onClick={() => go('settings')} data-tip={user ? user.display_name : 'Sign in with Discord'} data-tip-pos="right" data-tip-collapsed>
            {user?.avatar_url ? <img className="avatar" src={user.avatar_url} alt="" /> : <span className="avatar">{user ? user.display_name.slice(0, 1).toUpperCase() : '?'}</span>}
            <span className="who label">
              <b>{user ? user.display_name : 'Sign in'}</b>
              <span>{user ? 'Discord' : 'with Discord'}</span>
            </span>
          </button>
          <button className="nav-btn" onClick={() => setCollapsed(!collapsed)} aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'} data-tip={collapsed ? 'Expand' : 'Collapse'} data-tip-pos="right" data-tip-collapsed>
            {collapsed ? <PanelLeftOpen /> : <PanelLeftClose />}
            <span className="label">Collapse</span>
          </button>
        </div>
      </aside>

      <main className="main">
        {update && (
          <div className="banner" role="status">
            <ArrowUpCircle />
            {updating === null ? (
              <>
                <p><b>Clipr {update.version}</b> is ready to install.</p>
                <button className="btn primary small" onClick={install}>Update now</button>
                <button className="btn small" onClick={() => setUpdate(null)}>Later</button>
              </>
            ) : (
              <>
                <p>{updating < 100 ? 'Downloading the update' : 'Installing. Clipr restarts in a moment.'}</p>
                <div className="progress"><i style={{ width: `${updating}%` }} /></div>
              </>
            )}
          </div>
        )}
        {page === 'home' && <Home toast={show} go={go} user={user} snap={snap} />}
        {page === 'clips' && <Clips toast={show} go={go} initialId={openId} clearInitial={clearOpen} />}
        {page === 'settings' && <Settings toast={show} snap={snap} user={user} setUser={setUser} update={update} installUpdate={install} checkUpdate={checkUpdate} version={version} />}
      </main>
      <Toasts items={toasts} />
    </div>
  )
}
