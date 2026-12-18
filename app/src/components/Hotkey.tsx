import { Keyboard } from 'lucide-react'
import { useEffect, useState } from 'react'

/** KeyboardEvent.code -> the name the recorder understands, or null if it can't be used as a hotkey. */
export function keyName(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3)
  if (/^Digit\d$/.test(code)) return code.slice(5)
  if (/^F([1-9]|1\d|2[0-4])$/.test(code)) return code
  const named: Record<string, string> = { Space: 'Space', Enter: 'Enter', Tab: 'Tab', Insert: 'Insert', Delete: 'Delete', Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown', ArrowUp: 'ArrowUp', ArrowDown: 'ArrowDown', ArrowLeft: 'ArrowLeft', ArrowRight: 'ArrowRight' }
  return named[code] ?? null
}

type Props = { value: string; onChange: (v: string) => void }

/** Click it, press the keys you want. Escape cancels. */
export default function Hotkey({ value, onChange }: Props) {
  const [listening, setListening] = useState(false)
  const [hint, setHint] = useState('')

  useEffect(() => {
    if (!listening) return
    const down = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      if (e.key === 'Escape') { setListening(false); setHint(''); return }
      if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return
      const key = keyName(e.code)
      if (!key) { setHint('That key can’t be used. Try a letter, number or F-key.'); return }
      const mods = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super'].filter(Boolean) as string[]
      setListening(false)
      setHint('')
      onChange([...mods, key].join('+'))
    }
    window.addEventListener('keydown', down, true)
    return () => window.removeEventListener('keydown', down, true)
  }, [listening, onChange])

  return (
    <div>
      <button className="hotkey" aria-pressed={listening} onClick={() => { setListening(!listening); setHint('') }} onBlur={() => setListening(false)}>
        <Keyboard size={18} />
        {listening ? <span className="sub">Press your keys…</span> : value.split('+').map((k, i) => <kbd key={i} className="keycap">{k}</kbd>)}
      </button>
      {!listening && !value.includes('+') && !/^F\d+$/.test(value) && <p className="hint">This key now only clips. You can’t type it in other apps while Clipr runs.</p>}
      {listening && !hint && <p className="hint">Press Escape to cancel.</p>}
      {hint && <p className="hint" style={{ color: 'var(--danger)' }}>{hint}</p>}
    </div>
  )
}
