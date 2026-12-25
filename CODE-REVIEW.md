# ریویوی کد — پروژه Madar / AI_Developer

- **تاریخ:** 2026-12-25
- **برنچ بررسی‌شده:** `arena/e3b4e182-ai-developer` (برابر با `main` در کامیت `6f5d6cb` — روی این برنچ هیچ تغییری نسبت به `main` وجود نداشت؛ پس کل ریپو بررسی شد، نه یک PR)
- **دامنه:** `config/` و `main/` (Django)، `model_core/src/` (Rust، به‌جز `vendor/` و `native/` که کد شخص ثالث‌اند)، `templates/`، `static/`، اسکریپت‌های `start/stop.ps1`، تست‌ها و مستندات.
- **روش:** مطالعه‌ی استاتیک خط‌به‌خط بخش‌های اصلی + اجرای واقعی تست‌های پایتون (بخش «راستی‌آزمایی» در انتها).

## حکم کلی

ایده‌ی معماری («Django فقط UI ــ Rust مالک مدل، بردار و پردازش سند») مشخص و از نظر مفهومی دفاع‌پذیر است و در چند نقطه (به‌خصوص Deputy bridge) بسیار خوب پیاده شده. اما مهاجرت ناتمام از پیاده‌سازی پایتون به Rust باعث **دو منبع حقیقت (dual source of truth)** شده و نتیجه‌اش این است که بخش‌هایی از محصول ــ از جمله ویرایش متادیتای کتاب و چت پیش‌فرض ــ در وضعیت فعلی کار نمی‌کنند. تست اصلی قرمز است، وابستگی‌ها تعریف نشده‌اند و لایه‌ی API عملاً بدون احراز هویت است.

**جمع‌بندی:** در وضعیت فعلی این یک **پروتوتایپ تحقیقاتی روی یک ماشین مشخص** است، نه نرم‌افزاری آماده‌ی تحویل. چهار ایراد بحرانی زیر باید قبل از هر استفاده‌ی واقعی حل شوند.

---

## 🔴 بحرانی (P0)

### ۱. تقریباً هیچ APIای احراز هویت ندارد — هم در Django هم در Rust

- در `main/views.py` هیچ‌یک از `api_chat` (خط ۲۰۷)، `api_model_settings` (۱۶۳)، `api_kb_settings` (۲۵۷)، `api_kb_upload` (۲۹۹)، `api_kb_delete` (۴۱۷)، `api_kb_reprocess` (۴۱۲) و بقیه چک `is_authenticated/is_staff` ندارند؛ فقط POSTهای داخل `index()` برای fast-aq (خط ۵۷) و صفحه‌ی deputy (خط ۱۰۰) staff را چک می‌کنند. صفحه‌های «Users / Permissions / Settings» در سایدبار صرفاً placeholder هستند و در `config/urls.py` اصلاً مسیر login/logout وجود ندارد (لاگین فقط از طریق `/admin/` ممکن است).
- در هسته‌ی Rust (`model_core/src/main.rs`، تابع `route`) هم به‌جز Deputy و چند endpoint مربوط به Fast-A&Q که توکن ≥۳۲ کاراکتری می‌خواهند، بقیه‌ی مسیرها (`/settings`, `/chat`, `/kb/upload`, `/kb/books/*/delete`, `/kb/settings`, `/kb/rebuild-index`, `/fast-aq/drafts`, `/fast-aq/entries`) **بدون هیچ احراز هویتی** هستند. پاسخ‌ها هم با `Access-Control-Allow-Origin: *` برمی‌گردند (`model_core/src/http.rs:41`).
- بدترین حالت: `POST /settings` می‌تواند `llama_server_exe` و `model_path` را عوض کند و هسته هنگام تغییر این‌ها `llama-server` را restart می‌کند (`ensure_llama_running` با `Command::new`) — یعنی هر کسی که به پورت ۸۰۹۵ برسد می‌تواند **اجرای کد دلخواه** بگیرد. پیش‌فرض روی `127.0.0.1` بودن bind این را در شبکه محدود می‌کند، ولی کافی نیست: هر پروسس لوکال، هر SSRF از مرورگر/ابزار دیگر، یا هر تغییر `core_host` به `0.0.0.0` یعنی نفوذ کامل. آن‌هم یک کاربر ناشناس می‌تواند کتاب آپلود/حذف کند یا ایندکس را rebuild کند.
- نکته‌ی مثبت و الگوی آماده برای کپی: `main/deputy_views.py` + `deputy_route` در `http.rs` دقیقاً برعکس و درست است (loopback-only، توکن ۳۲+ کاراکتری، رد کردن redirect، غیرفعال کردن proxy، سقف حجم بدنه و پاسخ، اعتبارسنجی خروجی). همان الگو باید برای بقیه‌ی endpointهای Rust و یک shared-secret بین Django و Core تعمیم یابد و روی Django هم `login_required`/`staff_member_required` روی APIهای مدیریتی گذاشته شود.

