"""Tests for the MADAR Knowledge Base architecture and grounded chat."""

import io
import json
import os
import shutil
import tempfile
import zipfile
from pathlib import Path
from unittest.mock import patch

from django.conf import settings
from django.core.files.uploadedfile import SimpleUploadedFile
from django.test import Client, TestCase

from . import kb
from .models import (
    AnswerRecord,
    KnowledgeBaseSettings,
    KnowledgeChunk,
    KnowledgeLog,
    KnowledgePack,
    Resource,
)


def minimal_pdf(text_lines):
    """Create a small valid one-page PDF with selectable text (no external deps)."""
    stream = 'BT /F1 12 Tf 50 750 Td 16 TL\n'
    for line in text_lines:
        escaped = line.replace('\\', '\\\\').replace('(', '\\(').replace(')', '\\)')
        stream += f'({escaped}) Tj T*\n'
    stream += 'ET'
    objects = [
        '<< /Type /Catalog /Pages 2 0 R >>',
        '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
        '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>',
        '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
        f'<< /Length {len(stream.encode("latin-1"))} >>\nstream\n{stream}\nendstream',
    ]
    out = io.BytesIO()
    out.write(b'%PDF-1.4\n')
    offsets = []
    for i, body in enumerate(objects, start=1):
        offsets.append(out.tell())
        out.write(f'{i} 0 obj\n{body}\nendobj\n'.encode('latin-1'))
    xref = out.tell()
    out.write(f'xref\n0 {len(objects) + 1}\n0000000000 65535 f \n'.encode('latin-1'))
    for off in offsets:
        out.write(f'{off:010d} 00000 n \n'.encode('latin-1'))
    out.write(f'trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n'.encode('latin-1'))
    return out.getvalue()


def minimal_docx(paragraphs):
    """Create a small valid DOCX with Heading1 / Heading2 styles and a page break."""
    ns = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main'
    body = ''
    for style, text in paragraphs:
        if style == '__PAGEBREAK__' or text == '__PAGEBREAK__':
            body += '<w:p><w:r><w:br w:type="page"/></w:r></w:p>'
        elif style:
            body += f'<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>'
        else:
            body += f'<w:p><w:r><w:t>{text}</w:t></w:r></w:p>'
    document = (
        f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        f'<w:document xmlns:w="{ns}"><w:body>{body}</w:body></w:document>'
    )
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        '</Types>'
    )
    out = io.BytesIO()
    with zipfile.ZipFile(out, 'w') as zf:
        zf.writestr('[Content_Types].xml', content_types)
        zf.writestr('word/document.xml', document)
    return out.getvalue()


class KBTestBase(TestCase):
    def setUp(self):
        super().setUp()
        self.client = Client(enforce_csrf_checks=False)
        self.tmp = Path(tempfile.mkdtemp(prefix='kb-test-', dir=kb.RESOURCES_DIR))
        self._patchers = [
            patch.object(kb, 'RESOURCES_DIR', self.tmp),
            patch.object(kb, 'ORIGINALS_DIR', self.tmp / 'originals'),
            patch.object(kb, 'EXTRACTED_DIR', self.tmp / 'extracted'),
            patch.object(kb, 'PROCESSED_DIR', self.tmp / 'processed'),
            patch.object(kb, 'SUBDIRS', (self.tmp / 'originals', self.tmp / 'extracted', self.tmp / 'processed')),
        ]
        for p in self._patchers:
            p.start()
        kb.ensure_resource_dirs()
        kb._fts_clear()
        self.ks = KnowledgeBaseSettings.get_current()
        self.ks.background_processing = False  # deterministic tests
        self.ks.save()

    def tearDown(self):
        for p in reversed(self._patchers):
            p.stop()
        shutil.rmtree(self.tmp, ignore_errors=True)
        kb._fts_clear()
        super().tearDown()

    def upload(self, files, **extra):
        data = {'category': 'book', 'language': 'en', **extra,
                'files': [SimpleUploadedFile(name, content) for name, content in files]}
        return self.client.post('/api/kb/upload/', data)


