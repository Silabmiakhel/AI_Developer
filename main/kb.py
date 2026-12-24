"""Knowledge Base storage, structured extraction, chunking, embeddings and retrieval.

All processing reads its values from KnowledgeBaseSettings in the database.
Files live under <project>/resources/ and are never exposed over HTTP.
"""

import hashlib
import html
import json
import math
import os
import re
import threading
import urllib.error
import urllib.request
import uuid
from pathlib import Path
from xml.etree import ElementTree as ET

import numpy as np
from django.conf import settings as django_settings
from django.db import connection
from django.utils import timezone

from .models import (
    AnswerRecord,
    KnowledgeBaseSettings,
    KnowledgeChunk,
    KnowledgeLog,
    KnowledgePack,
    Resource,
)

RESOURCES_DIR = Path(django_settings.BASE_DIR) / 'resources'
ORIGINALS_DIR = RESOURCES_DIR / 'originals'
EXTRACTED_DIR = RESOURCES_DIR / 'extracted'
PROCESSED_DIR = RESOURCES_DIR / 'processed'
SUBDIRS = (ORIGINALS_DIR, EXTRACTED_DIR, PROCESSED_DIR)

TEXT_EXTS = {'.txt', '.md', '.markdown', '.csv', '.json', '.jsonl', '.xml', '.html', '.htm', '.log', '.py', '.rst', '.yaml', '.yml'}
CORE_URL = os.environ.get('MADAR_CORE_URL', 'http://127.0.0.1:8095')
EMBED_DIM = 128

STOPWORDS = {
    'the', 'a', 'an', 'of', 'to', 'in', 'on', 'for', 'and', 'or', 'is', 'are', 'was', 'were',
    'be', 'by', 'with', 'from', 'at', 'as', 'it', 'this', 'that', 'what', 'which', 'how',
    'does', 'do', 'did', 'can', 'about', 'into', 'their', 'there', 'چیست', 'چگونه', 'چه',
    'در', 'به', 'از', 'با', 'و', 'که', 'این', 'آن', 'را', 'برای', 'توسط', 'است', 'هستند',
    'چطور', 'کدام', 'مورد', 'درباره',
}

HEADING_PATTERNS = [
    re.compile(r'^\s*(chapter|part|section|book)\s+[0-9ivxlcdm]+\b.*$', re.IGNORECASE),
    re.compile(r'^\s*فصل\s+[0-9۰-۹]+\b.*$'),
    re.compile(r'^\s*بخش\s+[0-9۰-۹]+\b.*$'),
    re.compile(r'^\s*\d+(\.\d+)*[\.\-:]\s+\S.*$'),
    re.compile(r'^\s*\d+(\.\d+){1,3}\s+\S.*$'),
    re.compile(r'^\s*#{1,4}\s+\S.*$'),
]

_pool_lock = threading.Lock()
_pool_semaphore = None
_pool_workers = None


# --------------------------------------------------------------------------- #
# Filesystem / safety
# --------------------------------------------------------------------------- #
def ensure_resource_dirs():
    """Create resources/ and its subfolders automatically if missing."""
    for directory in (RESOURCES_DIR,) + SUBDIRS:
        directory.mkdir(parents=True, exist_ok=True)
        keep = directory / '.gitkeep'
        if not keep.exists():
            keep.touch()


def to_relative(path):
    path = Path(path).resolve()
    return path.relative_to(Path(django_settings.BASE_DIR).resolve()).as_posix()


def resolve_resource_path(relative_path):
    """Resolve a stored relative path while forbidding traversal outside resources/."""
    base = RESOURCES_DIR.resolve()
    target = (Path(django_settings.BASE_DIR) / relative_path).resolve()
    if target != base and base not in target.parents:
        raise ValueError('Path is outside resources/')
    return target