### ۲. چت «خارج از جعبه» همیشه پاسخ را رد می‌کند (verifier تنظیم نشده)

در `route_chat` (`model_core/src/main.rs:539-545`):

```rust
let accepted = grounded && ... && !verifier_addr.trim().is_empty()
    && verifier_addr != generator_addr
    && output_validation::verify(...);
if !accepted { /* پاسخ نهایی کاربر = GROUNDING_REFUSAL */ }
```

- اگر `MADAR_OUTPUT_VERIFIER_ADDR` ست نشده باشد (که در `start.ps1` و README هیچ‌جا ست نمی‌شود و مستند هم نیست)، **همه‌ی** پاسخ‌های grounded رد می‌شوند و کاربر فقط جمله‌ی «اطلاعات کافی نیست» می‌بیند — حتی وقتی مدل درست جواب داده.
- حالت `grounded=false` هم عملاً مرده است: چون `accepted` مستلزم `grounded==true` است، پاسخ ungrounded همیشه به refusal تبدیل می‌شود.
- Fail-closed بودن از نظر ایمنی قابل دفاع است، ولی «ناتنظیم‌شده و نامستند» یعنی محصول پیش‌فرض خراب است. یا verifier باید در `start.ps1`/health-check به‌صورت صریح پیکربندی و در `/health` گزارش شود، یا gate باید قابل تنظیم باشد و وضعیتش شفاف باشد.
- ایراد فرعی در `output_validation.rs`: تابع `citations_valid` هر `[` را در متن پاسخ citation می‌داند؛ پس لینک مارک‌داون یا پرانتز آرایه‌ای (`[1, 2]`) پاسخ سالم را هم رد می‌کند.
- هزینه‌ی پنهان: وقتی verifier فعال شود هر سؤال = ۲ فراخوانی کامل LLM (تولید + راستی‌آزمایی) بدون streaming و بدون deadline سرتاسری — زمان پاسخ عملاً دوبرابر می‌شود و در مستندات/بنچمارک‌ها اثری از این هزینه نیست.

### ۳. مهاجرت ناتمام پایتون→Rust: دو اسکیمای موازی در یک دیتابیس

دو مدل هم‌معنا در MySQL به‌صورت موازی وجود دارند:

| مفهوم | مالکیت Django (`main/models.py`) | مالکیت Rust (`model_core/src/mysql.rs`) |
|---|---|---|
| کتاب | `Resource` | `knowledge_books` |
| تنظیمات KB | `KnowledgeBaseSettings` | جدول KV ــ `knowledge_settings` |
| لاگ | `KnowledgeLog` | `knowledge_processing_logs` |
| چانک/بردار | `KnowledgeChunk.embedding` | `knowledge_chunks` + `knowledge_vectors` |

اثرات عینی:

