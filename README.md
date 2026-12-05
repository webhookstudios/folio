<p align="center">
  <img src="assets/app-icon/hicolor/256x256/apps/io.github.webhookstudios.Folio.png" width="128" height="128" alt="Folio icon">
</p>

<h1 align="center">Folio</h1>

<p align="center">
  <b>Read, organize, combine, split, annotate, OCR, and protect PDFs. A focused PDF workbench built in Rust by Webhook Studios.</b>
</p>

<p align="center">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-1D665D?style=flat-square&logo=rust&logoColor=white">
  <img alt="Runs on macOS, Windows, Linux, BSD and the web" src="https://img.shields.io/badge/runs%20on-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux%20%C2%B7%20BSD%20%C2%B7%20Web-247268?style=flat-square">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-1D665D?style=flat-square">
  <img alt="Agent-drivable over MCP" src="https://img.shields.io/badge/agents-MCP%20%C2%B7%20CLI-247268?style=flat-square">
</p>

<p align="center">
  <a href="#the-sedge-interface">Interface</a> ·
  <a href="#why-folio">Why Folio</a> ·
  <a href="#what-works-today">Capabilities</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#for-agents-cli-and-mcp">For agents</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#downloads">Downloads</a> ·
  <a href="#license-and-credits">License and credits</a>
</p>

## The Sedge interface

Folio uses the **Sedge** workspace — a calm, document-first interface built around your PDFs:

- **Start screen.** Reopen recent PDFs, browse templates, open files from disk, or tune workspace preferences from the opening view.
- **Quiet single-row top bar.** Keeps navigation, zoom, search, export, and core document actions in reach without burying pages under stacked ribbons.
- **Collapsible right side panel.** Houses **Inspector**, **Review**, **Library** (thumbnails, bookmarks, layers, attachments, destinations), and **Assistant** tools, tucked out of the way until needed.
- **Light and dark themes.** Full dark and light UI themes, configurable UI scale, and system-language support.

## Why Folio

- **Native & fast.** Pure-Rust PDF parsing, content evaluation, and page rendering (`vello_cpu` / `wgpu`) without browser wrappers or cloud uploads.
- **Non-destructive saves.** Ordinary saves append incremental updates and preserve original bytes; structural repairs cleanly rewrite damaged cross-reference tables when needed.
- **Everywhere.** One Rust codebase targeting macOS, Windows, Linux, FreeBSD, and WebAssembly (WebGPU / WebGL2).
- **Built for agents.** The command registry, `folio-cli`, `--control` IPC channel, and stdio MCP server share the same document automation surface.
- **Private.** Reading, editing, redaction inspection, signatures, and OCR run locally with no account or telemetry.
- **Open.** Dual-licensed under MIT or Apache-2.0.

## What works today

| Area | Highlights |
|---|---|
| **Reading & Navigation** | Continuous, single-page, and spread views; zoom presets and fit modes; outline/bookmarks, page labels, thumbnails, links, destinations, layers (OCGs), attachments, full-text search |
| **Annotations & Review** | Text highlights, underlines, strikeouts, sticky notes, threaded comments, free-text callouts, stamps, ink and geometric markups; XFDF import/export |
| **Organize, Combine & Split** | Reorder, rotate, crop, delete, insert blank pages, extract page ranges, merge/combine multiple PDFs or images into one PDF, split every *N* pages or before markers |
| **Forms & XFA** | Inspect and fill AcroForm fields (text, checkboxes, radio groups, choice lists), read XFA structures, flatten forms |
| **OCR & Text Extraction** | On-device neural text detection and recognition (`ocrs`) outputting searchable PDF text layers or extracted text across native and WASM workers |
| **Security & Redaction** | Open password-protected documents, configure permissions and encryption, verify and detect faux redactions (`audit`), permanently redact content, inspect/sign digital signatures |
| **Preflight, Audit & Print** | PDF/A and PDF/UA metadata inspection, preflight/accessibility/prepress checks, image compression/optimization, native printing |

## Quick start

```sh
git clone https://github.com/webhookstudios/folio.git
cd folio
cargo run --release -p folio                    # launch Folio
cargo run --release -p folio -- document.pdf    # open a PDF
```