def safe_original_path(filename):
    """Build a collision-free path in resources/originals (never overwrites)."""
    ensure_resource_dirs()
    name = os.path.basename(filename or 'upload')
    stem, ext = os.path.splitext(name)
    stem = re.sub(r'[^A-Za-z0-9._\-\u0600-\u06ff]+', '_', stem).strip('._') or 'resource'
    ext = re.sub(r'[^A-Za-z0-9.]+', '', ext)[:20]
    token = uuid.uuid4().hex[:12]
    candidate = ORIGINALS_DIR / f'{token}-{stem}{ext}'
    counter = 1
    while candidate.exists():
        candidate = ORIGINALS_DIR / f'{token}-{stem}-{counter}{ext}'
        counter += 1
    return candidate


def log_event(action, resource_id='', message=''):
    return KnowledgeLog.objects.create(action=action, resource_id=str(resource_id or ''), message=message[:2000])


# --------------------------------------------------------------------------- #
# Structured extraction (pages, chapters, headings)
# --------------------------------------------------------------------------- #
def _clean_text(text):
    text = text.replace('\r\n', '\n').replace('\r', '\n')
    text = re.sub(r'[ \t]+', ' ', text)
    text = re.sub(r'\n{3,}', '\n\n', text)
    return text.strip()


def _detect_heading(line):
    line = line.strip()
    if not line or len(line) > 160:
        return None
    for pat in HEADING_PATTERNS:
        if pat.match(line):
            return line.lstrip('# ').strip()
    # Short standalone uppercase/caps line in English text
    if 4 <= len(line) <= 80 and line == line.upper() and re.search(r'[A-Z]{3,}', line) and not line.endswith('.'):
        return line
    return None


def _parse_pages_with_headings(page_texts):
    """Turn a list of page strings into structured sections with chapters/headings."""
    pages = []
    sections = []
    chapter = ''
    heading = ''
    chapter_count = 0
    seen_chapters = set()

    for page_no, raw in enumerate(page_texts, start=1):
        text = _clean_text(raw)
        pages.append({'page': page_no, 'text': text})
        lines = text.split('\n') if text else []
        buf = []
        current_chapter = chapter
        current_heading = heading

        def flush():
            nonlocal buf
            body = _clean_text('\n'.join(buf))
            if body:
                sections.append({
                    'page': page_no,
                    'chapter': current_chapter,
                    'heading': current_heading,
                    'text': body,
                })
            buf = []

        for line in lines:
            h = _detect_heading(line)
            if h:
                flush()
                is_chapter = bool(re.match(r'^\s*(chapter|part|book|فصل|بخش)\b', h, re.IGNORECASE))
                if is_chapter:
                    chapter = h
                    current_chapter = chapter
                    heading = ''
                    current_heading = ''
                    if h not in seen_chapters:
                        seen_chapters.add(h)
                        chapter_count += 1
                else:
                    heading = h
                    current_heading = heading
                continue
            buf.append(line)
        flush()

    return {
        'text': '\n\n'.join(p['text'] for p in pages if p['text']),
        'pages': pages,
        'sections': sections,
        'page_count': len(pages),
        'chapter_count': chapter_count,
    }


