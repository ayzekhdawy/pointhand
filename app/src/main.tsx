// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { ConfigProvider } from './contexts/ConfigContext';
import { MotionConfig } from 'framer-motion';
import { I18nProvider } from './i18n';
import { PointHandThemeProvider } from './theme';

/**
 * Entry point for the React application.
 *
 * Mounts the root App component into the DOM container with ID 'root'.
 */
// The ask bar floats over the desktop: the window itself stays fully
// transparent (no backdrop, no frame) and only the bar paints.
document.documentElement.dataset.window = 'overlay';

ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  <React.StrictMode>
    <PointHandThemeProvider>
      <I18nProvider>
        <MotionConfig reducedMotion="user">
          <ConfigProvider>
            <App />
          </ConfigProvider>
        </MotionConfig>
      </I18nProvider>
    </PointHandThemeProvider>
  </React.StrictMode>,
);
