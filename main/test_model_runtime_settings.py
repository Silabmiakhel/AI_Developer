import json
from types import SimpleNamespace
from unittest.mock import patch, MagicMock
from django.test import SimpleTestCase, RequestFactory
from main.views import api_model_evolution_export, api_model_evolution_settings, api_model_evolution_status, api_model_settings

class ModelRuntimeSettingsTests(SimpleTestCase):
    def setUp(self):
        self.factory = RequestFactory()
        self.values = dict(chat_timeout_secs=3600, health_timeout_secs=5, max_context_tokens=32768, n_gpu_layers=-1)

    @patch('main.views.urllib.request.urlopen')
    def test_roundtrip(self, urlopen):
        response = MagicMock()
        response.read.return_value = json.dumps(self.values).encode()
        urlopen.return_value.__enter__.return_value = response
        result = api_model_settings(self.factory.get('/api/model-settings/'))
        self.assertEqual(json.loads(result.content)['settings'], self.values)
        response.read.return_value = b'{"ok":true}'
        result = api_model_settings(self.factory.post('/api/model-settings/', self.values, content_type='application/json'))
        self.assertEqual(result.status_code, 200)
        req = urlopen.call_args.args[0]
        self.assertEqual(req.get_method(), 'POST')
        self.assertEqual(json.loads(req.data), self.values)

    @patch('main.views.urllib.request.urlopen')
    def test_invalid_values(self, urlopen):
        for key, value in [('chat_timeout_secs',3601),('health_timeout_secs',0),('max_context_tokens',32769),('n_gpu_layers',-2),('n_gpu_layers',True),('chat_timeout_secs',1.5)]:
            result = api_model_settings(self.factory.post('/api/model-settings/', {key:value}, content_type='application/json'))
            self.assertEqual(result.status_code,400)
        urlopen.assert_not_called()


class ModelEvolutionStatusTests(SimpleTestCase):
    def setUp(self):
        self.factory = RequestFactory()

    def _request(self, **user_attrs):
        request = self.factory.get('/api/model-evolution/status/')
        request.user = SimpleNamespace(**user_attrs)
        return request

    @patch('main.views.urllib.request.urlopen')
    def test_staff_required(self, urlopen):
        result = api_model_evolution_status(self._request(
            is_authenticated=True, is_active=True, is_staff=False, is_superuser=False))
        self.assertEqual(result.status_code, 403)
        urlopen.assert_not_called()

    @patch('main.views.urllib.request.urlopen')
    def test_missing_server_token_fails_closed(self, urlopen):
        with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': ''}, clear=False):
            result = api_model_evolution_status(self._request(
                is_authenticated=True, is_active=True, is_staff=True, is_superuser=False))
        self.assertEqual(result.status_code, 503)
        urlopen.assert_not_called()

    @patch('main.views.urllib.request.urlopen')
    def test_staff_proxy_sends_token_and_returns_status(self, urlopen):
        payload = {'ok': True, 'versions': [], 'gates': {'weekly_books': {'allowed': False}}}
        response = MagicMock()
        response.read.return_value = json.dumps(payload).encode()
        urlopen.return_value.__enter__.return_value = response
        token = 't' * 32
        with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': token}):
            result = api_model_evolution_status(self._request(
                is_authenticated=True, is_active=True, is_staff=True, is_superuser=False))
        self.assertEqual(result.status_code, 200)
        self.assertEqual(json.loads(result.content), payload)
        req = urlopen.call_args.args[0]
        self.assertEqual(json.loads(req.data), {'action': 'status', 'token': token})


