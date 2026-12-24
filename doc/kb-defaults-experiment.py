"""Practical experiment to choose MADAR Knowledge Base default settings.

Runs against realistic synthetic scientific documents (English + Persian) with
chapter/heading/page structure, measuring Recall@K, MRR and query latency for
different chunk sizes, overlaps, search methods and reranking options.

Run:
    cd D:\Project\Madar
    .\venv\Scripts\python.exe doc\kb-defaults-experiment.py
"""
import math
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
os.environ.setdefault('DJANGO_SETTINGS_MODULE', 'config.settings')

import django
django.setup()

import numpy as np
from main import kb

# 12 synthetic scientific documents with headings/pages and distinct factual claims.
DOCS = [
    {
        'title': 'Retrieval-Augmented Generation for Knowledge-Intensive NLP',
        'facts': [
            'RAG combines a pre-trained parametric seq2seq generator with a non-parametric dense vector index of Wikipedia.',
            'The dense passage retriever uses a dual-encoder trained with contrastive negative sampling.',
            'RAG-Sequence uses the same retrieved passage for the entire generated sequence.',
            'RAG-Token can attend to different retrieved documents for each generated token.',
            'On open-domain question answering RAG outperforms parametric-only generators by about 4 points.',
        ],
    },
    {
        'title': 'BGE-M3: Multi-Linguality, Multi-Functionality, Multi-Granularity',
        'facts': [
            'BGE-M3 supports more than 100 working languages and produces dense, sparse and multi-vector representations.',
            'The model uses a unified multi-functionality training strategy with contrastive and distilled losses.',
            'BGE-M3 supports long input documents up to 8192 tokens.',
            'Multi-vector retrieval borrows ColBERT-style late interaction for fine-grained matching.',
            'Sparse retrieval in BGE-M3 learns lexical weights for every token.',
        ],
    },
    {
        'title': 'Docling: Document Conversion for AI',
        'facts': [
            'Docling converts PDF, DOCX and PPTX into a unified document representation with layout and table structure.',
            'Docling preserves reading order, page numbers, headings and cell structure from complex PDFs.',
            'Docling supports OCR for scanned pages through pluggable OCR engines.',
            'The parsed document can be exported to Markdown, JSON and DoclingDocument format.',
        ],
    },
    {
        'title': 'pgvector: Open-Source Vector Similarity Search for PostgreSQL',
        'facts': [
            'pgvector stores embeddings in a PostgreSQL column type named vector.',
            'pgvector supports exact nearest-neighbor search and approximate search with HNSW and IVFFlat indexes.',
            'Cosine distance, L2 distance, inner product and L1 distance are supported operators.',
            'Halfvec and binary quantization reduce memory usage for large embedding collections.',
        ],
    },
    {
        'title': 'فصل اول: مبانی بازیابی اطلاعات علمی',
        'facts': [
            'بازیابی اطلاعات علمی به دو روش متنی و معنایی انجام می‌شود.',
            'روش متنی بر اساس تطابق واژه‌ها و شاخص‌گذاری واژگانی مانند FTS5 کار می‌کند.',
            'روش معنایی از بردارهایembedding برای یافتن اسناد هم‌معنی استفاده می‌کند.',
            'روش ترکیبی نتایج متنی و معنایی را با هم ترکیب می‌کند تا دقت بازیابی بالا رود.',
            'رتبه‌بندی مجدد بهترین قطعات را پس از بازیابی اولیه مرتب‌سازی می‌کند.',
        ],
    },
    {
        'title': 'فصل دوم: پردازش کتاب‌های علمی',
        'facts': [
            'فایل اصلی کتاب بدون تغییر در پوشه originals نگهداری می‌شود.',
            'استخراج متن باید شماره صفحه، عنوان فصل و سرفصل‌ها را حفظ کند.',
            'تقسیم متن به قطعات هم‌پوشان مانع از دست رفتن معنی در مرز قطعات می‌شود.',
            'هر قطعه همراه با مشخصات منبع و بردار معنایی ذخیره شده و ایندکس می‌شود.',
        ],
    },
    {
        'title': 'Chunking Strategies for Long Document Retrieval',
        'facts': [
            'Fixed-size chunking with overlap is a robust baseline for long documents.',
            'Structure-aware chunking respects headings, paragraphs and page boundaries.',
            'Too small chunks lose contextual coherence, while too large chunks dilute embeddings.',
            'An overlap of roughly 10 to 20 percent of chunk size reduces boundary information loss.',
        ],
    },
    {
        'title': 'Evaluating Dense Retrievers on Scientific Corpora',
        'facts': [
            'Recall@K measures whether at least one relevant chunk appears among the top K results.',
            'MRR rewards systems that place the first relevant result near the top of the ranking.',
            'Minimum relevance thresholds trade off precision against the risk of refusing valid questions.',
            'Lexical plus dense hybrid retrieval usually improves recall over either method alone.',
        ],
    },
    {
        'title': 'Grounded Answer Generation and Hallucination Control',
        'facts': [
            'Grounded generation restricts the model to facts present in retrieved source passages.',
            'When no supporting passage is retrieved, the system must state that information is insufficient.',
            'Citing source markers such as [1] makes answers verifiable against the Knowledge Base.',
            'Lower temperature reduces unsupported elaboration in scientific question answering.',
        ],
    },
    {
        'title': 'فصل سوم: مدیریت اعتبار پاسخ‌ها',
        'facts': [
            'با تغییر یا حذف یک منبع، پاسخ‌های وابسته به آن باید برای بازبینی علامت‌گذاری شوند.',
            'بسته‌های دانش وابسته به منبع تغییر یافته_names نیاز به بازبینی دارند.',
            'گزارش رویدادها امکان ردیابی ایندکس‌گذاری و بازسازی ایندکس را فراهم می‌کند.',
        ],
    },
]

