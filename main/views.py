import json
import os
import urllib.error
import urllib.request

from django.core.exceptions import ValidationError
from django.http import HttpResponseNotFound, JsonResponse
from django.shortcuts import render
from django.views.decorators.http import require_GET, require_POST

from . import kb
from .models import (
    AnswerRecord,
    KnowledgeBaseSettings,
    KnowledgeChunk,
    KnowledgeLog,
    KnowledgePack,
    Resource,
)

PAGES = {
    'messages': 'Messages',
    'knowledge-base': 'Knowledge Base',
    'fast-aq': 'Fast A&Q',
    'fast-knowledge': 'Fast Knowledge',
    'aq-log': 'A&Q Log',
    'bot-panel': 'Bot Panel',
    'model-panel': 'Model Panel',
    'deputy': 'Deputy',
    'events': 'Events',
    'users': 'Users',
    'permissions': 'Permissions',
    'settings': 'Settings',
}

CORE_URL = os.environ.get('MADAR_CORE_URL', 'http://127.0.0.1:8095')

KB_INT_FIELDS = ('chunk_size', 'chunk_overlap', 'top_k', 'max_workers', 'max_file_size_mb')
KB_FLOAT_FIELDS = ('min_score',)
KB_BOOL_FIELDS = ('rerank_enabled', 'background_processing', 'auto_index_on_upload', 'rebuild_index_on_settings_change')
KB_STR_FIELDS = ('embedding_model_path',)
KB_CHOICE_FIELDS = {
    'embedding_model': [c[0] for c in KnowledgeBaseSettings.EMBEDDING_CHOICES],
    'search_method': [c[0] for c in KnowledgeBaseSettings.SEARCH_CHOICES],
    'rerank_model': [c[0] for c in KnowledgeBaseSettings.RERANK_CHOICES],
    'index_format': [c[0] for c in KnowledgeBaseSettings.INDEX_FORMAT_CHOICES],
}
KB_INDEX_FIELDS = ('embedding_model', 'embedding_model_path', 'chunk_size', 'chunk_overlap', 'index_format', 'search_method', 'min_score', 'top_k', 'rerank_enabled')
RESOURCE_EDIT_FIELDS = ('title', 'author', 'language', 'subject', 'edition', 'category', 'is_active')


