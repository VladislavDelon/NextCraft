import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import ErrorBoundary from './components/ErrorBoundary';
import PhonkLasers from './components/PhonkLasers';
import Winter from './components/Winter';
import '@fontsource-variable/inter';
import '@fontsource/jetbrains-mono/400.css';
import '@fontsource/jetbrains-mono/700.css';
import './styles/tokens.css';
import './styles/app.css';
import './styles/design.css';
import { applyUiPrefs, loadUiPrefs } from './uiPrefs';
import { installClickSound, setClickSound } from './sound';
import { initMusic } from './music';
import { clickSound } from './api';

applyUiPrefs(loadUiPrefs());
installClickSound();
initMusic();
// A custom `sounds/click.*` file next to the launcher replaces the built-in click.
clickSound()
  .then((url) => url && setClickSound(url))
  .catch(() => undefined);

ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
      <Winter />
      <PhonkLasers />
    </ErrorBoundary>
  </React.StrictMode>,
);
