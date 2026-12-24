# MADAR — Knowledge Base Architecture (معماری مستقل بخش دانش)

> این سند به‌صورت مستقل ساختار دیتابیس، توابع، الگوریتم‌ها، تنظیمات و ارتباطات Knowledge Base را مستند می‌کند.
> پیاده‌سازی فعلی با معماری موجود Django + Rust core سازگار است و از وابستگی‌های خارجی سنگین (PostgreSQL/pgvector، Docling، مدل embedding جداگانه) صرف‌نظر کرده است؛ مسیر ارتقا در انتهای سند توضیح داده شده است.

---

## ۱. اهداف و اصول

1. **پشتوانه علمی اجباری (Grounding):** مدل در Messages تنها قطعات بازیابی‌شده از Knowledge Base را به‌عنوان سند دریافت می‌کند و موظف است در نبود شواهد کافی، نبود اطلاعات را اعلام کند. ارسال کل کتاب‌ها به مدل انجام نمی‌شود.
2. **حفظ فایل اصلی بدون تغییر:** فایل آپلودشده در `resources/originals/` با نام یکتا ذخیره می‌شود؛ هم‌نامی دو فایل هرگز باعث بازنویسی نمی‌شود.
3. **دسترسی خصوصی:** مسیر `/resources/...` در `config/urls.py` صریحاً `404` برمی‌گرداند و `.gitignore` محتوای آپلودشده را از کنترل نسخه خارج می‌کند (فقط `.gitkeep` نگه داشته می‌شود).
4. **تنظیمات متمرکز در DB:** تمام تنظیمات فنی پردازش در جدول `KnowledgeBaseSettings` ذخیره شده و تنها از طریق تب **Knowledge Base Settings** در Model Panel ویرایش می‌شوند. صفحه اصلی Knowledge Base صرفاً مدیریت، آپلود، دسته‌بندی و وضعیت است.
5. **ردیابی اعتبار (Validity):** با ویرایش، غیرفعال‌سازی یا حذف منبع، پاسخ‌ها و بسته‌های دانش وابسته (`AnswerRecord`, `KnowledgePack`) به وضعیت `stale` («نیاز به بازبینی») تغییر می‌یابند و در `KnowledgeLog` ثبت می‌شوند.

---

## ۲. ساختار فایل‌سیستم (`resources/`)

```
D:\Project\Madar\resources\
├── originals\   # فایل اصلی بدون تغییر، با پیشوند token یکتا: <token>-<safe-name><ext>
├── extracted\   # <resource-uuid>.json : متن ساختاریافته + pages + sections (chapter/heading/page)
└── processed\   # <resource-uuid>.json : قطعات + بردارها + مشخصات منبع + snapshot تنظیمات
                 # index.json یا index.jsonl : ایندکس یکپارچه قطعات فعال/ایندکس‌شده
```

- پوشه‌ها توسط `MainConfig.ready()` → `kb.ensure_resource_dirs()` به‌طور خودکار ساخته می‌شوند.
- `kb.safe_original_path()` از نام فایل فقط کاراکترهای امن می‌سازد و با `uuid4().hex[:12]` و شمارندهٔ تکرار، برخورد نام را ناممکن می‌کند.
- `kb.resolve_resource_path()` هر مسیر ذخیره‌شده را بررسی می‌کند که خارج از `resources/` نباشد (جلوگیری از path traversal).

---

## ۳. ساختار دیتابیس (`main/models.py`)

