import type { ReactNode } from 'react';

interface Props {
  title: string;
  description?: string;
  children?: ReactNode;
}

export default function SectionCard({ title, description, children }: Props) {
  return (
    <section className="section-card">
      <header className="section-card__header">
        <h3>{title}</h3>
        {description && <p>{description}</p>}
      </header>
      <div className="section-card__body">{children}</div>
    </section>
  );
}
