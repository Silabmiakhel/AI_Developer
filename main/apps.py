from django.apps import AppConfig


class MainConfig(AppConfig):
    default_auto_field = 'django.db.models.BigAutoField'
    name = 'main'

    def ready(self):
        # Ensure resources/ and its subfolders exist automatically.
        from .kb import ensure_resource_dirs
        ensure_resource_dirs()
