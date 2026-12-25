# ساختار دقیق پروژه Madar — برداشت مهندسی از روی کد

- **تاریخ برداشت:** 2026-12-25
- **مبنای برداشت:** کامیت `6f5d6cb` روی `main` (تنها کامیت تاریخچه) + اسنادی که در همین نشست اضافه شده‌اند (`CODE-REVIEW.md` و `docs/rules/RULE-MADAR-LLM-V2-001.md` که هنوز tracked نیستند و جزو ساختار اصلی محسوب نمی‌شوند).
- **قاعده:** این سند ساختار **واقعی** را توصیف می‌کند، نه آن‌چه README ادعا می‌کند. هرجا ادعا و واقعیت فرق داشت، واقعیت نوشته شده است.

## ۰. موجودی در یک نگاه

| بخش | فایل tracked | توضیح |
|---|---:|---|
| کل ریپو | ۱۱۸۷ | — |
| `model_core/` | ۱۱۱۸ | ۸۱۶ فایل `vendor/` + ۱۹۰ فایل `native/` + ۱۰۷ فایل `src/` + `Cargo.toml/lock` |
| کد دست‌نویس خود پروژه (Rust) | ۱۰۷ فایل `src/`، حدود ۱۵٬۱۵۲ خط | شامل ۹ باینری بنچ و زیردرخت `kernel/` |
| کد دست‌نویس خود پروژه (Python) | حدود ۳٬۲۷۸ خط | دو فایل بزرگ اول: `main/kb.py` (۸۷۲) و `main/views.py` (۵۲۶) |
| `docs/` + `doc/` | ۲۳ + ۸ فایل | معماری‌ها، RULEها، لاگ عملیات |
| فرانت‌اند | `templates/` (۲ فایل) + `static/` (۳ فایل، ۲٬۲۴۸ خط) | یک قالب ۶۶۳ خطی برای همه‌ی صفحه‌ها |

نتیجه‌ی مستقیم موجودی: **~۸۵٪ فایل‌های ریپو FAISS شخص ثالثِ vendored است** (یک بار کامل در `vendor/faiss-sys` و یک بار هدرهایش در `native/faiss/include`). کد خود پروژه نسبت به حجم ریپو کوچک است.

## ۱. توپولوژی زمان اجرا (Runtime)

```
مرورگر
  │  http://127.0.0.1:8000   (Django: config/settings.py + main/)
  ▼
Django ──پروکسی HTTP (urllib)──► Rust Core: 127.0.0.1:8095
  │                                (model_core/src/main.rs، بدون فریم‌ورک؛
  │                                 TcpListener + thread به‌ازای هر اتصال)
  │                                  ├──► llama-server چت: 127.0.0.1:8093  (پروسس فرزند، خارجی)
  │                                  ├──► llama-server امبدینگ: 8094      (پروسس فرزند، خارجی)
  │                                  ├──► MySQL: 127.0.0.1:3306، دیتابیس «madar»
  │                                  └──► فایل: resources/{originals,extracted,processed,indexes}
  └──► همان MySQL (جدول‌های Django)

خارج از این حلقه (به حلقه‌ی اجرا وصل نیست):
  model_evolution/ (قالب YAML + اسکریپت idle) ──✂── هیچ فراخوانی از Django/Rust ندارد
  kernel/evidence (بخش بزرگش) ──✂── فقط چند تابعش در مسیر چت/deputy صدا زده می‌شود
```

- بالا آوردن: فقط ویندوز — `START.bat → start.ps1` (بیلد Rust با toolchain ــ `x86_64-pc-windows-gnu`، استارت core، استارت `manage.py runserver`) و `STOP.bat → stop.ps1` (کشتن پروسس‌ها بر اساس PID فایل‌های `.run/` و پورت‌ها).
- پیش‌نیازهای خارجی که در ریپو نیستند: سرور MySQL، فایل مدل در `models/*.gguf`، باینری `llama-server.exe` (پیش‌فرض کد: مسیر مطلق یک ماشین خاص)، محیط Python/venv، toolchain ــ Rust و CMake/MinGW.

## ۲. درخت پوشه‌ها (annotated)