| مدل | وظیفه | فیلدهای کلیدی |
|---|---|---|
| `KnowledgeBaseSettings` (singleton `pk=1`) | تنظیمات فنی KB | `embedding_model`, `embedding_model_path`, `chunk_size`, `chunk_overlap`, `top_k`, `min_score`, `search_method`, `rerank_enabled`, `rerank_model`, `max_workers`, `background_processing`, `max_file_size_mb`, `auto_index_on_upload`, `rebuild_index_on_settings_change`, `index_format`, `index_version`, `last_index_rebuilt_at` |
| `Resource` | متادیتای هر منبع | `id` (UUID)، `title`, `author`, `language`, `subject`, `edition`, `category`, `is_active`, `original_filename`, `relative_path`, `extracted_path`, `processed_path`, `file_size`, `mime_type`, `status`, `error_message`, `chunk_count`, `page_count`, `chapter_count`, `index_version`, `indexed_at` |
| `KnowledgeChunk` | قطعهٔ معنادار + بردار | `resource` (FK)، `chunk_index`, `page_number`, `chapter`, `heading`, `text`, `embedding` (BinaryField float32)، `token_count` |
| `KnowledgePack` | بستهٔ دانش وابسته به چند منبع | `name`, `resource_ids` (JSON)، `status` (`valid`/`stale`) |
| `AnswerRecord` | پاسخ مدل + منابع استفاده‌شده | `question`, `answer`, `source_resource_ids` (JSON)، `status` (`valid`/`stale`/`no-source`) |
| `KnowledgeLog` | گزارش رویدادها | `action`, `resource_id`, `message`, `created_at` |
| `kb_chunk_fts` (SQLite FTS5 virtual table) | ایندکس واژگانی (tokenize=`unicode61`) | `text, title, author, chapter, heading, chunk_id UNINDEXED, resource_id UNINDEXED, page_number UNINDEXED` |

وضعیت‌های پردازش `Resource.status`:
`uploaded → extracting → extracted → processing → indexed` (یا `failed` با `error_message`).

---

## ۴. الگوریتم پردازش (`main/kb.py`)

### ۴.۱ استخراج ساختاریافته (`extract_structured`)
- **TXT/MD/CSV/JSON/XML/HTML و غیره:** تشخیص encoding (`utf-8-sig`, `utf-8`, `cp1252`)، جداسازی صفحات با `\f` (Form Feed) و حذف تگ‌های HTML ساده.
- **PDF (`pypdf`):** استخراج متن به ازای هر صفحه؛ حفظ شماره صفحه، عنوان فصل و سرفصل با الگوهای `Chapter N`، `فصل N`، `بخش N`، `1.1 Title`، `# Markdown`.
- **DOCX (stdlib `zipfile` + XML):** خواندن `word/document.xml`، تشخیص سبک‌های `Heading1`/`Title`/`Heading2` و شکستن صریح صفحه (`<w:br w:type="page"/>`).
- خروجی: `text`, `pages[]`, `sections[]` (هر section دارای `page`, `chapter`, `heading`, `text`), `page_count`, `chapter_count`.

### ۴.۲ تقسیم‌بندی (`build_chunks`)
- پاراگرام‌محور و ساختارآگاه: مرزهای section/صفحه/پاراگرام حفظ می‌شوند و متادیتای `chapter` و `heading` به هر قطعه منتقل می‌شود.
- پاراگرام‌های بلندتر از `chunk_size` با `_split_long_text()` و هم‌پوشانی `chunk_overlap` بر اساس مرز کلمه تقسیم می‌شوند.
- هم‌پوشانی بین قطعات مجاور از انتهای قطعهٔ قبلی با رعایت مرز کلمه اضافه می‌شود تا اطلاعات مرز از دست نرود.

### ۴.۳ Embedding (`embed_text`)
- `local-hash-embed` (پیش‌فرض، کاملاً آفلاین): بردار ۱۲۸بعدی تعیین‌تعدادی از توکن‌های نرمال‌شده با `blake2b` + وزن `1 + log(tf)` و نرمال‌سازی L2. برای فارسی، عربی و انگلیسی کار می‌کند.
- `llama-server-embed` / `custom-gguf-embed`: Django **فقط** به `POST /embed` در Rust core درخواست می‌فرستد؛ Rust یک `llama-server` اختصاصی با `--embeddings` (روی پورت `llama_port + 1`) را با مسیر مدل تعیین‌شده در `Embedding model path` مدیریت می‌کند و `/v1/embeddings` را فراخوانی می‌نماید. هیچ تماس مستقیم Python با llama-server وجود ندارد.

### ۴.۴ ایندکس‌گذاری
- `KnowledgeChunk` (DB)، `kb_chunk_fts` (FTS5 برای جستجوی واژگانی سریع) و `resources/processed/index.json` یا `index.jsonl` (خروجی قابل مصرف توسط Fast Knowledge / سایر بخش‌ها).
- `rebuild_index()` فقط منابع `is_active=True` و `status='indexed'` را وارد ایندکس می‌کند، `index_version` را افزایش می‌دهد و در `KnowledgeLog` ثبت می‌کند.