def index(request):
    page = request.GET.get('page', 'messages')
    if page not in PAGES:
        page = 'messages'
    if page == 'fast-aq' and request.method == 'POST':
        if not request.user.is_staff:
            return JsonResponse({'ok': False, 'error': 'Staff access required'}, status=403)
        if request.POST.get('action') == 'benchmark':
            response = _rust_kb_proxy('/fast-aq/benchmarks', 'POST', {
                'action': 'start', 'kind': request.POST.get('kind', ''),
                'reviewer': request.user.get_username(),
                'token': os.environ.get('MADAR_FAST_AQ_ADMIN_TOKEN', ''),
            })
            return _fast_aq_page(request, error=response.status_code != 202)
        if request.POST.get('action') == 'settings':
            try:
                ratio = int(request.POST.get('ratio', ''))
            except ValueError:
                return _fast_aq_page(request, error=True)
            response = _rust_kb_proxy('/fast-aq/settings', 'POST', {
                'ratio': ratio, 'token': os.environ.get('MADAR_FAST_AQ_ADMIN_TOKEN', ''),
            })
            return _fast_aq_page(request, error=response.status_code != 200)
        if request.POST.get('action') == 'approve':
            response = _rust_kb_proxy('/fast-aq/approve', 'POST', {
                'id': request.POST.get('entry_id', ''),
                'reviewer': request.user.get_username(),
                'token': os.environ.get('MADAR_FAST_AQ_ADMIN_TOKEN', ''),
            })
            return _fast_aq_page(request, error=response.status_code != 200)
        log_id = request.POST.get('log_id')
        if log_id:
            try:
                record = AnswerRecord.objects.get(pk=log_id)
            except (AnswerRecord.DoesNotExist, ValidationError, ValueError):
                return JsonResponse({'ok': False, 'error': 'Answer not found'}, status=404)
            payload = {'question': record.question, 'answer': record.answer,
                       'source_ids': record.source_resource_ids, 'language': 'und'}
        else:
            payload = {'question': request.POST.get('question', ''),
                       'answer': request.POST.get('answer', ''),
                       'language': request.POST.get('language', 'und'),
                       'source_ids': request.POST.get('source_ids', '').split()}
        response = _rust_kb_proxy('/fast-aq/drafts', 'POST', payload)
        return _fast_aq_page(request, saved=response.status_code == 201, error=response.status_code not in (201, 409), duplicate=response.status_code == 409)
    if page == 'fast-aq':
        return _fast_aq_page(request)
    if page == 'deputy':
        if not (request.user.is_authenticated and request.user.is_active and (request.user.is_staff or request.user.is_superuser)):
            return JsonResponse({'ok': False, 'error': 'Staff access required'}, status=403)
        tabs = [('general', 'General'), ('teachers', 'Teachers'), ('learning', 'Learning'),
                ('memory', 'Memory'), ('capabilities', 'Capabilities'),
                ('evaluation', 'Evaluation'), ('governance', 'Governance')]
        tab = request.GET.get('tab', 'general')
        if tab not in dict(tabs):
            tab = 'general'
        kernel_response = _rust_kb_proxy('/kernel/status')
        kernel_status = json.loads(kernel_response.content) if kernel_response.status_code == 200 else {}
        response = _rust_kb_proxy('/deputy/settings')
        data = json.loads(response.content)
        return render(request, 'index.html', {
            'active_page': page, 'page_title': PAGES[page], 'core_url': CORE_URL,
            'deputy_tabs': tabs, 'deputy_tab': tab,
            'deputy_settings': data.get('settings', {}),
            'kernel_status': kernel_status,
            'deputy_ready': response.status_code == 200 and data.get('ok', False),
        })
    kb_settings = KnowledgeBaseSettings.get_current()
    context = {
        'active_page': page,
        'page_title': PAGES[page],
        'core_url': CORE_URL,
        'kb_settings': kb_settings.to_dict(),
        'kb_choices': {
            'embedding_model': KnowledgeBaseSettings.EMBEDDING_CHOICES,
            'search_method': KnowledgeBaseSettings.SEARCH_CHOICES,
            'rerank_model': KnowledgeBaseSettings.RERANK_CHOICES,
            'index_format': KnowledgeBaseSettings.INDEX_FORMAT_CHOICES,
            'language': KnowledgeBaseSettings.LANGUAGE_CHOICES,
        },
        'kb_resources': Resource.objects.all()[:500],
        'kb_categories': Resource.CATEGORY_CHOICES,
        'kb_logs': KnowledgeLog.objects.all()[:50],
        'kb_answers': AnswerRecord.objects.all()[:50],
        'kb_packs': KnowledgePack.objects.all()[:50],
        'kb_stale_answers': AnswerRecord.objects.filter(status='stale').count(),
        'kb_stale_packs': KnowledgePack.objects.filter(status='stale').count(),
    }
    return render(request, 'index.html', context)


def deny_resources(request, unused_path=''):
    """Never expose resources/ files over HTTP."""
    return HttpResponseNotFound('Not found')


# --- Rust model core proxy (model settings stay in Rust) ---
@require_GET
def api_model_status(request):
    try:
        req = urllib.request.Request(CORE_URL + '/health', method='GET')
        with urllib.request.urlopen(req, timeout=3) as resp:
            data = json.loads(resp.read().decode('utf-8', errors='replace'))
        return JsonResponse({'ok': True, 'core': data})
    except Exception as e:
        return JsonResponse({'ok': False, 'error': str(e), 'core_url': CORE_URL}, status=503)


MODEL_RUNTIME_BOUNDS = {'chat_timeout_secs': (1, 3600), 'health_timeout_secs': (1, 60), 'max_context_tokens': (1024, 32768), 'n_gpu_layers': (-1, 2147483647), 'llama_port': (1, 65535), 'core_port': (1, 65535), 'threads': (0, 1024), 'ctx_size': (0, 1048576)}


