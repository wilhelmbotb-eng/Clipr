import { open as pickFolder } from '@tauri-apps/plugin-dialog'
import { useCallback, useEffect, useRef, useState } from 'react'
import { api, errText, inTauri, type Config, type DiscordUser, type Encoder, type UpdateInfo } from '../api'
import type { Toast } from '../components/hooks'

type Props = {
  toast: Toast
  user: DiscordUser | null
  setUser: (u: DiscordUser | null) => void
  update: UpdateInfo | null
  installUpdate: () => void
  updating: number | null
  checkUpdate: (manual: boolean) => Promise<void>
  applyAccent: (c: Config['accent']) => void
  version: string
}

const sections = [
  ['record', 'When to record'],
  ['video', 'Video'],
  ['audio', 'Audio'],
  ['hotkey', 'Hotkey'],
  ['folders', 'Folders'],
  ['look', 'Look and behavior'],
  ['account', 'Account'],
  ['updates', 'Updates'],
] as const

const hex = (a: Config['accent']) => '#' + a.map((v) => v.toString(16).padStart(2, '0')).join('')
const fromHex = (h: string): Config['accent'] => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)) as Config['accent']
const accents: [string, Config['accent']][] = [['Gold', [255, 196, 0]], ['Red', [255, 80, 80]], ['Cyan', [0, 200, 255]], ['Green', [70, 220, 130]], ['Violet', [165, 120, 255]]]
const encoders: [Encoder, string][] = [['auto', 'Detect automatically'], ['nvenc', 'NVIDIA NVENC'], ['amf', 'AMD AMF'], ['qsv', 'Intel Quick Sync'], ['cpu', 'CPU (x264, slower)']]

function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="rowf">
      <label>{label}</label>
      <div className="inline">{children}</div>
      {hint && <div className="hint">{hint}</div>}
    </div>
  )
}

