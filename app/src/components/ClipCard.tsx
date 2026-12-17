import { useState } from 'react'
import { fileUrl, fmtDuration, fmtSize, timeAgo, type Clip } from '../api'
import { StarIcon } from './Icons'

export default function ClipCard({ clip, onOpen }: { clip: Clip; onOpen: () => void }) {
  const [hover, setHover] = useState(false)
  return (
    <button className="card" onClick={onOpen} onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)} aria-label={`Open ${clip.name}`}>
      <div className="thumb">
        {clip.thumb && <img src={fileUrl(clip.thumb)} alt="" loading="lazy" />}
        {hover && <video src={`${fileUrl(clip.path)}#t=0.1`} muted autoPlay loop playsInline preload="metadata" />}
        {clip.favorite && (
          <span className="star" title="Favorite">
            <StarIcon filled />
          </span>
        )}
        <span className="badge">{fmtDuration(clip.duration)}</span>
      </div>
      <div className="card-name">{clip.name}</div>
      <div className="card-meta">
        <span>{clip.game ?? 'Unknown game'}</span>
        <span>{timeAgo(clip.created)}</span>
        <span>{fmtSize(clip.size)}</span>
      </div>
    </button>
  )
}