```
AI_Developer/
├── manage.py                  ← ورودی Django
├── config/                    ← پروژه‌ی Django (۵ فایل)
│   ├── settings.py            ← MySQL، SECRET_KEY/DEBUG از env (با fallback ناامن)
│   ├── urls.py                ← ۱۶ مسیر (بخش ۳)
│   ├── wsgi.py / asgi.py
├── main/                      ← تنها اپ Django (۱۵ فایل tracked)
│   ├── views.py       (۵۲۶)   ← صفحه‌ی اصلی + همه‌ی APIها + پروکسی Rust
│   ├── kb.py          (۸۷۲)   ← پیاده‌سازی قدیمی پایتونی KB (در عمل مرده؛ بخش ۶)
│   ├── models.py      (۲۸۳)   ← ۶ مدل Django (بخش ۵)
│   ├── deputy_views.py(۱۹۰)   ← پل staff-only به Deputy در Rust (سالم‌ترین پل امنیتی)
│   ├── admin.py                 ← ثبت هر ۶ مدل در ادمین
│   ├── tests.py (۴۰۲)         ← تست‌های KB قدیمی — قرمز (۵ FAIL + ۱ ERROR از ۱۰)
│   ├── test_deputy_admin.py   ← تست پل Deputy (پاس)
│   ├── test_model_runtime_settings.py ← تست تنظیمات runtime (پاس)
│   └── migrations/ 0001..0004  ← فقط اسکیمای Django؛ اسکیمای Rust migration ندارد
├── templates/
│   ├── index.html     (۶۶۳)   ← تک‌قالب همه‌ی ۱۲ صفحه (بخش ۴)
│   └── deputy/index.html(۱۲۶) ← include ــ شرطی صفحه‌ی Deputy
├── static/{css/style.css (۸۴۰), js/app.js (۶۱۹), img/background.png}
├── model_core/                ← هسته‌ی Rust
│   ├── Cargo.toml             ← faiss-sys(path,vendor,static) + mysql 28 + lopdf + zip + quick-xml + blake2 + moka + arc-swap + sysinfo
│   ├── src/
│   │   ├── main.rs    (۹۶۴)   ← باینری عملیاتی: سرور HTTP دست‌ساز + routeها + چرخه‌ی llama
│   │   ├── lib.rs             ← فقط ۳ ماژول مشترک: faiss, json, fast_aq_snapshot
│   │   ├── mysql.rs  (۲۲۵۷)   ← بزرگ‌ترین فایل: اسکیما + همه‌ی دسترسی DB + رجیستری مدل + استخراج دیتاست
│   │   ├── pipeline.rs(۷۰۷)   ← پردازش کتاب: استخراج→چانک→امبد→MySQL/FAISS، جست‌وجو، حذف امن
│   │   ├── kernel/            ← ۷۴ فایل: بخش عملیاتی کوچک + بخش آزمایشی بزرگ (بخش ۷)
│   │   ├── deputy/            ← mod.rs (۲۹۴) + typed_synthesis.rs (۲۷۲): چرخه‌های تأییدمحور معاون
│   │   ├── faiss.rs   (۴۱۲)   ← لفاف FFI روی FAISS C API (در lib؛ توسط main و بنچ‌ها استفاده می‌شود)
│   │   ├── json.rs    (۲۴۷)   ← پارسر/سریالایزر JSON دست‌ساز (در lib)
│   │   ├── http.rs    (۲۸۵)   ← خواندن ریکوئست، multipart، و روت‌های Deputy
│   │   ├── chunking.rs(۲۴۳) / document.rs(۲۳۷) / embedding.rs(۱۳۵) / retrieval/mod.rs(۱۵۶)
│   │   ├── fast_aq_exact.rs / fast_aq_index.rs(۱۴۱) / fast_aq_snapshot.rs / fast_aq_semantic.rs(فقط تست)
│   │   ├── output_validation.rs ← دروازه‌ی verifier خروجی (بند ۲ ریویو)
│   │   ├── benchmark_manager.rs / resource_metrics.rs
│   │   ├── model_evolution.rs (۱۶۸) ← منطق OPT-16 خالص (بدون اجرا): گیت بیکاری، تگ نسخه، promote/rollback، split دیتاست
│   │   └── bin/               ← ۹ باینری بنچ (bench_faiss, bench_graph_compare, bench_*evidence*, …)
│   ├── vendor/faiss-sys/ (۸۱۶ فایل)  ← سورس کامل upstream ــ FAISS
│   ├── native/faiss/include/ (۱۹۰ فایل) ← هدرهای FAISS — تکرار vendor
│   └── scripts/bench_graph_compare.ps1
├── model_evolution/           ← مسیر آموزش (از حلقه‌ی اجرا جداست؛ بخش ۸)
│   ├── configs/{nightly_experience,weekly_books}.yaml
│   └── train_idle.{ps1,sh}
├── docs/
│   ├── architecture/ (۱۲ فایل ARCH-*)  ← چند سند بزرگ + چند stub ــ ۳ تا ۱۵ خطی
│   └── rules/ (۱۱ فایل RULE-*)        ← از جمله RULE-MADAR-LLM-V2-001 (همین نشست، بخش ۹ را ببین)
├── doc/                       ← kb-architecture.md، operations-log.md، اسکریپت‌های کالیبراسیون، عکس مرجع UI
├── README.md / START.bat / STOP.bat / start.ps1 / stop.ps1 / run-madar.ps1
└── (2).gitignore              ← فایل تصادفی کامیت‌شده (نامش با فاصله شروع می‌شود)
```