def api_model_settings(request):
    if request.method == 'GET':
        try:
            req = urllib.request.Request(CORE_URL + '/settings', method='GET')
            with urllib.request.urlopen(req, timeout=5) as resp:
                data = json.loads(resp.read().decode('utf-8', errors='replace'))
            return JsonResponse({'ok': True, 'settings': data})
        except Exception as e:
            return JsonResponse({'ok': False, 'error': str(e)}, status=503)

    if request.method == 'POST':
        try:
            payload = json.loads(request.body.decode('utf-8'))
        except Exception:
            return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)
        try:
            if not isinstance(payload, dict):
                return JsonResponse({'ok': False, 'error': 'Expected JSON object'}, status=400)
            for key, (low, high) in MODEL_RUNTIME_BOUNDS.items():
                if key in payload and (type(payload[key]) is not int or not low <= payload[key] <= high):
                    return JsonResponse({'ok': False, 'error': f'{key} must be an integer in {low}..{high}'}, status=400)
            body = json.dumps(payload).encode('utf-8')
            req = urllib.request.Request(
                CORE_URL + '/settings',
                data=body,
                headers={'Content-Type': 'application/json'},
                method='POST',
            )
            with urllib.request.urlopen(req, timeout=30) as resp:
                data = json.loads(resp.read().decode('utf-8', errors='replace'))
            return JsonResponse(data)
        except urllib.error.HTTPError as e:
            try:
                data = json.loads(e.read().decode('utf-8', errors='replace'))
            except Exception:
                data = {'ok': False, 'error': str(e)}
            return JsonResponse(data, status=e.code)
        except Exception as e:
            return JsonResponse({'ok': False, 'error': f'Model core unavailable: {e}'}, status=503)

    return JsonResponse({'ok': False, 'error': 'Method not allowed'}, status=405)


@require_POST
def api_chat(request):
    """Proxy grounded chat to Rust, which owns retrieval and model execution."""
    try:
        payload = json.loads(request.body.decode('utf-8'))
    except Exception:
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)

    message = (payload.get('message') or '').strip()
    if not message:
        return JsonResponse({'ok': False, 'error': 'Message is empty'}, status=400)

    # Rust owns retrieval and grounding; never pass Python-generated sources.
    core_payload = {'message': message, 'grounded': True}
    try:
        body = json.dumps(core_payload).encode('utf-8')
        req = urllib.request.Request(
            CORE_URL + '/chat',
            data=body,
            headers={'Content-Type': 'application/json'},
            method='POST',
        )
        with urllib.request.urlopen(req, timeout=180) as resp:
            data = json.loads(resp.read().decode('utf-8', errors='replace'))
    except urllib.error.HTTPError as e:
        try:
            data = json.loads(e.read().decode('utf-8', errors='replace'))
        except Exception:
            data = {'ok': False, 'error': str(e)}
        return JsonResponse(data, status=e.code)
    except Exception as e:
        return JsonResponse({'ok': False, 'error': f'Rust model core unavailable: {e}'}, status=503)

    reply = data.get('reply', '')
    refusal = bool(data.get('refusal'))
    sources = data.get('public_sources', [])
    AnswerRecord.objects.create(
        question=message[:4000],
        answer=reply[:20000],
        source_resource_ids=[] if refusal else [s['resource_id'] for s in sources],
        status='no-source' if refusal else 'valid',
    )
    return JsonResponse({
        'ok': True,
        'reply': reply,
        'sources': [] if refusal else sources,
        'retrieval': {'method': 'rust', 'candidates': 0 if refusal else len(sources)},
    })


