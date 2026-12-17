import { Check, FolderOpen, Play, Star } from 'lucide-react'
import { useState } from 'react'
import { fileUrl, fmtDuration, fmtSize, timeAgo, type Clip } from '../api'
import { NoThumb } from './ui'

type Props = {
  clip: Clip
  onOpen: () => void
  onFavorite: () => void
  onReveal: () => void
  selected?: boolean
  onSelect?: () => void
}

export default function ClipCard({ clip, onOpen, onFavorite, onReveal, selected, onSelect }: Props) {
  const [hover, setHover] = useState(false)
  return (
    <div className={`clip${selected ? ' selected' : ''}`} onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}>
      <button className="clip-media" onClick={onOpen} aria-label={`Play ${clip.name}`}>
        {clip.thumb ? <img src={fileUrl(clip.thumb)} alt="" loading="lazy" draggable={false} /> : <NoThumb />}
        {hover && <video src={`${fileUrl(clip.path)}#t=0.1`} muted autoPlay loop playsInline preload="metadata" />}
        <span className="badge">{fmtDuration(clip.duration)}</span>
        {clip.favorite && <span className="fav-flag" data-tip="Favorite"><Star /></span>}
      </button>
      {onSelect && (
        <button className="check" role="checkbox" aria-checked={!!selected} aria-label={`Select ${clip.name}`} onClick={onSelect}>
          <Check strokeWidth={3} />
        </button>
      )}
      <div className="clip-actions">
        <button className="mini" aria-pressed={clip.favorite} aria-label={clip.favorite ? 'Remove from favorites' : 'Add to favorites'} data-tip={clip.favorite ? 'Unfavorite' : 'Favorite'} data-tip-pos="bottom" onClick={onFavorite}><Star /></button>
        <button className="mini" aria-label="Show in folder" data-tip="Show in folder" data-tip-pos="bottom" onClick={onReveal}><FolderOpen /></button>
        <button className="mini" aria-label="Play" data-tip="Play" data-tip-pos="bottom" onClick={onOpen}><Play /></button>
      </div>
      <div className="clip-info">
        <div className="clip-name" title={clip.name}>{clip.name}</div>
        <div className="clip-meta">
          <span className="game-tag">{clip.game ?? 'Unknown game'}</span>
          <i className="sep" />
          <span>{timeAgo(clip.created)}</span>
          <i className="sep" />
          <span className="num">{fmtSize(clip.size)}</span>
        </div>
      </div>
    </div>
  )
}
