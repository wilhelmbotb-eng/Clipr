import { convertFileSrc, invoke as tauriInvoke } from '@tauri-apps/api/core'

export type Status = {
  state: 'recording' | 'idle' | 'paused' | 'error' | 'stopped'
  message: string
  game: string | null
  encoder: string | null
  clip_seconds: number
  fps: number
  ffmpeg_pid: number | null
  tray_pid: number
  hotkey: string
  hotkey_error: string | null
  last_saved: string | null
  saved_count: number
  save_error: string | null
}
export type Telemetry = {
  cpu_total: number
  clipr_cpu: number
  clipr_mem_mb: number
  disk_free_gb: number
  disk_total_gb: number
  gpu: number | null
  gpu_encoder: number | null
}
export type Encode = { fps: number; bitrate_kbps: number; dropped: number; speed: number; frames: number }
export type Seg = { age_ms: number; bytes: number }
export type Snapshot = {
  status: Status | null
  telemetry: Telemetry
  encode: Encode | null
  buffer: Seg[]
  clip_seconds: number
  fps: number
}
export type Clip = {
  id: number
  path: string
  name: string
  game: string | null
  created: number
  duration: number
  size: number
  width: number
  height: number
  favorite: boolean
  tags: string[]
  thumb: string | null
}
export type ClipQuery = {
  search: string
  game: string | null
  tag: string | null
  favorites_only: boolean
  since: number | null
  sort: string
}
export type Filters = { games: string[]; tags: string[] }
export type Storage = { clips: number; bytes: number; favorites: number }
export type Encoder = 'auto' | 'nvenc' | 'amf' | 'qsv' | 'cpu'
export type Config = {
  mode: 'games' | 'always'
  game_exes: string
  ignore_exes: string
  hotkey: string
  clip_seconds: number
  fps: number
  bitrate_mbps: number
  height: number
  encoder: Encoder
  capture: 'ddagrab' | 'gdigrab'
  monitor: number
  cursor: boolean
  game_audio: string
  mic: string
  output_dir: string
  buffer_dir: string
  ffmpeg_path: string
  accent: [number, number, number]
  play_sound: boolean
  autostart: boolean
  supabase_url: string
  supabase_anon_key: string
  auto_update_check: boolean
}

export type DiscordUser = { id: string; username: string; display_name: string; avatar_url: string }
export type UpdateInfo = { version: string; notes: string; size: number; asset_url: string; sig_url: string }

export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>
let impl: Invoke = tauriInvoke as Invoke

/** In a plain browser (design previews) the dev fixture answers instead of the Rust engine. */
export async function initApi() {
  if (!inTauri && import.meta.env.DEV) {
    const m = await import('./mock')
    impl = m.mockInvoke as Invoke
  }
}

export const call = <T,>(cmd: string, args?: Record<string, unknown>) => impl<T>(cmd, args)

export type TestStep = { name: string; ok: boolean; detail: string }

export const api = {
  snapshot: () => call<Snapshot>('snapshot'),
  scan: () => call<{ added: number; removed: number }>('scan_library'),
  clips: (query: ClipQuery) => call<Clip[]>('list_clips', { query }),
  filters: () => call<Filters>('filters'),
  storage: () => call<Storage>('storage'),
  favorite: (id: number, favorite: boolean) => call<void>('set_favorite', { id, favorite }),
  tags: (id: number, tags: string[]) => call<void>('set_tags', { id, tags }),
  rename: (id: number, name: string) => call<string>('rename_clip', { id, name }),
  remove: (id: number) => call<void>('delete_clip', { id }),
  reveal: (id: number) => call<void>('reveal_clip', { id }),
  exportClips: (ids: number[], dir: string) => call<number>('export_clips', { ids, dir }),
  trim: (id: number, start: number, end: number, exact: boolean) => call<string>('trim_clip', { id, start, end, exact }),
  shrink: (id: number, limitMb: number) => call<string>('shrink_clip', { id, limitMb }),
  runTest: () => call<TestStep[]>('run_test'),
  config: () => call<Config>('get_config'),
  saveConfig: (config: Config) => call<void>('save_config', { config }),
  audioDevices: () => call<string[]>('list_audio_devices'),
  detectEncoder: () => call<Encoder>('detect_encoder'),
  hotkeyValid: (hotkey: string) => call<boolean>('hotkey_valid', { hotkey }),
  command: (name: 'save' | 'pause') => call<void>('send_command', { name }),
  launchRecorder: () => call<void>('launch_recorder'),
  appVersion: () => call<string>('app_version'),
  discordUser: () => call<DiscordUser | null>('discord_user'),
  discordLogin: () => call<DiscordUser>('discord_login'),
  discordCancel: () => call<void>('discord_cancel'),
  discordLogout: () => call<void>('discord_logout'),
  checkUpdate: () => call<UpdateInfo | null>('check_update'),
  installUpdate: (info: UpdateInfo) => call<void>('install_update', { info }),
}

export const fileUrl = (path: string) => (inTauri ? convertFileSrc(path) : path)

export const emptyQuery: ClipQuery = { search: '', game: null, tag: null, favorites_only: false, since: null, sort: 'newest' }

export function fmtDuration(s: number) {
  const t = Math.round(s)
  const m = Math.floor(t / 60)
  return `${m}:${String(t % 60).padStart(2, '0')}`
}
/** Playback position with a tenth of a second: 1:04.3 */
export function fmtTime(s: number) {
  const t = Math.max(0, s)
  const m = Math.floor(t / 60)
  return `${m}:${(t % 60).toFixed(1).padStart(4, '0')}`
}
export function fmtSize(bytes: number) {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(0)} MB`
  return `${Math.max(1, Math.round(bytes / 1e3))} KB`
}
export function timeAgo(unix: number) {
  const s = Math.max(0, Date.now() / 1000 - unix)
  if (s < 60) return 'just now'
  if (s < 3600) return `${Math.floor(s / 60)} min ago`
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`
  if (s < 86400 * 7) return `${Math.floor(s / 86400)} d ago`
  return new Date(unix * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' })
}
export const errText = (e: unknown) => (typeof e === 'string' ? e : e instanceof Error ? e.message : 'Something went wrong')
