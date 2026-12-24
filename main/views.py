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
    'aq-log': 'A&Q Log',
    'bot-panel': 'Bot Panel',
    'model-panel': 'Model Panel',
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
    """RAG chat: retrieve KB chunks, send only those + question to the local model."""
    try:
        payload = json.loads(request.body.decode('utf-8'))
    except Exception:
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)

    message = (payload.get('message') or '').strip()
    if not message:
        return JsonResponse({'ok': False, 'error': 'Message is empty'}, status=400)

    kb_settings = KnowledgeBaseSettings.get_current()
    try:
        contexts = kb.search_knowledge(message, kb_settings)
    except Exception as e:
        return JsonResponse({'ok': False, 'error': f'Knowledge retrieval failed: {e}'}, status=503)

    # Django only supplies retrieved passages; all model-facing logic (context
    # assembly, [i] citation labels, grounding prompt, refusal policy, model call)
    # is implemented in the Rust model core.
    sources = []
    core_sources = []
    for i, c in enumerate(contexts, start=1):
        sources.append({
            'index': i,
            'resource_id': c['resource_id'],
            'title': c['title'],
            'author': c.get('author', ''),
            'page_number': c.get('page_number'),
            'chapter': c.get('chapter', ''),
            'heading': c.get('heading', ''),
            'score': c['score'],
        })
        core_sources.append({
            'index': i,
            'title': c['title'],
            'author': c.get('author', ''),
            'page_number': c.get('page_number'),
            'chapter': c.get('chapter', ''),
            'heading': c.get('heading', ''),
            'text': c['text'],
        })

    core_payload = {
        'message': message,
        'sources': core_sources,
        'grounded': True,
    }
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
        'retrieval': {
            'method': kb_settings.search_method,
            'top_k': kb_settings.top_k,
            'min_score': kb_settings.min_score,
            'rerank': kb_settings.rerank_enabled,
            'candidates': 0 if refusal else len(contexts),
        },
    })


# --- Knowledge Base settings (DB-backed, Model Panel tab) ---
def api_kb_settings(request):
    kb_settings = KnowledgeBaseSettings.get_current()
    if request.method == 'GET':
        return JsonResponse({'ok': True, 'settings': kb_settings.to_dict()})

    if request.method != 'POST':
        return JsonResponse({'ok': False, 'error': 'Method not allowed'}, status=405)

    try:
        payload = json.loads(request.body.decode('utf-8'))
    except Exception:
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)

    errors = {}
    for field in KB_INT_FIELDS:
        if field in payload:
            try:
                setattr(kb_settings, field, int(payload[field]))
            except (TypeError, ValueError):
                errors[field] = 'Must be an integer.'
    for field in KB_FLOAT_FIELDS:
        if field in payload:
            try:
                setattr(kb_settings, field, float(payload[field]))
            except (TypeError, ValueError):
                errors[field] = 'Must be a number.'
    for field in KB_BOOL_FIELDS:
        if field in payload:
            setattr(kb_settings, field, bool(payload[field]))
    for field in KB_STR_FIELDS:
        if field in payload:
            setattr(kb_settings, field, str(payload[field]).strip()[:500])
    for field, allowed in KB_CHOICE_FIELDS.items():
        if field in payload:
            value = str(payload[field])
            if value not in allowed:
                errors[field] = f'Invalid choice (allowed: {", ".join(allowed)}).'
            else:
                setattr(kb_settings, field, value)

    if errors:
        return JsonResponse({'ok': False, 'error': 'Invalid settings', 'field_errors': errors}, status=400)
    try:
        kb_settings.full_clean()
    except ValidationError as e:
        return JsonResponse({'ok': False, 'error': 'Invalid settings', 'field_errors': e.message_dict}, status=400)

    previous = KnowledgeBaseSettings.objects.filter(pk=1).values(*KB_INDEX_FIELDS).first() or {}
    changed_index = any(str(previous.get(f)) != str(getattr(kb_settings, f)) for f in KB_INDEX_FIELDS)
    kb_settings.save()
    kb.log_event('settings', '', 'Updated Knowledge Base settings.' + (' (index-affecting)' if changed_index else ''))

    rebuilt = None
    if kb_settings.rebuild_index_on_settings_change and changed_index:
        rebuilt = kb.rebuild_index(kb_settings)

    return JsonResponse({'ok': True, 'settings': kb_settings.to_dict(), 'rebuilt': rebuilt})


