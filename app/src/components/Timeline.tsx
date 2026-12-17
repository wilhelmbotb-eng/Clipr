import type { Seg } from '../api'

type Props = { buffer: Seg[]; clipSeconds: number; recording: boolean; emptyText: string }

function ticks(total: number) {
  const step = total <= 30 ? 10 : total <= 120 ? 30 : total <= 300 ? 60 : 120
  const out: number[] = []
  for (let t = total; t > 0; t -= step) out.push(t)
  return out
}

/** The replay buffer as it really is: one bar per 2-second segment on disk, tall = more data in that segment. */
export default function Timeline({ buffer, clipSeconds, recording, emptyText }: Props) {
  const n = Math.ceil(clipSeconds / 2) + 1
  const segs = buffer.slice(-n)
  const pad = n - segs.length
  const max = Math.max(1, ...segs.map((s) => s.bytes))
  const seconds = Math.min(clipSeconds, segs.length * 2)
  const mb = segs.reduce((a, s) => a + s.bytes, 0) / 1e6
  const pct = recording ? Math.round((seconds / clipSeconds) * 100) : 0

  return (
    <div>
      <div className="tl" role="img" aria-label={recording ? `${seconds} seconds buffered` : 'Replay buffer is empty'}>
        {Array.from({ length: n }, (_, i) => {
          const seg = i >= pad ? segs[i - pad] : undefined
          const h = seg ? 18 + (seg.bytes / max) * 82 : 10
          return (
            <div key={i} className={`tl-cell${seg ? ' full' : ''}${seg && i === n - 1 ? ' newest' : ''}`}>
              <i style={{ ['--h' as string]: `${h}%`, ['--o' as string]: seg ? 0.4 + (i / (n - 1)) * 0.6 : undefined }} />
            </div>
          )
        })}
        {!recording && <div className="tl-empty">{emptyText}</div>}
      </div>
      <div className="tl-axis" aria-hidden="true">
        <span style={{ left: 0 }}>{clipSeconds}s ago</span>
        {ticks(clipSeconds).slice(1).map((t) => (
          <span key={t} style={{ left: `${(1 - t / clipSeconds) * 100}%`, transform: 'translateX(-50%)' }}>{t}s</span>
        ))}
        <span style={{ right: 0 }}>Now</span>
      </div>
      <div className="buffer-bar" aria-hidden="true"><i style={{ ['--w' as string]: `${pct}%` }} /></div>
      <div className="buffer-row">
        <span><b>{recording ? `${seconds}s` : '0s'}</b> of {clipSeconds}s buffered</span>
        <span>{recording ? `${mb.toFixed(0)} MB on disk` : ''}</span>
      </div>
    </div>
  )
}
