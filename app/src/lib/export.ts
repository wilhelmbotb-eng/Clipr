import { open as pickFolder } from '@tauri-apps/plugin-dialog'
import { api, errText, inTauri } from '../api'
import type { Toast } from '../components/hooks'

/** Asks where to put the clips, then copies them there. */
export async function exportClips(ids: number[], toast: Toast) {
  try {
    // In a plain browser (design preview) there is no folder dialog; the fixture accepts any path.
    const dir = inTauri ? await pickFolder({ directory: true, title: ids.length === 1 ? 'Export clip to' : `Export ${ids.length} clips to` }) : 'Exports'
    if (typeof dir !== 'string') return
    const n = await api.exportClips(ids, dir)
    toast(n === 1 ? 'Exported 1 clip' : `Exported ${n} clips`)
  } catch (e) {
    toast(errText(e), true)
  }
}