# --- Knowledge Base resource management ---
@require_GET
def api_kb_resources(request):
    kb_settings = KnowledgeBaseSettings.get_current()
    return JsonResponse({
        'ok': True,
        'resources': [r.to_dict() for r in Resource.objects.all()[:500]],
        'index': {
            'version': kb_settings.index_version,
            'format': kb_settings.index_format,
            'chunks': KnowledgeChunk.objects.filter(resource__is_active=True, resource__status='indexed').count(),
            'last_rebuilt_at': kb_settings.last_index_rebuilt_at.isoformat() if kb_settings.last_index_rebuilt_at else None,
        },
        'validity': {
            'stale_answers': AnswerRecord.objects.filter(status='stale').count(),
            'stale_packs': KnowledgePack.objects.filter(status='stale').count(),
        },
    })


@require_POST
def api_kb_upload(request):
    kb.ensure_resource_dirs()
    kb_settings = KnowledgeBaseSettings.get_current()
    files = request.FILES.getlist('files') or request.FILES.getlist('file')
    if not files:
        return JsonResponse({'ok': False, 'error': 'No file uploaded.'}, status=400)

    category = (request.POST.get('category') or 'book').strip().lower()
    if category not in {c[0] for c in Resource.CATEGORY_CHOICES}:
        return JsonResponse({'ok': False, 'error': 'Invalid category.'}, status=400)
    language = (request.POST.get('language') or 'fa').strip().lower()
    if language not in {c[0] for c in KnowledgeBaseSettings.LANGUAGE_CHOICES}:
        return JsonResponse({'ok': False, 'error': 'Invalid language.'}, status=400)
    author = (request.POST.get('author') or '').strip()[:255]
    subject = (request.POST.get('subject') or '').strip()[:255]
    edition = (request.POST.get('edition') or '').strip()[:80]
    is_active = (request.POST.get('is_active', 'true').lower() not in ('false', '0', 'no', 'off'))

    max_bytes = kb_settings.max_file_size_mb * 1024 * 1024
    created_ids = []
    uploaded = []
    errors = []

    for uploaded_file in files:
        name = os.path.basename(uploaded_file.name or 'resource')
        if uploaded_file.size > max_bytes:
            errors.append(f'{name}: exceeds the {kb_settings.max_file_size_mb} MB limit.')
            continue
        if uploaded_file.size == 0:
            errors.append(f'{name}: file is empty.')
            continue
        ext = os.path.splitext(name)[1].lower()
        if ext not in {'.pdf', '.txt', '.docx', '.md', '.markdown', '.csv', '.json', '.jsonl', '.xml', '.html', '.htm', '.log', '.rst', '.yaml', '.yml'}:
            errors.append(f'{name}: unsupported file type. Upload PDF, TXT or DOCX.')
            continue

        dest = kb.safe_original_path(name)
        with dest.open('wb') as out:
            for chunk in uploaded_file.chunks():
                out.write(chunk)

        title = (request.POST.get('title') or '').strip()[:255] if len(files) == 1 else ''
        title = title or (os.path.splitext(name)[0] or name)[:255]
        resource = Resource.objects.create(
            title=title,
            author=author,
            language=language,
            subject=subject,
            edition=edition,
            category=category,
            is_active=is_active,
            original_filename=name,
            relative_path=kb.to_relative(dest),
            file_size=uploaded_file.size,
            mime_type=getattr(uploaded_file, 'content_type', '') or '',
            status='uploaded',
        )
        kb.log_event('upload', resource.pk, f'Uploaded {name} ({uploaded_file.size} bytes) as {resource.pk}.')
        created_ids.append(resource.pk)
        uploaded.append(resource.to_dict())

    if not created_ids:
        return JsonResponse({'ok': False, 'error': '; '.join(errors) or 'No valid files.'}, status=400)

    kb.schedule_processing(created_ids, kb_settings)
    return JsonResponse({
        'ok': True,
        'uploaded': uploaded,
        'errors': errors,
        'processing': {
            'background_processing': kb_settings.background_processing,
            'max_workers': kb_settings.max_workers,
            'chunk_size': kb_settings.chunk_size,
            'chunk_overlap': kb_settings.chunk_overlap,
            'embedding_model': kb_settings.embedding_model,
            'auto_index_on_upload': kb_settings.auto_index_on_upload,
        },
    })


