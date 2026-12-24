from django.contrib import admin

from .models import (
    AnswerRecord,
    KnowledgeBaseSettings,
    KnowledgeChunk,
    KnowledgeLog,
    KnowledgePack,
    Resource,
)


@admin.register(KnowledgeBaseSettings)
class KnowledgeBaseSettingsAdmin(admin.ModelAdmin):
    list_display = (
        'id', 'embedding_model', 'chunk_size', 'chunk_overlap', 'top_k',
        'min_score', 'search_method', 'rerank_enabled', 'max_workers',
        'max_file_size_mb', 'index_version',
    )


@admin.register(Resource)
class ResourceAdmin(admin.ModelAdmin):
    list_display = (
        'title', 'author', 'category', 'language', 'is_active', 'status',
        'page_count', 'chapter_count', 'chunk_count', 'index_version', 'file_size',
    )
    list_filter = ('status', 'category', 'language', 'is_active')
    search_fields = ('title', 'author', 'subject', 'original_filename')


@admin.register(KnowledgeChunk)
class KnowledgeChunkAdmin(admin.ModelAdmin):
    list_display = ('resource', 'chunk_index', 'page_number', 'chapter', 'heading', 'token_count')
    list_filter = ('resource',)


@admin.register(KnowledgePack)
class KnowledgePackAdmin(admin.ModelAdmin):
    list_display = ('name', 'status', 'updated_at')
    list_filter = ('status',)


@admin.register(AnswerRecord)
class AnswerRecordAdmin(admin.ModelAdmin):
    list_display = ('question', 'status', 'created_at')
    list_filter = ('status',)
    search_fields = ('question',)


@admin.register(KnowledgeLog)
class KnowledgeLogAdmin(admin.ModelAdmin):
    list_display = ('action', 'resource_id', 'message', 'created_at')
    list_filter = ('action',)