نکته‌ی ساختاری مهم Rust: **`main.rs` یک binary-crate جدا از `lib.rs` است.** فقط `faiss` و `json` و `fast_aq_snapshot` در lib ــ اند و بین باینری اصلی و بنچ‌ها مشترک‌اند؛ بقیه‌ی منطق عملیاتی (pipeline، mysql، http، deputy، kernel) ماژول‌های خصوصی داخل `main.rs` هستند و بنچ‌ها عملاً نمی‌توانند از آن‌ها استفاده کنند. به همین دلیل `main.rs` با ۹۶۴ خط و یک `route()` غول‌پیکر، مرکز ثقل کل سیستم شده است.

## ۳. لایه‌ی Django — مسیرها و وظایف

**URLها (`config/urls.py`):** صفحه‌ی اصلی روی `''` با کوئری `?page=` (۱۲ مقدار در `PAGES`)، و APIها: `chat`، `model-status`، `model-settings`، `kb-settings`، `kb/resources` (+`update/reprocess/delete` با UUID)، `kb/upload`، `kb/rebuild-index`، `kb/search`، `kb/logs`، `kb/packs`، `api/deputy/admin/`، بستن صریح `resources/**`، و `admin/`.

**`main/views.py` سه نقش قاطی دارد:**
1. رندر صفحه: `index()` بر اساس `?page=` یکی از سه مسیر را می‌رود (fast-aq با POSTهایش، deputy با پل Rust، و حالت عادی با کوئری‌های Django روی منابع/لاگ‌ها/پاسخ‌ها).
2. پروکسی به Rust: بیشتر APIها فقط بدنه را می‌گیرند و با `_rust_kb_proxy` (timeout ــ ۶۰۰ ثانیه!) به core پاس می‌دهند؛ آپلود multipart را دستی می‌سازد و فایل‌ها را یکی‌یکی فوروارد می‌کند.
3. منطق باقی‌مانده‌ی Django: ثبت `AnswerRecord` بعد از چت؛ ویرایش متادیتای کتاب (غیر از toggle) و ساخت packها هنوز روی مدل‌های Django انجام می‌شوند ــ منشأ باگ‌های بخش ۶.

**صفحه‌ها (`?page=`):** واقعی و دارای بخش اختصاصی: messages، knowledge-base، model-panel، fast-aq، (صفحه‌ی) fast-knowledge و aq-log روی داده‌های Django، events، deputy. **placeholder** (می‌افتند روی شاخه‌ی `else` قالب و فقط عنوان نشان می‌دهند): bot-panel، users، permissions، settings.

## ۴. فرانت‌اند

- یک قالب (`templates/index.html`) + یک فایل JS (`static/js/app.js`) برای هر ۱۲ صفحه؛ سوییچ صفحه سمت سرور با `active_page` است، داده‌ی زنده (منابع، لاگ، وضعیت مدل) با `fetch` و polling شش‌ثانیه‌ای از APIها می‌آید.
- CSRF با هدر `X-CSRFToken` ارسال می‌شود؛ رندر داده‌ی کاربر عمدتاً با `textContent` است (نقطه‌ی قوت).
- صفحه‌ی Deputy قالب جدای `templates/deputy/index.html` دارد ولی از همان `index.html` include می‌شود و فرم‌های POSTـش به پل `deputy_views` می‌رسند.