### ۴.۵ بازیابی (`search_knowledge`)
- **Score واژگانی (`_fts_search`):** FTS5 `OR MATCH` نامزدها را بر اساس BM25 برمی‌گزیند؛ سپس امتیاز مستقل از حجم کورپوس با «پوشش وزن‌دار IDF» محاسبه می‌شود:
  `weighted_coverage = Σ idf(t) for t ∈ (q ∩ c) / Σ idf(t) for t ∈ q`،
  `lexical = weighted_coverage × (0.7 + 0.3 × bm25_rank_bonus)`.
  stopwordهای رایچ انگلیسی/فارسی حذف می‌شوند تا پرسش‌های بیرون‌از‌حوزه امتیاز نگیرند.
- **Score معنایی:** شباهت کسینوسی بردار پرسش با ماتریس بردارهای قطعات (NumPy).
- **ترکیب:**
  - `keyword`: `lexical`
  - `vector`: `cosine`
  - `hybrid`: `0.55 × lexical + 0.45 × cosine`
- **Reranking (`lexical`):** در صورت فعال بودن، امتیاز با پوشش توکن پرسش تقویت می‌شود (`× (1 + 0.25 × coverage)`).
- فیلتر `score >= min_score`، مرتب‌سازی نزولی و برش به `top_k`. خروجی شامل `title`, `author`, `language`, `subject`, `edition`, `category`, `page_number`, `chapter`, `heading`, `text`, `score` است.

---

## ۵. تنظیمات و تعیین مقادیر پیش‌فرض با آزمایش عملی

مقادیر پیش‌فرض حدسی نیستند؛ با دو اسکریپت آزمایشی روی کورپوس مصنوعی علمی (۱۲ سند انگلیسی/فارسی، ۳ فصل در هر سند، ۱۲ پرسش داخل حوزه و ۸ پرسش بیرون از حوزه) اندازه‌گیری شدند:

- `doc/kb-defaults-experiment.py`: مقایسهٔ First-stage retrieval و تنظیم آستانه.
- `doc/kb-calibration.py`: آزمایش **کل مسیر واقعی MADAR** شامل FTS5، embedding، hybrid و rerank با پایگاه دادهٔ موقت.

نتیجهٔ نهایی (`doc/kb-calibration.py`):

| Chunk size | Overlap | Method | Rerank | Recall@6 | MRR | رد پرسش بیرون‌از‌حوزه | میانگین تأخیر |
|---:|---:|---|---|---:|---:|---:|---:|
| **900** | **150** | **hybrid** | **True** | **1.000** | **0.475** | **100%** | **~4.7 ms** |

سویپ آستانه برای این پیکربندی: `min_score=0.15` بالاترین تعادل را داد (Recall 100%، رد 100%). بنابراین پیش‌فرض‌های DB:

| تنظیم | مقدار | دلیل |
|---|---|---|
| `embedding_model` | `local-hash-embed` | آفلاین، بدون سرویس اضافی، پشتیبانی فارسی/انگلیسی |
| `chunk_size` | 900 | بالاترین Recall@6 در آزمایش |
| `chunk_overlap` | 150 (~17%) | جلوگیری از گم‌شدن معنا در مرز قطعات |
| `top_k` | 6 | پوشش کافی بدون پر کردن context مدل 1.7B |
| `min_score` | 0.15 | 100% رد پرسش‌های بی‌ربط با حفظ 100% Recall |
| `search_method` | `hybrid` | ترکیب تطابق واژه و شباهت معنایی |
| `rerank_enabled` | `True` (`lexical`) | MRR بهتر نسبت به hybrid ساده |
| `max_workers` | 3 | متعادل با CPU محلی هنگام پردازش هم‌زمان کتاب‌ها |
| `max_file_size_mb` | 100 | سقف ایمن برای کتاب‌های علمی PDF/DOCX |
| `background_processing` | `True` | آپلود چندکتابه بدون مسدود کردن UI |
| `index_format` | `json` | خواندن ساده و بازسازی سریع (`jsonl` نیز پشتیبانی می‌شود) |

---

## ۶. ارتباط با مدل و سایر بخش‌ها