def extract_structured(file_path, filename=''):
    """Extract text while preserving pages, chapter titles and headings."""
    path = Path(file_path)
    ext = path.suffix.lower() or Path(filename).suffix.lower()

    if ext in TEXT_EXTS:
        raw = path.read_bytes()
        text = None
        for enc in ('utf-8-sig', 'utf-8', 'cp1252'):
            try:
                text = raw.decode(enc)
                break
            except UnicodeDecodeError:
                continue
        if text is None:
            raise ValueError('Could not decode text file (unsupported encoding).')
        if ext in ('.html', '.htm'):
            text = html.unescape(re.sub(r'<[^>]+>', ' ', text))
        if '\f' in text:
            page_texts = text.split('\f')
        else:
            page_texts = [text]
        return _parse_pages_with_headings([_clean_text(p) for p in page_texts])

    if ext == '.pdf':
        try:
            from pypdf import PdfReader
        except ImportError as e:
            raise ValueError('PDF support requires pypdf to be installed.') from e
        reader = PdfReader(str(path))
        page_texts = [(page.extract_text() or '') for page in reader.pages]
        result = _parse_pages_with_headings(page_texts)
        if not result['text']:
            raise ValueError('No extractable text found in PDF (scanned PDF?).')
        return result

    if ext == '.docx':
        ns = '{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
        try:
            with __import__('zipfile').ZipFile(path) as zf:
                xml = zf.read('word/document.xml')
        except Exception as e:
            raise ValueError('Invalid DOCX file.') from e
        root = ET.fromstring(xml)
        page_texts = [[]]
        chapter = ''
        heading = ''
        chapter_count = 0
        seen_chapters = set()
        for p in root.iter(ns + 'p'):
            style_el = p.find(f'{ns}pPr/{ns}pStyle')
            style = style_el.get(ns + 'val', '') if style_el is not None else ''
            # Detect explicit page breaks
            for br in p.iter(ns + 'br'):
                if br.get(ns + 'type') == 'page':
                    page_texts.append([])
            line = ''.join(t.text or '' for t in p.iter(ns + 't')).strip()
            if not line:
                continue
            if style.lower().startswith('heading') or style in ('Title', 'Subtitle'):
                page_texts[-1].append(line)
                if style in ('Heading1', 'Title') or style.lower() in ('heading 1', 'title'):
                    chapter = line
                    heading = ''
                    if line not in seen_chapters:
                        seen_chapters.add(line)
                        chapter_count += 1
                else:
                    heading = line
            else:
                page_texts[-1].append(line)

        result = _parse_pages_with_headings(['\n'.join(lines) for lines in page_texts])
        # DOCX styles give more reliable chapter/heading detection than regex alone.
        result['chapter_count'] = max(result['chapter_count'], chapter_count)
        if not result['text']:
            raise ValueError('No extractable text found in DOCX.')
        return result

    raise ValueError(f'Unsupported file type "{ext or "(none)"}". Upload PDF, TXT, DOCX or other text files.')


# --------------------------------------------------------------------------- #
# Tokenization, embeddings, chunking
# --------------------------------------------------------------------------- #
def tokenize(text):
    """Unicode-aware tokenization (supports Persian, Arabic, English, numbers)."""
    return re.findall(r'[^\W_]+', text.lower(), flags=re.UNICODE)


def local_hash_embedding(text):
    """Deterministic offline 128-dim hashed-token embedding, L2-normalized."""
    from collections import Counter
    vec = np.zeros(EMBED_DIM, dtype=np.float64)
    counts = Counter(tokenize(text))
    for token, count in counts.items():
        h = int.from_bytes(hashlib.blake2b(token.encode('utf-8'), digest_size=8).digest(), 'big')
        idx = h % EMBED_DIM
        sign = 1.0 if (h >> 16) % 2 == 0 else -1.0
        vec[idx] += sign * (1.0 + math.log(count))
    norm = float(np.linalg.norm(vec))
    if norm > 0:
        vec /= norm
    return vec.tolist()


def embed_text(text, kb_settings):
    """Embed text via the Rust model core (/embed) when a model embedding is configured.

    All model-facing operations (chat, grounding, prompt/context assembly,
    embeddings, llama-server lifecycle) are implemented in the Rust core.
    """
    if kb_settings.embedding_model == 'local-hash-embed':
        return local_hash_embedding(text)

    payload = json.dumps({
        'model': kb_settings.embedding_model_path.strip(),
        'input': text,
    }).encode('utf-8')
    req = urllib.request.Request(
        CORE_URL + '/embed',
        data=payload,
        headers={'Content-Type': 'application/json'},
        method='POST',
    )
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            data = json.loads(resp.read().decode('utf-8', errors='replace'))
    except (urllib.error.URLError, TimeoutError) as e:
        raise RuntimeError(f'Rust model core unavailable for embeddings ({CORE_URL}): {e}') from e

    if data.get('embedding'):
        return [float(x) for x in data['embedding']]
    vectors = data.get('vectors') or []
    if vectors and vectors[0]:
        return [float(x) for x in vectors[0]]
    raise RuntimeError('Rust model core returned no embedding vector.')


