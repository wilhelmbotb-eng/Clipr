import type { Seg } from '../api'

type Props = { buffer: Seg[]; clipSeconds: number; recording: boolean; emptyText: string }

/** The replay buffer, drawn as it really is: one bar per 2-second segment on disk, height = how much data it holds. */
export default function Ribbon({ buffer, clipSeconds, recording, emptyText }: Props) {
  const n = Math.ceil(clipSeconds / 2) + 1
  const segs = buffer.slice(-n)
  const pad = n - segs.length
  const max = Math.max(1, ...segs.map((s) => s.bytes))
  const seconds = Math.min(clipSeconds, segs.length * 2)
  const mb = segs.reduce((a, s) => a + s.bytes, 0) / 1e6

  return (
    <div className="ribbon-wrap">
      <div className="ribbon" role="img" aria-label={recording ? `${seconds} seconds buffered` : 'Replay buffer is empty'}>
        {Array.from({ length: n }, (_, i) => {
          const seg = i >= pad ? segs[i - pad] : undefined
          const h = seg ? 22 + (seg.bytes / max) * 78 : 14
          const fresh = i / (n - 1)
          return (
            <div key={i} className={`cell${seg ? ' full' : ''}${seg && i === n - 1 ? ' newest' : ''}`}>
              <i style={{ ['--h' as string]: `${h}%`, ['--o' as string]: seg ? 0.35 + fresh * 0.65 : undefined }} />
            </div>
          )
        })}
        {!recording && <div className="ribbon-empty">{emptyText}</div>}
      </div>
      <div className="ribbon-axis">
        <span>{clipSeconds} s ago</span>
        <span>{recording ? `${seconds} s buffered, ${mb.toFixed(0)} MB on disk` : ''}</span>
        <span>Now</span>
      </div>
    </div>
  )
}