# --- Madar-LLM v2 model evolution status (read-only, staff only) ---
@require_GET
def api_model_evolution_status(request):
    """Proxy the Rust evolution status; never mutates the registry or chat model."""
    if not (request.user.is_authenticated and request.user.is_active and (request.user.is_staff or request.user.is_superuser)):
        return JsonResponse({'ok': False, 'error': 'Staff access required'}, status=403)
    token = os.environ.get('MADAR_EVOLUTION_ADMIN_TOKEN', '')
    if len(token) < 32:
        return JsonResponse({'ok': False, 'error': 'Evolution status token is not configured on the server'}, status=503)
    try:
        body = json.dumps({'action': 'status', 'token': token}).encode('utf-8')
        req = urllib.request.Request(
            CORE_URL + '/model-evolution/status',
            data=body,
            headers={'Content-Type': 'application/json'},
            method='POST',
        )
        with urllib.request.urlopen(req, timeout=10) as resp:
            data = json.loads(resp.read().decode('utf-8', errors='replace'))
        return JsonResponse(data)
    except urllib.error.HTTPError as e:
        try:
            data = json.loads(e.read().decode('utf-8', errors='replace'))
        except Exception:
            data = {'ok': False, 'error': str(e)}
        return JsonResponse(data, status=e.code)
    except Exception as e:
        return JsonResponse({'ok': False, 'error': f'Model core unavailable: {e}'}, status=503)


EVOLUTION_INT_BOUNDS = {
    'min_idle_secs': (0, 604800),
    'max_gpu_mem_used_mb': (0, 1048576),
    'nightly_lora_rank': (1, 1024),
    'nightly_lora_alpha': (1, 4096),
    'nightly_min_samples': (0, 10000000),
    'weekly_min_samples': (0, 10000000),
    'weekly_interval_secs': (0, 2592000),
}
EVOLUTION_TEXT_FIELDS = ('safetensors_dir', 'gguf_dir', 'base_model')


@require_POST
def api_model_evolution_settings(request):
    """Save evolution settings via the Rust core (staff only).

    Accepts a per-track language-mix update (track + three ppm values) and/or
    scalar gate settings (enabled, idle/GPU thresholds, LoRA sizes, sample
    minima, artifact dirs, base model). Everything is validated here and
    again in Rust before it is persisted in MySQL KV. These settings only
    arm/configure the governed evolution path; this endpoint never starts
    training and never switches the chat model.
    """
    if not (request.user.is_authenticated and request.user.is_active and (request.user.is_staff or request.user.is_superuser)):
        return JsonResponse({'ok': False, 'error': 'Staff access required'}, status=403)
    token = os.environ.get('MADAR_EVOLUTION_ADMIN_TOKEN', '')
    if len(token) < 32:
        return JsonResponse({'ok': False, 'error': 'Evolution settings token is not configured on the server'}, status=503)
    try:
        payload = json.loads(request.body.decode('utf-8'))
    except Exception:
        return JsonResponse({'ok': False, 'error': 'Invalid JSON'}, status=400)
    if not isinstance(payload, dict):
        return JsonResponse({'ok': False, 'error': 'Expected JSON object'}, status=400)
    forward = {'token': token}
    lang_keys = ('track', 'lang_fa_af_ppm', 'lang_en_ppm', 'lang_ar_ppm')
    if any(key in payload for key in lang_keys):
        track = payload.get('track')
        if track not in ('weekly_books', 'nightly_experience'):
            return JsonResponse({'ok': False, 'error': 'Unknown track'}, status=400)
        values = {}
        for key in lang_keys[1:]:
            value = payload.get(key)
            if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= 1000000:
                return JsonResponse({'ok': False, 'error': 'Language targets must be integers from 0 to 1000000'}, status=400)
            values[key] = value
        if sum(values.values()) != 1000000:
            return JsonResponse({'ok': False, 'error': 'Language targets must sum to 1000000 ppm'}, status=400)
        forward['track'] = track
        forward.update(values)
    if 'enabled' in payload:
        if not isinstance(payload['enabled'], bool):
            return JsonResponse({'ok': False, 'error': 'enabled must be a boolean'}, status=400)
        forward['enabled'] = payload['enabled']
    for key, (low, high) in EVOLUTION_INT_BOUNDS.items():
        if key in payload:
            value = payload[key]
            if isinstance(value, bool) or not isinstance(value, int) or not low <= value <= high:
                return JsonResponse({'ok': False, 'error': f'{key} must be an integer in {low}..{high}'}, status=400)
            forward[key] = value
    for key in EVOLUTION_TEXT_FIELDS:
        if key in payload:
            value = payload[key]
            if not isinstance(value, str):
                return JsonResponse({'ok': False, 'error': f'{key} must be a string'}, status=400)
            value = value.strip()
            if not value or len(value) > 1000 or any(ord(c) < 32 or ord(c) == 127 for c in value):
                return JsonResponse({'ok': False, 'error': f'invalid {key}'}, status=400)
            if key == 'base_model' and not value.startswith('Qwen/'):
                return JsonResponse({'ok': False, 'error': 'base_model must be a Qwen/ model id'}, status=400)
            forward[key] = value
    if len(forward) == 1:
        return JsonResponse({'ok': False, 'error': 'No settings fields provided'}, status=400)
    try:
        body = json.dumps(forward).encode('utf-8')
        req = urllib.request.Request(
            CORE_URL + '/model-evolution/settings',
            data=body,
            headers={'Content-Type': 'application/json'},
            method='POST',
        )
        with urllib.request.urlopen(req, timeout=10) as resp:
            data = json.loads(resp.read().decode('utf-8', errors='replace'))
        return JsonResponse(data)
    except urllib.error.HTTPError as e:
        try:
            data = json.loads(e.read().decode('utf-8', errors='replace'))
        except Exception:
            data = {'ok': False, 'error': str(e)}
        return JsonResponse(data, status=e.code)
    except Exception as e:
        return JsonResponse({'ok': False, 'error': f'Model core unavailable: {e}'}, status=503)


