// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Wizard step 3: the microphone. A live level meter shows it hears you.
 * Sound is only measured in memory, never recorded or sent anywhere.
 */

import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

/** 0..1 loudness from time-domain samples (128 = silence). */
export function levelOf(samples: Uint8Array): number {
  if (samples.length === 0) return 0;
  let sum = 0;
  for (const v of samples) {
    const x = (v - 128) / 128;
    sum += x * x;
  }
  return Math.min(1, Math.sqrt(sum / samples.length) * 4);
}

type MicState = 'idle' | 'listening' | 'blocked' | 'missing';

export function MicStep() {
  const [state, setState] = useState<MicState>('idle');
  const [level, setLevel] = useState(0);
  const stopRef = useRef<() => void>(() => undefined);

  useEffect(() => () => stopRef.current(), []);

  async function start() {
    const media = typeof navigator !== 'undefined' ? navigator.mediaDevices : undefined;
    if (!media?.getUserMedia) {
      setState('missing');
      return;
    }
    try {
      const stream = await media.getUserMedia({ audio: true });
      const ctx = new AudioContext();
      const analyser = ctx.createAnalyser();
      analyser.fftSize = 512;
      ctx.createMediaStreamSource(stream).connect(analyser);
      const buf = new Uint8Array(analyser.fftSize);
      let frame = 0;
      const tick = () => {
        analyser.getByteTimeDomainData(buf);
        setLevel(levelOf(buf));
        frame = requestAnimationFrame(tick);
      };
      tick();
      stopRef.current = () => {
        cancelAnimationFrame(frame);
        stream.getTracks().forEach((t) => t.stop());
        void ctx.close();
      };
      setState('listening');
    } catch (e) {
      const name = (e as { name?: string })?.name;
      setState(name === 'NotFoundError' ? 'missing' : 'blocked');
    }
  }

  return (
    <div className="flex flex-col gap-3 text-xs">
      <span>
        Voice is optional: you can always type. To talk to PointHand, check that it hears you.
      </span>
      {state === 'listening' ? (
        <div className="flex flex-col gap-1">
          <div
            role="meter"
            aria-label="Microphone level"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(level * 100)}
            style={{ height: 8, borderRadius: 4, background: 'rgb(var(--ph-rgb-fg) / 0.08)', overflow: 'hidden' }}
          >
            <div style={{ width: Math.round(level * 100) + '%', height: '100%', background: 'var(--ph-color-accent)', transition: 'width 80ms' }} />
          </div>
          <span style={{ color: 'var(--ph-color-text-secondary)' }}>Say something: the bar should move.</span>
        </div>
      ) : (
        <button type="button" onClick={() => void start()}>
          Test my microphone
        </button>
      )}
      {state === 'blocked' ? (
        <span role="alert">
          Windows is blocking the microphone. Turn on "Let desktop apps access your microphone", then test again.
        </span>
      ) : null}
      {state === 'missing' ? <span role="alert">No microphone found. Plug one in, or skip this step.</span> : null}
      <button type="button" onClick={() => void invoke('open_url', { url: 'ms-settings:privacy-microphone' })}>
        Open microphone privacy settings
      </button>
      <span style={{ color: 'var(--ph-color-text-secondary)' }}>
        Sound is measured here only; nothing is recorded or sent.
      </span>
    </div>
  );
}