- `main/kb.py` (۸۷۲ خط) پیاده‌سازی کامل پایتونی استخراج/چانک/embedding/جست‌وجو است که با Rust تقریباً تکراری است، ولی در جزئیات مهم با Rust فرق دارد (استاپ‌وردها، توکنایز <۲ حرف، بیت علامت در hash embedding)؛ بردارهای تولیدشده توسط دو پیاده‌سازی با هم سازگار نیستند.
- `kb.py` از **FTS5 ــ که فقط مخصوص SQLite است** ــ استفاده می‌کند (`_fts_ensure` با `CREATE VIRTUAL TABLE ... USING fts5`)، در حالی که `config/settings.py` دیتابیس را MySQL کرده است. روی MySQL این کوئری‌ها خطا می‌دهند و `process_resource` (که `_fts_insert` را بدون try صدا می‌زند) شکست می‌خورد. عملاً این فایل با تنظیمات فعلی قابل اجرا نیست و یا باید حذف شود یا رسماً legacy/freeze شود.
- ویرایش متادیتای کتاب در UI خراب است: `api_kb_resource_update` برای فیلدهایی غیر از `is_active` در جدول Django ــ `Resource` جست‌وجو می‌کند، ولی کتاب‌هایی که از مسیر Rust آپلود شده‌اند ردیفی در آن جدول ندارند ⟸ خطای ۴۰۴. (فقط toggle ــ `is_active` ــ به Rust می‌رود.)
- `api_kb_packs` اعتبار resource_idها را با جدول Django چک می‌کند؛ پس کتاب‌های Rust از packها حذف می‌شوند. `index()` هم settings/منابع/لاگ‌ها را از جدول‌های Django می‌خواند (نمایش اولیه‌ی صفحه با داده‌ی stale)، در حالی‌که APIها از Rust می‌خوانند. حذف کتاب هم ردیف Django را orphan می‌گذارد (خود کد هم این را کامنت کرده).
- **نتیجه:** یک مالک برای هر جدول انتخاب و مهاجرت تمام شود (یا حذف Django KB models و `kb.py`، یا برعکس). تا آن موقع هر باگی دو جا باید پیدا شود.

### ۴. تست‌ها قرمزند و اجرای پروژه از روی ریپو ممکن نیست

- **هیچ فایل وابستگی‌ای نیست:** نه `requirements.txt`، نه `pyproject.toml`. وابستگی‌های پایتون (Django، درایور MySQL شامل mysqlclient *یا* shim ــ که در کد مشخص نشده کدام است، `numpy`، `pypdf`) نه لیست شده‌اند نه نسخه‌پین. روی ماشین جدید پروژه اصلاً بالا نمی‌آید و README هم دستور ساخت venv و نصب‌ها را نمی‌گوید.
- `config/settings.py:56` با `os.environ['MADAR_DB_PASSWORD']` بدون `.get` ــ نبودن متغیر یعنی خطای فوری حتی برای `manage.py check` یا تست‌های بدون دیتابیس.
- اجرای واقعی (توضیح در انتها): `main/tests.py` ــ **۱۰ تست: ۵ FAIL + ۱ ERROR**. این تست‌ها هنوز رفتار پایتونی قدیمی (آپلود مستقیم به Django، جست‌وجوی `kb.search_knowledge`، فرمت `field_errors`) را انتظار دارند، ولی `views.py` الان آپلود/جست‌وجو/تنظیمات را به Rust پروکسی می‌کند و بدون mock کامل آن مسیرها ۵۰۳/۴۰۰ می‌گیرند. در مقابل دو فایل تست جدیدتر (`test_deputy_admin.py` و `test_model_runtime_settings.py`) هر ۷ تست‌شان پاس است ــ یعنی بخش جدید سالم است، بخش قدیمی رها شده.
- CI وجود ندارد (`.github/` نیست) و خود مستندات معماری در چند جا صریحاً نوشته‌اند «Not executed yet». با این وضعیت رگرسیون‌ها دیده نمی‌شوند؛ سند `doc/operations-log.md` هم هنوز «manage.py test 10/10 PASS» را برای گذشته ثبت کرده که با HEAD فعلی نمی‌خواند.

