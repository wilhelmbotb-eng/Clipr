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

export type Toast = (message: string, error?: boolean) => void

export function useToast() {
  const [toast, setToast] = useState<{ message: string; error: boolean } | null>(null)
  const timer = useRef<number>()
  const show = useCallback<Toast>((message, error = false) => {
    setToast({ message, error })
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => setToast(null), error ? 6000 : 3000)
  }, [])
  return { toast, show }
}
