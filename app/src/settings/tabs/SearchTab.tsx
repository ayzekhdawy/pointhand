// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * Web tab - SearXNG, reader, pipeline knobs, and timeouts.
 */

import { useState } from 'react';

import {
  Section,
  NumberSlider,
  NumberStepper,
  TextField,
  Toggle,
} from '../components';
import { SaveField } from '../components/SaveField';
import { configHelp } from '../configHelpers';
import styles from '../../styles/settings.module.css';
import type { RawAppConfig } from '../types';
import { useI18n } from '../../i18n';

interface SearchTabProps {
  config: RawAppConfig;
  resyncToken: number;
  onSaved: (next: RawAppConfig) => void;
}

export function SearchTab({ config, resyncToken, onSaved }: SearchTabProps) {
  const { t } = useI18n();
  const [devOpen, setDevOpen] = useState(false);
  return (
    <>
      <Section heading={t('search.services')}>
        <SaveField
          section="search"
          fieldKey="searxng_url"
          label={t('search.searxngUrl')}
          helper={t(configHelp('search', 'searxng_url'))}
          initialValue={config.search.searxng_url}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue, errored) => (
            <TextField
              value={value}
              onChange={setValue}
              placeholder="http://127.0.0.1:25017"
              errored={errored}
              ariaLabel={t('search.searxngUrl')}
            />
          )}
        />
        <SaveField
          section="search"
          fieldKey="reader_url"
          label={t('search.readerUrl')}
          helper={t(configHelp('search', 'reader_url'))}
          initialValue={config.search.reader_url}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue, errored) => (
            <TextField
              value={value}
              onChange={setValue}
              placeholder="http://127.0.0.1:25018"
              errored={errored}
              ariaLabel={t('search.readerUrl')}
            />
          )}
        />
      </Section>

      <Section heading={t('search.pipeline')}>
        <SaveField
          section="search"
          fieldKey="max_iterations"
          label={t('search.maxIterations')}
          helper={t(configHelp('search', 'max_iterations'))}
          initialValue={config.search.max_iterations}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberStepper value={value} min={1} max={10} onChange={setValue} ariaLabel={t('search.maxIterations')} />
          )}
        />
        <SaveField
          section="search"
          fieldKey="top_k_urls"
          label={t('search.topK')}
          helper={t(configHelp('search', 'top_k_urls'))}
          initialValue={config.search.top_k_urls}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberStepper value={value} min={1} max={20} onChange={setValue} ariaLabel={t('search.topK')} />
          )}
        />
        <SaveField
          section="search"
          fieldKey="searxng_max_results"
          label={t('search.maxResults')}
          helper={t(configHelp('search', 'searxng_max_results'))}
          initialValue={config.search.searxng_max_results}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberStepper value={value} min={1} max={20} onChange={setValue} ariaLabel={t('search.maxResults')} />
          )}
        />
      </Section>

      <Section heading={t('search.timeouts')}>
        <SaveField
          section="search"
          fieldKey="search_timeout_s"
          label={t('search.searchTimeout')}
          helper={t(configHelp('search', 'search_timeout_s'))}
          initialValue={config.search.search_timeout_s}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider value={value} min={1} max={300} unit={t('search.sec')} onChange={setValue} ariaLabel={t('search.searchTimeout')} />
          )}
        />
        <SaveField
          section="search"
          fieldKey="reader_per_url_timeout_s"
          label={t('search.perUrlTimeout')}
          helper={t(configHelp('search', 'reader_per_url_timeout_s'))}
          initialValue={config.search.reader_per_url_timeout_s}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider value={value} min={1} max={300} unit={t('search.sec')} onChange={setValue} ariaLabel={t('search.perUrlTimeout')} />
          )}
        />
        <SaveField
          section="search"
          fieldKey="reader_batch_timeout_s"
          label={t('search.batchTimeout')}
          helper={t(configHelp('search', 'reader_batch_timeout_s'))}
          initialValue={config.search.reader_batch_timeout_s}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider value={value} min={1} max={300} unit={t('search.sec')} onChange={setValue} ariaLabel={t('search.batchTimeout')} />
          )}
        />
        <SaveField
          section="search"
          fieldKey="judge_timeout_s"
          label={t('search.judgeTimeout')}
          helper={t(configHelp('search', 'judge_timeout_s'))}
          initialValue={config.search.judge_timeout_s}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider value={value} min={1} max={300} unit={t('search.sec')} onChange={setValue} ariaLabel={t('search.judgeTimeout')} />
          )}
        />
        <SaveField
          section="search"
          fieldKey="router_timeout_s"
          label={t('search.routerTimeout')}
          helper={t(configHelp('search', 'router_timeout_s'))}
          initialValue={config.search.router_timeout_s}
          resyncToken={resyncToken}
          onSaved={onSaved}
          render={(value, setValue) => (
            <NumberSlider value={value} min={1} max={300} unit={t('search.sec')} onChange={setValue} ariaLabel={t('search.routerTimeout')} />
          )}
        />
      </Section>

      <div className={styles.devSection}>
        <button
          type="button"
          className={styles.devTrigger}
          aria-expanded={devOpen}
          aria-controls="dev-diagnostics"
          onClick={() => setDevOpen((o) => !o)}
        >
          <span className={styles.devTriggerLabel}>{t('search.diagnostics')}</span>
          <span className={styles.devTag}>DEV</span>
          <svg
            className={`${styles.devChevron} ${devOpen ? styles.devChevronOpen : ''}`}
            viewBox="0 0 10 10"
            fill="currentColor"
            aria-hidden
          >
            <path d="M3 2l4 3-4 3" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" fill="none" />
          </svg>
        </button>
        {devOpen && (
          <div id="dev-diagnostics">
            <SaveField
              section="debug"
              fieldKey="search_trace_enabled"
              label={t('search.trace')}
              helper={t(configHelp('debug', 'search_trace_enabled'))}
              initialValue={config.debug.search_trace_enabled}
              resyncToken={resyncToken}
              onSaved={onSaved}
              rightAlign
              render={(value, setValue) => (
                <Toggle checked={value} onChange={setValue} ariaLabel={t('search.traceEnable')} />
              )}
            />
          </div>
        )}
      </div>
    </>
  );
}