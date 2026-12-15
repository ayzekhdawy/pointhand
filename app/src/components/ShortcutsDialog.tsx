// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/**
 * Ctrl+/ shows every keyboard shortcut. Esc or the Close button dismisses it.
 */

import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
} from '@fluentui/react-components';
import { useI18n, type MessageKey } from '../i18n';

const ROWS: { label: MessageKey; keys: string | MessageKey }[] = [
  { label: 'shortcuts.summon', keys: 'shortcuts.summonKeys' },
  { label: 'shortcuts.stop', keys: 'shortcuts.stopKeys' },
  { label: 'shortcuts.hide', keys: 'Esc / Ctrl+W' },
  { label: 'shortcuts.newChat', keys: 'Ctrl+N' },
  { label: 'shortcuts.save', keys: 'Ctrl+S' },
  { label: 'shortcuts.history', keys: 'Ctrl+H' },
  { label: 'shortcuts.copy', keys: 'Ctrl+Shift+C' },
  { label: 'shortcuts.help', keys: 'Ctrl+/' },
];

export function ShortcutsDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const keysText = (k: string) =>
    k.startsWith('shortcuts.') ? t(k as MessageKey) : k;
  return (
    <Dialog open={open} onOpenChange={(_e, data) => !data.open && onClose()}>
      <DialogSurface>
        <DialogBody>
          <DialogTitle>{t('shortcuts.title')}</DialogTitle>
          <DialogContent>
            <table className="w-full text-sm">
              <tbody>
                {ROWS.map((r) => (
                  <tr key={r.label}>
                    <th
                      scope="row"
                      className="text-start font-normal py-1 pe-4"
                    >
                      {t(r.label)}
                    </th>
                    <td className="py-1">
                      <kbd className="font-mono text-xs">
                        {keysText(r.keys)}
                      </kbd>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </DialogContent>
          <DialogActions>
            <Button appearance="primary" onClick={onClose}>
              {t('shortcuts.close')}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}
