<p align="center">
  <img src=".github/readme/baner.webp" alt="Riffle: lekki klient Apple Music" width="100%">
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-c9c9c9?style=for-the-badge&logo=rust&logoColor=white&labelColor=0a0a0a">
  <img alt="GPUI" src="https://img.shields.io/badge/GPUI-0.3-c9c9c9?style=for-the-badge&labelColor=0a0a0a">
  <img alt="Silnik" src="https://img.shields.io/badge/Silnik-WebView2-c9c9c9?style=for-the-badge&labelColor=0a0a0a">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-11-c9c9c9?style=for-the-badge&labelColor=0a0a0a">
  <img alt="Licencja GPL-3.0" src="https://img.shields.io/badge/Licencja-GPL--3.0-c9c9c9?style=for-the-badge&labelColor=0a0a0a">
</p>

<p align="center">
  <a href="#co-potrafi"><b>Co potrafi</b></a> ·
  <a href="#uruchomienie"><b>Uruchomienie</b></a> ·
  <a href="#jak-to-działa"><b>Jak to działa</b></a> ·
  <a href="#skróty"><b>Skróty</b></a> ·
  <a href="#czego-jeszcze-brakuje"><b>Czego brakuje</b></a> ·
  <a href="#licencje"><b>Licencje</b></a>
</p>

---

**Riffle** to lekki, czarno-biały klient Apple Music na Windows. Natywny interfejs w Rust + GPUI,
muzyka z oficjalnego odtwarzacza Apple, logowanie na stronie Apple.

## Co potrafi

| | |
|---|---|
| **Słuchanie** | Kolejka, losowo, powtarzanie, przewijanie, jakość dźwięku |
| **Odkrywanie** | Start, gatunki, radio, wyszukiwarka, strony albumów i artystów |
| **Biblioteka** | Twoje utwory, albumy i playlisty po zalogowaniu |
| **Widoki** | Pełny ekran odtwarzania, mini odtwarzacz, motyw jasny i ciemny |
| **Discord** | Status z utworem, wykonawcą i okładką, po wpisaniu ID własnej aplikacji |
| **Zasoby** | Około 146 MB RAM podczas grania, razem z silnikiem; w ciszy silnik zasypia |

## Uruchomienie

Potrzebne: Windows z WebView2 (jest w Windows 11), [rustup](https://rustup.rs) i Visual Studio
Build Tools z pakietem C++. Wersję Rusta (1.100.1) rustup pobierze sam z `rust-toolchain.toml`.

    cargo run --release

Gotowy plik: `target/release/riffle.exe`. Pełne utwory i biblioteka wymagają subskrypcji
Apple Music; bez logowania grają 30-sekundowe fragmenty.

## Jak to działa

- Interfejs jest w całości natywny (GPUI).
- Dźwięk gra oficjalny odtwarzacz music.apple.com w ukrytym WebView2, bo Apple
  nie udostępnia na Windows innego sposobu odtwarzania z DRM. Obrazy, style i fonty
  tej strony są blokowane, a po 30 s ciszy silnik zasypia.
- Logowanie odbywa się na stronie Apple. Riffle nie widzi hasła ani tokenów.
- Tekst utworu i teledyski otwierają się w oknie Apple Music.

Dane aplikacji: `%LOCALAPPDATA%\Riffle`.

## Status na Discordzie

1. Załóż aplikację na [discord.com/developers](https://discord.com/developers/applications) i nazwij ją Riffle.
   Ta nazwa pokaże się w statusie.
2. Skopiuj jej *Application ID* i wklej w Riffle: **Ustawienia → Status na Discordzie**.

Riffle rozmawia tylko z programem Discord na tym komputerze i wysyła mu tytuł, wykonawcę, album,
adres okładki i czas utworu. Bez wpisanego ID nie wysyła nic.

## Skróty

Spacja, strzałki (±10 s), Ctrl+strzałki (utwór, głośność), Ctrl+F (szukaj),
S, R (losowo, powtarzanie), N (teraz gra), Q (kolejka), U (ulubione), 1 do 6 (widoki).

Klawisze multimedialne działają przez systemowy panel odtwarzania Windows.

## Czego jeszcze brakuje

- [ ] Sprawdzenie na koncie z subskrypcją: logowanie, pełne utwory, biblioteka, playlisty, oceny
- [ ] Tekst utworu wewnątrz aplikacji (teraz w oknie Apple Music)
- [ ] Edycja playlist: zmiana nazwy, kolejności, usuwanie utworów
- [ ] Usuwanie z biblioteki i obserwowanie artystów
- [ ] Wybór kraju katalogu w ustawieniach (teraz `country` w `config.json`)
- [ ] Angielska wersja językowa
- [ ] Pamiętanie rozmiaru i położenia okna
- [ ] Ikona w zasobniku i granie po zamknięciu okna
- [ ] Automatyczny powrót po awarii procesu WebView2
- [ ] Instalator, podpis cyfrowy i aktualizacje

Poza zasięgiem odtwarzacza webowego Apple: Lossless, Dolby Atmos i pobieranie offline.

## Rozwój

    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test

`RIFFLE_DATA` zmienia folder danych. `RIFFLE_REMOTE` (tylko debug) wskazuje plik z poleceniami testowymi.

## Licencje

Kod: [GPL-3.0](LICENSE).
Fonty Bricolage Grotesque i Figtree: OFL. Ikony Lucide: ISC.
Riffle nie jest powiązany z Apple Inc.