QUERIES = [
    # (query, fact substring that must be retrieved)
    ('How does RAG combine generator and index?', 'non-parametric dense vector index'),
    ('Which retriever training does dense passage retriever use?', 'contrastive negative sampling'),
    ('What does BGE-M3 support for long documents?', '8192 tokens'),
    ('What does Docling preserve from PDFs?', 'reading order, page numbers'),
    ('Which index types does pgvector provide?', 'HNSW and IVFFlat'),
    ('روش ترکیبی بازیابی اطلاعات چیست؟', 'نتایج متنی و معنایی'),
    ('شماره صفحه و فصل چگونه حفظ می‌شود؟', 'شماره صفحه، عنوان فصل'),
    ('چرا هم‌پوشانی قطعات اهمیت دارد؟', 'مرز قطعات'),
    ('How is Recall@K defined?', 'at least one relevant chunk'),
    ('What must the model do when no source is found?', 'information is insufficient'),
    ('چگونه اعتبار پاسخ‌ها پس از حذف منبع بررسی می‌شود؟', 'پاسخ‌های وابسته'),
    ('What is the effect of lower temperature?', 'unsupported elaboration'),
]


def token_set(text):
    return set(kb.tokenize(text))


def build_corpus(chunk_size, chunk_overlap):
    """Expand each document into 3 chapters/pages to test realistic chunk counts."""
    corpus = []
    for doc in DOCS:
        pages = []
        for ch in range(1, 4):
            body = '\n\n'.join(
                [f'Chapter {ch}: {doc["title"]}'] +
                [f'{fact} (Section {ch}.{i + 1}, {doc["title"]}.)' for i, fact in enumerate(doc['facts'])]
            )
            pages.append(body)
        structured = kb._parse_pages_with_headings(pages)
        for idx, spec in enumerate(kb.build_chunks(structured, chunk_size, chunk_overlap)):
            corpus.append({
                'doc': doc['title'],
                'text': spec['text'],
                'vec': np.asarray(kb.local_hash_embedding(spec['text']), dtype=np.float64),
                'tokens': token_set(spec['text']),
            })
    return corpus


def score_query(query, corpus, method, rerank):
    q_tokens = token_set(query)
    q_vec = np.asarray(kb.local_hash_embedding(query), dtype=np.float64)
    q_vec = q_vec / (np.linalg.norm(q_vec) or 1.0)
    scores = []
    for item in corpus:
        v = item['vec']
        cosine = max(0.0, float(np.dot(v, q_vec) / (np.linalg.norm(v) or 1.0)))
        overlap = len(q_tokens & item['tokens'])
        keyword = min(1.0, (overlap / max(1, math.sqrt(len(q_tokens) * len(item['tokens'])))) * 1.4)
        if method == 'keyword':
            s = keyword
        elif method == 'vector':
            s = cosine
        else:
            s = 0.55 * keyword + 0.45 * cosine
        if rerank and overlap:
            s = min(1.0, s * (1.0 + 0.25 * (overlap / len(q_tokens))))
        scores.append((s, item))
    scores.sort(key=lambda x: x[0], reverse=True)
    return scores


