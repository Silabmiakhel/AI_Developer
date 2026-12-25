from django.contrib import admin
from django.urls import path
from main.deputy_views import deputy_admin

from main.views import (
    api_chat,
    api_kb_delete,
    api_kb_logs,
    api_kb_packs,
    api_kb_rebuild_index,
    api_kb_reprocess,
    api_kb_resources,
    api_kb_resource_update,
    api_kb_search,
    api_kb_settings,
    api_kb_upload,
    api_model_evolution_export,
    api_model_evolution_settings,
    api_model_evolution_status,
    api_model_settings,
    api_model_status,
    deny_resources,
    index,
)

urlpatterns = [
    path('api/deputy/admin/', deputy_admin, name='deputy_admin'),
    path('', index, name='home'),
    path('api/chat/', api_chat, name='api_chat'),
    path('api/model-status/', api_model_status, name='api_model_status'),
    path('api/model-settings/', api_model_settings, name='api_model_settings'),
    path('api/model-evolution/status/', api_model_evolution_status, name='api_model_evolution_status'),
    path('api/model-evolution/settings/', api_model_evolution_settings, name='api_model_evolution_settings'),
    path('api/model-evolution/export/', api_model_evolution_export, name='api_model_evolution_export'),
    path('api/kb-settings/', api_kb_settings, name='api_kb_settings'),
    path('api/kb/resources/', api_kb_resources, name='api_kb_resources'),
    path('api/kb/upload/', api_kb_upload, name='api_kb_upload'),
    path('api/kb/rebuild-index/', api_kb_rebuild_index, name='api_kb_rebuild_index'),
    path('api/kb/search/', api_kb_search, name='api_kb_search'),
    path('api/kb/logs/', api_kb_logs, name='api_kb_logs'),
    path('api/kb/packs/', api_kb_packs, name='api_kb_packs'),
    path('api/kb/resources/<uuid:resource_id>/update/', api_kb_resource_update, name='api_kb_resource_update'),
    path('api/kb/resources/<uuid:resource_id>/reprocess/', api_kb_reprocess, name='api_kb_reprocess'),
    path('api/kb/resources/<uuid:resource_id>/delete/', api_kb_delete, name='api_kb_delete'),
    # Explicitly block any direct public access to resources/
    path('resources', deny_resources),
    path('resources/<path:unused_path>', deny_resources),
    path('admin/', admin.site.urls),
]
