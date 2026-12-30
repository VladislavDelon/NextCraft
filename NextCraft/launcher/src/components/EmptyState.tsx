import type { ReactNode } from 'react';

interface Props {
  title: string;
  description?: string;
  actionLabel?: string;
  onAction?: () => void;
  secondaryLabel?: string;
  onSecondary?: () => void;
  children?: ReactNode;
}

export default function EmptyState({
  title,
  description,
  actionLabel,
  onAction,
  secondaryLabel,
  onSecondary,
  children,
}: Props) {
  return (
    <div className="empty-state">
      <img className="empty-state__art" src="/art/empty.svg" alt="" />
      <h2>{title}</h2>
      {description && <p>{description}</p>}
      {(actionLabel || secondaryLabel) && (
        <div className="empty-state__actions">
          {secondaryLabel && onSecondary && (
            <button type="button" className="button button--ghost" onClick={onSecondary}>
              {secondaryLabel}
            </button>
          )}
          {actionLabel && onAction && (
            <button type="button" className="button button--primary" onClick={onAction}>
              {actionLabel}
            </button>
          )}
        </div>
      )}
      {children}
    </div>
  );
}
