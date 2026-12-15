// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import type { MessageKey } from './en';

/** Türkçe arayüz metinleri. */
export const tr: Record<MessageKey, string> = {
  'agent.status.idle': 'Ajan',
  'agent.status.capturing': 'Ekran alınıyor...',
  'agent.status.analyzing': 'İnceleniyor...',
  'agent.status.executing': 'İşlem yapılıyor...',
  'agent.status.waiting_confirmation': 'Onay bekleniyor...',
  'agent.status.done': 'Bitti',
  'agent.status.error': 'Hata',
  'agent.stop': 'Durdur',
  'agent.stopLabel': 'Ajanı durdur',
  'agent.region': 'Ajan durumu',
  'agent.confirm.title': 'Bu işlem için onay gerekiyor:',
  'agent.confirm.allow': 'İzin ver',
  'agent.confirm.deny': 'Reddet',
  'agent.confirm.hint': 'Reddet seçili. İzin ver için Tab tuşuna bas.',
  'ask.placeholder': "PointHand'e bir şey sor...",
  'ask.placeholderReply': 'Yanıtla...',
  'settings.nav': 'Ayarlar menüsü',
  'settings.sections': 'Ayar bölümleri',
  'appearance.theme': 'Tema',
  'appearance.theme.system': "Windows'la aynı",
  'appearance.theme.light': 'Açık',
  'appearance.theme.dark': 'Koyu',
  'appearance.theme.help':
    "PointHand'in görünümünü seç. “Windows'la aynı” Windows renk modunu izler.",
  'appearance.theme.contrast':
    'Windows karşıtlık teması açık, PointHand onun renklerini kullanıyor.',
  'appearance.materials': 'Saydamlık efektleri',
  'appearance.materials.help':
    "Windows 11'de Mica ve Akrilik arka planlar. Windows ayarlarında Saydamlık efektleri de açık olmalı. Pencere titrerse bunu kapat.",
  'appearance.language': 'Dil',
  'appearance.language.system': "Windows'la aynı",
  'appearance.language.help': 'PointHand menülerinin ve mesajlarının dili.',
  'shortcuts.title': 'Klavye kısayolları',
  'shortcuts.close': 'Kapat',
  'shortcuts.summon': "PointHand'i aç veya gizle",
  'shortcuts.summonKeys': 'Ctrl, Ctrl (iki kez dokun)',
  'shortcuts.hide': "PointHand'i gizle",
  'shortcuts.newChat': 'Yeni sohbet',
  'shortcuts.save': 'Sohbeti kaydet',
  'shortcuts.history': 'Geçmişi göster veya gizle',
  'shortcuts.copy': 'Son yanıtı kopyala',
  'shortcuts.help': 'Bu listeyi göster',
  'shortcuts.stop': 'Ajanı hemen durdur',
  'shortcuts.stopKeys': 'Esc (fiziksel tuş)',
};
