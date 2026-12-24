"""End-to-end calibration of real MADAR KB pipeline (SQLite FTS5 + embeddings).

Uses an isolated in-memory DB and synthetic scientific documents to measure
Recall@K, MRR, false-positive rate and query latency, then recommends defaults.

Run:
    cd D:\Project\Madar
    .\venv\Scripts\python.exe doc\kb-calibration.py
"""
import importlib.util
import os
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
os.environ.setdefault('DJANGO_SETTINGS_MODULE', 'config.settings')

import django
from django.conf import settings
settings.DATABASES['default'] = {'ENGINE': 'django.db.backends.sqlite3', 'NAME': ':memory:'}
django.setup()

from django.core.management import call_command
call_command('migrate', verbosity=0)

from main import kb
from main.models import KnowledgeBaseSettings, Resource

spec = importlib.util.spec_from_file_location('kbexp', ROOT / 'doc' / 'kb-defaults-experiment.py')
exp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(exp)

OUT_OF_SCOPE = [
    'weather forecast for tomorrow in Tehran',
    'recipe for baking chocolate cake with almonds',
    'latest football match score and player transfers',
    'how to repair a leaking kitchen faucet pipe',
    'stock market closing prices of technology companies',
    'ترافیک خیابان‌های تهران در ساعات پیک',
    'دستور پخت قورمه سبزی با لوپیا',
    'نتیجه مسابقه فوتبال تیم ملی',
]


def seed_corpus(settings_obj):
    Resource.objects.all().delete()
    kb._fts_clear()
    kb.ensure_resource_dirs()
    for doc in exp.DOCS:
        pages = []
        for ch in range(1, 4):
            body = '\n\n'.join(
                [f'Chapter {ch}: {doc["title"]}'] +
                [f'{fact} (Section {ch}.{i + 1}, {doc["title"]}.)' for i, fact in enumerate(doc['facts'])]
            )
            pages.append(body)
        structured = kb._parse_pages_with_headings(pages)
        chunks = kb.build_chunks(structured, settings_obj.chunk_size, settings_obj.chunk_overlap)
        r = Resource.objects.create(
            title=doc['title'], category='book', status='indexed',
            original_filename=doc['title'] + '.txt',
            relative_path='resources/originals/seed.txt',
            chunk_count=len(chunks), page_count=1,
        )
        for idx, spec_chunk in enumerate(chunks):
            ch = kb.KnowledgeChunk(
                resource=r, chunk_index=idx,
                page_number=spec_chunk.get('page_number'),
                chapter=spec_chunk.get('chapter', ''),
                heading=spec_chunk.get('heading', ''),
                text=spec_chunk['text'],
                token_count=len(kb.tokenize(spec_chunk['text'])),
            )
            ch.set_embedding(kb.local_hash_embedding(spec_chunk['text']))
            ch.save()
            kb._fts_insert(ch)
    return kb.KnowledgeChunk.objects.count()


def evaluate(settings_obj):
    hits = 0
    reciprocal = 0.0
    t0 = time.perf_counter()
    for query, expected in exp.QUERIES:
        results = kb.search_knowledge(query, settings_obj)
        rank = next((i + 1 for i, item in enumerate(results, 1) if expected.lower() in item['text'].lower()), None)
        if rank:
            hits += 1
            reciprocal += 1.0 / rank
    ms = (time.perf_counter() - t0) * 1000 / len(exp.QUERIES)
    rejected = sum(1 for q in OUT_OF_SCOPE if not kb.search_knowledge(q, settings_obj))
    return {
        'recall': hits / len(exp.QUERIES),
        'mrr': reciprocal / len(exp.QUERIES),
        'out_reject': rejected / len(OUT_OF_SCOPE),
        'ms': ms,
    }


if __name__ == '__main__':
    ks = KnowledgeBaseSettings.get_current()
    ks.embedding_model = 'local-hash-embed'
    ks.min_score = 0.0
    ks.top_k = 6
    print('Real pipeline calibration (FTS5 + local hash embeddings):')
    print(f"{'size':>5} {'over':>5} {'method':>8} {'rerank':>6} {'chunks':>6} {'recall':>7} {'mrr':>7} {'out_rej':>8} {'ms/q':>6}")
    best = None
    for size, overlap in [(600, 100), (800, 120), (900, 150)]:
        ks.chunk_size, ks.chunk_overlap = size, overlap
        n = seed_corpus(ks)
        for method in ('keyword', 'vector', 'hybrid'):
            for rerank in (False, True):
                ks.search_method, ks.rerank_enabled = method, rerank
                r = evaluate(ks)
                print(f"{size:>5} {overlap:>5} {method:>8} {str(rerank):>6} {n:>6} {r['recall']:>7.3f} {r['mrr']:>7.3f} {r['out_reject']:>7.1%} {r['ms']:>6.2f}")
                key = (r['recall'], r['mrr'], r['out_reject'], -r['ms'])
                if best is None or key > best[0]:
                    best = (key, size, overlap, method, rerank)
    size, overlap, method, rerank = best[1:5]
    ks.chunk_size, ks.chunk_overlap, ks.search_method, ks.rerank_enabled = size, overlap, method, rerank
    seed_corpus(ks)
    print(f'\nBest config: size={size}, overlap={overlap}, method={method}, rerank={rerank}')
    print('Threshold sweep for best config:')
    print(f"{'min_score':>9} {'recall':>7} {'mrr':>7} {'out_rej':>8}")
    best_th = None
    for th in (0.02, 0.04, 0.06, 0.08, 0.10, 0.12, 0.15, 0.20, 0.25):
        ks.min_score = th
        r = evaluate(ks)
        print(f"{th:>9.2f} {r['recall']:>7.3f} {r['mrr']:>7.3f} {r['out_reject']:>7.1%}")
        score = r['recall'] * r['out_reject'] + 0.1 * r['mrr']
        if best_th is None or score > best_th[0]:
            best_th = (score, th, r)
    print('Recommended min_score:', best_th[1], best_th[2])
