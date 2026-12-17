import { useCallback, useEffect, useState } from 'react'
import { api, errText, type Config, type DiscordUser, type UpdateInfo } from './api'
import { ClipsIcon, HomeIcon, Mark, SettingsIcon } from './components/Icons'
import { useToast } from './components/hooks'
import Clips from './pages/Clips'
import Home from './pages/Home'
import Settings from './pages/Settings'
import { listen } from '@tauri-apps/api/event'
import { inTauri } from './api'

type Page = 'home' | 'clips' | 'settings'

export function applyAccent(a: Config['accent']) {
  const r = document.documentElement.style
  r.setProperty('--accent', `rgb(${a[0]} ${a[1]} ${a[2]})`)
  const lum = (0.299 * a[0] + 0.587 * a[1] + 0.114 * a[2]) / 255
  r.setProperty('--accent-ink', lum > 0.55 ? '#16120a' : '#ffffff')
}

export default function App() {
  const [page, setPage] = useState<Page>('home')
  const [openId, setOpenId] = useState<number | null>(null)
  const { toast, show } = useToast()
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

  const open = (id: number) => { setOpenId(id); setPage('clips') }
  const nav: [Page, string, JSX.Element][] = [['home', 'Home', <HomeIcon />], ['clips', 'My clips', <ClipsIcon />], ['settings', 'Settings', <SettingsIcon />]]
  const clearInitial = useCallback(() => setOpenId(null), [])

  return (
    <div className="shell">
      <nav className="rail" aria-label="Main">
        <Mark />
        {nav.map(([id, label, icon]) => (
          <button key={id} className="rail-btn" aria-current={page === id ? 'page' : undefined} onClick={() => setPage(id)}>
            {icon}
            {label}
          </button>
        ))}
        <div className="rail-spacer" />
        <button className="rail-btn" title={user ? user.display_name : 'Sign in with Discord'} onClick={() => { setPage('settings'); setTimeout(() => document.getElementById('account')?.scrollIntoView(), 50) }}>
          {user?.avatar_url ? <img className="avatar" src={user.avatar_url} alt="" /> : <span className="avatar">{user ? user.display_name.slice(0, 1).toUpperCase() : '?'}</span>}
          {user ? 'Profile' : 'Sign in'}
        </button>
      </nav>
      <main className="main">
        {update && page !== 'settings' && (
          <div className="banner" role="status">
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
        {page === 'home' && <Home toast={show} openClip={open} go={setPage} />}
        {page === 'clips' && <Clips toast={show} initialId={openId} clearInitial={clearInitial} />}
        {page === 'settings' && <Settings toast={show} user={user} setUser={setUser} update={update} installUpdate={install} updating={updating} checkUpdate={checkUpdate} applyAccent={applyAccent} version={version} />}
      </main>
      {toast && <div className={`toast${toast.error ? ' err' : ''}`} role="status">{toast.message}</div>}
    </div>
  )
}
