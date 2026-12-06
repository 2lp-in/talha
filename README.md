# talha

Serviço headless e CLI em Rust para conversão modular de arquivos no ecossistema do **mocambo** (`pipelines.toml`).

## Documentação

- [Especificação Arquitetural (SPEC.md)](SPEC.md)
- [Presets padrão (presets.toml)](presets.toml)

## Uso (HTTP e CLI)

```bash
# Subir servidor headless interno (porta padrão 7910)
cargo run -- serve --config presets.toml

# Listar presets carregados
cargo run -- presets

# Converter arquivo localmente
cargo run -- convert --preset to-jpg foto.png -o foto.jpg
```

## Backends modulares (feature flags)

- `backend-image` (`talha-backend-image`): conversão/redimensionamento de imagens (`jpg`, `webp`, `png`, fallback HEIC/AVIF via `ffmpeg`).
- `backend-media` (`talha-backend-media`): áudio e vídeo via `ffmpeg`.
- `backend-pdf` (`talha-backend-pdf`): rasterização de PDF via `pdftoppm` (`tar` 1 -> N) e compressão via Ghostscript (`gs`).

## Conformidade GOST

Este projeto adota a norma **[GOST](https://gost.2lp.in)** e o perfil **[Lilya](https://lilya.2lp.in)** (`2.3.0`).
- **Linguagens:** `rust`
- **Licença:** `GPL-3.0`

```bash
cccp check --strict
```

Desenvolvido com carinho travesti e rigor de engenharia no ecossistema [lumen.pink](https://lumen.pink).
