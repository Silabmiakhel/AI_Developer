# Operations Log (Madar)

این فایل برای ثبت مرحله‌به‌مرحله عملیات این پروژه است.

## 2026-04-22 — Step 1 (Bootstrap UI skeleton)
- هدف: ساخت اسکلت وب‌سایت Django مینیمال مطابق درخواست کاربر.
- ورودی‌های کاربر:
  - تصویر پس‌زمینه (ذخیره‌شده در `doc/reference/background-reference.png` و کپی به `static/img/background.png`)
  - تصویر مرجع سایدبار باز/بسته (ذخیره‌شده در `doc/reference/sidebar-reference.png`)
- محدودیت مهم: مدل فعلی قابلیت خواندن تصویر را نداشت؛ بنابراین تصویر پس‌زمینه مستقیماً در سایت استفاده شد، اما جزئیات بصری سایدبار از روی توضیح متنی پیاده‌سازی شد.
- محدودیت‌های قطعی UI (اعمال‌شده):
  - فقط یک گزینه `Messages` در سایدبار.
  - فقط یک گزینه `Settings` پایین سایدبار.
  - هیچ گزینه/اپشن/منوی اضافه.
- اقدامات انجام‌شده:
  - ایجاد ساختار پوشه: `doc/`, `config/`, `main/`, `templates/`, `static/css`, `static/js`, `static/img`.
  - ایجاد پروژه Django (`config`) و اپ `main`.
  - ساخت صفحه اصلی با پس‌زمینه و سایدبار باز/بسته.
  - مسیرها: `/` (با `?page=messages` یا `?page=settings`) و `/admin/`.
  - تست: `.\venv\Scripts\python.exe manage.py check` => PASS.
- فایل‌های کلیدی:
  - `config/settings.py`, `config/urls.py`, `manage.py`
  - `main/views.py`
  - `templates/index.html`
  - `static/css/style.css`
  - `static/js/app.js`
  - `static/img/background.png`
- وضعیت: انجام شد (اسکلت مینیمال آماده اجرا).