export default function Settings({ toast, user, setUser, update, installUpdate, updating, checkUpdate, applyAccent, version }: Props) {
  const [cfg, setCfg] = useState<Config | null>(null)
  const saved = useRef('')
  const [audio, setAudio] = useState<string[]>([])
  const [hotkeyOk, setHotkeyOk] = useState(true)
  const [busy, setBusy] = useState('')
  const [checked, setChecked] = useState<string | null>(null)

  const loadAudio = useCallback(() => {
    setBusy('audio')
    api.audioDevices().then(setAudio).catch(() => setAudio([])).finally(() => setBusy(''))
  }, [])

  useEffect(() => {
    api.config().then((c) => { setCfg(c); saved.current = JSON.stringify(c) }).catch((e) => toast(errText(e), true))
    loadAudio()
  }, [loadAudio, toast])

  useEffect(() => {
    if (!cfg) return
    api.hotkeyValid(cfg.hotkey).then(setHotkeyOk).catch(() => setHotkeyOk(true))
  }, [cfg?.hotkey]) // eslint-disable-line react-hooks/exhaustive-deps

  if (!cfg) return <div className="page" />
  const dirty = JSON.stringify(cfg) !== saved.current
  const set = <K extends keyof Config>(k: K, v: Config[K]) => setCfg({ ...cfg, [k]: v })

  const save = async () => {
    if (!hotkeyOk) return toast('Fix the hotkey first', true)
    try {
      await api.saveConfig(cfg)
      saved.current = JSON.stringify(cfg)
      applyAccent(cfg.accent)
      setCfg({ ...cfg })
      toast('Settings saved. The recorder applies them automatically.')
    } catch (e) {
      toast(errText(e), true)
    }
  }
  const folder = async (k: 'output_dir' | 'buffer_dir') => {
    if (!inTauri) return
    const r = await pickFolder({ directory: true, defaultPath: cfg[k] || undefined })
    if (typeof r === 'string') set(k, r)
  }
  const login = async () => {
    if (cfg.discord_client_id.trim() && JSON.stringify(cfg) !== saved.current) await api.saveConfig(cfg).then(() => (saved.current = JSON.stringify(cfg)))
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
  const audioOptions = (cur: string) => (audio.includes(cur) || !cur ? audio : [cur, ...audio])

  return (
    <div className="page">
      <h1>Settings</h1>
      <div className="settings" style={{ marginTop: 28 }}>
        <nav className="subnav" aria-label="Sections">
          {sections.map(([id, label]) => <button key={id} onClick={() => document.getElementById(id)?.scrollIntoView({ behavior: 'smooth' })}>{label}</button>)}
        </nav>

        <div>
          <section className="group" id="record">
            <h2>When to record</h2>
            <Row label="Recording mode" hint={cfg.mode === 'games' ? 'The recorder is off on the desktop, so it costs no GPU and no disk until a game appears.' : 'The replay buffer never stops.'}>
              <div className="seg">
                <button aria-pressed={cfg.mode === 'games'} onClick={() => set('mode', 'games')}>Only during games</button>
                <button aria-pressed={cfg.mode === 'always'} onClick={() => set('mode', 'always')}>Always</button>
              </div>
            </Row>
            <Row label="Always count as a game" hint="Separate programs with commas. Fortnite, Valorant, CS2, Apex, Rocket League, Overwatch 2, Call of Duty, League and Roblox are already known."><input className="field" value={cfg.game_exes} placeholder="minecraft.exe, javaw.exe" onChange={(e) => set('game_exes', e.target.value)} /></Row>
            <Row label="Never count as a game"><input className="field" value={cfg.ignore_exes} onChange={(e) => set('ignore_exes', e.target.value)} /></Row>
          </section>

          <section className="group" id="video">
            <h2>Video</h2>
            <Row label={`Replay length: ${cfg.clip_seconds} s`} hint="How much you can save when you press the hotkey."><input type="range" min={15} max={600} step={5} value={cfg.clip_seconds} onChange={(e) => set('clip_seconds', Number(e.target.value))} /></Row>
            <Row label="Frame rate">
              <select className="select" value={cfg.fps} onChange={(e) => set('fps', Number(e.target.value))}>{[30, 60, 120, 144, 240].map((f) => <option key={f} value={f}>{f} fps</option>)}</select>
            </Row>
            <Row label="Resolution" hint="Scaling down uses the CPU. Native resolution on NVIDIA stays fully on the GPU.">
              <select className="select" value={cfg.height} onChange={(e) => set('height', Number(e.target.value))}>
                <option value={0}>Native</option><option value={1440}>1440p</option><option value={1080}>1080p</option><option value={720}>720p</option>
              </select>
            </Row>
            <Row label={`Bitrate: ${cfg.bitrate_mbps} Mbps`}><input type="range" min={4} max={100} value={cfg.bitrate_mbps} onChange={(e) => set('bitrate_mbps', Number(e.target.value))} /></Row>
            <Row label="Encoder">
              <select className="select" value={cfg.encoder} onChange={(e) => set('encoder', e.target.value as Encoder)}>{encoders.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>
              <button className="btn small" disabled={busy === 'enc'} onClick={() => { setBusy('enc'); api.detectEncoder().then((e) => toast(`Your best encoder is ${encoders.find((x) => x[0] === e)?.[1]}`)).catch((e) => toast(errText(e), true)).finally(() => setBusy('')) }}>{busy === 'enc' ? 'Testing…' : 'Test my GPU'}</button>
            </Row>
            <Row label="Capture method">
              <div className="seg">
                <button aria-pressed={cfg.capture === 'ddagrab'} onClick={() => set('capture', 'ddagrab')}>Fast (recommended)</button>
                <button aria-pressed={cfg.capture === 'gdigrab'} onClick={() => set('capture', 'gdigrab')}>Compatibility</button>
              </div>
            </Row>
            <Row label="Monitor"><input className="field" style={{ width: 90 }} type="number" min={0} max={7} value={cfg.monitor} onChange={(e) => set('monitor', Number(e.target.value))} /></Row>
            <Row label="Mouse cursor"><label className="inline"><input type="checkbox" checked={cfg.cursor} onChange={(e) => set('cursor', e.target.checked)} /> Show the cursor in clips</label></Row>
          </section>

          <section className="group" id="audio">
            <h2>Audio</h2>
            <Row label="Game audio" hint="Needs a loopback device. Pick “virtual-audio-capturer” or “Stereo Mix” if they appear.">
              <select className="select" value={cfg.game_audio} onChange={(e) => set('game_audio', e.target.value)}><option value="">Off</option>{audioOptions(cfg.game_audio).map((d) => <option key={d}>{d}</option>)}</select>
            </Row>
            <Row label="Microphone" hint="Game audio and microphone are saved as separate tracks.">
              <select className="select" value={cfg.mic} onChange={(e) => set('mic', e.target.value)}><option value="">Off</option>{audioOptions(cfg.mic).map((d) => <option key={d}>{d}</option>)}</select>
              <button className="btn small" disabled={busy === 'audio'} onClick={loadAudio}>{busy === 'audio' ? 'Looking…' : 'Refresh devices'}</button>
            </Row>
          </section>

          <section className="group" id="hotkey">
            <h2>Hotkey</h2>
            <Row label="Save clip" hint="Examples: Alt+F10, Ctrl+Shift+K, F9">
              <input className="field" style={{ width: 200 }} value={cfg.hotkey} onChange={(e) => set('hotkey', e.target.value)} />
              <span className={hotkeyOk ? 'ok' : 'bad'}>{hotkeyOk ? 'Valid' : 'Not a valid hotkey'}</span>
            </Row>
          </section>

          <section className="group" id="folders">
            <h2>Folders</h2>
            <Row label="Clips"><input className="field" value={cfg.output_dir} onChange={(e) => set('output_dir', e.target.value)} />{inTauri && <button className="btn small" onClick={() => folder('output_dir')}>Browse</button>}</Row>
            <Row label="Replay buffer" hint="A rolling set of small files. Point it at a RAM disk to avoid disk writes."><input className="field" value={cfg.buffer_dir} onChange={(e) => set('buffer_dir', e.target.value)} />{inTauri && <button className="btn small" onClick={() => folder('buffer_dir')}>Browse</button>}</Row>
            <Row label="ffmpeg location" hint="Leave empty to use the ffmpeg.exe next to Clipr."><input className="field" value={cfg.ffmpeg_path} onChange={(e) => set('ffmpeg_path', e.target.value)} /></Row>
          </section>

          <section className="group" id="look">
            <h2>Look and behavior</h2>
            <Row label="Accent color">
              <input type="color" aria-label="Accent color" value={hex(cfg.accent)} onChange={(e) => { const a = fromHex(e.target.value); set('accent', a); applyAccent(a) }} />
              <div className="chips">{accents.map(([n, a]) => <button key={n} className="chip" onClick={() => { set('accent', a); applyAccent(a) }}>{n}</button>)}</div>
            </Row>
            <Row label="Sound"><label className="inline"><input type="checkbox" checked={cfg.play_sound} onChange={(e) => set('play_sound', e.target.checked)} /> Beep when a clip is saved</label></Row>
            <Row label="Startup"><label className="inline"><input type="checkbox" checked={cfg.autostart} onChange={(e) => set('autostart', e.target.checked)} /> Start the recorder with Windows</label></Row>
          </section>

          <section className="group" id="account">
            <h2>Account</h2>
            {user ? (
              <div className="usercard">
                {user.avatar_url ? <img className="avatar" src={user.avatar_url} alt="" /> : <span className="avatar">{user.display_name.slice(0, 1).toUpperCase()}</span>}
                <div style={{ flex: 1 }}>
                  <h3>{user.display_name}</h3>
                  <span className="sub" style={{ margin: 0 }}>@{user.username}, signed in with Discord</span>
                </div>
                <button className="btn small" onClick={() => api.discordLogout().then(() => { setUser(null); toast('Signed out') })}>Sign out</button>
              </div>
            ) : (
              <>
                <Row label="Discord application ID" hint="Create an application at discord.com/developers, copy its Application ID here, and add http://127.0.0.1:53682/callback under OAuth2 > Redirects.">
                  <input className="field" value={cfg.discord_client_id} placeholder="123456789012345678" onChange={(e) => set('discord_client_id', e.target.value.trim())} />
                </Row>
                <Row label="Sign in">
                  <button className="btn primary" disabled={!/^\d{15,22}$/.test(cfg.discord_client_id) || busy === 'login'} onClick={login}>{busy === 'login' ? 'Waiting for your browser…' : 'Sign in with Discord'}</button>
                  {busy === 'login' && <button className="btn small" onClick={() => api.discordCancel()}>Cancel</button>}
                </Row>
              </>
            )}
            <p className="sub" style={{ maxWidth: 560 }}>Signing in stores your Discord name and avatar on this PC. Clipr never sees your Discord password and keeps no Discord token. Uploads and sharing arrive with the social stage.</p>
          </section>

          <section className="group" id="updates">
            <h2>Updates</h2>
            <Row label="Installed version"><span>Clipr {version}</span></Row>
            <Row label="Check automatically"><label className="inline"><input type="checkbox" checked={cfg.auto_update_check} onChange={(e) => set('auto_update_check', e.target.checked)} /> Look for updates when Clipr opens</label></Row>
            <Row label="Status">
              {update ? (
                updating !== null ? (
                  <><div className="progress"><i style={{ width: `${updating}%` }} /></div><span>{updating < 100 ? `Downloading ${updating}%` : 'Installing…'}</span></>
                ) : (
                  <><span>Version {update.version} is available.</span><button className="btn primary small" onClick={installUpdate}>Update now</button></>
                )
              ) : (
                <><span>{checked ?? 'You can check at any time.'}</span><button className="btn small" disabled={busy === 'check'} onClick={async () => { setBusy('check'); await checkUpdate(true); setChecked('Checked just now.'); setBusy('') }}>{busy === 'check' ? 'Checking…' : 'Check for updates'}</button></>
              )}
            </Row>
            {update?.notes && <p className="sub" style={{ maxWidth: 560 }}>{update.notes}</p>}
          </section>

          <div className="savebar">
            {dirty && <span className="sub" style={{ margin: 0 }}>You have unsaved changes</span>}
            <button className="btn" disabled={!dirty} onClick={() => { setCfg(JSON.parse(saved.current)); applyAccent(JSON.parse(saved.current).accent) }}>Discard</button>
            <button className="btn primary" disabled={!dirty || !hotkeyOk} onClick={save}>Save changes</button>
          </div>
        </div>
      </div>
    </div>
  )
}