def _split_long_text(text, chunk_size, chunk_overlap):
    words = text.split()
    if not words:
        return []
    pieces = []
    cur = ''
    i = 0
    guard = 0
    while i < len(words) and guard < len(words) * 4 + 10:
        guard += 1
        token = words[i]
        if cur and len(cur) + 1 + len(token) > chunk_size:
            pieces.append(cur)
            tail = ''
            if chunk_overlap > 0:
                for prev in reversed(cur.split()):
                    if len(tail) + len(prev) + 1 <= chunk_overlap:
                        tail = (prev + ' ' + tail).strip()
                    else:
                        break
            cur = (tail + ' ' + token).strip() if tail else token
            if len(cur) > chunk_size:
                cur = token
            i += 1
        else:
            cur = (cur + ' ' + token).strip() if cur else token
            i += 1
    if cur:
        pieces.append(cur)
    return pieces


def build_chunks(structured, chunk_size, chunk_overlap):
    """Create meaningful chunks respecting headings, paragraphs and page boundaries."""
    chunk_size = max(64, int(chunk_size))
    chunk_overlap = max(0, min(int(chunk_overlap), chunk_size - 1))
    chunks = []

    for section in structured.get('sections', []):
        meta = {
            'page_number': section.get('page'),
            'chapter': section.get('chapter', ''),
            'heading': section.get('heading', ''),
        }
        paragraphs = [p.strip() for p in re.split(r'\n\s*\n', section.get('text', '')) if p.strip()]
        buf = ''
        for para in paragraphs:
            if len(para) > chunk_size:
                if buf:
                    chunks.append({**meta, 'text': buf})
                    buf = ''
                for piece in _split_long_text(para, chunk_size, chunk_overlap):
                    chunks.append({**meta, 'text': piece})
                continue
            if buf and len(buf) + 2 + len(para) > chunk_size:
                chunks.append({**meta, 'text': buf})
                # Overlap from the end of the previous chunk on a word boundary.
                tail = ''
                if chunk_overlap > 0:
                    for prev in reversed(buf.split()):
                        if len(tail) + len(prev) + 1 <= chunk_overlap:
                            tail = (prev + ' ' + tail).strip()
                        else:
                            break
                buf = (tail + '\n\n' + para).strip() if tail else para
            else:
                buf = (buf + '\n\n' + para).strip() if buf else para
        if buf:
            chunks.append({**meta, 'text': buf})

    # Fallback for files without detectable sections/paragraphs
    if not chunks and structured.get('text'):
        for piece in _split_long_text(structured['text'], chunk_size, chunk_overlap):
            chunks.append({'page_number': 1, 'chapter': '', 'heading': '', 'text': piece})

    return chunks


def settings_snapshot(kb_settings):
    return {
        'embedding_model': kb_settings.embedding_model,
        'embedding_model_path': kb_settings.embedding_model_path,
        'chunk_size': kb_settings.chunk_size,
        'chunk_overlap': kb_settings.chunk_overlap,
        'top_k': kb_settings.top_k,
        'min_score': kb_settings.min_score,
        'search_method': kb_settings.search_method,
        'rerank_enabled': kb_settings.rerank_enabled,
        'rerank_model': kb_settings.rerank_model,
        'max_workers': kb_settings.max_workers,
        'background_processing': kb_settings.background_processing,
        'max_file_size_mb': kb_settings.max_file_size_mb,
        'auto_index_on_upload': kb_settings.auto_index_on_upload,
        'index_format': kb_settings.index_format,
        'index_version': kb_settings.index_version,
    }


# --------------------------------------------------------------------------- #
# FTS5 lexical index
# --------------------------------------------------------------------------- #
def _fts_ensure():
    with connection.cursor() as cur:
        cur.execute("""
            CREATE VIRTUAL TABLE IF NOT EXISTS kb_chunk_fts USING fts5(
                text, title, author, chapter, heading,
                chunk_id UNINDEXED, resource_id UNINDEXED, page_number UNINDEXED,
                tokenize='unicode61'
            )
        """)