class ModelEvolutionSettingsTests(SimpleTestCase):
    def setUp(self):
        self.factory = RequestFactory()
        self.token = 't' * 32

    def _request(self, payload, **user_attrs):
        request = self.factory.post(
            '/api/model-evolution/settings/',
            data=json.dumps(payload),
            content_type='application/json',
        )
        request.user = SimpleNamespace(**user_attrs)
        return request

    _STAFF = dict(is_authenticated=True, is_active=True, is_staff=True, is_superuser=False)

    @patch('main.views.urllib.request.urlopen')
    def test_staff_required(self, urlopen):
        payload = {'track': 'weekly_books', 'lang_fa_af_ppm': 333334, 'lang_en_ppm': 333333, 'lang_ar_ppm': 333333}
        result = api_model_evolution_settings(self._request(
            payload, is_authenticated=True, is_active=True, is_staff=False, is_superuser=False))
        self.assertEqual(result.status_code, 403)
        urlopen.assert_not_called()

    @patch('main.views.urllib.request.urlopen')
    def test_bad_sum_rejected_before_core(self, urlopen):
        payload = {'track': 'nightly_experience', 'lang_fa_af_ppm': 500000, 'lang_en_ppm': 300000, 'lang_ar_ppm': 200001}
        with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': self.token}):
            result = api_model_evolution_settings(self._request(payload, **self._STAFF))
        self.assertEqual(result.status_code, 400)
        urlopen.assert_not_called()

    @patch('main.views.urllib.request.urlopen')
    def test_staff_save_forwards_validated_mix(self, urlopen):
        payload = {'track': 'weekly_books', 'lang_fa_af_ppm': 500000, 'lang_en_ppm': 300000, 'lang_ar_ppm': 200000}
        response = MagicMock()
        response.read.return_value = json.dumps({'ok': True, 'config': {'weekly_lang_mix': payload}}).encode()
        urlopen.return_value.__enter__.return_value = response
        with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': self.token}):
            result = api_model_evolution_settings(self._request(payload, **self._STAFF))
        self.assertEqual(result.status_code, 200)
        req = urlopen.call_args.args[0]
        self.assertEqual(json.loads(req.data), {'token': self.token, **payload})
    @patch('main.views.urllib.request.urlopen')
    def test_scalar_only_save_forwards_validated(self, urlopen):
        payload = {'enabled': True, 'min_idle_secs': 1200, 'nightly_lora_rank': 32,
                   'safetensors_dir': 'model_evolution/safetensors', 'base_model': 'Qwen/Qwen3.5-9B'}
        response = MagicMock()
        response.read.return_value = json.dumps({'ok': True, 'config': {}}).encode()
        urlopen.return_value.__enter__.return_value = response
        with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': self.token}):
            result = api_model_evolution_settings(self._request(payload, **self._STAFF))
        self.assertEqual(result.status_code, 200)
        req = urlopen.call_args.args[0]
        self.assertEqual(json.loads(req.data), {'token': self.token, **payload})

    @patch('main.views.urllib.request.urlopen')
    def test_bad_scalar_rejected_before_core(self, urlopen):
        for payload in ({'nightly_lora_rank': 0}, {'enabled': 'yes'},
                        {'base_model': 'gpt-x'}, {'min_idle_secs': True}, {}):
            with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': self.token}):
                result = api_model_evolution_settings(self._request(payload, **self._STAFF))
            self.assertEqual(result.status_code, 400, payload)
        urlopen.assert_not_called()


class ModelEvolutionExportTests(SimpleTestCase):
    def setUp(self):
        self.factory = RequestFactory()
        self.token = 't' * 32
        self._STAFF = dict(is_authenticated=True, is_active=True, is_staff=True, is_superuser=False)

    def _request(self, payload, **user_attrs):
        request = self.factory.post(
            '/api/model-evolution/export/',
            data=json.dumps(payload),
            content_type='application/json',
        )
        request.user = SimpleNamespace(**user_attrs)
        return request

    @patch('main.views.urllib.request.urlopen')
    def test_staff_and_track_required(self, urlopen):
        result = api_model_evolution_export(self._request(
            {'track': 'weekly_books'},
            is_authenticated=True, is_active=True, is_staff=False, is_superuser=False))
        self.assertEqual(result.status_code, 403)
        with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': self.token}):
            result = api_model_evolution_export(self._request({'track': 'nope'}, **self._STAFF))
        self.assertEqual(result.status_code, 400)
        urlopen.assert_not_called()

    @patch('main.views.urllib.request.urlopen')
    def test_success_forwards_and_returns_job_dir(self, urlopen):
        payload = {'ok': True, 'track': 'nightly_experience',
                   'job_dir': 'model_evolution/exports/nightly_experience/20261225-3',
                   'stats': {'sample_count': 41}}
        response = MagicMock()
        response.read.return_value = json.dumps(payload).encode()
        urlopen.return_value.__enter__.return_value = response
        with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': self.token}):
            result = api_model_evolution_export(self._request({'track': 'nightly_experience'}, **self._STAFF))
        self.assertEqual(result.status_code, 200)
        self.assertEqual(json.loads(result.content), payload)
        req = urlopen.call_args.args[0]
        self.assertEqual(json.loads(req.data), {'token': self.token, 'track': 'nightly_experience'})

    @patch('main.views.urllib.request.urlopen')
    def test_gate_refusal_passes_through_409(self, urlopen):
        import io
        import urllib.error
        body = {'ok': False, 'error': 'gate_not_allowed',
                'gate': {'allowed': False, 'reasons': ['active_chats']}}
        urlopen.side_effect = urllib.error.HTTPError(
            'http://core/model-evolution/export', 409, 'Conflict', None,
            io.BytesIO(json.dumps(body).encode()))
        with patch.dict('os.environ', {'MADAR_EVOLUTION_ADMIN_TOKEN': self.token}):
            result = api_model_evolution_export(self._request({'track': 'weekly_books'}, **self._STAFF))
        self.assertEqual(result.status_code, 409)
        self.assertEqual(json.loads(result.content), body)
