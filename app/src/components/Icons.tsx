import type { ReactNode } from 'react'

const wrap = (d: ReactNode) => (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {d}
  </svg>
)

export const HomeIcon = () => wrap(<><path d="M4 11.5 12 5l8 6.5" /><path d="M6 10.5V19h12v-8.5" /></>)
export const ClipsIcon = () => wrap(<><rect x="3.5" y="5" width="17" height="14" rx="2.5" /><path d="m10 9.5 5 2.5-5 2.5z" /></>)
export const SettingsIcon = () => wrap(<><circle cx="12" cy="12" r="3" /><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M18.4 5.6l-2.1 2.1M7.7 16.3l-2.1 2.1" /></>)
export const StarIcon = ({ filled }: { filled?: boolean }) => (
  <svg viewBox="0 0 24 24" fill={filled ? 'currentColor' : 'none'} stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" aria-hidden="true">
    <path d="m12 3.5 2.6 5.4 5.9.8-4.3 4.1 1 5.8L12 16.8 6.8 19.6l1-5.8L3.5 9.7l5.9-.8z" />
  </svg>
)
export const ScissorsIcon = () => wrap(<><circle cx="6" cy="7" r="2.5" /><circle cx="6" cy="17" r="2.5" /><path d="m8 8.5 12 8M8 15.5l12-8" /></>)

export const Mark = () => (
  <svg className="mark" viewBox="0 0 64 64" aria-label="Clipr">
    <rect width="64" height="64" rx="15" fill="#0c0c0e" />
    <circle cx="32" cy="32" r="20" fill="none" stroke="var(--accent)" strokeWidth="5" />
    <circle cx="32" cy="32" r="8" fill="var(--accent)" />
  </svg>
)
