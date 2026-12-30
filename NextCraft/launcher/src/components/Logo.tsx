import logoUrl from '../assets/logo.png';

export default function Logo({ compact = false }: { compact?: boolean }) {
  return (
    <div className={`logo ${compact ? 'logo--compact' : ''}`}>
      <span className="logo__mark">
        <span className="logo-glow" aria-hidden="true" />
        <img src={logoUrl} alt="NextCraft" />
      </span>
      {!compact && (
        <span className="logo__text">
          <span className="logo__text--white">NEXT</span>
          <span className="logo__text--teal">CRAFT</span>
        </span>
      )}
    </div>
  );
}