### ۶.۱ قانون معماری: هر آنچه به مدل مربوط است در Rust (`model_core/`)
به دستور کاربر، **تمام منطق مربوط به مدل صرفاً در Rust پیاده‌سازی شده است**؛ Django فقط داده (سؤال و قطعات بازیابی‌شده) را به Rust core می‌فرستد و پاسخ را در DB/UI ثبت می‌کند:

| مسئولیت | محل پیاده‌سازی |
|---|---|
| ساخت متن context شماره‌گذاری‌شده `[i] Title (chapter, heading, p.N)` | Rust `build_context()` |
| قوانین Grounding در system prompt و ارجاع `[i]` | Rust `call_llama_chat()` |
| امتناع قطعی در نبود شواهد (`refusal: true`) بدون فراخوانی مدل | Rust `POST /chat` |
| فراخوانی `/v1/chat/completions` و `/v1/embeddings` | Rust `http_json_request_at()` |
| راه‌اندازی/توقف `llama-server` گفتگو و سرور اختصاصی Embedding | Rust `ensure_llama_running()` / `ensure_embed_running()` |
| خواندن/نوشتن تنظیمات مدل (`model_core/settings.json`) | Rust `GET/POST /settings` |
| تجزیهٔ JSON درخواست/پاسخ مدل (Unicode/فارسی، surrogate، خطاهای تو در تو) | Rust `JsonParser` (stdlib، بدون crate خارجی) |

`POST /api/chat/` (Django):
1. `kb.search_knowledge(message, kb_settings)` را اجرا می‌کند (فقط قطعات مرتبط، نه کل کتاب‌ها).
2. سؤال و آرایهٔ `sources` (شامل `text` و مشخصات منبع) را همراه `grounded: true` به `POST /chat` در Rust core می‌فرستد؛ نه متن prompt می‌سازد و نه تصمیم امتناع را در Python می‌گیرد.
3. Rust متن `[1] ...` را می‌سازد. **اگر هیچ قطعه‌ای بالای `min_score` یافت نشده باشد (`sources: []`)، Rust بدون فراخوانی llama-server پاسخ قطعی «There is not enough information in the Knowledge Base to answer this question.» را با `refusal: true` برمی‌گرداند.**
4. در صورت وجود شواهد، Rust قوانین Grounding را به system prompt اضافه می‌کند: *فقط از قطعات ارائه‌شده استفاده کن، به `[i]` ارجاع بده، و اگر شواهد کافی نبود صریحاً اعلام کن در Knowledge Base اطلاعات کافی وجود ندارد.*
5. Django پاسخ و پرچم `refusal` را دریافت می‌کند، `AnswerRecord` را با وضعیت `valid`/`no-source` ثبت می‌نماید و پاسخ + `sources` + آمار بازیابی را به UI برمی‌گرداند.

پایانه‌های Rust core (`http://127.0.0.1:8095`):
```
GET  /health                  # وضعیت مدل/llama_ready + model_boundary="rust"
GET/POST /settings            # تنظیمات مدل (فایل model_core/settings.json)
POST /chat                    # {message, sources[], grounded} -> {reply, refusal, grounded, sources}
POST /embed                   # {model, input} -> {embedding, vectors} (سرور Embedding اختصاصی)
```

### ۶.۲ اتصالات بخش‌های دیگر
| بخش | نقطهٔ اتصال | توضیح |
|---|---|---|
| Fast A&Q | `/api/kb/search/` | بازیابی مستقیم قطعات (Fast Knowledge) با تنظیمات فعلی DB |
| Fast Knowledge | `kb.load_index_chunks()` + `resources/processed/index.json(l)` | خروجی ایندکس قابل خواندن توسط سرویس‌های دانش |
| Model Core | `/api/model-settings/` ← `model_core/settings.json` | تنظیمات مدل/llama-server در Rust؛ تنظیمات KB جداگانه در DB |
| Indexing | `kb.rebuild_index()`, `/api/kb/rebuild-index/` | بازسازی ایندکس FTS5 + فایل ایندکس، با نسخه‌گذاری |
| Logs & Validity | `KnowledgeLog`, `AnswerRecord`, `KnowledgePack`, `/api/kb/logs/` | ثبت رویدادها و علامت‌گذاری وابستگان پس از تغییر/حذف منبع |