def _fts_clear(resource_id=None):
    _fts_ensure()
    with connection.cursor() as cur:
        if resource_id is None:
            cur.execute('DELETE FROM kb_chunk_fts')
        else:
            cur.execute('DELETE FROM kb_chunk_fts WHERE resource_id = %s', [str(resource_id)])


def _fts_insert(chunk):
    _fts_ensure()
    with connection.cursor() as cur:
        cur.execute(
            """INSERT INTO kb_chunk_fts
               (text, title, author, chapter, heading, chunk_id, resource_id, page_number)
               VALUES (%s, %s, %s, %s, %s, %s, %s, %s)""",
            [
                chunk.text,
                chunk.resource.title,
                chunk.resource.author,
                chunk.chapter,
                chunk.heading,
                str(chunk.pk),
                str(chunk.resource_id),
                chunk.page_number or 0,
            ],
        )


def refresh_fts_for_resource(resource):
    """Re-sync FTS5 rows for a resource after metadata edits."""
    _fts_clear(resource.pk)
    for chunk in KnowledgeChunk.objects.filter(resource=resource):
        _fts_insert(chunk)


def _fts_search(query, limit=200):
    """Lexical retrieval via FTS5 with corpus-size-independent IDF-weighted coverage.

    FTS5 OR MATCH shortlists candidates (scales to large corpora); bm25 only breaks
    ties among candidates with similar query-term coverage.
    """
    _fts_ensure()
    tokens = [t for t in tokenize(query) if t not in STOPWORDS]
    if not tokens:
        tokens = tokenize(query)
    if not tokens:
        return {}
    fts_query = ' OR '.join('"' + t.replace('"', '') + '"' for t in tokens if t)
    if not fts_query:
        return {}
    try:
        with connection.cursor() as cur:
            cur.execute(
                'SELECT chunk_id, bm25(kb_chunk_fts), text FROM kb_chunk_fts WHERE kb_chunk_fts MATCH %s ORDER BY bm25(kb_chunk_fts) LIMIT %s',
                [fts_query, limit],
            )
            rows = cur.fetchall()
            n_docs = cur.execute('SELECT count(*) FROM kb_chunk_fts').fetchone()[0]
            df = {}
            for t in set(tokens):
                try:
                    cur.execute('SELECT count(*) FROM kb_chunk_fts WHERE kb_chunk_fts MATCH %s', ['"' + t.replace('"', '') + '"'])
                    df[t] = cur.fetchone()[0]
                except Exception:
                    df[t] = 0
    except Exception:
        return {}

    idf = {t: math.log((n_docs + 1.0) / (df.get(t, 0) + 1.0)) + 1.0 for t in set(tokens)}
    total_idf = sum(idf.values()) or 1.0
    qset = set(tokens)
    best_bm25 = min((abs(float(score)) for _cid, score, _text in rows), default=1.0) or 1.0
    scores = {}
    for cid, bm25_score, text in rows:
        c_tokens = set(tokenize(text or ''))
        matched = qset & c_tokens
        if not matched:
            continue
        weighted_coverage = sum(idf[t] for t in matched) / total_idf
        rank_bonus = best_bm25 / (best_bm25 + abs(float(bm25_score)))
        scores[str(cid)] = min(1.0, weighted_coverage * (0.7 + 0.3 * rank_bonus))
    return scores


# --------------------------------------------------------------------------- #
# Processing & indexing pipeline
# --------------------------------------------------------------------------- #
def _write_json(path, obj):
    temp = path.with_suffix(path.suffix + '.tmp')
    temp.write_text(json.dumps(obj, ensure_ascii=False), encoding='utf-8')
    temp.replace(path)


def _write_jsonl(path, rows):
    temp = path.with_suffix(path.suffix + '.tmp')
    with temp.open('w', encoding='utf-8') as f:
        for row in rows:
            f.write(json.dumps(row, ensure_ascii=False) + '\n')
    temp.replace(path)


