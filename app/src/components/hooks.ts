import { useCallback, useEffect, useRef, useState } from 'react'

/** Runs `fn` now and then every `ms`, keeping the latest result. Errors are ignored; the next poll retries. */
export function usePoll<T>(fn: () => Promise<T>, ms: number, deps: unknown[] = []) {
  const [value, setValue] = useState<T | null>(null)
  const ref = useRef(fn)
  ref.current = fn
  useEffect(() => {
    let live = true
    const run = async () => {
      try {
        const r = await ref.current()
        if (live) setValue(r)
      } catch {
        /* retry on next tick */
      }
    }
    run()
    const t = setInterval(run, ms)
    return () => {
      live = false
      clearInterval(t)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ms, ...deps])
  return value
}

/** The last `n` values of a number that changes over time. Null values are skipped. */
export function useHistory(value: number | null | undefined, stamp: unknown, n = 40) {
  const [h, setH] = useState<number[]>([])
  useEffect(() => {
    if (value == null) return
    setH((p) => [...p.slice(-(n - 1)), value])
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stamp])
  return h
}

export type Toast = (message: string, error?: boolean) => void
export type ToastItem = { id: number; message: string; error: boolean }

export function useToast() {
  const [toasts, setToasts] = useState<ToastItem[]>([])
  const next = useRef(1)
  const show = useCallback<Toast>((message, error = false) => {
    const id = next.current++
    setToasts((t) => [...t.slice(-2), { id, message, error }])
    window.setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), error ? 6000 : 3200)
  }, [])
  return { toasts, show }
}

/** A value kept in localStorage when it is available; plain state when it is not. */
export function useStored<T extends string | boolean>(key: string, initial: T) {
  const [v, setV] = useState<T>(() => {
    try {
      const s = localStorage.getItem(key)
      if (s !== null) return (typeof initial === 'boolean' ? s === 'true' : s) as T
    } catch { /* storage unavailable */ }
    return initial
  })
  const set = useCallback((x: T) => {
    setV(x)
    try { localStorage.setItem(key, String(x)) } catch { /* ignore */ }
  }, [key])
  return [v, set] as const
}