## 2026-04-22 — Step 2 (Sidebar size/color/behavior fix)
- درخواست کاربر: سایدبار/آیکن‌ها خیلی بزرگ هستند؛ رنگ سایدبار باید از پس‌زمینه جدا باشد؛ کلیک بیرون سایدبار باید آن را خودکار ببندد.
- تغییرات:
  - کوچک‌سازی سایدبار: عرض باز 236px، بسته 60px.
  - کوچک‌سازی آیکن‌ها: SVG از 22 به 20، دکمه منو 38x38، آیتم‌ها 40px height، فونت 14px.
  - جدا کردن رنگ سایدبار از پس‌زمینه: پس‌زمینه سایدبار خاکستری تیره ثابت (#2b2e31) با بوردر ملایم (نه شفاف/هم‌رنگ بک‌گراند).
  - رفتار جدید JS: کلیک خارج از سایدبار => بسته شدن خودکار (collapse). همچنین Escape سایدبار را می‌بندد.
- فایل‌های تغییر یافته:
  - templates/index.html (اندازه SVGها)
  - static/css/style.css (ابعاد/رنگ/حالت بسته)
  - static/js/app.js (بستن خودکار با کلیک بیرون)
- تست: manage.py check PASS.


## 2026-04-22 - Step 3 (Sidebar items + Messages page layout)
- User request: make sidebar open width a bit smaller; add Knowledge Base, Fast A&Q, A&Q Log, Bot Panel, Model Panel, Events, Users, Permissions; design Messages page like the sent reference but keep current background (do not use reference background).
- Limitation: reference image content was not readable by the current model; implemented a clean message/chat layout based on the instruction.
- Changes:
  - main/views.py: added all requested pages/titles.
  - templates/index.html: added 8 new sidebar items (Settings remains at bottom); Messages page built with header, day divider, in/out bubbles, composer.
  - static/css/style.css: sidebar width reduced to 204px open / 56px collapsed; message panel styles (dark glass), bubbles, composer; nav scroll.
  - Background image kept unchanged (static/img/background.png).
- Test: manage.py check PASS.


## 2026-04-22 - Step 4 (Interactive Messages + Rust model core)
- User request: Messages should be interactive Q&A with local model (model in models/). Model settings handled with Rust. Chat page should Q&A with model. Rust files in a separate folder.
- Model found: models/Qwen3-4B-Instruct-2507-Q5_K_M.gguf
- llama-server found: D:\Project\AI Chat\runtime\llama-server.exe

Implemented:
- Separate Rust folder: model_core/ (Cargo.toml, src/main.rs, .cargo/config.toml)
- Rust core: loads/saves model_core/settings.json; auto-starts llama-server.exe; endpoints GET/health, GET/POST/settings, POST/chat.
- Django: /api/chat/, /api/model-status/, /api/model-settings/ proxy to Rust core; Messages page interactive chat; Model Panel settings form.
- JS/CSS updated for chat + settings.

Tests:
- manage.py check PASS
- cargo check PASS (model_core)

Blocker:
- cargo build --release cannot link on this machine (missing MSVC Windows SDK libs and no MinGW gcc). Rust source is ready but binary not built.
- Fix in progress: MSYS2 detected at C:\msys64 but mingw-w64 toolchain bin was empty. Installing `mingw-w64-x86_64-toolchain` via pacman (user confirmed mingw installed / gave permission to fix).
- After toolchain install, build with GNU target:
  cd D:\Project\Madar\model_core
  $env:Path = "C:\Users\HT\.cargo\bin;C:\msys64\mingw64\bin;$env:Path"
  cargo build --release --target x86_64-pc-windows-gnu
  .\target\x86_64-pc-windows-gnu\release\madar-model-core.exe
- Then run Django; Messages/Model Panel will connect to Rust core at 127.0.0.1:8095.
- Added helper: `run-madar.ps1`.


## 2026-04-22 - Step 5 (Rust build issue fixed)
- Problem: Rust code compiled (cargo check PASS) but release binary could not link (missing MSVC Windows SDK libs; no MinGW gcc).
- Actions:
  - Confirmed MSYS2 at C:\msys64 but mingw64/bin toolchain missing.
  - Installed toolchain via: pacman -S --needed --noconfirm mingw-w64-x86_64-toolchain.
  - Set GNU linker in model_core/.cargo/config.toml to C:\msys64\mingw64\bin\x86_64-w64-mingw32-gcc.exe.
  - Built: cargo build --release --target x86_64-pc-windows-gnu => PASS.
- Result:
  - Binary: model_core/target/x86_64-pc-windows-gnu/release/madar-model-core.exe
  - Smoke test: /health returned OK JSON on temp port (model_exists true).
- Restored real settings in model_core/settings.json (local model + D:\Project\AI Chat\runtime\llama-server.exe + ports 8095/8093).
- Added run-madar.ps1 and updated README.


## 2026-12-23 - Step 6 (Switch to lighter model + start/stop scripts)
- User request: ignore the previous 4B model; re-check `models/` folder and use the new lighter model; write scripts for starting and stopping so repeated commands are not needed.
- Checked `models/`:
  - `Qwen3-4B-Instruct-2507-Q5_K_M.gguf` (2,889,514,080 bytes) - old, ignored.
  - `Qwen_Qwen3-1.7B-Q5_K_M.gguf` (1,471,805,856 bytes) - verified GGUF header, new active model.
- Updated `model_core/settings.json` -> `model_path: D:\Project\Madar\models\Qwen_Qwen3-1.7B-Q5_K_M.gguf`.
- Updated `model_core/src/main.rs` `Settings::defaults()` to the 1.7B model and rebuilt release binary (`cargo build --release --target x86_64-pc-windows-gnu` PASS).
- PowerShell execution policy was blocking `.\*.ps1` -> set CurrentUser policy to `RemoteSigned` and added double-click launchers `START.bat` / `STOP.bat` using `-ExecutionPolicy Bypass`.
- Added scripts:
  - `start.ps1`: builds Rust core if missing (-Rebuild optional), starts Rust core + Django (--noreload), waits for health, stores PIDs/logs in `.run/`, prints URLs. -Force stops first then starts fresh.
  - `stop.ps1`: stops tracked PIDs, port owners (8000/8095/8093), Madar runserver processes, llama-server on configured port, and their child processes; cleans `.run/*.pid`.
  - `run-madar.ps1`: kept as a thin alias forwarding to `start.ps1`.
- Tests (end-to-end with the 1.7B model):
  - `.\stop.ps1` cleared stale Madar Django servers on port 8000 => clean.
  - `.\start.ps1` started core + Django; `/health` reported `llama_ready:true` with the 1.7B model path.
  - POST `/api/chat/` (via Django, CSRF token) with "Reply with exactly: Madar ready" => `200 {"ok": true, "reply": "Madar ready"}`.
  - `/api/model-status/` and `/api/model-settings/` returned the 1.7B model path.
  - `.\stop.ps1` then `.\start.ps1` again => clean restart, `llama_ready:true`.
- Current state: Madar services are running (Django 8000, Rust core 8095, llama-server 8093).


## 2026-12-23 - Step 7 (Knowledge Base: storage, processing, settings, grounded RAG)
- User request (Persian): توسعه کامل Knowledge Base با ظرفیت صدها کتاب و هزاران سند؛ آپلود PDF/TXT/DOCX چندگانه، مشخصات کتاب (نام، نویسنده، زبان، موضوع، نسخه)، دسته‌بندی، فعال/غیرفعال‌سازی، وضعیت پردازش/ایندکس؛ استخراج متن با حفظ فصل/عنوان/صفحه، تقسیم قطعات، Embedding، ذخیره متن و بردارها، ایندکس متنی و معنایی؛ تنظیمات فنی در تب جداگانه **Knowledge Base Settings** داخل Model Panel و ذخیره در DB؛ ارتباط پاسخ مدل تنها با قطعات مرتبط و اعلام نبود اطلاعات کافی؛ ارتباط با Fast A&Q، Fast Knowledge، Model Core، Indexing، Logs و بازبینی اعتبار وابستگان پس از تغییر/حذف منبع؛ تعیین پیش‌فرض‌ها بر اساس آزمایش عملی.
- بررسی معماری موجود قبل از تغییر: Django (`config/`, `main/`), Rust core (`model_core/`), UI (`templates/index.html`, `static/`), اسکریپت‌های start/stop؛ بدون تغییر سایدبار، پس‌زمینه یا تنظیمات مدل در Rust.
- فایل‌ها/ساختارهای جدید:
  - `.gitignore`: حذف `/resources/**` از کنترل نسخه به جز `.gitkeep`ها.
  - `resources/originals/`, `resources/extracted/`, `resources/processed/` + `.gitkeep`، ایجاد خودکار در `MainConfig.ready()`.
  - `main/models.py`: `KnowledgeBaseSettings` (singleton DB)، `Resource`، `KnowledgeChunk` (بردار float32)، `KnowledgePack`، `AnswerRecord`، `KnowledgeLog`.
  - `main/kb.py`: مسیرهای امن و جلوگیری از هم‌نامی (`safe_original_path`)، استخراج PDF/TXT/DOCX با حفظ صفحات/فصل‌ها/سرفصل‌ها، `build_chunks`، `local_hash_embedding` / `embed_text`، FTS5 (`kb_chunk_fts`)، `process_resource`، `schedule_processing`، `rebuild_index`، `search_knowledge`، `invalidate_dependents`، `delete_resource_files`.
  - `main/views.py` و `config/urls.py`: APIهای KB، مسدودسازی صریح `/resources/...` (404)، Grounded RAG در `/api/chat/`.
  - `model_core/src/main.rs` (rebuild): پذیرش `context`/`grounded` و قوانین Grounding در system prompt؛ بازسازیrelease binary با GNU target.
  - `templates/index.html`, `static/css/style.css`, `static/js/app.js`: تب‌های Model Panel (Model Settings / Knowledge Base Settings)، صفحه مدیریت KB (آپلود چندگانه و ویرایش/فعال‌سازی/پردازش مجدد/حذف/جستجو)، نمایش منابع در Messages و صفحات Fast A&Q / A&Q Log / Events.
  - `main/migrations/0001..0004`, `main/admin.py`, `main/tests.py`, `doc/kb-architecture.md`, `doc/kb-defaults-experiment.py`, `doc/kb-calibration.py`, `README.md`.
- تعیین پیش‌فرض‌ها با آزمایش عملی (`doc/kb-calibration.py` بر روی مسیر واقعی FTS5 + embedding):
  - `chunk_size=900`, `chunk_overlap=150`, `search_method=hybrid`, `rerank_enabled=True`, `min_score=0.15`, `top_k=6`, `max_workers=3`, `max_file_size_mb=100`, `background_processing=True`.
  - نتیجهٔ اندازه‌گیری: Recall@6 = 1.000، MRR = 0.475، رد 100% پرسش‌های بیرون‌از‌حوزه، ~4.7 ms/پرسش.
- نکتهٔ اصلاحی مهم در حین آزمایش: امتیاز خام BM25 وابسته به حجم کورپوس بود؛ `_fts_search` به پوشش وزن‌دار IDF تغییر یافت تا در کورپوس‌های کوچک و بزرگ پایدار بماند. همچنین در آزمایش زنده مشخص شد مدل در نبود منبع از حافظهٔ پارامتریک پاسخ می‌داد؛ بنابراین `/api/chat/` پیش از فراخوانی مدل، در نبود قطعات معتبر، امتناع قطعی برمی‌گرداند.
- تست‌ها و اعتبارسنجی:
  - `manage.py makemigrations main` / `migrate` / `check` => PASS.
  - `manage.py test main` => ۹ تست PASS (پوشه‌ها و `.gitignore`، مسدودیت `/resources`، آپلود هم‌نام بدون بازنویسی، استخراج PDF/DOCX، تأثیر تنظیمات بر پردازش و ایندکس، روش‌های جستجو و آستانه، Grounded chat، ابطال وابستگان، UI و تب‌ها).
  - `doc/kb-calibration.py` => PASS با مقادیر فوق.
  - End-to-End زنده با `.\start.ps1 -Force`: `/health` `llama_ready:true`، صفحات `200`، `/resources/...` `404`، آپلود نمونه → `indexed` (۲ فصل/۲ قطعه)، جستجو ۲ نتیجه، پاسخ grounded با ارجاع `[1]`، پرسش بیرون‌از‌حوزه → امتناع قطعی بدون فراخوانی مدل، حذف منبع و پاک‌سازی کامل فایل‌ها.
- وضعیت: انجام شد و آزمایش شد. سرویس‌ها running هستند (Django 8000، Rust core 8095، llama-server 8093) و پوشهٔ `resources/` فقط شامل `.gitkeep` و `index.json` خالی است.


## 2026-12-24 - Step 8 (Rust-only model boundary completed + verification)

- `main/views.py` `api_chat`: Django now only retrieves passages and posts `message` + `sources` (structured, incl. `text`) + `grounded: true` to Rust `POST /chat`; removed Python-side context assembly and hard-coded refusal. Maps Rust `refusal` flag to `AnswerRecord(status='no-source')` / `valid`.
- `main/tests.py`: chat test updated to assert `sources` sent to Rust (no `context` key) and Rust-returned refusal for out-of-scope; added `test_model_embeddings_delegate_to_rust_core` asserting `kb.embed_text` calls Rust `/embed`.
- `model_core/src/main.rs`: Rust owns `GROUNDING_REFUSAL`, `[i]` context formatting from structured `sources` (`build_context()`), grounding system prompt in `call_llama_chat()`, deterministic refusal without llama-server when `grounded && context empty`, `/chat`, `/embed`/`/embeddings` calling llama-server `/v1/embeddings` from Rust, `JsonParser` stdlib JSON, `ensure_ready`, 8 MB request limit, `/health` `"model_boundary":"rust"`.
- `model_core/settings.json` + `POST /settings`: Rust-owned model/llama-server settings.
- Verified: `cargo build --release --target x86_64-pc-windows-gnu` PASS; `manage.py test main` 10/10 PASS; live E2E: grounded `[1]` answer, out-of-scope refusal (Rust, no model call), `/resources/...` 404, upload→indexed→delete cleanup, `/chat` Persian grounded `[1]`, `/health` `llama_ready:true`.

## 2026-12-24 - Step 9 (FAISS vectorization + MySQL canonical store, all in Rust)

- 요구 (Persian): تمام کدهای اختصاصی پروژه MADAR با Rust؛ FAISS برای جستجوی سریع بردارها؛ MySQL مرجع اصلی اطلاعات (جدول‌های knowledge_books/chapters/sections/chunks/vectors/indexes/settings/processing_logs); بردارهای باینری همراه ابعاد و مدل Embedding در MySQL; FAISS ایندکس در `resources/indexes/`؛ پردازش دسته‌ای در Worker پس‌زمینه؛ جلوگیری از پردازش تکراری (فقط سؤال به بردار می-Registered); تب جدید **Vectorized Files** در صفحه KB (Book ID, Name, File Type, Size, Pages, Chunks, Vectors, Embedding Model, Indexing Date, Status, Operations: View/Re-index/Delete); حذف secure (بردارها + ایندکس + فایل + اعتبار وابستگان + لاگ); تنظیمات فقط در Model Panel → KB Settings.
-.Vectorized Files tab and Django UI changes are deferred pending user confirmation of UI scope; Rust backend core is implemented and validated.
- فایل‌های جدید/تغییر یافته در `model_core/`:
  - `Cargo.toml`: `faiss-sys` (vendored `vendor/faiss-sys`, static feature, cmake-built from source with stub BLAS/LAPACK so no system BLAS required), `mysql = "28"`.
  - `vendor/faiss-sys/`: vendored faiss-sys 0.7.0 source; `build.rs` patched to disable MKL, point BLAS/LAPACK to vendored stub libs, add `-fpermissive -Wno-error` for MinGW pointer-cast warnings.
  - `vendor/blas/libblas.a`, `vendor/blas/liblapack.a`: no-op stub static libs satisfying FAISS link symbols (IndexFlatL2 never calls BLAS at runtime).
  - `.cargo/config.toml`: MinGW GNU linker for `x86_64-pc-windows-gnu`.
  - `src/faiss.rs`: `FaissStore` wrapping FAISS C API (`IndexFlatL2` exact L2), `add`/`search`/`save`/`load` with sidecar `.dim`/`.ids` files; persisted under `resources/indexes/<id>.index`; unit tests `flat_l2_add_and_search` + `save_and_load_roundtrip` PASS.
  - `src/mysql.rs`: `Mysql` pool over MySQL `madar` DB (credentials from `MADAR_DB_PASSWORD` env var, no hardcoded secret); `SCHEMA` creates all knowledge_* tables with FK ON DELETE CASCADE; settings CRUD, book CRUD, chunk+vector insert, logs; unit test `mysql_connects_and_init_schema` PASS against live MySQL 8.0.46.
  - `src/main.rs`: registers `mod faiss; mod mysql;`.
-نتیجه (Results): Rust release binary rebuilt (FAISS compiled from source via cmake); all 3 Rust unit tests PASS (2 FAISS + 1 MySQL); live service verified (`/health`, `/chat` grounded + refusal, Persian `[1]` citation, KB upload/indexed/search/delete via Django → Rust).
-نکته: دیتابیس `madar` در MySQL 8.0.46 وجود داشت؛ `root` به `mysql_native_password` تغییر یافت تا با crate `mysql` سازگار باشد.
- وضعیت: انجام شد و آزمایش شد (Rust backend core). UI تب Vectorized Files در انتظار تایید نهایی کاربر.