def process_resource(resource_id):
    """Extract, chunk, embed and index one resource using current DB settings."""
    ensure_resource_dirs()
    resource = Resource.objects.filter(pk=resource_id).first()
    if not resource:
        return False
    kb_settings = KnowledgeBaseSettings.get_current()

    try:
        resource.status = 'extracting'
        resource.error_message = ''
        resource.save(update_fields=['status', 'error_message', 'updated_at'])

        original = resolve_resource_path(resource.relative_path)
        if not original.exists():
            raise FileNotFoundError(f'Original file missing: {resource.relative_path}')

        structured = extract_structured(original, resource.original_filename)
        extracted_path = EXTRACTED_DIR / f'{resource.pk}.json'
        _write_json(extracted_path, {
            'resource_id': str(resource.pk),
            'title': resource.title,
            'original_filename': resource.original_filename,
            **structured,
        })
        resource.extracted_path = to_relative(extracted_path)
        resource.page_count = structured['page_count']
        resource.chapter_count = structured['chapter_count']
        resource.status = 'extracted'
        resource.save(update_fields=['extracted_path', 'page_count', 'chapter_count', 'status', 'updated_at'])
        log_event('extract', resource.pk, f'Extracted {structured["page_count"]} page(s), {structured["chapter_count"]} chapter(s).')

        if not kb_settings.auto_index_on_upload:
            return True

        resource.status = 'processing'
        resource.save(update_fields=['status', 'updated_at'])

        chunk_specs = build_chunks(structured, kb_settings.chunk_size, kb_settings.chunk_overlap)
        if not chunk_specs:
            raise ValueError('No text chunks could be created from this file.')

        KnowledgeChunk.objects.filter(resource=resource).delete()
        _fts_clear(resource.pk)
        processed_chunks = []
        for idx, spec in enumerate(chunk_specs):
            vector = embed_text(spec['text'], kb_settings)
            chunk = KnowledgeChunk(
                resource=resource,
                chunk_index=idx,
                page_number=spec.get('page_number'),
                chapter=spec.get('chapter', ''),
                heading=spec.get('heading', ''),
                text=spec['text'],
                token_count=len(tokenize(spec['text'])),
            )
            chunk.set_embedding(vector)
            chunk.save()
            _fts_insert(chunk)
            processed_chunks.append({
                'index': idx,
                'page_number': chunk.page_number,
                'chapter': chunk.chapter,
                'heading': chunk.heading,
                'text': chunk.text,
                'embedding': vector,
            })

        payload = {
            'resource_id': str(resource.pk),
            'title': resource.title,
            'author': resource.author,
            'language': resource.language,
            'subject': resource.subject,
            'edition': resource.edition,
            'category': resource.category,
            'original_filename': resource.original_filename,
            'settings': settings_snapshot(kb_settings),
            'chunk_count': len(processed_chunks),
            'chunks': processed_chunks,
        }
        processed_path = PROCESSED_DIR / f'{resource.pk}.json'
        _write_json(processed_path, payload)

        resource.processed_path = to_relative(processed_path)
        resource.chunk_count = len(processed_chunks)
        resource.status = 'indexed'
        resource.index_version = kb_settings.index_version
        resource.indexed_at = timezone.now()
        resource.error_message = ''
        resource.save(update_fields=[
            'processed_path', 'chunk_count', 'index_version', 'status',
            'indexed_at', 'error_message', 'updated_at',
        ])
        log_event('chunk', resource.pk, f'Created {len(processed_chunks)} chunks and embeddings.')
        log_event('index', resource.pk, f'Indexed v{kb_settings.index_version}.')
        invalidate_dependents(resource.pk, 'resource re-indexed')
        rebuild_index(kb_settings)
        return True
    except Exception as e:
        resource.status = 'failed'
        resource.error_message = str(e)[:1000]
        resource.save(update_fields=['status', 'error_message', 'updated_at'])
        log_event('error', resource.pk, str(e)[:1000])
        return False


def get_background_pool(max_workers):
    global _pool_semaphore, _pool_workers
    with _pool_lock:
        if _pool_semaphore is None or _pool_workers != max_workers:
            _pool_semaphore = threading.Semaphore(max_workers)
            _pool_workers = max_workers
        return _pool_semaphore


