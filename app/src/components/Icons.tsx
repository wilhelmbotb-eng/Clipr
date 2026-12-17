import logoMark from '../assets/logo-mark.png'
import logoWord from '../assets/logo-word.png'

export const Logo = ({ word = true }: { word?: boolean }) => (
  <>
    <img className="mark" src={logoMark} alt={word ? '' : 'Clipr'} draggable={false} />
    {word && <img className="word label" src={logoWord} alt="Clipr" draggable={false} />}
  </>
)
