// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
import React from 'react';
import ReactDOM from 'react-dom/client';
import { SettingsWindow } from './settings/SettingsWindow';
import { ConfigProvider } from './contexts/ConfigContext';
import { MotionConfig } from 'framer-motion';
import { I18nProvider } from './i18n';
import { PointHandThemeProvider } from './theme';
import './App.css';

ReactDOM.createRoot(
  document.getElementById('settings-root') as HTMLElement,
).render(
  <React.StrictMode>
    <PointHandThemeProvider material="mica">
      <I18nProvider>
        <MotionConfig reducedMotion="user">
          <ConfigProvider>
            <SettingsWindow />
          </ConfigProvider>
        </MotionConfig>
      </I18nProvider>
    </PointHandThemeProvider>
  </React.StrictMode>,
);