def schedule_processing(resource_ids, kb_settings=None):
    """Run processing synchronously or in background according to DB settings."""
    kb_settings = kb_settings or KnowledgeBaseSettings.get_current()
    ensure_resource_dirs()
    ids = list(resource_ids)

    if not kb_settings.background_processing:
        for rid in ids:
            process_resource(rid)
        return

    semaphore = get_background_pool(kb_settings.max_workers)

    def worker(rid):
        try:
            with semaphore:
                process_resource(rid)
        except Exception:
            pass

    for rid in ids:
        threading.Thread(target=worker, args=(rid,), daemon=True, name=f'madar-kb-{rid}').start()


def rebuild_index(kb_settings=None):
    """Rebuild the on-disk index file from active, indexed DB chunks."""
    ensure_resource_dirs()
    kb_settings = kb_settings or KnowledgeBaseSettings.get_current()
    rows = []
    chunks = KnowledgeChunk.objects.filter(
        resource__is_active=True, resource__status='indexed'
    ).select_related('resource').order_by('resource_id', 'chunk_index')
    for chunk in chunks:
        r = chunk.resource
        rows.append({
            'resource_id': str(r.pk),
            'title': r.title,
            'author': r.author,
            'category': r.category,
            'chunk_id': str(chunk.pk),
            'chunk_index': chunk.chunk_index,
            'page_number': chunk.page_number,
            'chapter': chunk.chapter,
            'heading': chunk.heading,
            'text': chunk.text,
            'embedding': chunk.get_embedding(),
        })

    if kb_settings.index_format == 'jsonl':
        index_path = PROCESSED_DIR / 'index.jsonl'
        other = PROCESSED_DIR / 'index.json'
        _write_jsonl(index_path, rows)
    else:
        index_path = PROCESSED_DIR / 'index.json'
        other = PROCESSED_DIR / 'index.jsonl'
        _write_json(index_path, {'version': kb_settings.index_version, 'chunks': rows})

    if other.exists():
        other.unlink(missing_ok=True)

    kb_settings.index_version += 1
    kb_settings.last_index_rebuilt_at = timezone.now()
    kb_settings.save(update_fields=['index_version', 'last_index_rebuilt_at'])
    Resource.objects.filter(status='indexed').update(index_version=kb_settings.index_version)
    log_event('rebuild', '', f'Rebuilt index v{kb_settings.index_version}: {len(rows)} chunks.')
    return {'index_path': to_relative(index_path), 'chunk_count': len(rows), 'index_version': kb_settings.index_version}


def load_index_chunks(kb_settings=None):
    """Load exported index chunks (for inspection / Fast Knowledge)."""
    kb_settings = kb_settings or KnowledgeBaseSettings.get_current()
    index_path = PROCESSED_DIR / ('index.jsonl' if kb_settings.index_format == 'jsonl' else 'index.json')
    if not index_path.exists():
        return []
    if kb_settings.index_format == 'jsonl':
        rows = []
        for line in index_path.read_text(encoding='utf-8').splitlines():
            if line.strip():
                try:
                    rows.append(json.loads(line))
                except ValueError:
                    continue
        return rows
    try:
        data = json.loads(index_path.read_text(encoding='utf-8'))
        return data.get('chunks', []) if isinstance(data, dict) else []
    except ValueError:
        return []


# --------------------------------------------------------------------------- #
# Retrieval (lexical FTS5 + vector cosine + rerank), driven by DB settings
# --------------------------------------------------------------------------- #
def cosine_similarity(a, b):
    va = np.asarray(a, dtype=np.float64)
    vb = np.asarray(b, dtype=np.float64)
    if va.size == 0 or vb.size == 0 or va.shape != vb.shape:
        return 0.0
    na, nb = float(np.linalg.norm(va)), float(np.linalg.norm(vb))
    if na == 0 or nb == 0:
        return 0.0
    return float(np.dot(va, vb) / (na * nb))


