# Bobby 3D

A tiny, dependency-free, standalone 3D modeling, validation, export, and photoreal CPU path-tracing engine built in pure Rust (`std` only) for Apple Silicon (macOS ARM64) and designed to be driven by AI assistants.

## Highlights

- **Zero dependencies, tiny native binary**: Compiles with standard Rust (`cargo build --release`) into a single ~500 KB–1 MB native Apple Silicon binary.
- **Concise plain-text scene script (`.bobby` / `.pipe`)**: Primitives (`box`, `bevel`, `sphere`, `cylinder`, `cone`, `prism`, `torus`, `capsule`, `extrude`, `lathe`, `plane`, `mesh`), transforms, loops, math, and watertight CSG booleans (`union`, `cut`, `intersect`).
- **Photoreal multithreaded CPU path tracer**: SAH BVH across all CPU cores, GGX metallic/dielectric PBR, clearcoat, glass refraction with Beer-Lambert absorption and tinted shadows, subsurface scattering, procedural wood/marble/checker/bump textures, studio/physical-sky/HDRI environment domes, softbox area/point/sun lights, thin-lens depth of field, ACES filmic tone mapping, and an AOV-guided À-Trous wavelet denoiser.
- **Actionable AI geometry checks (`bobby check`)**: Instant checks for open/non-watertight boundary edges, non-manifold edges, inverted normals, degenerate triangles, almost-touching hairline gaps, overlapping parts, floating parts, and camera/lighting errors—in human-readable text or structured JSON.
- **Standard 3D & media outputs**: Exports `.glb` (glTF 2.0 with PBR materials for Blender/Unity/Unreal/Godot), binary `.stl` & `.3mf` (for 3D printing slicers), `.obj` + `.mtl`, `.png`, `.ppm`, pure-Rust animated `.gif`, and optional `.mp4` via `ffmpeg`.
- **Live preview & server interfaces**:
  - `bobby preview <scene.bobby>` — watches your file for edits, serves an interactive dark-mode studio preview with drag-to-orbit camera, live diagnostics, built-in editor, and one-click exports.
  - `bobby serve` — lightweight HTTP/JSON API (`/check`, `/render`, `/export`, `/animate`, `/spec`).
  - `bobby mcp` — built-in Model Context Protocol (MCP) JSON-RPC 2.0 server over `stdio` exposing `bobby_spec`, `bobby_check`, `bobby_render`, `bobby_export`, and `bobby_animate`.

## Build on macOS (Apple Silicon M1)

```bash
make release
# or directly:
DEVELOPER_DIR=/Library/Developer/CommandLineTools cargo build --release
```

## Quick Start

```bash
# Print the compact AI-agent language specification
./target/release/bobby spec

# Fast geometry & spatial checks (human or JSON)
./target/release/bobby check examples/studio_still_life.bobby
./target/release/bobby check examples/broken_checks.bobby --json

# Render a photoreal still image
./target/release/bobby render examples/studio_still_life.bobby -o studio.png

# Render a 24-frame animated GIF (zero dependencies!)
./target/release/bobby render examples/turntable.bobby -o turntable.gif

# Export 3D files for Blender, game engines, or 3D printing
./target/release/bobby export examples/mechanical_part.bobby -o bracket.glb
./target/release/bobby export examples/mechanical_part.bobby -o bracket.stl --scale 1000
./target/release/bobby export examples/mechanical_part.bobby -o bracket.3mf
./target/release/bobby export examples/mechanical_part.bobby -o bracket.obj

# Live preview while editing (auto-reloads on save + interactive orbit camera)
./target/release/bobby preview examples/studio_still_life.bobby --port 8080

# Start HTTP API server
./target/release/bobby serve --port 8080

# Start MCP stdio server for Claude Desktop / Cursor / AI assistants
./target/release/bobby mcp
```