---

## 🟠 بالا (P1)

### ۵. HTTP و JSON در Rust دست‌ساز و شکننده است

`model_core/src/http.rs` و `model_core/src/json.rs` کل استک شبکه را با `std` بازنویسی کرده‌اند:

- به‌ازای هر اتصال یک thread نامحدود (`main.rs:164`)، بدنه تا ۱۲۸MB در رم خوانده می‌شود (`http.rs:26`)، Chunked Transfer پشتیبانی نمی‌شود و سقف سایز برای هر route جدا تعریف نشده (فایل ۱۰۰MB مجاز است ولی بدنه‌ی JSON هم تا ۱۲۸MB قبول می‌شود).
- پارسر JSON بازگشتی (recursive) است و **محدودیت عمق فقط در مسیر deputy چک می‌شود**؛ یک JSON عمیقاً تو‌در‌تو در `/chat` یا `/settings` می‌تواند با stack overflow کل پروسس را بیندازد (DoS). اعداد به‌صورت `f64` ذخیره می‌شوند؛ اعداد بزرگ `u64` و کلیدهای تکراری (اولی برنده است، برخلاف بقیه‌ی JSON parserها) رفتار متفاوتی دارند.
- `parse_multipart` با جست‌وجوی ساده‌ی بایت‌های boundary کار می‌کند؛ اگر محتوای فایل تصادفاً همان رشته را داشته باشد فایل خراب می‌شود. `http_json_request_at` هم status code پاسخ llama را اصلاً چک نمی‌کند و فقط body را برمی‌گرداند.
- توصیه: مهاجرت به `serde_json` (و ترجیحاً یک HTTP server واقعی مثل axum/tiny-http) حداقل برای JSON؛ این بخش الان بیشترین ریسک امنیتی-عملیاتی پروژه است در برابر کمترین ارزش.

### ۶. اعتبارسنجی تنظیمات در Rust وجود ندارد و خطاها بی‌صدا «درست» می‌شوند

- `POST /kb/settings` در Rust بدون هیچ range-checkی `chunk_size=0`، `chunk_overlap>=chunk_size`، `top_k` نجومی، `min_score` خارج بازه یا `search_method` ناشناخته را قبول و ذخیره می‌کند؛ `KBSettings::load` هم مقادیر DB را کورکورانه می‌خواند. در حالی که مدل Django ــ که الان دور زده می‌شود ــ در `clean()` اعتبارسنجی کامل دارد. تست `test_settings_drive_...` هم انتظار فرمت `field_errors` را دارد که دیگر برگردانده نمی‌شود.
- در تنظیمات مدل (`Settings::from_json_or_defaults`) مقدار نامعتبر «به‌جای خطا» با پیش‌فرض جایگزین می‌شود (از جمله `temperature` و `threads` بدون سقف، و cast شدن پورت‌ها به `u16` با truncation). `ctx_size` هم بی‌صدا از `max_context_tokens` بازنویسی می‌شود.
- نوشتن `settings.json` با `fs::write` اتمیک نیست؛ کرش وسط نوشتن یعنی فایل خراب ــ و چون fallback پیش‌فرض است، خرابی بی‌صدا به تنظیمات اشتباه تبدیل می‌شود (همان باگ کلاسیک «self-healing که مشکل را پنهان می‌کند»).

### ۷. مسیر آپلود: رم، سایز و سقف نداشتن فایل فشرده