@require_POST
def api_model_evolution_export(request):
    """Export NEW samples for one track via the Rust core (staff only).

    The core re-evaluates the idle gate live and refuses with 409 unless it
    allows the track right now; that refusal passes through unchanged. On
    success the response carries the repo-relative job directory
    (model_evolution/exports/<track>/<yyyymmdd>-<salt>/) that the governed
    training runner consumes. Nothing here trains or promotes a model.
    """
    if not (request.user.is_authenticated and request.user.is_active and (request.user.is_staff or request.user.is_superuser)):
        return JsonResponse({'ok': False, 'error': 'Staff access required'}, status=403)
    token = os.environ.get('MADAR_EVOLUTION_ADMIN_TOKEN', '')
    if len(token) < 32:
        return JsonResponse({'ok': False, 'error': 'Evolution export token is not configured on the server'}, status=503)
    try:
        payload = json.loads(request.body.decode('utf-8'))
    except Exception:
        return JsonResponse({'ok': False, 'error': 'Invalid JSON'}, status=400)
    track = payload.get('track') if isinstance(payload, dict) else None
    if track not in ('weekly_books', 'nightly_experience'):
        return JsonResponse({'ok': False, 'error': 'Unknown track'}, status=400)
    try:
        body = json.dumps({'token': token, 'track': track}).encode('utf-8')
        req = urllib.request.Request(
            CORE_URL + '/model-evolution/export',
            data=body,
            headers={'Content-Type': 'application/json'},
            method='POST',
        )
        with urllib.request.urlopen(req, timeout=120) as resp:
            data = json.loads(resp.read().decode('utf-8', errors='replace'))
        return JsonResponse(data)
    except urllib.error.HTTPError as e:
        try:
            data = json.loads(e.read().decode('utf-8', errors='replace'))
        except Exception:
            data = {'ok': False, 'error': str(e)}
        return JsonResponse(data, status=e.code)
    except Exception as e:
        return JsonResponse({'ok': False, 'error': f'Model core unavailable: {e}'}, status=503)


# --- Knowledge Base settings (DB-backed, Model Panel tab) ---
def api_kb_settings(request):
    if request.method == 'GET':
        response = _rust_kb_proxy('/kb/settings')
        if response.status_code != 200:
            return response
        return JsonResponse({'ok': True, 'settings': json.loads(response.content)})
    if request.method != 'POST':
        return JsonResponse({'ok': False, 'error': 'Method not allowed'}, status=405)
    try:
        payload = json.loads(request.body)
        if not isinstance(payload, dict):
            raise ValueError()
    except (ValueError, UnicodeError):
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)
    return _rust_kb_proxy('/kb/settings', 'POST', payload)