## ۵. داده — یک MySQL، دو اسکیما

دیتابیس `madar` روی یک سرور MySQL واحد است، ولی دو مالک اسکیما دارد:

| مالک | جدول‌ها | مدیریت |
|---|---|---|
| Django (`main_models` + auth/admin/sessions) | `KnowledgeBaseSettings`، `Resource`، `KnowledgeChunk`، `KnowledgePack`، `AnswerRecord`، `KnowledgeLog` | migration ــ های `main/migrations/0001..0004` |
| Rust (`mysql.rs`، ثابت `SCHEMA`) | `knowledge_books/chapters/sections/chunks/vectors/indexes/settings/processing_logs`، `fast_aq_entries/vectors/duplicate_keys`، `benchmark_runs`، `model_registry(+gate)`، و ۶ جدول `deputy_*` (کالیبراسیون/تجربه/مهارت/حسابرسی/کشف بین‌کتابی) | اجرای مستقیم DDL در هر استارت (`init_schema`)؛ migration واقعی ندارد |

فایل‌های روی دیسک (gitignore شده، در ریپو نیستند): `resources/originals/<uuid>-<name>` (اصل فایل)، `resources/extracted/<id>.json`، `resources/processed/<id>.json` و `.../index.{json,jsonl}` (خروجی لایه‌ی قدیمی پایتون)، `resources/indexes/<id>.index` + سایدکارهای `.dim/.ids/.kind` و `global.index/global.count` (خروجی Rust/FAISS)، `model_core/settings.json` (تنظیمات مدل، جنریت‌شونده)، `models/*.gguf` (خارجی)، `.run/*.pid|*.log` (اجرا).

## ۶. دو پیاده‌سازی موازی KB — مهم‌ترین بدهی ساختاری

| | لایه‌ی پایتون (قدیمی) | لایه‌ی Rust (فعلی) |
|---|---|---|
| فایل‌ها | `main/kb.py` (۸۷۲ خط) | `pipeline.rs` + `document.rs` + `chunking.rs` + `embedding.rs` + `mysql.rs` + `faiss.rs` |
| استخراج | pypdf، خواندن دستی DOCX با XML | lopdf، zip + quick-xml |
| جست‌وجوی واژگانی | جدول مجازی **FTS5 ــ مخصوص SQLite** | MySQL FULLTEXT |
| امبدینگ پیش‌فرض | hash ــ ۱۲۸ بعدی در پایتون | hash ــ BLAKE2b ــ ۱۲۸ بعدی در Rust (با فرمول متفاوت!) |
| وضعیت در اجرا | از `views.py` تقریباً هیچ‌جا صدا زده نمی‌شود؛ فقط `log_event/invalidate/refresh_fts/rebuild` در چند مسیر باقی مانده و تست‌های قدیمی | مسیر اصلی آپلود/جست‌وجو/حذف/تنظیمات |

این دو لایه در جزئیات (استاپ‌ورد، توکنایایزر، بیت علامت هش) با هم فرق دارند، پس بردارهایشان قابل جایگزینی نیست؛ و لایه‌ی پایتون با کانفیگ MySQL فعلی ــ عملاً به‌خاطر FTS5 ــ قابل اجرا نیست.

## ۷. هسته‌ی Rust — چه چیزی واقعاً در مسیر اجراست

