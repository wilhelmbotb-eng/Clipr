import { CheckCircle2, LogOut, TriangleAlert, XCircle } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { api, errText, type Config, type DiscordUser, type Snapshot, type TestStep, type UpdateInfo } from '../api'
import Hotkey from '../components/Hotkey'
import type { Toast } from '../components/hooks'
import { Slider, Toggle } from '../components/ui'

type Props = {
  toast: Toast
  snap: Snapshot | null
  user: DiscordUser | null
  setUser: (u: DiscordUser | null) => void
  update: UpdateInfo | null
  installUpdate: () => void
  checkUpdate: (manual: boolean) => Promise<void>
  version: string
}

function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="srow">
      <div><div className="lbl">{label}</div>{hint && <div className="hint">{hint}</div>}</div>
      <div className="ctl">{children}</div>
    </div>
  )
}

export default function Settings({ toast, snap, user, setUser, update, installUpdate, checkUpdate, version }: Props) {
  const [cfg, setCfg] = useState<Config | null>(null)
  const [pending, setPending] = useState<string | null>(null) // hotkey we just asked for
  const [busy, setBusy] = useState('')
  const [steps, setSteps] = useState<TestStep[] | null>(null)
  const runTest = async () => {
    setBusy('test')
    setSteps(null)
    try {
      setSteps(await api.runTest())
    } catch (e) {
      toast(errText(e), true)
    }
    setBusy('')
  }
  const timer = useRef<number>()

  useEffect(() => { api.config().then(setCfg).catch((e) => toast(errText(e), true)) }, [toast])

  // Saves straight away. The recorder notices the change within a second.
  const apply = useCallback(async (patch: Partial<Config>) => {
    const next = { ...(await api.config()), ...patch }
    await api.saveConfig(next)
    setCfg(next)
  }, [])

  const changeHotkey = async (hk: string) => {
    try {
      if (!(await api.hotkeyValid(hk))) return toast('That hotkey isn’t valid', true)
      setPending(hk)
      await apply({ hotkey: hk })
    } catch (e) {
      setPending(null)
      toast(errText(e), true)
    }
  }

  const st = snap?.status
  const active = !!st && cfg && st.hotkey === cfg.hotkey
  const hotkeyState = !cfg ? null : !st ? { kind: 'wait', text: 'The recorder is not running.' } : !active ? { kind: 'wait', text: 'Applying…' } : st.hotkey_error ? { kind: 'bad', text: st.hotkey_error } : { kind: 'ok', text: 'Active. Works inside games.' }
  useEffect(() => { if (active && pending) setPending(null) }, [active, pending])

  const login = async () => {
    setBusy('login')
    try {
      setUser(await api.discordLogin())
      toast('Signed in with Discord')
    } catch (e) {
      toast(errText(e), true)
    } finally {
      setBusy('')
    }
  }
  const configured = !!cfg?.supabase_url && !!cfg?.supabase_anon_key

  if (!cfg) return <div className="page"><div className="skel" style={{ height: 24, width: 160 }} /></div>

  return (
    <div className="page" style={{ maxWidth: 820 }}>
      <div className="page-head"><h1>Settings</h1></div>

      <section className="card panel" aria-label="Clipping">
        <div className="panel-head"><h2>Clipping</h2></div>
        <Row label="Save clip hotkey" hint="Click the box, then press the keys you want.">
          <div>
            <Hotkey value={cfg.hotkey} onChange={changeHotkey} />
            {hotkeyState && (
              <p className={hotkeyState.kind === 'ok' ? 'ok' : hotkeyState.kind === 'bad' ? 'bad' : 'hint'} style={{ display: 'flex', gap: 6, alignItems: 'center', marginTop: 8, whiteSpace: 'normal', textAlign: 'left' }}>
                {hotkeyState.kind === 'ok' ? <CheckCircle2 size={16} /> : hotkeyState.kind === 'bad' ? <TriangleAlert size={16} /> : null}{hotkeyState.text}
              </p>
            )}
          </div>
        </Row>
        <Row label="Clip length" hint="How many seconds before the hotkey each clip contains.">
          <Slider label="Clip length" min={10} max={120} step={5} value={cfg.clip_seconds} format={(v) => `${v} s`} onChange={(v) => {
            setCfg({ ...cfg, clip_seconds: v })
            window.clearTimeout(timer.current)
            timer.current = window.setTimeout(() => apply({ clip_seconds: v }).catch((e) => toast(errText(e), true)), 500)
          }} />
        </Row>
        <Row label="Only record while a game is open" hint="Off: Clipr always keeps the last seconds, so the hotkey works anywhere.">
          <Toggle label="Only record while a game is open" checked={cfg.mode === 'games'} onChange={(v) => apply({ mode: v ? 'games' : 'always' }).catch((e) => toast(errText(e), true))} />
        </Row>
      </section>

      <section className="card panel" aria-label="Test recording" style={{ marginTop: 16 }}>
        <div className="panel-head"><h2>Test recording</h2></div>
        <Row label="Check that clipping works" hint="Records 4 seconds of your screen and checks the encoder, recorder and hotkey. Nothing is saved.">
          <button className="btn" disabled={busy === 'test'} onClick={runTest}>{busy === 'test' ? 'Testing…' : 'Run test'}</button>
        </Row>
        {steps && (
          <ul className="teststeps" aria-live="polite">
            {steps.map((s, i) => (
              <li key={i} className={s.ok ? 'ok' : 'bad'}>
                {s.ok ? <CheckCircle2 size={16} /> : <XCircle size={16} />}
                <div><strong>{s.name}</strong><span>{s.detail}</span></div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="card panel" aria-label="Account" style={{ marginTop: 16 }}>
        <div className="panel-head"><h2>Account</h2></div>
        {user ? (
          <div className="usercard">
            {user.avatar_url ? <img className="avatar lg" src={user.avatar_url} alt="" /> : <span className="avatar lg">{user.display_name.slice(0, 1).toUpperCase()}</span>}
            <div className="who"><h3>{user.display_name}</h3><span>Signed in with Discord</span></div>
            <button className="btn" onClick={() => api.discordLogout().then(() => { setUser(null); toast('Signed out') })}><LogOut /> Sign out</button>
          </div>
        ) : (
          <Row label="Sign in" hint={configured ? 'Opens your browser to sign in with Discord.' : 'Sign-in isn’t set up in this build yet.'}>
            {busy === 'login' && <button className="btn" onClick={() => api.discordCancel()}>Cancel</button>}
            <button className="btn primary" disabled={!configured || busy === 'login'} onClick={login}>{busy === 'login' ? 'Waiting for your browser…' : 'Sign in with Discord'}</button>
          </Row>
        )}
      </section>

      <section className="card panel" aria-label="About" style={{ marginTop: 16 }}>
        <Row label={`Clipr ${version}`} hint={update ? `Version ${update.version} is available.` : undefined}>
          {update ? <button className="btn primary" onClick={installUpdate}>Update now</button> : <button className="btn" disabled={busy === 'check'} onClick={async () => { setBusy('check'); await checkUpdate(true); setBusy('') }}>{busy === 'check' ? 'Checking…' : 'Check for updates'}</button>}
        </Row>
      </section>
    </div>
  )
}
