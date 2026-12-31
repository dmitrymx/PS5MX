<div align="center">

<img src="branding/icon.png" width="82" alt="PS5MX">

# PS5MX

**PKG, FTP и обновления homebrew для PlayStation 5 в локальной сети (Windows)**

[![Релиз](https://img.shields.io/github/v/release/dmitrymx/PS5MX?label=stable&style=flat-square&color=087f72)](https://github.com/dmitrymx/PS5MX/releases/latest)
[![Windows](https://img.shields.io/badge/Windows-10%2B-2563eb?style=flat-square)](https://github.com/dmitrymx/PS5MX/releases/latest)
![Rust](https://img.shields.io/badge/Rust-egui-25395b?style=flat-square)
![Лицензия](https://img.shields.io/badge/license-MIT-6b7280?style=flat-square)

[**Скачать PS5MX.exe**](https://github.com/dmitrymx/PS5MX/releases/latest) · [Исходники](https://github.com/dmitrymx/PS5MX) · [Сообщить об ошибке](https://github.com/dmitrymx/PS5MX/issues/new/choose)

![Обзор: очередь PKG, IP консоли и быстрые действия](docs/screens/overview.png)

*PS5MX 0.4 · на скриншотах демо-интерфейс (IP задаётся в настройках)*

</div>

## Зачем это нужно

На джейлбрейкнутой PS5 часто нужно с ПК: поставить PKG через **nexHEN**, скопировать файлы по **FTP**, подтянуть ELF или читы с GitHub. PS5MX собирает это в одно окно — без «магии» в интернете консоли (кроме того, что уже работает у вас на PS5).

| [Обзор и очередь](docs/screens/overview.png) | [Дашборд и карточки](docs/screens/dashboard.png) |
| :--- | :--- |
| ![Обзор LAN](docs/screens/overview.png) | ![Карточки действий](docs/screens/dashboard.png) |
| Очередь PKG, проверка портов, переход в FTP | Быстрые сценарии установки и файлов |

> [!IMPORTANT]  
> PS5MX **не** ставит джейбрейк и **не** поднимает FTP на консоли. Нужны уже работающие **nexHEN / ftpsrv** (или аналог) и доверенная домашняя LAN.

## Возможности

- **Package Installer** — очередь PKG, прогресс, пауза, история сеанса (API nexHEN/etaHEN, порт по умолчанию `9090`).
- **Двухпанельный FTP** — ПК ↔ PS5, папки, drag-and-drop, проверка размеров, безопасное удаление деревьев.
- **Обновления** — сверка известных ELF и читов с публичными релизами GitHub (интернет только на ПК).
- **Диагностика** — опрос портов (`9090`, `9021`, `2121`, …), klog, библиотека `.pkg` на диске ПК.
- **Автообновление PS5MX** — вкладка «О программе» → проверка релиза на GitHub (как в [RouterPulse](https://github.com/dmitrymx/RouterPulse)).

## Первый запуск

1. Скачайте **`PS5MX.exe`** из [последнего релиза](https://github.com/dmitrymx/PS5MX/releases/latest).
2. Положите файл в любую папку — рядом появится **`data/config.json`** (портативный режим).
3. Откройте **Настройки**, укажите **IPv4 консоли** (например `192.168.1.170`) и при необходимости порты FTP / PKG.
4. На PS5 в той же сети должны отвечать FTP и установщик пакетов.

Никакой IP с моей сети в репозиторий не зашит — у каждого пользователя свой `config.json`.

## Обновление программы

**О программе** → **Проверить обновление** → **Установить и перезапустить** (скачивается `PS5MX.exe` с GitHub Releases).

Или вручную: замените exe из [релизов](https://github.com/dmitrymx/PS5MX/releases). Файл `data/config.json` сохраняется.

## Обновления на консоли (вкладка «Обновления»)

- **ELF** — сравнение SHA-256 с GitHub Releases для известных payload.
- **Читы** — каталог [HEN-Cheats-Collection](https://github.com/TeeKay87/HEN-Cheats-Collection).

Перед заменой файлов на PS5 закройте игры и связанные программы. Резервные копии — в `data/backups` и `.mx-*.bak` на консоли.

## Сборка

```powershell
git clone https://github.com/dmitrymx/PS5MX.git
cd PS5MX
cargo test --release
.\build.ps1
```

Готовый файл: `dist/PS5MX.exe`.

### Релиз для maintainers

```bash
git tag v0.4.3
git push origin v0.4.3
```

Workflow **Release** прикрепит `PS5MX.exe` и zip к тегу.

## Совместимость

| Компонент | Роль |
| --- | --- |
| Windows 10/11 | Клиент PS5MX |
| nexHEN / etaHEN Package Installer | Очередь PKG по HTTP |
| ftpsrv (или другой FTP) | Файлы и вкладка обновлений |
| elfldr `:9021` | Не обязателен для PS5MX, но полезен в стеке homebrew |

Проверялось в домашней LAN; прошивка и стек homebrew у всех разные — при проблемах открывайте [Issue](https://github.com/dmitrymx/PS5MX/issues/new/choose) с версией PS5MX и кратким описанием (без паролей).

## Лицензия

MIT — см. [LICENSE](LICENSE).

---

Максимов Д.А. · [GitHub @dmitrymx](https://github.com/dmitrymx) · [mxmvdev.ru](https://mxmvdev.ru) · [@dmitrymx](https://t.me/dmitrymx)