- سمت Django کل multipart را با `b''.join(chunks)` در رم می‌سازد و سایز فایل را با `max_file_size_mb` تنظیمات چک نمی‌کند (`main/views.py:332`); چک سایز در Rust بعد از دریافت و خواندن کامل بدنه انجام می‌شود.
- سمت Rust فایل قبل از insert در DB و قبل از هر اعتبارسنجی پسوند روی دیسک نوشته می‌شود و پسوند ناشناخته در `document.rs` به‌عنوان text fallback پردازش می‌شود (فایل باینری آشغال هم «پردازش» می‌شود). ترکیب فایل+DB تراکنشی نیست؛ روی خطا orphan روی دیسک می‌ماند.
- DOCX: هم در Rust (`read_to_string` روی `word/document.xml`) و هم در پایتون (`zf.read`) کل XML از حالت فشرده خارج و در رم خوانده می‌شود **بدون سقف حجم decompress** ⟸ زیپ‌بمب کلاسیک با یک فایل ۱۰۰MB می‌تواند چند GB رم بگیرد.

### ۸. `simple_uuid` تصادفی نیست؛ شناسه‌ها قابل حدس‌اند

`model_core/src/mysql.rs:833` شناسه‌ها را از «time + pid + counter» می‌سازد و آن‌ها را قالب UUIDv4 می‌دهد؛ entropy واقعی کم است و بعد از restart، counter از ۱ شروع می‌شود. این شناسه‌ها هم PK دیتابیس‌اند، هم نام فایل روی دیسک (`<id>.json`، `<id>.index`) و هم در evidence. حداقل از کرِیت `uuid` (OS RNG) استفاده شود — در پروژه‌ای که نبود auth را با «حدس‌نزدنی بودن» جبران نمی‌کند، قابل حدس بودن ID اوضاع را بدتر می‌کند.

---

## 🟡 متوسط (P2)

- **قفل سراسری و head-of-line blocking**: `Arc<Mutex<AppState>>` در تقریباً همه‌ی مسیرها قفل می‌شود و زیر قفل، health-check شبکه‌ای با timeout تا ۶۰ ثانیه (قابل تنظیم توسط کاربر!) انجام می‌شود (`llama_health_at`). یک llama هنگ‌کرده یعنی همه‌ی ریکوئست‌ها پشت همان قفل می‌ایستند. `unwrap()` روی `lock()` هم یعنی poison شدن قفل = panic در threadهای بعدی.
- **جست‌وجوی غیر hybrid کل کورپوس را هر بار در رم می‌خواند**: `pipeline::search` برای روش‌های غیر hybrid همه‌ی چانک‌ها و کتاب‌ها را load و روی همه توکنایز می‌کند تا IDF بسازد (O(corpus) در هر سؤال)؛ مسیر hybrid از FULLTEXT/MySQL استفاده می‌کند ولی lexical score آن coverage ساده است (نه IDF) ــ پس معنای `min_score` بین روش‌ها فرق می‌کند و کاربر متوجه نمی‌شود. مقدار ناشناخته‌ی `search_method` هم بی‌صدا به مسیر blend می‌افتد.
- **نام‌گذاری ناسازگار ایندکس HNSW**: سه شکل مختلف (`HNSW16,Flat`، `IndexHNSWFlat(M=16)` و منطق parse در `pipeline.rs:105` با `trim_start_matches("Flat(M=")`) وجود دارد؛ مقدار ذخیره‌شده به شکل دوم از `strip_prefix("HNSW")` رد نمی‌شود و بی‌صدا به `FlatL2` برمی‌گردد. یعنی HNSW انتخاب‌شده در UI ممکن است اصلاً ساخته نشود و کسی هم متوجه نشود.
- **Timeoutهای ناهماهنگ**: Django برای پروکسی ۶۰۰ ثانیه و برای chat ــ ۱۸۰ ثانیه‌ی ثابت دارد، Rust تا ۳۶۰۰ ثانیه قبول می‌کند و llama تا ۱۸۰. بدون deadline propagation، کاربر وسط راه timeout می‌خورد ولی Rust/مدل همچنان کار می‌کنند (و برعکس).
- **`max_workers` عملاً بی‌اثر است**: اندازه‌ی worker pool فقط هنگام `start_workers` خوانده می‌شود؛ تغییرش در تنظیمات تا restart بعدی هیچ اثری ندارد و هیچ‌جا هم گفته نشده.
- **خطاهای داخلی به کلاینت نشت می‌کنند**: `str(e)` در چندین endpoint پایتون مستقیم در پاسخ JSON برمی‌گردد (مسیر فایل، آدرس core و…). در `api_chat` اگر ساختار پاسخ Rust عوض شود (`s['resource_id']`) خطای مدیریت‌نشده ــ و حتی در حالت عادی اگر ثبت `AnswerRecord` در DB خطا بدهد، کاربر ۵۰۰ می‌گیرد در حالی که پاسخ مدل تولید شده و هزینه‌اش پرداخت شده است.
- **تنظیمات پیش‌فرض خطرناک Django**: `SECRET_KEY` با fallback ثابت `'dev-only-madar-change-me'` (`config/settings.py:7`) و `DEBUG` پیش‌فرض روشن (خط ۸). اگر کسی با همین پیش‌فرض‌ها deploy کند، secret شناخته‌شده + صفحه‌ی خطای debug لو رفته است. هیچ `SECURE_*`/cookie hardening ــ ای هم نیست. کاربر MySQL هم در هر دو سمت `root` است و Rust در هر استارت روی همان کاربر DDL و migration اجرا می‌کند (`init_schema` که با `split(';')` ــ شکننده ــ اسکیما را می‌خواند و هر بار کل `fast_aq_entries` را برای ساخت کلیدهای تکراری اسکن می‌کند).
- **`stop.ps1` کورکورانه می‌کشد**: پروسس گوش‌دهنده روی پورت‌های ۸۰۰۰/۸۰۹۳/۸۰۹۴/۸۰۹۵ (مال هر کسی باشد)، PIDهای فایل‌های `.run` (در صورت reuse شدن PID، پروسس بی‌گناه) و همه‌ی فرزندانشان با `-Force` کشته می‌شوند. `start.ps1` هم در صورت fail شدن health/core، بدون توقف ادامه می‌دهد.
- **PDF**: کتابخانه‌ی `lopdf` برای استخراج متن هر صفحه جدا صدا زده می‌شود؛ برای PDFهای طولانی رفتار O(n²) ــ مانند دارد و خطای صفحه‌ی بد فقط `unwrap_or_default` می‌شود (صفحه بی‌صدا خالی می‌ماند).

