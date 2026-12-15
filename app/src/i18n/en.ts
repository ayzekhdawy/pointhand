// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
/** English UI strings. Every key here must exist in tr.ts (enforced by the type and a test). */
export const en = {
  'agent.status.idle': 'Agent',
  'agent.status.capturing': 'Capturing screen...',
  'agent.status.analyzing': 'Analyzing...',
  'agent.status.executing': 'Executing action...',
  'agent.status.waiting_confirmation': 'Confirm action...',
  'agent.status.done': 'Done',
  'agent.status.error': 'Error',
  'agent.stop': 'Stop',
  'agent.stopLabel': 'Stop the agent',
  'agent.region': 'Agent status',
  'agent.confirm.title': 'Action requires confirmation:',
  'agent.confirm.allow': 'Allow',
  'agent.confirm.deny': 'Deny',
  'agent.confirm.hint': 'Deny is selected. Press Tab to reach Allow.',
  'ask.placeholder': 'Ask PointHand anything...',
  'ask.placeholderReply': 'Reply...',
  'settings.nav': 'Settings navigation',
  'settings.sections': 'Settings sections',
  'appearance.theme': 'Theme',
  'appearance.theme.system': 'Same as Windows',
  'appearance.theme.light': 'Light',
  'appearance.theme.dark': 'Dark',
  'appearance.theme.help':
    'Choose how PointHand looks. "Same as Windows" follows your Windows colour mode.',
  'appearance.theme.contrast':
    'A Windows contrast theme is on, so PointHand uses its colours.',
  'appearance.materials': 'Transparency effects',
  'appearance.materials.help':
    'Mica and Acrylic backgrounds on Windows 11. They also need Transparency effects on in Windows settings. Turn this off if a window flickers.',
  'appearance.language': 'Language',
  'appearance.language.system': 'Same as Windows',
  'appearance.language.help': 'Language of PointHand menus and messages.',
  'shortcuts.title': 'Keyboard shortcuts',
  'shortcuts.close': 'Close',
  'shortcuts.summon': 'Open or hide PointHand',
  'shortcuts.summonKeys': 'Ctrl, Ctrl (double tap)',
  'shortcuts.hide': 'Hide PointHand',
  'shortcuts.newChat': 'New conversation',
  'shortcuts.save': 'Save conversation',
  'shortcuts.history': 'Show or hide history',
  'shortcuts.copy': 'Copy the last answer',
  'shortcuts.help': 'Show this list',
  'shortcuts.stop': 'Stop the agent right away',
  'shortcuts.stopKeys': 'Esc (physical key)',
} as const;

export type MessageKey = keyof typeof en;
