# ph: herkesin kurup kullanabileceği sağlam araç (winget hedefi)

17.12.2026. Amaç: winget ile kurulabilen, kararlı ve başkalarının kendi işine katabileceği bir araç.

## Hedef

`winget install PointHand.ph` ile kurulan, tek dosyalık `ph` aracı. Hem insanlar hem yapay zekâ araçları (Claude Code, Codex, Cursor) kullanır. Yazılımcılar da kendi programlarına gömebilir.

## Bugün elimizde olan (dal ph/p18-ph, yerel)

- `ph` komutları: open, go, focus, see, click, text, tap, type, key, scroll (faster/slower/stop), when, say, live, do.
- Hız: öğe bulma 0,2–0,7 sn, tıklama 0,5–0,6 sn, görüntüdeki yazıyı okuma 0,5 sn.
- Hepsi bu bilgisayarda çalışır; dış servis yok.

## Aşamalar

**1. Sağlamlık (kodda, herkese açık değil)**
- Her komut için otomatik test: Not Defteri gibi sabit bir pencerede aç, yaz, tıkla, oku, kapat.
- Arka plandaki çekirdek düşerse kendini yeniden başlatsın. Takılan komut zaman aşımına düşsün.
- `ph --version`, `ph doctor` (eksik ne var: yazı tanıma dili, ses dosyaları, izin listesi).
- Hata mesajları kısa, tek satır ve ne yapılacağını söylesin.
- Çıktı biçimi sabitlensin; yapay zekâlar için ayrıca `--json` seçeneği olsun.

**2. Paket (kodda)**
- Tek `ph.exe`. Ses (Piper) isteğe bağlı ayrı indirme, ilk `ph say`'de sorulsun.
- `ph setup claude|codex|cursor`: bu araçların ayar dosyasına "ph kullanabilirsin" satırını ekler (onay sorarak).
- Kütüphane: `pointhand-ph` Rust paketi olarak; ileride Python paketi.

**3. Yayın (herkese açık, depo sahibinin onayıyla)**
- GitHub sürümü (etiket + zip/kurulum dosyası). Bu, mevcut release.yml ile yapılır.
- winget: microsoft/winget-pkgs deposuna bildirim (manifest) gönderilir; Microsoft'un otomatik denetiminden geçer.
- **Kod imzası:** İmzasız `.exe` dosyasını SmartScreen ve antivirüsler engelleyebilir. Azure Trusted Signing (aylık ücretli) ya da kod imzalama sertifikası gerekir. Ücretlidir; karar depo sahibinindir.

## Riskler

- Masaüstünü yöneten bir araç kötüye kullanılabilir: izin listesi, Esc ile durdurma ve kenarlık (canlı mod) varsayılan olarak açık kalmalı.
- winget'e imzasız paket kabul edilir ama kullanıcıyı uyarı ekranı karşılar.

## İlk adım

1. aşamaya başla. Bitiş koşulu: otomatik testlerin tümü geçiyor, `ph doctor` temiz çıkıyor.
