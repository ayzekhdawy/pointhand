// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import React from 'react';
import ReactDOM from 'react-dom/client';
import { SettingsWindow } from './settings/SettingsWindow';
import { ConfigProvider } from './contexts/ConfigContext';
import { PointHandThemeProvider } from './theme';
import './App.css';

ReactDOM.createRoot(
  document.getElementById('settings-root') as HTMLElement,
).render(
  <React.StrictMode>
    <PointHandThemeProvider material="mica">
      <ConfigProvider>
        <SettingsWindow />
      </ConfigProvider>
    </PointHandThemeProvider>
  </React.StrictMode>,
);
