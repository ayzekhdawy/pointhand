// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Top-level component for the Settings window.
 *
 * Tabs: AI, Web, Display, Agent, Memory, Full access, Developer, Shell, Gateway, Sound, About.
 * Uses Ctrl+, and Ctrl+W keyboard shortcuts (Windows convention).
 */

import {
  type MouseEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from 'react';

import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';

import { useConfigSync } from './hooks/useConfigSync';
import { useSettingsAutoResize } from './hooks/useSettingsAutoResize';
import { ModelTab } from './tabs/ModelTab';
import { SearchTab } from './tabs/SearchTab';
import { DisplayTab } from './tabs/DisplayTab';
import { AgentTab } from './tabs/AgentTab';
import { MemoryTab } from './tabs/MemoryTab';
import { GatewayTab } from './tabs/GatewayTab';
import { SoundTab } from './tabs/SoundTab';
import { ShellTab } from './tabs/ShellTab';
import { FullAccessTab } from './tabs/FullAccessTab';
import { PhonesTab } from './tabs/PhonesTab';
import { IntegrationsTab } from './tabs/IntegrationsTab';
import { DeveloperTab } from './tabs/DeveloperTab';
import { AboutTab } from './tabs/AboutTab';
import { SavedPill } from './components';
import styles from '../styles/settings.module.css';
import { type MessageKey, useI18n } from '../i18n';
import type { CorruptMarker, RawAppConfig, SettingsTabId } from './types';

const TABS: ReadonlyArray<{
  id: SettingsTabId;
  labelKey: MessageKey;
  icon: ReactNode;
}> = [
  {
    id: 'general',
    labelKey: 'settings.tab.ai',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <path d="M9.5 2a3 3 0 0 0-3 3v.5a2.5 2.5 0 0 0-2 4 3 3 0 0 0 .5 5 2.5 2.5 0 0 0 1.5 4.5 3 3 0 0 0 5.5-1.5V5a3 3 0 0 0-2.5-3z" />
        <path d="M14.5 2a3 3 0 0 1 3 3v.5a2.5 2.5 0 0 1 2 4 3 3 0 0 1-.5 5 2.5 2.5 0 0 1-1.5 4.5 3 3 0 0 1-5.5-1.5V5a3 3 0 0 1 2.5-3z" />
      </svg>
    ),
  },
  {
    id: 'search',
    labelKey: 'settings.tab.web',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <circle cx="12" cy="12" r="10" />
        <line x1="2" y1="12" x2="22" y2="12" />
        <path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z" />
      </svg>
    ),
  },
  {
    id: 'display',
    labelKey: 'settings.tab.display',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <rect x="2" y="3" width="20" height="14" rx="2" />
        <line x1="8" y1="21" x2="16" y2="21" />
        <line x1="12" y1="17" x2="12" y2="21" />
      </svg>
    ),
  },
  {
    id: 'agent',
    labelKey: 'settings.tab.agent',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <path d="M12 2a5 5 0 0 1 5 5v1a5 5 0 0 1-10 0V7a5 5 0 0 1 5-5z" />
        <path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2" />
      </svg>
    ),
  },
  {
    id: 'memory',
    labelKey: 'settings.tab.memory',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <path d="M9 3a3 3 0 0 0-3 3 3 3 0 0 0-2 5 3 3 0 0 0 2 5 3 3 0 0 0 3 3 3 3 0 0 0 3-3V6a3 3 0 0 0-3-3z" />
        <path d="M15 3a3 3 0 0 1 3 3 3 3 0 0 1 2 5 3 3 0 0 1-2 5 3 3 0 0 1-3 3 3 3 0 0 1-3-3" />
      </svg>
    ),
  },
  {
    id: 'integrations',
    labelKey: 'settings.tab.integrations',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <path d="M9 7V3M15 7V3M7 7h10v4a5 5 0 0 1-10 0V7zM12 16v5" />
      </svg>
    ),
  },
  {
    id: 'fullaccess',
    labelKey: 'settings.tab.fullaccess',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <rect x="3" y="11" width="18" height="11" rx="2" />
        <path d="M7 11V7a5 5 0 0 1 9.9-1" />
      </svg>
    ),
  },
  {
    id: 'phones',
    labelKey: 'settings.tab.phones',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <rect x="6" y="2" width="12" height="20" rx="2.5" />
        <line x1="11" y1="18" x2="13" y2="18" />
      </svg>
    ),
  },
  {
    id: 'developer',
    labelKey: 'settings.tab.developer',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <polyline points="16 18 22 12 16 6" />
        <polyline points="8 6 2 12 8 18" />
      </svg>
    ),
  },
  {
    id: 'shell',
    labelKey: 'settings.tab.shell',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <polyline points="4 17 10 11 4 5" />
        <line x1="12" y1="19" x2="20" y2="19" />
      </svg>
    ),
  },
  {
    id: 'gateway',
    labelKey: 'settings.tab.gateway',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <rect x="2" y="2" width="20" height="8" rx="2" />
        <rect x="2" y="14" width="20" height="8" rx="2" />
        <line x1="6" y1="6" x2="6.01" y2="6" />
        <line x1="6" y1="18" x2="6.01" y2="18" />
      </svg>
    ),
  },
  {
    id: 'sound',
    labelKey: 'settings.tab.sound',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
        <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
        <path d="M19.07 4.93a10 10 0 0 1 0 14.14" />
      </svg>
    ),
  },
  {
    id: 'about',
    labelKey: 'settings.tab.about',
    icon: (
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <circle cx="12" cy="12" r="10" />
        <line x1="12" y1="16" x2="12" y2="12" />
        <line x1="12" y1="8" x2="12.01" y2="8" />
      </svg>
    ),
  },
];