## 🧹 نگهداری و بهداشت ریپو

- **تورم vendor**: از ۱۱۸۷ فایل tracked، تعداد ۸۱۶ فایل `model_core/vendor/` (کل درخت upstream ــ faiss-sys شامل تست‌ها، بنچ‌ها و بخش GPU) و ۱۹۰ فایل `model_core/native/faiss/include/` (هدرهای تکراری همان FAISS) است. یعنی ~۸۵٪ فایل‌های ریپو کد شخص ثالثِ تکراری است؛ نسخه‌ی FAISS عملاً دو جا پین شده و drift آن‌ها حتمی است. راه بهتر: faiss-sys از crates.io/git با revision مشخص، یا submodule ــ نه کپی کامل سورس.
- حدود ۷٬۶۵۰ خط از ۱۵٬۱۵۰ خط Rust پروژه `kernel/evidence` است ــ کد آزمایشی گراف شواهد/کالیبراسیون که بخش زیادی‌اش فقط `status_json` برمی‌گرداند (`"semantic_classifier_ready": false`) و خود مستندات از «۶۷ dead-code warning» می‌گویند، در برابر هسته‌ی عملیاتی نسبتاً کوچک. این scope creep ــ تمرکز و ریسک را از مسیر اصلی (آپلود→ایندکس→سؤال grounded) گرفته است. پیشنهاد: جداسازی فیزیکی آزمایش‌ها از باینری عملیاتی یا دست‌کم feature-flag کردن.
- فایل تصادفی **` (2).gitignore`** (با فاصله در ابتدا!) در ریپو کامیت شده؛ `.env.example` در `.gitignore` مستثناست ولی وجود ندارد؛ `LICENSE` نیست؛ هیچ کانفیگ lint/format (ruff/clippy/rustfmt) و CI ــ ای نیست.
- مسیرهای مطلق ماشین توسعه‌دهنده در کد و مستندات پخش‌اند: `D:\Project\AI Chat\runtime\llama-server.exe` به‌عنوان پیش‌فرض در Rust (`main.rs:64`) و `C:\Users\HT\.cargo\bin...` در `start.ps1:70` و README. پروژه عملاً فقط روی همان یک ماشین ویندوزی بالا می‌آید و این محدودیت جایی صریح نوشته نشده.
- مستندات (`doc/kb-architecture.md` و چند فایل `docs/architecture/ARCH-UCEC-*`) هنوز معماری پایتون/FTS5 را شرح می‌دهند یا stub ـهای ۳ تا ۱۵ خطی‌اند؛ با وضعیت فعلی drift دارند و خواننده را گمراه می‌کنند.
- فرانت‌اند عمدتاً خوب است (داده‌ی کاربر با `textContent` رندر می‌شود، CSRF هدر دارد) اما `index()` در هر صفحه ۵ کوئری Django ــ از جمله `get_or_create` برای settings ــ می‌زند و جدول‌ها را از منبع اشتباه (Django) پر می‌کند، بعد JS دوباره از Rust fetch می‌کند؛ صفحه‌ی deputy/fast-aq هم به‌ازای هر رندر چند فراخوانی ترتیبی به core می‌زند که با timeout ــ ۶۰۰ ثانیه‌ای پروکسی می‌تواند صفحه را دقیقه‌ها معطل کند.

