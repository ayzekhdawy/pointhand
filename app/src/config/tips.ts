// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
/**
 * A tip is either a plain string or a `{ text, url }` pair where the entire
 * tip bar becomes clickable and opens `url` in the user's default browser
 * via the Tauri `open_url` command. Use the linked form when the tip
 * references a public resource (docs, repo) so DMG users without the
 * codebase on disk can still reach it.
 */
export type Tip = string | { text: string; url: string };

export const TIPS: readonly Tip[] = [
  'Use /screen to snap your display and attach it to the chat for visual context',
  'Highlight text in any app before summoning PointHand to include it as context',
  '/think makes PointHand reason step by step before answering, great for hard questions',
  '/search pulls live web results into the chat so answers stay current',
  'Ctrl+W or Esc hides the window; PointHand keeps running in the background',
  'Drop an image onto the bar to attach it and ask questions about what you see',
  'Paste images from your clipboard directly; no need to save to disk first',
  'Click the chip icon to switch between any model you have installed in Ollama',
  'The bookmark icon saves the full conversation so you can come back to it later',
  '/translate converts your selected text to any language you specify',
  'Click the clock icon to browse all your past conversations',
  'Highlight any text and type /rewrite to get a cleaner, better-flowing version without changing the meaning',
  '/tldr condenses any highlighted or pasted block of text into 1-3 sentences',
  '/refine fixes grammar, spelling, and punctuation in highlighted text while keeping your voice and tone',
  '/bullets turns highlighted text or a pasted block into a concise bullet list of key points',
  '/todos scans highlighted text or notes and pulls out every action item as a checkbox list',
  'Type / in the ask bar to see all available commands and pick one with Tab',
  'Commands can combine in one message: try /screen /think to capture your screen and reason through it',
  'Everything runs locally through Ollama; your conversations never leave your machine',
  'Attach images to your messages for visual context; visit Settings to adjust the limit',
  'Turn on Keep Warm in Settings to skip the cold-load wait so your first reply is near-instant every time',
  'Keep Warm holds your active model ready in VRAM so there is no loading delay when you summon PointHand',
  'Set a release timer in Settings to keep your active model warm for a while, then free VRAM automatically',
  'Keep Warm auto-releases after your chosen timeout so it never holds GPU memory longer than you need',
  'The green dot next to your active model in Settings means it is live in VRAM and ready to respond instantly',
  'Keep Warm in Settings keeps your active model loaded between sessions so PointHand is always ready at full speed',
  'Set Keep Warm to -1 in Settings to keep your active model loaded indefinitely until you unload it yourself',
  'Click Unload now in Settings to free your model from VRAM the moment you are done with it',
  'Crank the Context Window slider in Settings up if PointHand is forgetting earlier parts of long conversations',
  'Lower the Context Window in Settings to reclaim VRAM if your GPU is running tight on memory',
  'Doubling the context window roughly doubles the VRAM the KV cache needs; nudge it up gradually',
  'Ollama caps the effective context to your model trained max, so values above that are silently clamped down',
  'The default 16K context fits a long chat; raise it in Settings when you paste big documents or whole files',
  'Type a token count directly into the chip next to the Context Window slider for an exact value',
  'Run `ollama ps` in a terminal to see which model is loaded, its size, and the active context length',
  {
    text: 'Context Window can be tuned in Settings. Learn how in five minutes ↗',
    url: 'https://github.com/ayzekhdawy/pointhand/blob/main/docs/tuning-context-window.md',
  },
];

/** The same tips in Turkish, in the same order. */
export const TIPS_TR: readonly Tip[] = [
  "/screen ekranının görüntüsünü alır ve sohbete ekler",
  "PointHand'i açmadan önce herhangi bir programda metni seçersen o metin de soruya eklenir",
  "/think, zor sorularda PointHand'in adım adım düşünerek cevap vermesini sağlar",
  "/search internetten güncel sonuçları sohbete getirir",
  "Ctrl+W ya da Esc pencereyi gizler; PointHand arka planda çalışmaya devam eder",
  "Bir görseli çubuğa sürükleyip bırakırsan eklenir, sonra onunla ilgili soru sorabilirsin",
  "Panodaki görseli doğrudan yapıştırabilirsin; önce kaydetmen gerekmez",
  "Model simgesine tıklayıp Ollama'da kurulu modeller arasında geçiş yapabilirsin",
  "Yer imi simgesi sohbetin tamamını kaydeder, sonra geri dönebilirsin",
  "/translate seçtiğin metni istediğin dile çevirir",
  "Saat simgesine tıklayıp eski sohbetlerine bakabilirsin",
  "Bir metni seçip /rewrite yazarsan anlamı değişmeden daha akıcı hâle gelir",
  "/tldr seçtiğin ya da yapıştırdığın metni 1-3 cümlede özetler",
  "/refine seçtiğin metindeki yazım ve noktalama hatalarını senin üslubunu bozmadan düzeltir",
  "/bullets seçtiğin metni kısa maddeler hâline getirir",
  "/todos notlarındaki yapılacak işleri bulup işaretlenebilir liste yapar",
  "Çubuğa / yazınca tüm komutları görürsün; Tab ile seçebilirsin",
  "Komutları birleştirebilirsin: /screen /think ekranı alıp üzerinde düşünür",
  "Her şey Ollama ile bu bilgisayarda çalışır; sohbetlerin bilgisayarından çıkmaz",
  "Mesajına görsel ekleyebilirsin; sınırı Ayarlar'dan değiştirebilirsin",
  "Ayarlar'da \"Hazır tut\"u açarsan ilk cevap beklemeden gelir",
  "\"Hazır tut\" modeli bellekte tutar, PointHand'i açınca yükleme beklemezsin",
  "Ayarlar'da bir süre seçersen model o süre hazır kalır, sonra belleği kendiliğinden boşaltır",
  "\"Hazır tut\" seçtiğin süre dolunca belleği bırakır, gereğinden uzun tutmaz",
  "Ayarlar'da modelin yanındaki yeşil nokta, modelin bellekte ve hazır olduğunu gösterir",
  "\"Hazır tut\" modeli oturumlar arasında yüklü tutar, PointHand hep tam hızda açılır",
  "Ayarlar'da \"Hazır tut\"u -1 yaparsan model sen boşaltana kadar yüklü kalır",
  "İşin bitince Ayarlar'da \"Şimdi boşalt\"a basıp belleği hemen boşaltabilirsin",
  "Uzun sohbetlerde PointHand baştakileri unutuyorsa Ayarlar'da Bağlam penceresini büyüt",
  "Bellek darsa Ayarlar'da Bağlam penceresini küçültüp yer açabilirsin",
  "Bağlam penceresini iki katına çıkarmak bellek ihtiyacını da yaklaşık iki katına çıkarır; yavaş yavaş artır",
  "Ollama bağlamı modelin en fazla desteklediği boyutla sınırlar; üstündeki değerler sessizce düşürülür",
  "Varsayılan 16K bağlam uzun bir sohbete yeter; büyük belge yapıştıracaksan Ayarlar'dan artır",
  "Bağlam penceresi kaydırıcısının yanındaki kutuya tam sayıyı yazabilirsin",
  "Hangi modelin yüklü olduğunu görmek için terminalde `ollama ps` yaz",
  {
    text: 'Bağlam penceresini Ayarlar\'dan ayarlayabilirsin. Beş dakikada nasıl yapılacağını öğren ↗',
    url: 'https://github.com/ayzekhdawy/pointhand/blob/main/docs/tuning-context-window.md',
  },
];