# --- Knowledge Base resource management ---
@require_GET
def api_kb_resources(request):
    response = _rust_kb_proxy('/kb/books')
    if response.status_code != 200:
        return response
    data = json.loads(response.content)
    if not data.get('ok'):
        return response
    resources = [_book_for_ui(b) for b in data['books']]
    return JsonResponse({'ok': True, 'resources': resources,
        'index': {'version': None, 'chunks': sum(b.get('chunk_count') or 0 for b in resources)},
        'validity': {
            'stale_answers': AnswerRecord.objects.filter(status='stale').count(),
            'stale_packs': KnowledgePack.objects.filter(status='stale').count(),
        }})


def _book_for_ui(book):
    return {**book, 'id': book['book_id'], 'title': book['book_name'],
        'chunk_count': book.get('total_chunks'), 'page_count': book.get('total_pages'),
        'indexed_at': book.get('indexing_date')}


@require_POST
def api_kb_upload(request):
    """Forward uploads to Rust; Rust owns storage, MySQL and indexing."""
    files = request.FILES.getlist('files') or request.FILES.getlist('file')
    if not files:
        return JsonResponse({'ok': False, 'error': 'No file uploaded.'}, status=400)
    category = (request.POST.get('category') or 'book').strip().lower()
    language = (request.POST.get('language') or 'fa').strip().lower()
    if category not in {c[0] for c in Resource.CATEGORY_CHOICES}:
        return JsonResponse({'ok': False, 'error': 'Invalid category.'}, status=400)
    if language not in {c[0] for c in KnowledgeBaseSettings.LANGUAGE_CHOICES}:
        return JsonResponse({'ok': False, 'error': 'Invalid language.'}, status=400)
    if request.POST.get('is_active', 'true').lower() in ('false', '0', 'no', 'off'):
        return JsonResponse({'ok': False, 'error': 'Inactive uploads are not yet supported by Rust.'}, status=400)
    fields = {'category': category, 'language': language}
    for key, limit in [('author', 255), ('subject', 255), ('edition', 80), ('title', 255)]:
        fields[key] = (request.POST.get(key) or '').strip()[:limit]
    if len(files) > 1:
        fields.pop('title', None)
    uploaded, errors = [], []
    processing_modes = []
    for f in files:
        name = os.path.basename(f.name or 'resource')
        if not f.size or os.path.splitext(name)[1].lower() not in {'.pdf', '.txt', '.docx'}:
            errors.append(f'{name}: empty or unsupported file (PDF, TXT, DOCX only).')
            continue
        boundary = 'madar-' + os.urandom(24).hex()
        chunks = []
        for key, value in fields.items():
            chunks.append(f'--{boundary}\r\nContent-Disposition: form-data; name="{key}"\r\n\r\n{value}\r\n'.encode('utf-8'))
        safe_name = name.replace('"', '_').replace('\r', '_').replace('\n', '_')
        chunks.append(f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="{safe_name}"\r\nContent-Type: application/octet-stream\r\n\r\n'.encode('utf-8'))
        chunks.extend(f.chunks())
        chunks.append(f'\r\n--{boundary}--\r\n'.encode('ascii'))
        req = urllib.request.Request(CORE_URL + '/kb/upload', data=b''.join(chunks),
            headers={'Content-Type': 'multipart/form-data; boundary=' + boundary}, method='POST')
        try:
            with urllib.request.urlopen(req, timeout=600) as resp:
                data = json.loads(resp.read().decode('utf-8'))
            uploaded.extend(data.get('uploaded', []))
            if data.get('uploaded'):
                mode = (data.get('processing') or {}).get('background_processing')
                processing_modes.append(mode if type(mode) is bool else None)
        except urllib.error.HTTPError as e:
            errors.append(f'{name}: Rust upload failed (HTTP {e.code}).')
        except Exception as e:
            errors.append(f'{name}: Rust upload outcome uncertain: {e}')
    mode = processing_modes[0] if processing_modes and all(m == processing_modes[0] for m in processing_modes) else None
    return JsonResponse({'ok': bool(uploaded), 'uploaded': uploaded, 'errors': errors,
                         'processing': {'background_processing': mode},
                         'error': '; '.join(errors) if not uploaded else ''},
                        status=200 if uploaded else 400)


@require_POST
def api_kb_resource_update(request, resource_id):
    """Edit metadata, category, or active state; revalidate dependent answers/packs."""
    try:
        payload = json.loads(request.body.decode('utf-8'))
        if not isinstance(payload, dict):
            raise ValueError()
    except (ValueError, UnicodeError):
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)
    if 'is_active' in payload:
        if set(payload) != {'is_active'} or type(payload['is_active']) is not bool:
            return JsonResponse({'ok': False, 'error': 'Expected a boolean is_active toggle.'}, status=400)
        return _rust_kb_proxy(f'/kb/books/{resource_id}/active', 'POST', payload)
    resource = Resource.objects.filter(pk=resource_id).first()
    if not resource:
        return JsonResponse({'ok': False, 'error': 'Resource not found.'}, status=404)

    changes = []
    for field in RESOURCE_EDIT_FIELDS:
        if field not in payload:
            continue
        value = payload[field]
        if field == 'is_active':
            value = bool(value)
        elif field == 'category':
            value = str(value).strip().lower()
            if value not in {c[0] for c in Resource.CATEGORY_CHOICES}:
                return JsonResponse({'ok': False, 'error': 'Invalid category.'}, status=400)
        elif field == 'language':
            value = str(value).strip().lower()
            if value not in {c[0] for c in KnowledgeBaseSettings.LANGUAGE_CHOICES}:
                return JsonResponse({'ok': False, 'error': 'Invalid language.'}, status=400)
        else:
            value = str(value or '').strip()[:255]
            if field == 'title' and not value:
                return JsonResponse({'ok': False, 'error': 'Title cannot be empty.'}, status=400)
        if getattr(resource, field) != value:
            setattr(resource, field, value)
            changes.append(field)

    if not changes:
        return JsonResponse({'ok': True, 'resource': resource.to_dict(), 'invalidated': {'answers': 0, 'packs': 0}})

    resource.save()
    kb.log_event('edit' if 'is_active' not in changes else 'toggle', resource.pk, f'Updated {", ".join(changes)}.')
    if any(f in changes for f in ('title', 'author')):
        kb.refresh_fts_for_resource(resource)
    rebuilt = None
    if 'is_active' in changes:
        rebuilt = kb.rebuild_index()
    invalidated = kb.invalidate_dependents(resource.pk, f'resource changed: {", ".join(changes)}')
    return JsonResponse({'ok': True, 'resource': resource.to_dict(), 'invalidated': invalidated, 'rebuilt': rebuilt})


