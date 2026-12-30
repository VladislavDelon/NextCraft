import { SERVERS } from '../servers';
import { toastOk } from '../components/Toast';

export function ServerCards() {
  return (
    <div className="server-grid">
      {SERVERS.map((server) => (
        <article key={server.id} className="server-card">
          <img src={server.art} alt="" />
          <div className="server-card__body">
            <h3>{server.name}</h3>
            <p className="muted">{server.description}</p>
            <div className="server-card__meta">
              <span className="badge badge--loader">{server.build}</span>
              <span className="badge badge--warn">Скоро открытие</span>
            </div>
            <div className="server-card__download">
              <p className="muted">
                Перед игрой на сервере скачайте нашу сборку. <span className="server-card__soon">Сборка пока не готова.</span>
              </p>
              <button type="button" className="button button--ghost button--sm" onClick={() => toastOk('Скачивание сборки: в разработке')}>
                Скачать сборку
              </button>
            </div>
          </div>
        </article>
      ))}
    </div>
  );
}

export default function ServersPage() {
  return (
    <div className="page page--wide">
      <header className="page-header">
        <div>
          <h1>Серверы</h1>
          <p className="muted">Серверы проекта NextCraft под разные сборки.</p>
        </div>
      </header>
      <ServerCards />
    </div>
  );
}