### ۶.۳ APIها
```
GET/POST /api/kb-settings/                       # خواندن/ویرایش تنظیمات فنی (DB)
GET      /api/kb/resources/                      # فهرست منابع + وضعیت ایندکس + اعتبار
POST     /api/kb/upload/                         # آپلود تکی/چندگانه + پردازش خودکار
POST     /api/kb/resources/<uuid>/update/        # ویرایش متادیتا، دسته، فعال/غیرفعال
POST     /api/kb/resources/<uuid>/reprocess/     # استخراج/ایندکس مجدد
POST     /api/kb/resources/<uuid>/delete/        # حذف فایل‌ها، DB، FTS5 و بازسازی ایندکس
POST     /api/kb/rebuild-index/                  # بازسازی دستی ایندکس
POST     /api/kb/search/                         # جستجوی متنی/معنایی/ترکیبی
GET      /api/kb/logs/                           # گزارش رویدادها
GET/POST /api/kb/packs/                          # بسته‌های دانش وابسته به منابع
GET      /resources/<path>                       # همیشه 404 (دسترسی عمومی ممنوع)
```

### ۶.۴ بردار‌سازی و جستجوی معنایی (Step 9 — کاملاً در Rust)

طبق شرط الزامی کاربر، تمام منطق بردار‌سازی و جستجوی معنایی در `model_core/` (Rust) پیاده شده است؛ Django برای ذخیره/جستجوی بردار استفاده نمی‌کند.

- **ذخیره canoncial:** MySQL دیتابیس `madar` (مرجع اصلی) با جدول‌ها:
  `knowledge_books`, `knowledge_chapters`, `knowledge_sections`, `knowledge_chunks`,
  `knowledge_vectors` (ستون `vector` از نوع `LONGBLOB` همراه `dim` و `dtype`)،
  `knowledge_indexes`, `knowledge_settings`, `knowledge_processing_logs`.
  کلید خارجی‌ها با `ON DELETE CASCADE`؛ حذف منبع ⇒ بردارها و ردیف‌های وابسته خودکار حذف می‌شوند.
- **نمایه FAISS:** `IndexFlatL2` (دقیق L2) در `src/faiss.rs`؛ `FaissStore::add` برای اضافه کردن بردار (float32، ردیف‌محور) با شناسه قطعه (chunk UUID); `FaissStore::search` برای k نزدیک‌ترین؛ `save`/`load` فایل `<id>.index` در `resources/indexes/` همراه sidecarهای `.dim` و `.ids`. تست‌های واحد `flat_l2_add_and_search` و `save_and_load_roundtrip` PASS.
- **ساخت FAISS از منبع:** `vendor/faiss-sys` (faiss-sys 0.7.0، ویژگی `static`، cmake) با BLAS/MKL غیرفعال و کتابخانه‌های استاب `vendor/blas/libblas.a` + `liblapack.a` (IndexFlatL2 در زمان اجرا BLAS فراخوانی نمی‌کند). لینک ثابت ⇒ فایل DLL در زمان اجرا نیاز نیست.
- **دسترسی MySQL:** `src/mysql.rs` از crate `mysql` (28) استفاده می‌کند؛ `Mysql::new()` از `MADAR_DB_PASSWORD` (و گزینه‌های `MADAR_DB_USER`/`MADAR_DB_HOST`/`MADAR_DB_PORT`/`MADAR_DB_NAME`) با رمزگذاری درصدی userinfo برای `mysql::Opts::from_url` استفاده می‌کند؛ هیچ رمزی در کد یا مستندات ذخیره نشده است; `init_schema()` تمام جداول knowledge_* را می‌سازد; CRUD تنظیمات، کتاب، قطعه+بردار و لاگ.
- **Processing:** هنگام آپلود کتاب، پس از استخراج و 채فر، هر قطعه توسط مدل Embeding (از طریق Rust `POST /embed` ⇒ llama-server اختصاصی `--embeddings`) به بردار تبدیل می‌شود و هم‌زمان در `knowledge_chunks`/`knowledge_vectors` (MySQL) و ایندکس FAISS ذخیره می‌شود. پردازش دسته‌ای و در پس‌زمینه (Worker) تا UI مسدود نشود.
- **جلوگیری از بازسازی تکراری:** فقط پرسش کاربر به بردار تبدیل و با بردارهای موجود مقایسه می‌شود; بازسازی بردارهای کتاب فقط در صورت تغییر متن/مدل Embeding/تنظیمات مؤثر بر chunking.

