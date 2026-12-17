import { AlertCircle, CheckCircle2, Film, type LucideIcon } from 'lucide-react'
import { useEffect, type ReactNode } from 'react'
import type { ToastItem } from './hooks'

export function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return <button type="button" role="switch" className="toggle" aria-checked={checked} aria-label={label} onClick={() => onChange(!checked)} />
}

export function Slider({ value, min, max, step = 1, onChange, format, label }: { value: number; min: number; max: number; step?: number; onChange: (v: number) => void; format: (v: number) => string; label: string }) {
  const pct = ((value - min) / (max - min)) * 100
  return (
    <div className="slider">
      <input type="range" aria-label={label} min={min} max={max} step={step} value={value} style={{ ['--fill' as string]: `${pct}%` }} onChange={(e) => onChange(Number(e.target.value))} />
      <output>{format(value)}</output>
    </div>
  )
}

export function Seg<T extends string>({ value, options, onChange }: { value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <div className="seg" role="group">
      {options.map(([v, l]) => <button type="button" key={v} aria-pressed={value === v} onClick={() => onChange(v)}>{l}</button>)}
    </div>
  )
}

export function Confirm({ title, body, confirm, danger, onYes, onNo }: { title: string; body: string; confirm: string; danger?: boolean; onYes: () => void; onNo: () => void }) {
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); onNo() } }
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [onNo])
  return (
    <div className="scrim" style={{ zIndex: 70 }} onMouseDown={(e) => e.target === e.currentTarget && onNo()}>
      <div className="dialog" role="alertdialog" aria-label={title}>
        <h2>{title}</h2>
        <p>{body}</p>
        <div className="foot">
          <button className="btn" onClick={onNo} autoFocus>Cancel</button>
          <button className={`btn ${danger ? 'danger solid' : 'primary'}`} onClick={onYes}>{confirm}</button>
        </div>
      </div>
    </div>
  )
}

export function Empty({ icon: Icon, title, children, action }: { icon: LucideIcon; title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="empty">
      <div className="ico"><Icon size={20} /></div>
      <h3>{title}</h3>
      {children && <p>{children}</p>}
      {action}
    </div>
  )
}

export function Toasts({ items }: { items: ToastItem[] }) {
  return (
    <div className="toasts" aria-live="polite">
      {items.map((t) => (
        <div key={t.id} className={`toast${t.error ? ' err' : ''}`} role="status">
          {t.error ? <AlertCircle /> : <CheckCircle2 />}
          <span>{t.message}</span>
        </div>
      ))}
    </div>
  )
}

export const ClipGrid = ({ children, four }: { children: ReactNode; four?: boolean }) => <div className={`grid${four ? ' four' : ''}`}>{children}</div>

export function ClipSkeletons({ n = 8 }: { n?: number }) {
  return (
    <div className="grid" aria-hidden="true">
      {Array.from({ length: n }, (_, i) => (
        <div key={i}>
          <div className="skel" style={{ aspectRatio: '16 / 9', borderRadius: 10 }} />
          <div className="skel" style={{ height: 14, width: '70%', marginTop: 12 }} />
          <div className="skel" style={{ height: 12, width: '45%', marginTop: 8 }} />
        </div>
      ))}
    </div>
  )
}

export const NoThumb = () => <div className="clip-none"><Film /></div>
