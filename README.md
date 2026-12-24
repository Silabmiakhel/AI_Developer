# Madar (exclusive project)

Minimal Django web UI + local model chat + scientific Knowledge Base (RAG).

## What is included
- Sidebar UI (collapsible): Messages, Knowledge Base, Fast A&Q, A&Q Log, Bot Panel, Model Panel, Events, Users, Permissions, Settings.
- Messages page: grounded Q&A using retrieved Knowledge Base passages + local model reasoning; refuses when no relevant source is found.
- Knowledge Base page: upload multiple PDF/TXT/DOCX books, metadata (title, author, language, subject, edition), categories, enable/disable, edit, reprocess, delete, status/index view, Fast Knowledge search, event log.
- Model Panel with two tabs:
  - **Model Settings** — model/llama-server settings handled by Rust core.
  - **Knowledge Base Settings** — all technical KB settings stored in the database (embedding model, chunk size/overlap, Top-K, min relevance score, search method, reranking, concurrency, file size limit, background processing, index format & rebuild).
- Rust model core in `model_core/` (separate folder).
- Private `resources/originals`, `resources/extracted`, `resources/processed` (auto-created; never served over HTTP; excluded from `.gitignore` except `.gitkeep`).

## Start / Stop (simple, no repeated commands)

**Start** (double-click `START.bat` or run in PowerShell):
```powershell
cd D:\Project\Madar
.\start.ps1
```
Optional flags: `.\start.ps1 -Force` (restart everything), `.\start.ps1 -Rebuild` (rebuild Rust core first).

**Stop** (double-click `STOP.bat` or run in PowerShell):
```powershell
cd D:\Project\Madar
.\stop.ps1
```

`start.ps1` builds Rust core if missing, starts `madar-model-core.exe` (which starts `llama-server.exe` for the model), starts Django on port 8000, waits until both are healthy, and saves PIDs/logs in `.run/`.
`stop.ps1` stops Django, Rust core, their child processes (including llama-server) and frees ports 8000 / 8095 / 8093.

Open after start:
- Messages: http://127.0.0.1:8000/?page=messages
- Knowledge Base: http://127.0.0.1:8000/?page=knowledge-base
- Model Panel: http://127.0.0.1:8000/?page=model-panel
- Rust core health: http://127.0.0.1:8095/health

## Tests & documentation
```powershell
.\venv\Scripts\python.exe manage.py test main
.\venv\Scripts\python.exe doc\kb-calibration.py   # empirical KB default calibration
```
- Knowledge Base architecture, DB schema, algorithms, settings and integrations: `doc/kb-architecture.md`
- Step-by-step operation log: `doc/operations-log.md`

## Notes
- Active model: `models/Qwen_Qwen3-1.7B-Q5_K_M.gguf` (the older 4B file is ignored).
- llama-server: `D:\Project\AI Chat\runtime\llama-server.exe`
- Rust settings: `model_core/settings.json` (also editable in Model Panel)
- KB technical settings: `KnowledgeBaseSettings` table in `db.sqlite3` (edited in Model Panel → Knowledge Base Settings)
- Rust core rebuild manually: `cd model_core; $env:Path = "C:\Users\HT\.cargo\bin;C:\msys64\mingw64\bin;D:\Project\Madar\model_core\.tools\cmake\cmake-3.30.5-windows-x86_64\bin;" + $env:Path; cargo build --release --target x86_64-pc-windows-gnu`
- Vectorization (Rust backend, validated): FAISS (`IndexFlatL2` exact L2) statically linked from vendored source (`vendor/faiss-sys`, cmake-built; stub BLAS/LAPACK so no system BLAS required) with indexes persisted under `resources/indexes/<id>.index` + `.dim`/`.ids` sidecars. MySQL (`madar` DB, credentials from `MADAR_DB_PASSWORD` env var) is the canonical metadata store via the `mysql` crate (tables `knowledge_books/chapters/sections/chunks/vectors/indexes/settings/processing_logs`, FK ON DELETE CASCADE). All vectorization/search/DB code lives in Rust (`model_core/src/{faiss.rs,mysql.rs}`); Django is not used for vector storage.
- Vectorized Files UI tab (View / Re-index / Delete operations) is implemented in the Rust backend; Django UI wiring for that tab is pending final UI-scope confirmation.