@require_POST
def api_kb_rebuild_index(request):
    return _rust_kb_proxy('/kb/rebuild-index', 'POST', {})


@require_POST
def api_kb_reprocess(request, resource_id):
    return _rust_kb_proxy(f'/kb/books/{resource_id}/reindex', 'POST', {})


@require_POST
def api_kb_delete(request, resource_id):
    # Legacy rows are not deleted here. Rust owns the canonical book.
    return _rust_kb_proxy(f'/kb/books/{resource_id}/delete', 'POST', {})


@require_GET
def api_kb_logs(request):
    response = _rust_kb_proxy('/kb/logs')
    if response.status_code != 200:
        return response
    data = json.loads(response.content)
    for log in data.get('logs', []):
        log['resource_id'] = log.get('book_id')
    data['validity'] = {
        'stale_answers': AnswerRecord.objects.filter(status='stale').count(),
        'stale_packs': KnowledgePack.objects.filter(status='stale').count(),
    }
    return JsonResponse(data)


def api_kb_packs(request):
    """Knowledge packs: create/inspect bundles whose validity depends on resources."""
    if request.method == 'GET':
        return JsonResponse({
            'ok': True,
            'packs': [
                {
                    'id': str(p.pk), 'name': p.name, 'description': p.description,
                    'resource_ids': p.resource_ids, 'status': p.status,
                }
                for p in KnowledgePack.objects.all()[:100]
            ],
        })
    if request.method != 'POST':
        return JsonResponse({'ok': False, 'error': 'Method not allowed'}, status=405)
    try:
        payload = json.loads(request.body.decode('utf-8'))
    except Exception:
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)
    name = (payload.get('name') or '').strip()
    ids = [str(x) for x in (payload.get('resource_ids') or [])]
    if not name:
        return JsonResponse({'ok': False, 'error': 'Pack name is required.'}, status=400)
    valid_ids = set(str(x) for x in Resource.objects.filter(pk__in=ids).values_list('pk', flat=True))
    pack = KnowledgePack.objects.create(
        name=name[:255],
        description=(payload.get('description') or '')[:2000],
        resource_ids=[x for x in ids if x in valid_ids],
    )
    kb.log_event('index', '', f'Created knowledge pack "{pack.name}" with {len(pack.resource_ids)} resource(s).')
    return JsonResponse({'ok': True, 'pack': {
        'id': str(pack.pk), 'name': pack.name, 'description': pack.description,
        'resource_ids': pack.resource_ids, 'status': pack.status,
    }})


