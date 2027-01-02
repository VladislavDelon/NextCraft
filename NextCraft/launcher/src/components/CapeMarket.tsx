interface CapeItem {
  file: string;
  name: string;
}

const CAPES: CapeItem[] = [
  { file: 'phonk.png', name: 'Phonk' },
  { file: 'mint.png', name: 'Мятный' },
  { file: 'inferno.png', name: 'Инферно' },
  { file: 'ocean.png', name: 'Океан' },
  { file: 'gold.png', name: 'Золотой' },
  { file: 'creeper.png', name: 'Крипер' },
  { file: 'night.png', name: 'Ночь' },
  { file: 'checker.png', name: 'Шахматка' },
];

interface Props {
  /** File name of the catalog cape currently worn, null for a custom upload. */
  wornFile: string | null;
  onTryOn: (file: string) => void;
}

/** Built-in cape catalog. Trying on is free; the in-game cape requires the
 *  cape feature to be purchased (the shop card explains that). */
export default function CapeMarket({ wornFile, onTryOn }: Props) {
  return (
    <div className="skin-market cape-market">
      {CAPES.map((cape) => (
        <button
          key={cape.file}
          type="button"
          className={`choice cape-choice ${wornFile === cape.file ? 'choice--active' : ''}`}
          title="Примерить"
          onClick={() => onTryOn(cape.file)}
        >
          <img src={`/capes/preview-${cape.file}`} alt={cape.name} className="cape-choice__img" />
          <span>{cape.name}</span>
        </button>
      ))}
    </div>
  );
}