---

## ✅ نقاط قوت (برای حفظ کردن)

- **Deputy bridge** (`main/deputy_views.py` و `deputy_route` در `http.rs`) الگوی امنیتی درست پروژه است: loopback-only، توکن ≥۳۲ کاراکتر با مقایسه‌ی ثابت، بستن redirect و proxy، سقف ۲۵۶KB، عمق JSON، اعتبارسنجی ساختار پاسخ، CSRF + ‏`never_cache` + چک staff + تأییدیه‌های صریح چندمرحله‌ای. بقیه‌ی endpointها باید همین‌طور شوند.
- کوئری‌های Rust عموماً پارامتری‌اند (`exec` با `?`)؛ injection ــ ی آشکاری در SQL دیده نشد. تراکنش‌ها در approve و فعال/غیرفعال‌کردن کتاب درست استفاده شده‌اند و FK ــ ها cascade را پوشش می‌دهند.
- لفاف FAISS (`faiss.rs`) دفاعی نوشته شده: چک null و dimension و count و finite بودن بردار/خروجی، آزادسازی_ptr در خطا، و تست‌های safety regression.
- مفهوم fail-closed در grounding و verifier، هش کردن evidence با هویت ترکیبی (کتاب+چانک+متن)، و تصمیم «Caller-supplied source هرگز قبول نیست» در `route_chat` ــ از نظر طراحی درست است؛ مشکل فقط پیکربندی/مستندسازی آن است نه ایده.
- در پایتون: گارد path traversal در `resolve_resource_path`، نام‌گذاری بدون برخورد در آپلود (`safe_original_path`)، و رد صریح `resources/` در URLها.
- رمز DB هاردکد نشده و نبودنش خطای صریح می‌دهد (در Rust؛ در Django به شکل KeyError ــ بهتر است صریح شود).
- فایل اسکیمای Rust SQLite ــ محور نیست؛ انتخاب MySQL + FULLTEXT + FAISS به‌عنوان derived index از روی MySQL تصمیم معماری منسجمی است (مشکل، نیمه‌کاره رها کردن لایه‌ی قبلی است).

---

## 🔎 راستی‌آزمایی انجام‌شده