**مسیر عملیاتی (از `main.rs:route` و `route_chat` صدا زده می‌شود):**
- سرور و پروتکل: `http.rs` (خواندن ریکوئست، multipart، پاسخ با CORS باز) + `json.rs` (پارسر دست‌ساز).
- چرخه‌ی مدل: استارت/توقف `llama-server` چت و امبدینگ، health-check، فراخوانی `/v1/chat/completions` و `/v1/embeddings` در `main.rs`.
- مسیر چت: `kernel::select` (contracts/planner) ← رد سیاست‌های خارجی؛ `kernel::scheduler::admit_chat` (ظرفیت هم‌روندی)؛ `kernel::residency` (lease ــ انحصار generation/embedding)؛ بازیابی از `pipeline`؛ `kernel::context::assemble_bounded` (قطع context در بودجه)؛ `kernel::evidence::identity` (هش شواهد)؛ `kernel::observe_evidence` → `scace::assess` (فقط شمارنده/تله‌متری)؛ در نهایت `output_validation::verify` (دروازه‌ی verifier ــ نگاه کنید به ریویو).
- Fast A&Q: `fast_aq_exact` (کش دقیق) + `fast_aq_index` (ایندکس resident، اختیاری و فقط با env روشن می‌شود) + `fast_aq_snapshot` (در lib).
- Deputy: روت‌های loopback ــ توکن‌دار در `http.rs` ← `deputy/mod.rs` و `deputy/typed_synthesis.rs` ← زیرمجموعه‌هایی از `kernel/evidence` (`live_snapshot`، `typed_synthesis`، `experience_distillation`، `skill_synthesis`، `identity`).
- KB: `pipeline` + `mysql` + `faiss` (لفاف FFI؛ فقط FlatL2 و HNSW از طریق factory) + `retrieval` (ترکیب RRF هیبرید).
- بنچمارک: `benchmark_manager` (مسیر `POST /fast-aq/benchmarks` با توکن ادمین).

**بخش آزمایشی/مرجع (در مسیر چت نیست؛ عمدتاً تست، بنچ و `status_json`):**
بیشتر `kernel/evidence/` ــ حدود ۶۰ فایل: گراف شواهد (`graph`, `numeric_graph`, CSRها)، کالیبراسیون (`calibrated_selector`, `offline/residual_calibration`, بنچ‌های holdout)، حسابداری منابع/حافظه، persistence ــ نوع‌دار (NodeId/Edge/LogicalKey/dependency_gate و…)، و `kernel/scace` (ccvce/cisc ــ فقط assessment و شمارنده). خود مستندات پروژه از «۶۷ dead-code warning» و «semantic_classifier_ready: false» می‌گویند؛ این بخش را باید **آزمایشگاه** دانست نه زیرساخت تولید.

## ۸. زیرسیستم آموزش و تکامل مدل (Madar-LLM v2) — جدا از حلقه‌ی اجرا

سه تکه دارد و هیچ‌کدام به سرور زنده وصل نیستند:
1. `model_evolution.rs` (۱۶۸ خط، منطق خالص + تست): گیت بیکاری GPU، ساخت/اعتبارسنجی تگ `madar-vNNN-YYYYMMDD`، ترکیب زبانی برابر، تابع promote/rollback، و توابع split/dedup دیتاست.
2. توابع DB در `mysql.rs`: `register_model_version`، `record_model_evaluation`، `promote_or_rollback_model_version` و `export_*_dataset` ــ **فقط از تست‌ها صدا زده می‌شوند** (در `main.rs` هیچ route ــ ای برایشان نیست).
3. `model_evolution/` روی دیسک: دو قالب YAML (شبانه LoRA و هفتگی full، مطابق RULE-MADAR-LLM-V2-001) و دو اسکریپت `train_idle` که executableهای train/convert/evaluate را از اپراتور می‌گیرند ــ خودشان آموزشی اجرا نمی‌کنند.

پس OPT-16.1 (رجیستری) و OPT-16.2 (استخراج دیتاست + قالب‌ها) زیرساخت‌شان در کد هست، ولی **OPT-16.3 (اتصال به هسته و پنل وب) انجام نشده** و هیچ مدل `madar-v*` ــ ای تا امروز ساخته نشده است. مدل جاری چت همچنان فایل محلی `Qwen_Qwen3-1.7B` است.

## ۹. مستندات و تست‌ها

- `docs/architecture/`: دوازده سند ARCH ــ؛ فقط `ARCH-UEGDI-001-PERSISTENT-GRAPH.md` (۵۴۶ خط) و `...-GRAPH.md` مفصل‌اند، بقیه عمدتاً stub ــ های چندخطیِ OPTهای تاریخی‌اند (و در OPT-16.1 هنوز نسبت زبان قدیمی ۵۰/۳۵/۱۵ را نوشته‌اند).
- `docs/rules/`: یازده RULE ــ؛ قانون حاکم جدید پروژه `RULE-MADAR-LLM-V2-001.md` است که در همین نشست از دستور مالک ثبت شد.
- `doc/`: معماری قدیمی KB (پایتونی/FTS5 ــ امروزه منسوخ نسبت به کد)، لاگ عملیات تاریخی، دو اسکریپت آزمایش کالیبراسیون، سه عکس مرجع UI.
- تست‌ها: پایتون ۳ فایل (فقط deputy و runtime سالم‌اند — نگاه کنید به `CODE-REVIEW.md`)، Rust ده‌ها تست یونیت درون ماژول‌ها (بدون toolchain ــ ویندوزی در این محیط قابل اجرا نبودند)، و ۹ باینری بنچ در `src/bin/`.

