import logoUrl from '../assets/logo.svg';

export default function Logo({ compact = false }: { compact?: boolean }) {
  return (
    <div className={`logo ${compact ? 'logo--compact' : ''}`}>
      <span className="logo__mark">
        <span className="logo-glow" aria-hidden="true" />
        <img src={logoUrl} alt="NextCraft" />
      </span>
      {!compact && <span>NEXTCRAFT</span>}
    </div>
  );
}