def evaluate(chunk_size, chunk_overlap, method, rerank, top_k=6):
    corpus = build_corpus(chunk_size, chunk_overlap)
    hits = 0
    reciprocal = 0.0
    t0 = time.perf_counter()
    for query, expected in QUERIES:
        ranked = score_query(query, corpus, method, rerank)[:top_k]
        first_hit = next((i + 1 for i, (_s, item) in enumerate(ranked) if expected.lower() in item['text'].lower()), None)
        if first_hit:
            hits += 1
            reciprocal += 1.0 / first_hit
    elapsed = (time.perf_counter() - t0) * 1000
    return {
        'recall': hits / len(QUERIES),
        'mrr': reciprocal / len(QUERIES),
        'chunks': len(corpus),
        'ms': elapsed / len(QUERIES),
    }


if __name__ == '__main__':
    print('Chunks per config + retrieval quality (12 docs, 12 queries, top_k=6):')
    print(f"{'size':>5} {'overlap':>7} {'method':>8} {'rerank':>6} {'recall':>7} {'mrr':>7} {'chunks':>6} {'ms/q':>7}")
    best = None
    for size, overlap in [(400, 60), (600, 100), (800, 120), (900, 150), (1200, 200)]:
        for method in ('keyword', 'vector', 'hybrid'):
            for rerank in (False, True):
                r = evaluate(size, overlap, method, rerank)
                print(f"{size:>5} {overlap:>7} {method:>8} {str(rerank):>6} {r['recall']:>7.3f} {r['mrr']:>7.3f} {r['chunks']:>6} {r['ms']:>7.2f}")
                key = (r['recall'], r['mrr'], -r['ms'])
                if best is None or key > best[0]:
                    best = (key, size, overlap, method, rerank, r)
    print('\nBest measured config:', best[1:])

    # Calibrate min_score: in-scope queries should return >=1 result, out-of-scope none.
    best_size, best_overlap, best_method, best_rerank = best[1:5]
    corpus = build_corpus(best_size, best_overlap)
    out_of_scope = [
        ' weather forecast for tomorrow in Tehran ',
        'recipe for baking chocolate cake with almonds',
        'latest football match score and player transfers',
        'how to repair a leaking kitchen faucet pipe',
        'stock market closing prices of technology companies',
        'ترافیک خیابان‌های تهران در ساعات پیک',
        'دستور پخت قورمه سبزی با لوپیا',
        'نتیجه مسابقه فوتبال تیم ملی',
    ]
    print(f'\nThreshold calibration ({best_size}/{best_overlap}/{best_method}/rerank={best_rerank}):')
    print(f"{'min_score':>9} {'in_hit%':>8} {'out_reject%':>12} {'f1':>7}")
    best_th = None
    for th in (0.02, 0.04, 0.06, 0.08, 0.10, 0.12, 0.15, 0.20, 0.25, 0.30):
        in_ok = sum(1 for q, exp in QUERIES if any(
            exp.lower() in item['text'].lower() for _s, item in score_query(q, corpus, best_method, best_rerank) if _s >= th
        )) / len(QUERIES)
        out_ok = sum(1 for q in out_of_scope if not any(
            s >= th for s, _item in score_query(q, corpus, best_method, best_rerank)
        )) / len(out_of_scope)
        f1 = 2 * in_ok * out_ok / (in_ok + out_ok) if (in_ok + out_ok) else 0
        print(f'{th:>9.2f} {in_ok * 100:>7.1f}% {out_ok * 100:>11.1f}% {f1:>7.3f}')
        if best_th is None or f1 > best_th[0]:
            best_th = (f1, th, in_ok, out_ok)
    print('Recommended min_score:', best_th[1], '(in-scope hit %.1f%%, out-of-scope reject %.1f%%)' % (best_th[2] * 100, best_th[3] * 100))