class KnowledgeBaseTests(KBTestBase):
    def test_defaults_and_dirs_and_gitignore(self):
        self.assertEqual((kb.ORIGINALS_DIR, kb.EXTRACTED_DIR, kb.PROCESSED_DIR), kb.SUBDIRS)
        for d in kb.SUBDIRS:
            self.assertTrue(d.is_dir())
        self.assertTrue(all((settings.BASE_DIR / 'resources' / sub / '.gitkeep').is_file()
                            for sub in ('originals', 'extracted', 'processed')))
        ignore = (settings.BASE_DIR / '.gitignore').read_text(encoding='utf-8')
        self.assertIn('/resources/**', ignore)
        self.assertIn('!/resources/**/.gitkeep', ignore)
        # Defaults come from practical calibration (doc/kb-calibration.py)
        self.assertEqual(self.ks.chunk_size, 900)
        self.assertEqual(self.ks.chunk_overlap, 150)
        self.assertEqual(self.ks.search_method, 'hybrid')
        self.assertTrue(self.ks.rerank_enabled)
        self.assertEqual(self.ks.min_score, 0.15)

    def test_resources_are_never_publicly_served(self):
        for path in ('/resources/originals/secret.pdf', '/resources/', '/resources',
                     '/resources/originals/../../config/settings.py'):
            resp = self.client.get(path)
            self.assertEqual(resp.status_code, 404, path)

    def test_same_name_multi_upload_no_overwrite_and_originals_preserved(self):
        text = ('# Chapter 1: Neural Retrieval\n\nDense retrieval encodes questions and passages '
                'with a dual encoder. Vector similarity finds semantic matches even without exact words.\n\n'
                '# Chapter 2: Evaluation\n\nRecall@K checks whether a relevant passage appears in the '
                'top K retrieved results. MRR rewards ranking relevant passages first.\n')
        payload = ('same-book.txt', text.encode('utf-8'))
        resp = self.upload([payload, payload, ('paper.txt', b'Paper about pgvector HNSW indexing.')])
        self.assertEqual(resp.status_code, 200)
        body = resp.json()
        self.assertTrue(body['ok'])
        self.assertEqual(len(body['uploaded']), 3)
        ids = [r['id'] for r in body['uploaded']]
        self.assertEqual(len(set(ids)), 3)
        paths = [r['relative_path'] for r in body['uploaded']]
        self.assertEqual(len(set(paths)), 3)
        for rel, expected in zip(paths[:2], [text.encode('utf-8'), text.encode('utf-8')]):
            stored = (settings.BASE_DIR / rel)
            self.assertTrue(stored.is_file())
            self.assertEqual(stored.read_bytes(), expected)
        self.assertEqual((settings.BASE_DIR / paths[2]).read_bytes(), b'Paper about pgvector HNSW indexing.')
        resources = list(Resource.objects.all())
        self.assertEqual(len(resources), 3)
        self.assertTrue(all(r.status == 'indexed' and r.chunk_count >= 1 for r in resources))
        # Extracted JSON preserves pages/chapters/headings; processed JSON stores vectors
        for r in resources:
            extracted = json.loads((settings.BASE_DIR / r.extracted_path).read_text(encoding='utf-8'))
            self.assertEqual(extracted['page_count'], 1)
            self.assertTrue(extracted['sections'])
            if r.original_filename == 'same-book.txt':
                self.assertGreaterEqual(extracted['chapter_count'], 2)
            processed = json.loads((settings.BASE_DIR / r.processed_path).read_text(encoding='utf-8'))
            self.assertEqual(len(processed['chunks']), r.chunk_count)
            self.assertTrue(processed['chunks'][0]['embedding'])
            self.assertEqual(processed['settings']['chunk_size'], self.ks.chunk_size)
        self.assertTrue(kb.load_index_chunks(self.ks))

    def test_extraction_pdf_docx_preserves_structure(self):
        pdf = minimal_pdf(['Chapter 3: Scientific Indexing', 'FTS5 provides lexical full-text search.'])
        pdf_path = kb.safe_original_path('sample.pdf')
        pdf_path.write_bytes(pdf)
        structured = kb.extract_structured(pdf_path)
        self.assertIn('FTS5', structured['text'])
        self.assertEqual(structured['page_count'], 1)
        self.assertGreaterEqual(structured['chapter_count'], 1)

        docx = minimal_docx([
            ('Heading1', 'Chapter 1: Knowledge Bases'),
            ('', 'A knowledge base stores scientific documents.'),
            ('__PAGEBREAK__', ''),
            ('Heading2', '1.1 Retrieval'),
            ('', 'Hybrid retrieval combines lexical and dense scores.'),
        ])
        docx_path = kb.safe_original_path('sample.docx')
        docx_path.write_bytes(docx)
        structured = kb.extract_structured(docx_path)
        self.assertEqual(structured['page_count'], 2)
        self.assertIn('Hybrid retrieval', structured['text'])
        self.assertGreaterEqual(structured['chapter_count'], 1)
        self.assertTrue(any(s['heading'] for s in structured['sections']))

    def test_settings_drive_chunking_retrieval_and_validation(self):
        resp = self.client.post('/api/kb-settings/', data=json.dumps({
            'chunk_size': 128, 'chunk_overlap': 16, 'min_score': 0.01,
            'top_k': 2, 'search_method': 'keyword', 'rerank_enabled': False,
        }), content_type='application/json')
        self.assertEqual(resp.status_code, 200)
        self.assertEqual(resp.json()['settings']['chunk_size'], 128)
        text = ('# Chapter 1: Document Conversion\n\n' +
                'Docling converts PDF and DOCX into structured documents with layout, tables and reading order. ' * 4 +
                '\n# Chapter 2: Vector Stores\n\n' +
                'pgvector stores embeddings in PostgreSQL with HNSW and IVFFlat indexes. ' * 4)
        self.upload([('structured.txt', text.encode('utf-8'))], title='Structured Notes')
        r = Resource.objects.first()
        self.assertEqual(r.status, 'indexed')
        self.assertGreater(r.chunk_count, 1)  # small chunk_size => many chunks
        self.assertTrue(all(len(c.text) <= 160 for c in KnowledgeChunk.objects.all()))
        res = self.client.post('/api/kb/search/', data=json.dumps({'query': 'pgvector HNSW indexes'}),
                               content_type='application/json').json()
        self.assertEqual(res['settings']['search_method'], 'keyword')
        self.assertLessEqual(len(res['results']), 2)
        self.assertTrue(res['results'])
        # Invalid settings rejected
        bad = self.client.post('/api/kb-settings/', data=json.dumps({'chunk_overlap': 9999, 'top_k': 0}),
                               content_type='application/json')
        self.assertEqual(bad.status_code, 400)
        self.assertIn('chunk_overlap', bad.json()['field_errors'])
        # Settings change rebuilds index when enabled
        before = self.ks.index_version
        self.client.post('/api/kb-settings/', data=json.dumps({'chunk_size': 400}),
                         content_type='application/json')
        self.assertGreater(KnowledgeBaseSettings.get_current().index_version, before)

    def test_search_methods_and_threshold(self):
        self.upload([('kb.txt', ('# Chapter 1: RAG\n\nRetrieval-Augmented Generation grounds answers '
                                 'in external documents using dense vector indexes.\n\n'
                                 '# Chapter 2: Reranking\n\nReranking orders retrieved passages by relevance '
                                 'to the user question.\n').encode('utf-8'))])
        for method in ('keyword', 'vector', 'hybrid'):
            self.ks.search_method = method
            self.ks.min_score = 0.0
            self.ks.save()
            data = self.client.post('/api/kb/search/', data=json.dumps({'query': 'dense vector indexes'}),
                                    content_type='application/json').json()
            self.assertTrue(data['ok'], method)
            self.assertTrue(data['results'], method)
            self.assertIn('title', data['results'][0])
            self.assertIn('score', data['results'][0])
        self.ks.min_score = 0.999
        self.ks.save()
        empty = self.client.post('/api/kb/search/', data=json.dumps({'query': 'dense vector indexes'}),
                                 content_type='application/json').json()
        self.assertEqual(empty['results'], [])

    def test_grounded_chat_receives_only_retrieved_context(self):
        self.upload([('science.txt', ('# Chapter 1: Solar Physics\n\nThe solar corona reaches temperatures '
                                      'above one million kelvin, far hotter than the photosphere.\n').encode('utf-8'))])
        captured = {}

        class FakeResp:
            def __init__(self, payload):
                self._payload = payload

            def read(self):
                return json.dumps(self._payload).encode('utf-8')

            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

        def fake_urlopen(req, timeout=None):
            captured['url'] = req.full_url
            captured['body'] = json.loads(req.data.decode('utf-8'))
            return FakeResp({'ok': True, 'reply': 'According to [1], the corona exceeds one million kelvin.',
                             'refusal': False, 'grounded': True, 'sources': 1})

        with patch('main.views.urllib.request.urlopen', side_effect=fake_urlopen):
            resp = self.client.post('/api/chat/', data=json.dumps({'message': 'solar corona temperature'}),
                                    content_type='application/json')
        self.assertEqual(resp.status_code, 200)
        payload = resp.json()
        self.assertTrue(payload['ok'])
        self.assertEqual(len(payload['sources']), 1)
        # Only retrieved passages go to the Rust core; Rust builds the [i] context & prompt.
        self.assertTrue(captured['url'].endswith('/chat'))
        self.assertNotIn('context', captured['body'])
        self.assertTrue(captured['body']['grounded'])
        self.assertEqual(len(captured['body']['sources']), 1)
        self.assertIn('solar corona', captured['body']['sources'][0]['text'].lower())
        self.assertEqual(captured['body']['sources'][0]['title'], 'science')
        self.assertEqual(captured['body']['sources'][0]['chapter'], 'Chapter 1: Solar Physics')
        self.assertEqual(AnswerRecord.objects.count(), 1)
        self.assertEqual(AnswerRecord.objects.first().status, 'valid')

        # Out-of-scope: Django passes an empty source list to Rust; Rust enforces refusal.
        def fake_refusal(req, timeout=None):
            captured['url'] = req.full_url
            captured['body'] = json.loads(req.data.decode('utf-8'))
            return FakeResp({'ok': True,
                             'reply': 'There is not enough information in the Knowledge Base to answer this question.',
                             'refusal': True, 'grounded': True, 'sources': 0})

        with patch('main.views.urllib.request.urlopen', side_effect=fake_refusal):
            resp = self.client.post('/api/chat/', data=json.dumps({'message': 'football transfer news'}),
                                    content_type='application/json')
        self.assertEqual(resp.status_code, 200)
        self.assertEqual(captured['body']['sources'], [])
        self.assertTrue(captured['body']['grounded'])
        self.assertEqual(resp.json()['sources'], [])
        self.assertIn('not enough information', resp.json()['reply'].lower())
        self.assertEqual(AnswerRecord.objects.filter(status='no-source').count(), 1)

    def test_model_embeddings_delegate_to_rust_core(self):
        captured = {}

        class FakeResp:
            def __init__(self, payload):
                self._payload = payload

            def read(self):
                return json.dumps(self._payload).encode('utf-8')

            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

        def fake_urlopen(req, timeout=None):
            captured['url'] = req.full_url
            captured['body'] = json.loads(req.data.decode('utf-8'))
            return FakeResp({'ok': True, 'embedding': [0.25, 0.5, 0.75], 'vectors': [[0.25, 0.5, 0.75]]})

        self.ks.embedding_model = 'llama-server-embed'
        self.ks.save()
        with patch('main.kb.urllib.request.urlopen', side_effect=fake_urlopen):
            vector = kb.embed_text('solar corona', self.ks)
        self.assertEqual(vector, [0.25, 0.5, 0.75])
        self.assertTrue(captured['url'].endswith('/embed'))
        self.assertEqual(captured['body']['input'], 'solar corona')

    def test_edit_toggle_delete_invalidate_dependents_and_logs(self):
        self.upload([('book.txt', b'# Chapter 1\n\nQuantum entanglement links particle states.')])
        r = Resource.objects.first()
        AnswerRecord.objects.create(question='What is entanglement?', answer='[1]',
                                    source_resource_ids=[str(r.pk)], status='valid')
        KnowledgePack.objects.create(name='Physics', resource_ids=[str(r.pk)], status='valid')
        url = f'/api/kb/resources/{r.pk}/update/'
        resp = self.client.post(url, data=json.dumps({'title': 'Renamed Book', 'author': 'A. Einstein'}),
                                content_type='application/json')
        self.assertEqual(resp.status_code, 200)
        self.assertEqual(resp.json()['invalidated']['answers'], 1)
        self.assertEqual(resp.json()['invalidated']['packs'], 1)
        r.refresh_from_db()
        self.assertEqual(r.title, 'Renamed Book')
        self.assertEqual(AnswerRecord.objects.first().status, 'stale')
        self.assertEqual(KnowledgePack.objects.first().status, 'stale')
        # Disable removes chunks from active retrieval & index
        resp = self.client.post(url, data=json.dumps({'is_active': False}), content_type='application/json')
        self.assertEqual(resp.status_code, 200)
        self.assertEqual(kb.search_knowledge('entanglement', self.ks), [])
        self.assertEqual(kb.load_index_chunks(self.ks), [])
        self.client.post(url, data=json.dumps({'is_active': True}), content_type='application/json')
        # Delete removes all files and DB row
        original = settings.BASE_DIR / r.relative_path
        extracted = settings.BASE_DIR / r.extracted_path
        processed = settings.BASE_DIR / r.processed_path
        resp = self.client.post(f'/api/kb/resources/{r.pk}/delete/')
        self.assertEqual(resp.status_code, 200)
        self.assertFalse(Resource.objects.filter(pk=r.pk).exists())
        self.assertFalse(KnowledgeChunk.objects.filter(resource_id=r.pk).exists())
        self.assertFalse(original.exists())
        self.assertFalse(extracted.exists())
        self.assertFalse(processed.exists())
        self.assertGreater(KnowledgeLog.objects.filter(action='delete').count(), 0)

    def test_ui_pages_tabs_and_endpoints(self):
        mp = self.client.get('/?page=model-panel')
        self.assertEqual(mp.status_code, 200)
        html = mp.content.decode('utf-8')
        self.assertIn('Knowledge Base Settings', html)
        self.assertIn('kb_embedding_model', html)
        self.assertIn('kb_chunk_size', html)
        self.assertIn('kb_top_k', html)
        self.assertIn('kb_min_score', html)
        self.assertIn('kb_search_method', html)
        self.assertIn('kb_rerank_enabled', html)
        self.assertIn('kb_max_workers', html)
        self.assertIn('kb_max_file_size_mb', html)
        self.assertIn('kb_background_processing', html)
        self.assertIn('rebuildIndexBtn', html)
        kb_page = self.client.get('/?page=knowledge-base').content.decode('utf-8')
        self.assertIn('kbUploadForm', kb_page)
        self.assertIn('kbAuthor', kb_page)
        self.assertIn('kbLanguage', kb_page)
        self.assertIn('kbSubject', kb_page)
        self.assertIn('kbEdition', kb_page)
        self.assertNotIn('kb_chunk_size', kb_page)  # technical settings only in Model Panel tab
        self.assertEqual(self.client.get('/api/kb/resources/').status_code, 200)
        self.assertEqual(self.client.get('/api/kb/logs/').status_code, 200)
        self.assertEqual(self.client.get('/api/kb/packs/').status_code, 200)
