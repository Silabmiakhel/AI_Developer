import json
from unittest.mock import patch, MagicMock
from django.test import SimpleTestCase, RequestFactory
from main.views import api_model_settings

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
