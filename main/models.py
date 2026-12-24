import uuid

from django.core.exceptions import ValidationError
from django.db import models


class KnowledgeBaseSettings(models.Model):
    """Technical knowledge-base settings (stored in DB, edited in Model Panel)."""

    EMBEDDING_CHOICES = [
        ('local-hash-embed', 'Local hash embedding (built-in, offline)'),
        ('llama-server-embed', 'llama-server embeddings (via Rust core)'),
        ('custom-gguf-embed', 'Custom GGUF embedding model'),
    ]
    SEARCH_CHOICES = [
        ('hybrid', 'Hybrid (vector + keyword)'),
        ('vector', 'Vector similarity'),
        ('keyword', 'Keyword (FTS5)'),
    ]
    RERANK_CHOICES = [
        ('lexical', 'Local lexical reranker'),
        ('none', 'Disabled'),
    ]
    INDEX_FORMAT_CHOICES = [
        ('json', 'JSON'),
        ('jsonl', 'JSONL'),
    ]
    LANGUAGE_CHOICES = [
        ('fa', 'Persian'),
        ('en', 'English'),
        ('ar', 'Arabic'),
        ('other', 'Other'),
    ]

    embedding_model = models.CharField(max_length=64, choices=EMBEDDING_CHOICES, default='local-hash-embed')
    embedding_model_path = models.CharField(max_length=500, blank=True, default='')
    # Defaults chosen from doc/kb-calibration.py measurements (see doc/kb-architecture.md).
    chunk_size = models.PositiveIntegerField(default=900)
    chunk_overlap = models.PositiveIntegerField(default=150)
    top_k = models.PositiveIntegerField(default=6)
    min_score = models.FloatField(default=0.15)
    search_method = models.CharField(max_length=16, choices=SEARCH_CHOICES, default='hybrid')
    rerank_enabled = models.BooleanField(default=True)
    rerank_model = models.CharField(max_length=32, choices=RERANK_CHOICES, default='lexical')
    max_workers = models.PositiveIntegerField(default=3)
    background_processing = models.BooleanField(default=True)
    max_file_size_mb = models.PositiveIntegerField(default=100)
    auto_index_on_upload = models.BooleanField(default=True)
    rebuild_index_on_settings_change = models.BooleanField(default=True)
    index_format = models.CharField(max_length=8, choices=INDEX_FORMAT_CHOICES, default='json')
    index_version = models.PositiveIntegerField(default=1)
    last_index_rebuilt_at = models.DateTimeField(null=True, blank=True)
    updated_at = models.DateTimeField(auto_now=True)

    class Meta:
        verbose_name = 'Knowledge Base Settings'
        verbose_name_plural = 'Knowledge Base Settings'

    @classmethod
    def get_current(cls):
        obj, _created = cls.objects.get_or_create(pk=1)
        return obj

    def clean(self):
        errors = {}
        if self.chunk_size < 64:
            errors['chunk_size'] = 'Chunk size must be at least 64 characters.'
        if self.chunk_overlap >= self.chunk_size:
            errors['chunk_overlap'] = 'Chunk overlap must be smaller than chunk size.'
        if self.top_k < 1 or self.top_k > 100:
            errors['top_k'] = 'Top-K must be between 1 and 100.'
        if self.min_score < 0.0 or self.min_score > 1.0:
            errors['min_score'] = 'Minimum score must be between 0 and 1.'
        if self.max_workers < 1 or self.max_workers > 16:
            errors['max_workers'] = 'Concurrency must be between 1 and 16.'
        if self.max_file_size_mb < 1 or self.max_file_size_mb > 4096:
            errors['max_file_size_mb'] = 'File size limit must be between 1 and 4096 MB.'
        if self.embedding_model == 'custom-gguf-embed' and not self.embedding_model_path.strip():
            errors['embedding_model_path'] = 'Enter the embedding model path.'
        if errors:
            raise ValidationError(errors)

    def to_dict(self):
        return {
            'embedding_model': self.embedding_model,
            'embedding_model_path': self.embedding_model_path,
            'chunk_size': self.chunk_size,
            'chunk_overlap': self.chunk_overlap,
            'top_k': self.top_k,
            'min_score': self.min_score,
            'search_method': self.search_method,
            'rerank_enabled': self.rerank_enabled,
            'rerank_model': self.rerank_model,
            'max_workers': self.max_workers,
            'background_processing': self.background_processing,
            'max_file_size_mb': self.max_file_size_mb,
            'auto_index_on_upload': self.auto_index_on_upload,
            'rebuild_index_on_settings_change': self.rebuild_index_on_settings_change,
            'index_format': self.index_format,
            'index_version': self.index_version,
            'last_index_rebuilt_at': self.last_index_rebuilt_at.isoformat() if self.last_index_rebuilt_at else None,
            'updated_at': self.updated_at.isoformat() if self.updated_at else None,
        }