پایانه‌های Rust core (`http://127.0.0.1:8095`):
```
GET  /health                  # وضعیت مدل + model_boundary="rust"
GET/POST /settings            # تنظیمات مدل
POST /chat                    # {message, sources[], grounded} -> {reply, refusal, grounded, sources}
POST /embed                   # {model, input} -> {embedding, vectors} (سرور Embeding اختصاصی)
```

---

## ۷. آزمایش و اعتبارسنجی

`.\venv\Scripts\python.exe manage.py test main` — ۹ تست-self contained:
1..auto创建对象 پوشه‌ها، `.gitignore` و مقادیر پیش‌فرض تجربی
2. مسدود بودن تمام مسیرهای `/resources/...`
3. آپلود هم‌زمان چند فایل هم‌نام، عدم بازنویسی، حفظ محتوی فایل اصلی، وضعیت `indexed`، وجود فایل extracted/processed و بردارها
4. استخراج PDF و DOCX با حفظ صفحات، فصل‌ها و سرفصل‌ها
5. تأثیر تنظیمات DB بر تقسیم‌بندی، بازیابی، اعتبارسنجی و بازسازی ایندکس
6. روش‌های جستجو (`keyword`, `vector`, `hybrid`) و فیلتر `min_score`
7. Grounded chat: ارسال تنها قطعات بازیابی‌شده به Rust core و ثبت `AnswerRecord` / `no-source`
8. ویرایش، غیرفعال‌سازی، حذف، ابطال پاسخ‌ها و بسته‌های وابسته و ثبت `KnowledgeLog`
9. ساختار UI (تب Knowledge Base Settings در Model Panel و نبود تنظیمات فنی در صفحه KB)

### آزمایش زنده (End-to-End با مدل 1.7B و Django/Rust serviceها)
- `.\start.ps1 -Force` → `/health` با `llama_ready:true`، تمام صفحات `200` و `/resources/originals/anything.txt` → `404`.
- آپلود سند علمی نمونه → `uploaded → extracting → extracted → processing → indexed` با ۲ فصل، ۱ صفحه، ۲ قطعه و فایل‌های original/extracted/processed.
- `/api/kb/search/` → ۲ قطعه با امتیاز بالا؛ `/api/chat/` با سؤال مرتبط → «According to the Knowledge Base, the temperature of the solar corona is above one million kelvin [1].» با ۱ منبع.
- `/api/chat/` با سؤال بیرون از حوزه (فوتبال) → امتناع قطعی بدون فراخوانی مدل، `sources: []`.
- حذف منبع آزمایشی → حذف فایل‌ها و ردیف DB، بازسازی ایندکس، پاک‌ماندن پوشه‌ها فقط با `.gitkeep` و `index.json` خالی.

---

## ۸. منابع پیشنهادی و مسیر ارتقا

منابع ذکرشده توسط کاربر به‌عنوان گزینه‌های پیشنهادی بررسی شدند:
- **RAG (Lewis et al., 2020, arXiv:2005.11401):** الگوی بازیابی + استدلال در Messages پیاده‌سازی شد.
- **Docling:** برای کتاب‌های اسکن‌شده/جداول پیچیده، می‌تواند جایگزین `pypdf` + XML DOCX فعلی شود (نیاز به وابستگی سنگین و OCR).
- **BGE-M3:** وقتی مدل embedding چندزبانهٔ واقعی مورد نیاز باشد، از طریق `llama-server-embed` / `custom-gguf-embed` قابل فعال‌سازی است.
- **pgvector:** برای مقیاس ده‌ها هزار قطعه، انتقال از SQLite + FTS5 به PostgreSQL + pgvector (HNSW) توصیه می‌شود؛ ساختار `KnowledgeChunk.embedding` و APIها پایدار می‌مانند.

معماری فعلی با همین ابزارها ظرفیت صدها کتاب و هزاران سند متنی/PDF/DOCX را دارد؛ فایل اصلی جداست و بازیابی با FTS5 + ماتریس NumPy انجام می‌شود.
