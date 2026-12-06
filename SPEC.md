# SPEC.md — Especificação Arquitetural do `talha`

> Especificação oficial do **talha**, serviço headless e CLI em Rust para conversão modular de arquivos no ecossistema **mocambo** / **gralha**, em conformidade com GOST (`KOLLONTAI-003` / `KOLLONTAI-016` / `Lilya 2.3.0`).

---

## 1. Visão Geral e Arquitetura do Ecossistema

O **talha** segue uma topologia em estrela centrada no **mocambo**:

```mermaid
flowchart LR
    Client["PC / Celular (1 Drive WebDAV)"] -->|"WebDAV PUT / MOVE"| Mocambo["mocambo (Central de Arquivos e Pipelines)"]
    Mocambo -->|"POST /v1/convert?preset=... (stream)"| Talha["talha (Conversor Headless)"]
    Talha -->|"Stream convertido (single ou tar)"| Mocambo
    Mocambo -->|"POST /api/internal/ingest (JSON ref + sha256)"| Gralha["gralha (Transcricao, Diarizacao e Resumo)"]
```

- **`mocambo`:** ponto único de entrada, WebDAV, isolamento multiusuário, pastas compartilhadas e roteamento declarativo (`pipelines.toml`).
- **`talha`:** especialista headless em conversão de arquivos por presets declarativos (`presets.toml`). Não implementa WebDAV, não gerencia usuárias e não conhece o `gralha`.

---

## 2. Árvore de Decisões Arquiteturais (Natasha)

### 2.1. Topologia em Estrela vs. `talha` como Roteador
- **Decisão adotada:** o `mocambo` roteia pastas (`pipelines.toml`); o `talha` apenas recebe stream + `preset` e devolve o resultado convertido.
- **Alternativa descartada:** colocar ingestão do `gralha` dentro do `talha`, o que acoplaria dois serviços especializados e tornaria o `talha` um gargalo.

### 2.2. Cargo Workspace Modular vs. Múltiplos Containers Docker
- **Decisão adotada:** Cargo workspace único (`talha-core` + `talha-backend-image` + `talha-backend-media` + `talha-backend-pdf`), selecionável via *feature flags* e com ferramentas pesadas (`ffmpeg`, `pdftoppm`, `gs`) chamadas em subprocessos isolados.
- **Alternativas descartadas:**
  - *Quatro containers separados na v1:* multiplicaria Dockerfiles e pipelines sem ganho prático.
  - *Monólito sem separação de crates:* impediria testes e compilações isoladas por família (`cargo test -p talha-backend-image`).
- **Extensibilidade futura (Office):** `DOCX/ODT/XLSX/PPTX -> PDF` (LibreOffice headless) fica explicitamente fora da v1; quando necessário, um sidecar separado (`talha-office`) pode falar o mesmo contrato `POST /v1/convert`.

### 2.3. Streaming em Disco Temporário com Limpeza RAII
- `POST /v1/convert` grava o corpo em `/tmp/talha-jobs/<uuid>/input.<ext>` respeitando `max_input_bytes` (evitando OOM em vídeos grandes) e mantém o diretório temporário vivo apenas até a conclusão/drop do stream de resposta (`CleanupStream` + `JobWorkDir::Drop`).

### 2.4. Semáforo de Concorrência por Classe de Recurso
- Presets são classificados em `light` (imagens, compressão de PDF) e `heavy` (`ffmpeg`, rasterização de PDF), com semáforos independentes no `talha-core` para impedir que uma conversão pesada bloqueie fotos rápidas.

### 2.5. Protocolo `1 -> 1` e `1 -> N`
- `X-Output-Mode: single` + `X-Output-Filename`: retorna o arquivo convertido diretamente em stream.
- `X-Output-Mode: tar` + `X-Output-Filename: <stem>.tar`: retorna arquivo `.tar` não comprimido quando uma entrada produz múltiplos arquivos (ex.: `pdf-to-jpg`), evitando desperdiçar CPU recomprimindo JPEGs.

---

## 3. Estrutura do Workspace Rust

```text
talha/
├── Cargo.toml                     # Workspace + binário/lib raiz (feature flags + workspace.dependencies)
├── presets.toml                   # Presets padrão embarcados e montáveis
├── Dockerfile                     # Multi-stage com ffmpeg, poppler-utils e ghostscript
├── compose.yaml                   # Stack na rede interna infra_net
├── src/
│   ├── lib.rs                     # Montagem de BackendRegistry conforme features habilitadas
│   └── main.rs                    # Entrypoint CLI (serve, convert, presets)
├── crates/
│   ├── talha-core/
│   │   └── src/
│   │       ├── domain/            # Puro (KOLLONTAI-003): preset, job, ports
│   │       ├── config.rs          # AppConfig + presets.toml + env overrides
│   │       ├── scheduler.rs       # Semáforos light/heavy + JobWorkDir RAII
│   │       ├── archive.rs         # Empacotamento .tar (1 -> N)
│   │       ├── registry.rs        # BackendRegistry
│   │       ├── http.rs            # Servidor Axum (/healthz, /v1/presets, /v1/convert)
│   │       └── cli.rs             # Subcomandos clap
│   ├── talha-backend-image/       # image (JPEG/PNG/WebP) + resize + fallback HEIC/AVIF via ffmpeg
│   ├── talha-backend-media/       # ffmpeg subprocess com timeout
│   └── talha-backend-pdf/         # pdftoppm (rasterize) + gs (compress)
└── tests/
    └── talha_http_and_backends_test.rs
```

---

## 4. Contrato HTTP Interno e CLI

| Endpoint | Método | Entrada | Saída | Status |
|---|---|---|---|---|
| `/healthz` | `GET` | — | `{ "status": "ok", "version", "backends" }` | `200` |
| `/v1/presets` | `GET` | — | Lista de presets configurados | `200` |
| `/v1/convert?preset=<id>&filename=<nome>` | `POST` | Stream binário (`Authorization: Bearer` opcional) | Stream (`single` ou `tar`) + `X-Output-Mode` + `X-Output-Filename` | `200`, `400`, `401`, `404`, `413`, `415`, `422`, `500`, `503` |

CLI local embutida:
- `talha serve [--config presets.toml]`
- `talha convert --preset <id> <arquivo> [-o <destino>] [--config presets.toml]`
- `talha presets [--config presets.toml]`

> **Status:** Fase 9 concluída (`v1` headless + backends `image`, `media`, `pdf`).