const SAVED_PILL_DURATION_MS = 1500;
const CHROME_HEIGHT = 148;
const BANNER_HEIGHT = 56;

export function SettingsWindow() {
  const { t } = useI18n();
  const { config, reload, setConfig } = useConfigSync();
  const [activeTab, setActiveTab] = useState<SettingsTabId>('general');
  const [savedVisible, setSavedVisible] = useState(false);
  const [marker, setMarker] = useState<CorruptMarker | null>(null);
  const [markerDismissed, setMarkerDismissed] = useState(false);

  const [resyncToken, setResyncToken] = useState(0);

  const savedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [contentEl, setContentEl] = useState<HTMLDivElement | null>(null);

  const bannerVisible = Boolean(marker && !markerDismissed);
  const bodyShouldScroll = useSettingsAutoResize(
    contentEl,
    CHROME_HEIGHT + (bannerVisible ? BANNER_HEIGHT : 0),
    activeTab,
  );

  const handleSaved = useCallback(
    (next: RawAppConfig) => {
      setConfig(next);
      setResyncToken((prev) => prev + 1);
      setSavedVisible(true);
      if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
      savedTimerRef.current = setTimeout(() => {
        setSavedVisible(false);
        savedTimerRef.current = null;
      }, SAVED_PILL_DURATION_MS);
    },
    [setConfig],
  );

  useEffect(
    () => () => {
      if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
    },
    [],
  );

  useEffect(() => {
    void invoke<CorruptMarker | null>('get_corrupt_marker').then((m) => {
      if (m) setMarker(m);
    });
  }, []);

  // Ctrl+, and Ctrl+W keyboard shortcuts (Windows convention)
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key === ',') {
        e.preventDefault();
        void getCurrentWindow().setFocus();
      }
      if (e.ctrlKey && e.key === 'w') {
        e.preventDefault();
        void getCurrentWindow().hide();
      }
    };
    document.addEventListener('keydown', handler);
    return () => document.removeEventListener('keydown', handler);
  }, []);

  const handleHide = useCallback(() => {
    void getCurrentWindow().hide();
  }, []);

  const handleDragStart = useCallback((e: MouseEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const el = e.target as HTMLElement;

    const INTERACTIVE_TAGS = new Set([
      'TEXTAREA',
      'INPUT',
      'BUTTON',
      'A',
      'SELECT',
      'PATH',
      'SVG',
      'LABEL',
    ]);
    let current: HTMLElement | null = el;
    while (current) {
      if (INTERACTIVE_TAGS.has(current.tagName.toUpperCase())) return;
      current = current.parentElement;
    }

    for (const node of Array.from(el.childNodes)) {
      if (
        node.nodeType === Node.TEXT_NODE &&
        node.textContent &&
        node.textContent.trim().length > 0
      ) {
        return;
      }
    }

    e.preventDefault();
    void getCurrentWindow().startDragging();
  }, []);

  if (!config) return null;

  return (
    <div className={styles.window} onMouseDown={handleDragStart}>
      {/* Close button for Windows */}
      <div
        style={{
          display: 'flex',
          justifyContent: 'flex-end',
          padding: '4px 8px 0',
          flexShrink: 0,
        }}
      >
        <button
          type="button"
          onClick={handleHide}
          style={{
            width: 28,
            height: 28,
            border: 'none',
            background: 'transparent',
            color: 'var(--ph-color-text-secondary)',
            cursor: 'pointer',
            borderRadius: 4,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            fontSize: 14,
          }}
          aria-label={t('settings.close')}
        >
          <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
            <path
              d="M1 1L9 9M9 1L1 9"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
            />
          </svg>
        </button>
      </div>

      {marker && !markerDismissed ? (
        <div className={styles.banner} role="alert">
          <span className={styles.bannerIcon} aria-hidden>
            !
          </span>
          <span className={styles.bannerText}>
            {t('settings.corrupt.banner')
              .split(/(\{file\}|\{backup\})/)
              .map((part) =>
                part === '{file}' ? (
                  <code key={part}>config.toml</code>
                ) : part === '{backup}' ? (
                  <code key={part}>{baseName(marker.path)}</code>
                ) : (
                  part
                ),
              )}
          </span>
          <span className={styles.bannerActions}>
            <button
              type="button"
              className={`${styles.button} ${styles.buttonGhost}`}
              onClick={() => void invoke('reveal_config_in_explorer')}
            >
              {t('settings.corrupt.reveal')}
            </button>
            <button
              type="button"
              className={`${styles.button} ${styles.buttonGhost}`}
              onClick={() => setMarkerDismissed(true)}
            >
              {t('settings.corrupt.dismiss')}
            </button>
          </span>
        </div>
      ) : null}

      <div className={styles.layout}>
        <nav aria-label={t('settings.nav')} className={styles.nav}>
          <div
            role="tablist"
            aria-label={t('settings.sections')}
            aria-orientation="vertical"
            className={styles.tabBar}
          >
            {TABS.map((tab) => {
              const active = tab.id === activeTab;
              return (
                <button
                  key={tab.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  aria-controls={`panel-${tab.id}`}
                  tabIndex={active ? 0 : -1}
                  className={`${styles.tab} ${active ? styles.tabActive : ''}`}
                  onClick={() => setActiveTab(tab.id)}
                  onKeyDown={(e) => {
                    const forward =
                      e.key === 'ArrowRight' || e.key === 'ArrowDown';
                    const back = e.key === 'ArrowLeft' || e.key === 'ArrowUp';
                    if (forward || back) {
                      e.preventDefault();
                      const idx = TABS.findIndex((t) => t.id === activeTab);
                      const next = forward
                        ? TABS[(idx + 1) % TABS.length]
                        : TABS[(idx - 1 + TABS.length) % TABS.length];
                      setActiveTab(next.id);
                    }
                  }}
                >
                  <span className={styles.tabIcon} aria-hidden>
                    {tab.icon}
                  </span>
                  <span className={styles.tabLabel}>{t(tab.labelKey)}</span>
                </button>
              );
            })}
          </div>
        </nav>

        <div
          className={`${styles.body} ${bodyShouldScroll ? styles.bodyScrollable : ''}`}
          id={`panel-${activeTab}`}
          role="tabpanel"
        >
          <div ref={setContentEl} className={styles.content}>
            {activeTab === 'general' ? (
              <ModelTab
                config={config}
                resyncToken={resyncToken}
                onSaved={handleSaved}
              />
            ) : null}
            {activeTab === 'search' ? (
              <SearchTab
                config={config}
                resyncToken={resyncToken}
                onSaved={handleSaved}
              />
            ) : null}
            {activeTab === 'display' ? (
              <DisplayTab
                config={config}
                resyncToken={resyncToken}
                onSaved={handleSaved}
              />
            ) : null}
            {activeTab === 'agent' ? (
              <AgentTab
                config={config}
                resyncToken={resyncToken}
                onSaved={handleSaved}
              />
            ) : null}
            {activeTab === 'memory' ? <MemoryTab /> : null}
            {activeTab === 'fullaccess' ? <FullAccessTab onOpenTab={setActiveTab} /> : null}
            {activeTab === 'integrations' ? <IntegrationsTab /> : null}
            {activeTab === 'phones' ? <PhonesTab /> : null}
            {activeTab === 'developer' ? <DeveloperTab /> : null}
            {activeTab === 'shell' ? <ShellTab /> : null}
            {activeTab === 'gateway' ? (
              <GatewayTab
                config={config}
                resyncToken={resyncToken}
                onSaved={handleSaved}
              />
            ) : null}
            {activeTab === 'sound' ? (
              <SoundTab
                config={config}
                resyncToken={resyncToken}
                onSaved={handleSaved}
              />
            ) : null}
            {activeTab === 'about' ? (
              <AboutTab onSaved={handleSaved} onReload={reload} />
            ) : null}
          </div>
        </div>
      </div>

      <SavedPill visible={savedVisible} />
    </div>
  );
}

function baseName(path: string): string {
  const idx = path.lastIndexOf(
    /[/\\]/.test(path) ? (path.includes('\\') ? '\\' : '/') : '/',
  );
  return idx >= 0 ? path.slice(idx + 1) : path;
}