## ۱۰. متغیرهای محیطی و پورت‌ها

| دسته | متغیرها / مقادیر |
|---|---|
| دیتابیس | `MADAR_DB_PASSWORD` (اجباری)، `MADAR_DB_USER/HOST/PORT/NAME` (پیش‌فرض root/127.0.0.1/3306/madar) |
| اتصال Django↔Core | `MADAR_CORE_URL` (پیش‌فرض `127.0.0.1:8095`) |
| ادمین | `MADAR_DEPUTY_ADMIN_TOKEN`، `MADAR_FAST_AQ_ADMIN_TOKEN`، `MADAR_EVOLUTION_ADMIN_TOKEN` (هر سه ≥۳۲ کاراکتر وقتی لازم‌اند) |
| چت/وريفاير | `MADAR_OUTPUT_VERIFIER_ADDR` (اگر خالی بماند همه‌ی پاسخ‌ها refuse می‌شوند) |
| Fast A&Q معنایی | `MADAR_FAST_AQ_SEMANTIC=1`، `MADAR_FAST_AQ_EMBEDDING_MODEL/VERSION`، `MADAR_FAST_AQ_SNAPSHOT_DIR` |
| بنچ‌ها | `MADAR_BENCH_{NODES,SHAPE,QUICK,KIND,CSR_MODE,REGISTRY}` |
| Django | `DJANGO_SECRET_KEY` (fallback ناامن)، `DJANGO_DEBUG` (پیش‌فرض روشن)، `DJANGO_ALLOWED_HOSTS` |
| پورت‌ها | Django ‏8000، هسته‌ی Rust ‏8095، llama چت 8093، llama امبدینگ 8094 (=8093+1)، MySQL ‏3306 |

## ۱۱. جمع‌بندی بدهی‌های ساختاری (ارجاع به CODE-REVIEW.md)

1. دو مالک برای هر مفهوم داده (Django/Rust) و دو پیاده‌سازی KB ــ پاشنه‌ی آشیل فعلی.
2. `main.rs` به‌عنوان god-module + سرور/JSON دست‌ساز به‌جای فریم‌ورک.
3. بخش آزمایشی بزرگ `kernel/evidence` در همان باینری تولید و بدون feature-flag.
4. زیرسیستم آموزش (OPT-16) کامل ولی **بی‌اتصال** به محصول زنده.
5. نبود CI، نبود فایل وابستگی پایتون، وابستگی مطلق به یک ماشین ویندوزی خاص.
6. مستندات معماری قدیمی (FTS5/پایتونی و نسبت زبان قبلی) که با کد فعلی نمی‌خوانند.

## ۱۲. الحاقیه‌ی اجرایی (2026-12-25)

بند ۸ بالا snapshot زمان تطبیق بود. قدم‌های ۱ تا ۵ در کد اعمال شده‌اند (جزئیات: `docs/rules/RULE-MADAR-LLM-V2-001.md` بخش ۸ و `docs/MADAR-LLM-V2-CORE-GAP-REVIEW.md` بخش ۱۰):

- هسته: گیت بیکاری با ورودی واقعی scheduler/GPU/KV، رجیستری per-track با راستی‌آزمایی آرتیفکت، خروجی جریانی گروهی دیتاست با `dataset_info.json`، و route فقط‌خواندنی `POST /model-evolution/status` (توکن‌دار).
- Django/وب: پروکسی staff-only ‏`/api/model-evolution/status/` و تب «Model Evolution» در Model Panel — فقط وضعیت، بدون ارتقا یا سوییچ مدل چت.
- `model_evolution/scripts/`: ‏`run_training.py`، `convert_gguf.py`، `evaluate.py` و قرارداد کامل در `model_evolution/README.md`.