class Resource(models.Model):
    """An uploaded scientific resource (metadata in DB, files in resources/)."""

    STATUS_CHOICES = [
        ('uploaded', 'Uploaded'),
        ('extracting', 'Extracting'),
        ('extracted', 'Extracted'),
        ('processing', 'Processing'),
        ('indexed', 'Indexed'),
        ('failed', 'Failed'),
    ]
    CATEGORY_CHOICES = [
        ('article', 'Article'),
        ('book', 'Book'),
        ('thesis', 'Thesis'),
        ('report', 'Report'),
        ('document', 'Document'),
        ('other', 'Other'),
    ]
    ACTIVE_STATUSES = ('uploaded', 'extracting', 'extracted', 'processing')

    id = models.UUIDField(primary_key=True, default=uuid.uuid4, editable=False)
    title = models.CharField(max_length=255)
    author = models.CharField(max_length=255, blank=True, default='')
    language = models.CharField(max_length=16, choices=KnowledgeBaseSettings.LANGUAGE_CHOICES, default='fa')
    subject = models.CharField(max_length=255, blank=True, default='')
    edition = models.CharField(max_length=80, blank=True, default='')
    category = models.CharField(max_length=32, choices=CATEGORY_CHOICES, default='book')
    is_active = models.BooleanField(default=True)

    original_filename = models.CharField(max_length=255)
    relative_path = models.CharField(max_length=500)
    extracted_path = models.CharField(max_length=500, blank=True, default='')
    processed_path = models.CharField(max_length=500, blank=True, default='')
    file_size = models.BigIntegerField(default=0)
    mime_type = models.CharField(max_length=120, blank=True, default='')

    status = models.CharField(max_length=16, choices=STATUS_CHOICES, default='uploaded')
    error_message = models.TextField(blank=True, default='')
    chunk_count = models.PositiveIntegerField(default=0)
    page_count = models.PositiveIntegerField(default=0)
    chapter_count = models.PositiveIntegerField(default=0)
    index_version = models.PositiveIntegerField(default=0)
    indexed_at = models.DateTimeField(null=True, blank=True)
    created_at = models.DateTimeField(auto_now_add=True)
    updated_at = models.DateTimeField(auto_now=True)

    class Meta:
        ordering = ['-created_at']
        indexes = [
            models.Index(fields=['status', 'is_active']),
            models.Index(fields=['category']),
        ]

    def __str__(self):
        return self.title

    def to_dict(self):
        return {
            'id': str(self.id),
            'title': self.title,
            'author': self.author,
            'language': self.language,
            'subject': self.subject,
            'edition': self.edition,
            'category': self.category,
            'is_active': self.is_active,
            'original_filename': self.original_filename,
            'relative_path': self.relative_path,
            'extracted_path': self.extracted_path,
            'processed_path': self.processed_path,
            'file_size': self.file_size,
            'mime_type': self.mime_type,
            'status': self.status,
            'error_message': self.error_message,
            'chunk_count': self.chunk_count,
            'page_count': self.page_count,
            'chapter_count': self.chapter_count,
            'index_version': self.index_version,
            'indexed_at': self.indexed_at.isoformat() if self.indexed_at else None,
            'created_at': self.created_at.isoformat() if self.created_at else None,
            'updated_at': self.updated_at.isoformat() if self.updated_at else None,
        }


class KnowledgeChunk(models.Model):
    """A meaningful text chunk with preserved page/chapter/heading and a vector."""

    resource = models.ForeignKey(Resource, on_delete=models.CASCADE, related_name='chunks')
    chunk_index = models.PositiveIntegerField()
    page_number = models.PositiveIntegerField(null=True, blank=True)
    chapter = models.CharField(max_length=255, blank=True, default='')
    heading = models.CharField(max_length=255, blank=True, default='')
    text = models.TextField()
    embedding = models.BinaryField()
    token_count = models.PositiveIntegerField(default=0)
    created_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ['resource_id', 'chunk_index']
        indexes = [models.Index(fields=['resource', 'chunk_index'])]

    def get_embedding(self):
        import numpy as np
        return np.frombuffer(bytes(self.embedding), dtype='<f4').astype(np.float64).tolist()

    def set_embedding(self, vector):
        import numpy as np
        self.embedding = np.asarray(vector, dtype='<f4').tobytes()


class KnowledgePack(models.Model):
    """A named bundle of resources whose validity depends on those resources."""

    STATUS_CHOICES = [('valid', 'Valid'), ('stale', 'Needs review')]

    id = models.UUIDField(primary_key=True, default=uuid.uuid4, editable=False)
    name = models.CharField(max_length=255)
    description = models.TextField(blank=True, default='')
    resource_ids = models.JSONField(default=list)
    status = models.CharField(max_length=16, choices=STATUS_CHOICES, default='valid')
    created_at = models.DateTimeField(auto_now_add=True)
    updated_at = models.DateTimeField(auto_now=True)

    class Meta:
        ordering = ['-created_at']


class AnswerRecord(models.Model):
    """A model answer grounded in specific KB resources (for validity review)."""

    STATUS_CHOICES = [('valid', 'Valid'), ('stale', 'Needs review'), ('no-source', 'No source')]

    id = models.UUIDField(primary_key=True, default=uuid.uuid4, editable=False)
    question = models.TextField()
    answer = models.TextField()
    source_resource_ids = models.JSONField(default=list)
    status = models.CharField(max_length=16, choices=STATUS_CHOICES, default='valid')
    created_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ['-created_at']


class KnowledgeLog(models.Model):
    """Audit/activity log for indexing, settings, invalidation and resource events."""

    ACTION_CHOICES = [
        ('upload', 'Upload'),
        ('extract', 'Extract'),
        ('chunk', 'Chunk & embed'),
        ('index', 'Index'),
        ('rebuild', 'Rebuild index'),
        ('settings', 'Settings change'),
        ('edit', 'Resource edit'),
        ('toggle', 'Enable / disable'),
        ('delete', 'Delete'),
        ('invalidate', 'Validity review'),
        ('error', 'Error'),
    ]

    action = models.CharField(max_length=24, choices=ACTION_CHOICES)
    resource_id = models.CharField(max_length=64, blank=True, default='')
    message = models.TextField(blank=True, default='')
    created_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ['-created_at']
        indexes = [models.Index(fields=['action', 'created_at'])]

    def to_dict(self):
        return {
            'id': self.id,
            'action': self.action,
            'resource_id': self.resource_id,
            'message': self.message,
            'created_at': self.created_at.isoformat() if self.created_at else None,
        }