def search_knowledge(query, kb_settings=None):
    """Retrieve the most relevant chunks with source metadata using DB settings."""
    kb_settings = kb_settings or KnowledgeBaseSettings.get_current()
    query = (query or '').strip()
    q_tokens = set(tokenize(query)) - STOPWORDS or set(tokenize(query))
    if not q_tokens:
        return []

    chunks = list(KnowledgeChunk.objects.filter(
        resource__is_active=True, resource__status='indexed'
    ).select_related('resource'))
    if not chunks:
        return []

    keyword_map = _fts_search(query, limit=max(200, len(chunks))) if kb_settings.search_method in ('keyword', 'hybrid') else {}
    query_vector = None
    if kb_settings.search_method in ('vector', 'hybrid'):
        try:
            query_vector = np.asarray(embed_text(query, kb_settings), dtype=np.float64)
        except Exception:
            query_vector = None

    matrix = None
    if query_vector is not None:
        matrix = np.vstack([np.frombuffer(bytes(c.embedding), dtype='<f4') for c in chunks]).astype(np.float64)
        q_norm = float(np.linalg.norm(query_vector))
        if q_norm > 0:
            query_vector = query_vector / q_norm
        norms = np.linalg.norm(matrix, axis=1)
        nonzero = norms > 0
        sims = np.zeros(len(chunks), dtype=np.float64)
        if nonzero.any():
            sims[nonzero] = (matrix[nonzero] @ query_vector) / norms[nonzero]
        vector_scores = np.clip(sims, 0.0, 1.0)
    else:
        vector_scores = np.zeros(len(chunks), dtype=np.float64)

    results = []
    for i, chunk in enumerate(chunks):
        r = chunk.resource
        if kb_settings.search_method == 'keyword':
            score = keyword_map.get(str(chunk.pk), 0.0)
        elif kb_settings.search_method == 'vector':
            score = float(vector_scores[i])
        else:
            score = 0.55 * keyword_map.get(str(chunk.pk), 0.0) + 0.45 * float(vector_scores[i])

        c_tokens = set(tokenize(chunk.text))
        overlap = len(q_tokens & c_tokens)
        if kb_settings.rerank_enabled and kb_settings.rerank_model == 'lexical' and overlap:
            coverage = overlap / len(q_tokens)
            score = min(1.0, score * (1.0 + 0.25 * coverage))

        if score >= kb_settings.min_score:
            results.append({
                'resource_id': str(r.pk),
                'title': r.title,
                'author': r.author,
                'language': r.language,
                'subject': r.subject,
                'edition': r.edition,
                'category': r.category,
                'page_number': chunk.page_number,
                'chapter': chunk.chapter,
                'heading': chunk.heading,
                'text': chunk.text,
                'score': round(float(score), 4),
            })

    results.sort(key=lambda item: item['score'], reverse=True)
    return results[:kb_settings.top_k]


# --------------------------------------------------------------------------- #
# Dependency / validity management
# --------------------------------------------------------------------------- #
def invalidate_dependents(resource_id, reason=''):
    """Mark answers and knowledge packs depending on a resource for review."""
    rid = str(resource_id)
    answers = 0
    for ans in AnswerRecord.objects.filter(status='valid'):
        if rid in (ans.source_resource_ids or []):
            ans.status = 'stale'
            ans.save(update_fields=['status'])
            answers += 1
    packs = 0
    for pack in KnowledgePack.objects.filter(status='valid'):
        if rid in (pack.resource_ids or []):
            pack.status = 'stale'
            pack.save(update_fields=['status', 'updated_at'])
            packs += 1
    if answers or packs:
        log_event('invalidate', rid, f'{answers} answer(s) and {packs} knowledge pack(s) need review: {reason}')
    return {'answers': answers, 'packs': packs}


def delete_resource_files(resource):
    """Remove a resource's files from resources/ (never outside it)."""
    for rel in (resource.relative_path, resource.extracted_path, resource.processed_path):
        if not rel:
            continue
        try:
            path = resolve_resource_path(rel)
            if path.is_file():
                path.unlink()
        except ValueError:
            continue