همچنان صادقانه: هیچ مدل/آرتیفکت `madar-v*`ای ساخته نشده، محتوای eval ثابت ۵۰+۲۰ هنوز در ریپو نیست، زمان‌بند سیستم‌عامل و job پس‌زمینه نصب نشده‌اند، و کامپایل Rust/تست زنده‌ی MySQL به ماشین مقصد موکول‌اند (toolchain در sandbox نبود).

## ۱۳. الحاقیه‌ی سند مادر (2026-12-25)

سند جامع مالک (۶۲ بخش) با نام `docs/MADAR-INTELLIGENCE-MASTER-PLAN.md` به‌عنوان طرح مادر/اولیه‌ی پروژه ثبت شد و مرجع هویت، اهداف، معماری‌ها و قوانین کلان است؛ این سند ساختار و وضعیت کد را توصیف می‌کند و در صورت تعارض وضعیت، بخش‌های ۸ و ۱۲ (و توضیحات کد) ملاک «واقعیت پیاده‌سازی» و RULE-MADAR-LLM-V2-001 بخش ۹ ملاک سلسله‌مراتب اسناد است.

نگاشت سریع سند مادر به کد امروز: لایه‌های §۸ سند مادر روی Django (رابط/کنترل) و هسته Rust (معاون، بازیابی، گراف، منابع، مدل) سوارند؛ جداول §۵۳ تا §۵۵ با اسکیمای جاری منطبق‌اند با این بسط که `model_registry` ستون‌های یکپارچگی آرتیفکت و امتیاز هر زبان را هم دارد و `fast_aq_entries` ستون `reasoning_path` گرفته است. موارد باقی‌مانده‌ی صریح سند مادر (§۶۰) — از جمله تنظیم نسبت زبان‌ها از وب‌سایت، gate مستقل هر زبان در ارتقا، نمونه‌برداری بر اساس نسبت هدف هدف، رزرو/زمان‌بندی/تعلیق واقعی آموزش و اجراهای واقعی آموزش روی سخت‌افزار — همچنان بازند و در بخش ۸/۱۲ چیزی به‌عنوان تکمیل‌شده‌ی آن‌ها ادعا نشده است.

## ۱۴. الحاقیه‌ی هسته/معاون/آموزش (2026-12-25)

- هسته Rust: `POST /model-evolution/settings` (تنظیم نسبت زبان هر track، توکن‌دار و اعتبارسنجی‌شده)؛ `plan_targeted_split` + `export_stats.json` در export؛ گیت ارتقای هرزبان در `promote_or_rollback_model_version`؛ KVهای جدید `evolution.<track>.lang_*_ppm` و `evolution.<track>.export_seq`.
- Django: روت `api/model-evolution/settings/` + ویو staff-only؛ فرم «Target language mix per track» در تب Model Evolution؛ ۳ تست جدید (مجموع تست‌های این مجموعه: ۱۳ سبز).
- آموزش: `run_training.py` گیت idle هسته را خودش اعمال می‌کند (fail-closed)، track را با `dataset_info.json` تطبیق می‌دهد و `export_stats.json` را در manifest می‌آورد؛ README آموزش به‌روز شد.
- وضعیت اعتبارسنجی: کامپایل Rust و تست live MySQL همچنان روی ماشین هدف pending است (sandbox فاقد cargo است).

## ۱۵. الحاقیه‌ی کنترل وب تنظیمات (2026-12-25)

- هسته Rust: `POST /deputy/settings` (Bearer توکن معاون، loopback) + `settings_json(db)` خواننده‌ی KVهای `deputy.*`؛ `POST /model-evolution/settings` اکنون اسکالرها (`evolution.enabled/min_idle_secs/max_gpu_mem_used_mb/nightly_lora_*/…_min_samples/weekly_interval_secs/safetensors_dir/gguf_dir/base_model`) را هم می‌پذیرد (`set_evolution_settings`).
- Django: bounds تکمیلی مدل (`llama_port/core_port/threads/ctx_size`)، ویو تکامل با اعتبارسنجی اسکالرها، و شاخه‌ی `update_settings` در `deputy_admin`.
- وب: فیلدهای core host/port و ctx در فرم مدل؛ چهار فیلد KB (`embedding_model_id/version/batch_size/index_kind`)؛ فرم «Evolution gate & training settings» در تب تکامل؛ فرم ویرایش ۷ فلگ معاون در صفحه‌ی Deputy.
- تست‌ها: ۱۷ تست سبز؛ کامپایل Rust/live MySQL pending.