| بررسی | نتیجه |
|---|---|
| `py_compile` روی فایل‌های اصلی پایتون | ✅ بدون خطا |
| `main.test_deputy_admin` + `main.test_model_runtime_settings` (۷ تست) | ✅ هر ۷ پاس — با venv موقت در `/tmp` و Django 5.2 + shim ــ ‏PyMySQL به‌جای mysqlclient |
| `main.tests` (۱۰ تست) | ❌ **۵ FAIL + ۱ ERROR** — چون با override به SQLite اجرا شد تا اصل خطا دیده شود؛ با کانفیگ پیش‌فرض MySQL، تست‌ها قبل از آن به‌خاطر نبود سرور/درایور متوقف می‌شوند |
| Rust (`cargo test/check`) | ⚠️ اجرا نشد: در محیط بررسی cargo وجود ندارد و بیلد پروژه وابسته به toolchain ــ ویندوزی GNU + بیلد C++ ــ می ‏FAISS است. یافته‌های Rust صرفاً استاتیک‌اند. |
| جست‌وجوی الگوهای پرخطر (`unwrap/expect/unsafe/format!` در SQL و…) | انجام شد؛ SQL پارامتری است، `unwrap`ها عمدتاً در تست/بنچ‌اند |

## 🗺️ نقشه‌ی راه پیشنهادی اصلاح

**P0 ــ قبل از هر استفاده‌ی واقعی**
1. احراز هویت یکدست: shared-secret لوکال بین Django و Core (به الگوی Deputy) برای همه‌ی endpointهای Rust؛ `login/staff` روی APIهای Django؛ حذف `CORS: *` یا محدود کردنش. مسدود کردن `POST /settings` برای ناشناس به‌خصوص.
2. تصمیم نهایی درباره‌ی verifier: یا در `start.ps1` مقداردهی + نمایش در `/health`، یا gate قابل تنظیم صریح. رفتار `grounded=false` مشخص شود.
3. پایان مهاجرت: یا `kb.py` و مدل‌های Django KB حذف و همه‌چیز Rust شود، یا برعکس؛ یک مالک برای هر داده. ویرایش متادیتا و packs بعد از آن باید روی همان منبع کار کنند.
4. `requirements.txt`/‏`pyproject.toml` با نسخه‌های پین‌شده + اصلاح `settings.py` (خطای صریح بدون `MADAR_DB_PASSWORD`، secret بدون fallback در production) + سبز کردن تست‌ها و افزودن CI حداقلی (Django tests + `cargo test` روی `--lib`).

**P1**
5. جایگزینی JSON دستی با `serde_json` و سقف عمق/حجم برای هر route؛ چک status پاسخ llama؛ بافر/استریم کردن آپلود به‌جای خواندن کامل در رم.
6. اعتبارسنجی کامل KB settings در Rust (همان قوانین `clean()` فعلی Django) با پاسخ خطای ساخت‌یافته؛ نوشتن اتمیک `settings.json` (temp + rename)؛ خطا دادن به‌جای fallback بی‌صدا.
7. `uuid` واقعی از RNG؛ سقف decompress برای DOCX/PDF؛ اعتبارسنجی پسوند در Rust مستقل از Django.

**P2**
8. حذف تکرار vendor (faiss-sys از رجیستری/git مشخص)، حذف فایل ` (2).gitignore`، افزودن `.env.example` و `LICENSE`، یکسان‌سازی نام‌گذاری HNSW و parse آن.
9. کم‌کردن قفل سراسری (نگه نداشتن lock هنگام شبکه)، timeout سرتاسری واحد از Django تا llama، و یکسان‌کردن معنای score/min_score بین روش‌های جست‌وجو.
10. به‌روزرسانی README و `doc/kb-architecture.md` به معماری فعلی و تصریح محدودیت ویندوز/مسیرهای ماشین توسعه؛ quarantine کردن `kernel/evidence` آزمایشی از باینری عملیاتی.

---

*این ریویو فقط بررسی است؛ هیچ تغییر رفتاری در کد داده نشده است. تنها فایل افزوده‌شده همین `CODE-REVIEW.md` است.*