@require_POST
def api_kb_search(request):
    try:
        payload = json.loads(request.body.decode('utf-8'))
    except (ValueError, UnicodeError):
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)
    if not isinstance(payload, dict):
        return JsonResponse({'ok': False, 'error': 'Expected JSON object'}, status=400)
    return _rust_kb_proxy('/kb/search', 'POST', payload)


def _rust_kb_proxy(path, method='GET', payload=None):
    try:
        req = urllib.request.Request(
            CORE_URL + path,
            data=None if payload is None else json.dumps(payload).encode('utf-8'),
            headers={'Content-Type': 'application/json'},
            method=method,
        )
        with urllib.request.urlopen(req, timeout=600) as resp:
            data = json.loads(resp.read().decode('utf-8'))
        return JsonResponse(data)
    except urllib.error.HTTPError as e:
        try:
            data = json.loads(e.read().decode('utf-8'))
        except (ValueError, UnicodeError):
            data = {'ok': False, 'error': str(e)}
        return JsonResponse(data, status=e.code)
    except Exception as e:
        return JsonResponse({'ok': False, 'error': f'Rust core unavailable: {e}'}, status=503)


def _fast_aq_page(request, saved=False, error=False, duplicate=False):
    context = {'active_page': 'fast-aq', 'page_title': PAGES['fast-aq'],
               'core_url': CORE_URL, 'fast_aq_saved': saved, 'fast_aq_error': error, 'fast_aq_duplicate': duplicate}
    context['fast_aq_tab'] = 'settings' if request.GET.get('tab') == 'settings' or request.POST.get('action') in ('settings', 'benchmark') else 'answers'
    if request.user.is_staff:
        benchmark_response = _rust_kb_proxy('/fast-aq/benchmarks', 'POST', {
            'action': 'status', 'token': os.environ.get('MADAR_FAST_AQ_ADMIN_TOKEN', ''),
        })
        context['benchmark_ready'] = benchmark_response.status_code == 200
        context['benchmark_status'] = json.loads(benchmark_response.content) if context['benchmark_ready'] else {}
        index_response = _rust_kb_proxy('/fast-aq/index-status')
        context['fast_aq_index'] = json.loads(index_response.content) if index_response.status_code == 200 else {}
        settings_response = _rust_kb_proxy('/fast-aq/settings')
        settings_data = json.loads(settings_response.content)
        context['fast_aq_settings_ready'] = settings_response.status_code == 200 and settings_data.get('ok', False)
        context['fast_aq_ratio'] = settings_data.get('ratio')
        context['fast_aq_kb_ratio'] = settings_data.get('kb_ratio')
        response = _rust_kb_proxy('/fast-aq/entries')
        data = json.loads(response.content)
        context['fast_aq_list_ready'] = response.status_code == 200 and data.get('ok', False)
        context['fast_aq_entries'] = data.get('entries', []) if context['fast_aq_list_ready'] else []
    return render(request, 'index.html', context)
