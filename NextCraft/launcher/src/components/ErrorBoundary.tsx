import { Component, type ReactNode } from 'react';
import { frontendLogEvent } from '../api';

interface Props {
  children: ReactNode;
}

interface State {
  error: Error | null;
}

/**
 * Top-level React error boundary. Crashes are reported to `frontend.log`
 * via the `frontend_log_event` command and shown as a friendly message —
 * never a raw stack trace.
 */
export default class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: { componentStack?: string }) {
    const message = `${error.name}: ${error.message}${info.componentStack ? `\n${info.componentStack}` : ''}`;
    frontendLogEvent('ERROR', 'react', message).catch(() => {});
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="error-boundary">
        <div className="error-boundary__card">
          <h1>Что-то пошло не так</h1>
          <p>
            В интерфейсе NextCraft произошла непредвиденная ошибка. Подробности
            записаны в <code>data/logs/frontend.log</code> — их можно отправить
            разработчику для исправления.
          </p>
          <p className="muted mono" style={{ fontSize: '0.875rem' }}>
            {this.state.error.message}
          </p>
          <div className="error-boundary__actions">
            <button
              type="button"
              className="button button--primary"
              onClick={() => window.location.reload()}
            >
              Перезагрузить
            </button>
          </div>
        </div>
      </div>
    );
  }
}
