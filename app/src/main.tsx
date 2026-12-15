// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { ConfigProvider } from './contexts/ConfigContext';
import { PointHandThemeProvider } from './theme';

/**
 * Entry point for the React application.
 *
 * Mounts the root App component into the DOM container with ID 'root'.
 */
ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  <React.StrictMode>
    <PointHandThemeProvider material="acrylic">
      <ConfigProvider>
        <App />
      </ConfigProvider>
    </PointHandThemeProvider>
  </React.StrictMode>,
);