Optional interface translations come from [webhookstudios/craft-i18n](https://github.com/webhookstudios/craft-i18n) pinned in `craft-i18n.rev`:

```sh
git clone https://github.com/webhookstudios/craft-i18n ../craft-i18n
git -C ../craft-i18n checkout "$(cat craft-i18n.rev)"
CRAFT_I18N_DIR="$PWD/../craft-i18n" cargo run --release -p folio
```

Command-line interface (`folio-cli`):

```sh
folio-cli info document.pdf                                # JSON summary & PDF/A or PDF/UA status
folio-cli render document.pdf --page 1 --dpi 144 --out p1.png
folio-cli text document.pdf                                # extract text across pages
folio-cli edit in.pdf --out out.pdf --rotate 1,3:90        # rotate, delete, move, insert pages
folio-cli combine a.pdf b.pdf --out combined.pdf           # merge PDFs
folio-cli extract in.pdf --pages 1,3,5-8 --out excerpt.pdf # extract specific pages
folio-cli split in.pdf --every 5 --out-dir parts/          # split into chunks
folio-cli audit document.pdf                               # detect faux redactions
```

Web build:

```sh
cd apps/folio-web && trunk serve                           # open http://127.0.0.1:8771/
```

## For agents: CLI and MCP

Folio exposes its automation tools over [Model Context Protocol](https://modelcontextprotocol.io) stdio (`folio://document` and `folio://commands` resources, inspection, rendering, editing, organization, and scripted workflows):

```sh
claude mcp add folio -- folio-cli mcp                      # headless mode
# Confine filesystem access:
# folio-cli mcp --automation-read-root DIR --automation-write-root DIR

folio --control /tmp/folio.sock &                          # drive a running desktop window
folio-cli ui --control /tmp/folio.sock ui.state
```

## Architecture

| Layer | Crates / Apps | Role |
|---|---|---|
| L0 | `folio-geom`, `folio-filters`, `folio-crypt`, `folio-arlington`, `folio-prc` | Units/rectangles, stream codecs, cryptography, Arlington spec checks, 3D PRC primitives |
| L1 | `folio-cos` | Low-level PDF object graph, parser, xref repair, incremental/full writer |
| L2 | `folio-content`, `folio-model`, `folio-color`, `folio-fonts`, `folio-ops` | Content stream interpreter, high-level document model, color management, fonts |
| L3 | `folio-render`, `folio-prc-render`, `folio-text`, `folio-annot`, `folio-forms`, `folio-js`, `folio-xfa`, `folio-ml` | Rendering, text layout/extraction, annotations, AcroForm/XFA, JS, ML runtime |
| L4 | `folio-edit`, `folio-organize`, `folio-security`, `folio-redact`, `folio-audit`, `folio-xfdf`, `folio-sign`, `folio-ocr`, `folio-create`, `folio-export`, `folio-optimize`, `folio-preflight`, `folio-prepress`, `folio-a11y`, `folio-compare`, `folio-measure`, `folio-search`, `folio-print`, `folio-media`, `folio-ai` | Domain workflows, OCR, redaction, signatures, preflight, optimization |
| L5 | `folio-viewport`, `folio-tools` | Page viewport state and interactive editing tools |
| L6 | `folio-engine` | `DocumentSession`, command registry, update checking, persistence coordination |
| L7 | `folio-platform`, `folio-ui-common`, `folio-ui-egui`, `folio-automation` | OS integration, Sedge workspace UI (`eframe`/`egui`), MCP & automation server |
| Apps | `folio`, `folio-cli`, `folio-web`, `folio-ocr-worker`, `xtask` | Desktop app (`apps/folio`), CLI (`apps/folio-cli`), WASM web app & OCR worker, workspace checks |

## Downloads

Tagged releases on [GitHub Releases](https://github.com/webhookstudios/folio/releases) publish desktop and web packages along with `SHA256SUMS.txt`:

- **Linux:** `folio-<ver>-linux-x86_64.AppImage` (+ `.zsync`), `.deb`, `.rpm`, `.tar.gz`
- **macOS:** `folio-<ver>-macos-universal.dmg`, `folio-cli-<ver>-macos-universal.zip`
- **Windows:** `folio-<ver>-windows-x64.msi`, `folio-<ver>-windows-x64-portable.zip`
- **Web:** `folio-web-<ver>.zip`

## License and credits

Folio is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Copyright (c) 2026 Webhook Studios.

Folio is built on upstream **PdfCraft** by the ArtCraft Team and the PdfCraft contributors. Required notices and third-party license attributions are kept in [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md).
