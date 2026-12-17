// Design-preview fixture, used only by `npm run dev` in a normal browser. It is not part of the production build.
import type { Clip, Config, Snapshot } from './api'

const art = (i: number) => {
  const h = (i * 47) % 360
  const svg = `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 480 270'><defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'><stop offset='0' stop-color='hsl(${h} 45% 22%)'/><stop offset='1' stop-color='hsl(${(h + 60) % 360} 55% 10%)'/></linearGradient></defs><rect width='480' height='270' fill='url(#g)'/><circle cx='${120 + ((i * 53) % 240)}' cy='${90 + ((i * 29) % 90)}' r='${30 + ((i * 7) % 30)}' fill='hsl(${h} 60% 45% / .35)'/></svg>`
  return 'data:image/svg+xml,' + encodeURIComponent(svg)
}
const now = Math.floor(Date.now() / 1000)
const games = ['Fortnite', 'Valorant', 'Counter-Strike 2', 'Roblox', 'Minecraft']
let clips: Clip[] = Array.from({ length: 14 }, (_, i) => ({
  id: i + 1,
  path: `C:\\Clips\\Clip ${i + 1}.mp4`,
  name: ['Ace on Ascent', 'Victory royale', 'Last-second clutch', 'Skate trick chain', 'Creeper dodge', 'Spray transfer'][i % 6] + (i > 5 ? ` ${i}` : ''),
  game: games[i % games.length],
  created: now - i * 5400 - 120,
  duration: 18 + ((i * 7) % 40),
  size: (40 + i * 9) * 1e6,
  width: 1920,
  height: 1080,
  favorite: i % 4 === 0,
  tags: i % 3 === 0 ? ['clutch', 'ace'] : [],
  thumb: art(i),
}))
let config: Config = {
  mode: 'games', game_exes: '', ignore_exes: 'explorer.exe, chrome.exe, msedge.exe', hotkey: 'Alt+F10', clip_seconds: 30, fps: 60,
  bitrate_mbps: 20, height: 0, encoder: 'auto', capture: 'ddagrab', monitor: 0, cursor: true, game_audio: 'virtual-audio-capturer',
  mic: '', output_dir: 'C:\\Users\\you\\Videos\\Clipr', buffer_dir: 'C:\\Temp\\clipr-buffer', ffmpeg_path: '', accent: [255, 196, 0],
  play_sound: true, autostart: false, discord_client_id: '', auto_update_check: true,
}
let tick = 0
const scenario = new URLSearchParams(location.search).get('state') ?? 'recording'

function snapshot(): Snapshot {
  tick++
  const rec = scenario === 'recording'
  const n = 16
  const buffer = rec ? Array.from({ length: n }, (_, i) => ({ age_ms: (n - i) * 2000, bytes: 3_000_000 + ((i * 7919 + tick * 13) % 4_000_000) })) : []
  return {
    status: scenario === 'off' ? null : {
      state: scenario as 'recording', message: '', game: rec ? 'Fortnite' : null, encoder: 'NVIDIA NVENC', clip_seconds: 30, fps: 60, ffmpeg_pid: 1, tray_pid: 2,
    },
    telemetry: { cpu_total: 21, clipr_cpu: rec ? 0.8 : 0.1, clipr_mem_mb: rec ? 142 : 9, disk_free_gb: 212, disk_total_gb: 931, gpu: rec ? 64 : 3, gpu_encoder: rec ? 9 : 0 },
    encode: rec ? { fps: 59.9, bitrate_kbps: 19840, dropped: 0, speed: 1, frames: tick * 120 } : null,
    buffer, clip_seconds: 30, fps: 60,
  }
}

export async function mockInvoke(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
  await new Promise((r) => setTimeout(r, 40))
  switch (cmd) {
    case 'snapshot': return snapshot()
    case 'scan_library': return { added: 0, removed: 0 }
    case 'list_clips': {
      const q = args.query as { search: string; game: string | null; favorites_only: boolean; tag: string | null }
      return clips.filter((c) => (!q.search || c.name.toLowerCase().includes(q.search.toLowerCase())) && (!q.game || c.game === q.game) && (!q.favorites_only || c.favorite) && (!q.tag || c.tags.includes(q.tag)))
    }
    case 'filters': return { games, tags: ['ace', 'clutch'] }
    case 'storage': return { clips: clips.length, bytes: clips.reduce((a, c) => a + c.size, 0), favorites: clips.filter((c) => c.favorite).length }
    case 'set_favorite': clips = clips.map((c) => (c.id === args.id ? { ...c, favorite: args.favorite as boolean } : c)); return null
    case 'set_tags': clips = clips.map((c) => (c.id === args.id ? { ...c, tags: args.tags as string[] } : c)); return null
    case 'rename_clip': clips = clips.map((c) => (c.id === args.id ? { ...c, name: args.name as string } : c)); return ''
    case 'delete_clip': clips = clips.filter((c) => c.id !== args.id); return null
    case 'get_config': return config
    case 'save_config': config = args.config as Config; return null
    case 'list_audio_devices': return ['virtual-audio-capturer', 'Stereo Mix (Realtek Audio)', 'Microphone (USB Audio)']
    case 'detect_encoder': return 'nvenc'
    case 'hotkey_valid': return /^(ctrl|alt|shift)\+/i.test(String(args.hotkey)) || /^f\d+$/i.test(String(args.hotkey))
    case 'app_version': return '0.2.0'
    case 'discord_user': return scenario === 'signedin' ? { id: '1', username: 'fraxz', display_name: 'FRAXZ', avatar_url: '' } : null
    case 'check_update': return scenario === 'update' ? { version: '0.2.1', notes: 'Faster library scans and a fix for hotkeys.', size: 41e6, asset_url: '', sig_url: '' } : null
    default: return null
  }
}