@require_POST
def api_kb_resource_update(request, resource_id):
    """Edit metadata, category, or active state; revalidate dependent answers/packs."""
    resource = Resource.objects.filter(pk=resource_id).first()
    if not resource:
        return JsonResponse({'ok': False, 'error': 'Resource not found.'}, status=404)
    try:
        payload = json.loads(request.body.decode('utf-8'))
    except Exception:
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)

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
    result = kb.rebuild_index()
    return JsonResponse({'ok': True, **result})


@require_POST
def api_kb_reprocess(request, resource_id):
    resource = Resource.objects.filter(pk=resource_id).first()
    if not resource:
        return JsonResponse({'ok': False, 'error': 'Resource not found.'}, status=404)
    kb.schedule_processing([resource.pk])
    return JsonResponse({'ok': True, 'resource': resource.to_dict()})


@require_POST
def api_kb_delete(request, resource_id):
    resource = Resource.objects.filter(pk=resource_id).first()
    if not resource:
        return JsonResponse({'ok': False, 'error': 'Resource not found.'}, status=404)
    invalidated = kb.invalidate_dependents(resource.pk, 'resource deleted')
    kb.delete_resource_files(resource)
    KnowledgeLog.objects.filter(resource_id=str(resource.pk)).delete()
    kb._fts_clear(resource.pk)
    resource.delete()
    rebuilt = kb.rebuild_index()
    kb.log_event('delete', resource_id, f'Deleted resource and invalidated dependent items.')
    return JsonResponse({'ok': True, 'index_version': rebuilt['index_version'], 'invalidated': invalidated})


@require_GET
def api_kb_logs(request):
    return JsonResponse({
        'ok': True,
        'logs': [log.to_dict() for log in KnowledgeLog.objects.all()[:100]],
        'validity': {
            'stale_answers': AnswerRecord.objects.filter(status='stale').count(),
            'stale_packs': KnowledgePack.objects.filter(status='stale').count(),
        },
    })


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
    """Fast Knowledge endpoint: lexical/semantic/hybrid search over indexed KB."""
    try:
        payload = json.loads(request.body.decode('utf-8'))
    except Exception:
        return JsonResponse({'ok': False, 'error': 'Invalid JSON body'}, status=400)
    kb_settings = KnowledgeBaseSettings.get_current()
    query = (payload.get('query') or '').strip()
    try:
        results = kb.search_knowledge(query, kb_settings)
    except Exception as e:
        return JsonResponse({'ok': False, 'error': str(e)}, status=503)
    return JsonResponse({
        'ok': True,
        'query': query,
        'results': results,
        'settings': {
            'search_method': kb_settings.search_method,
            'top_k': kb_settings.top_k,
            'min_score': kb_settings.min_score,
            'rerank_enabled': kb_settings.rerank_enabled,
            'embedding_model': kb_settings.embedding_model,
        },
    })
