import logoUrl from '../assets/logo.svg';

export default function Logo({ compact = false }: { compact?: boolean }) {
  return (
    <div className={`logo ${compact ? 'logo--compact' : ''}`}>
      <img src={logoUrl} alt="NextCraft" />
      {!compact && <span>NEXTCRAFT</span>}
    </div>
  );
}
