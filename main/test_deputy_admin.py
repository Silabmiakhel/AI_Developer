"""Isolated bridge tests: no database or Rust server required."""
import json
from types import SimpleNamespace
from unittest.mock import patch, MagicMock
from django.test import SimpleTestCase, Client, override_settings
from django.urls import path
from django.http import HttpResponse
from django.middleware.csrf import get_token
from main.deputy_views import deputy_admin, APPROVAL_KEYS

def csrf_seed(request):
    get_token(request)
    return HttpResponse("ok")

class FakeUserMiddleware:
    def __init__(self, get_response):
        self.get_response = get_response
    def __call__(self, request):
        role = request.headers.get("X-Test-Role", "staff")
        request.user = SimpleNamespace(is_authenticated=role!="anonymous", is_active=role!="inactive",
                                       is_staff=role in ("staff","inactive"), is_superuser=role=="root")
        return self.get_response(request)

urlpatterns = [path("api/deputy/admin/", deputy_admin), path("csrf/", csrf_seed)]

@override_settings(ROOT_URLCONF=__name__, MIDDLEWARE=[
    "django.middleware.csrf.CsrfViewMiddleware",
    __name__ + ".FakeUserMiddleware",
], ALLOWED_HOSTS=["testserver"], CSRF_USE_SESSIONS=False, CSRF_COOKIE_NAME="csrftoken")
class DeputyAdminTests(SimpleTestCase):
    def setUp(self):
        self.client = Client(enforce_csrf_checks=True)
        self.client.get("/csrf/")
        self.csrf = self.client.cookies["csrftoken"].value
        self.payload = {"action":"synthesize_typed","approved":True,
                        "approval":dict.fromkeys(APPROVAL_KEYS, True),
                        "selections":[{"book_id":"b1","approval_id":"a1"},{"book_id":"b2","approval_id":"a2"}]}
        self.report = {"ok":True,"automatic_learning":False,
                       "summary":dict(books=2,chunks=2,evidence=2,claims=1,derived_from=6,supports=2,related_to=2,contradicts=0),
                       "claims":[dict(claim_id="a"*128,supporting_books=2,supporting_evidence=2,
                                      direct_contradictions=0,evidence_contradictions=0,status="uncontested")]}
        self.env = patch.dict("os.environ", {"MADAR_CORE_URL":"http://127.0.0.1:8095","MADAR_DEPUTY_ADMIN_TOKEN":"x"*32})
        self.env.start(); self.addCleanup(self.env.stop)
        self.mock = patch("main.deputy_views.urllib.request.build_opener")
        self.opener = self.mock.start(); self.addCleanup(self.mock.stop)
        self.response = self.opener.return_value.open.return_value.__enter__.return_value
        self.response.status = 200
        self.response.read.side_effect = lambda n: json.dumps(self.report).encode()

    def post(self, payload=None, role="staff", csrf=True):
        headers = {"HTTP_X_TEST_ROLE":role}
        if csrf: headers["HTTP_X_CSRFTOKEN"] = self.csrf
        return self.client.post("/api/deputy/admin/", json.dumps(self.payload if payload is None else payload),
                                content_type="application/json", **headers)

    def test_success_and_forwarding(self):
        self.assertEqual(self.post().json(), self.report)
        req = self.opener.return_value.open.call_args.args[0]
        self.assertEqual(req.full_url, "http://127.0.0.1:8095/api/deputy/admin")
        self.assertEqual(req.get_header("Authorization"), "Bearer "+"x"*32)
        self.assertEqual(json.loads(req.data)["selections"], self.payload["selections"])
        self.assertEqual(self.post(role="root").status_code, 200)

    def test_single_book(self):
        del self.payload["selections"]
        self.payload.update(book_id="b1", approval_id="a1")
        self.assertEqual(self.post().status_code, 200)

    def test_access_and_csrf(self):
        for role in ("anonymous","ordinary","inactive"):
            self.assertEqual(self.post(role=role).status_code, 403)
        self.assertEqual(self.post(csrf=False).status_code, 403)
        self.opener.assert_not_called()

    def test_invalid_input(self):
        for change, status in [({"approved":False},403),({"approval":{}},403),
                               ({"threshold_ppm":True},400),({"selections":[]},400),
                               ({"action":"unknown"},400),({"book_id":"b1"},400)]:
            self.assertEqual(self.post({**self.payload,**change}).status_code,status)
        self.opener.assert_not_called()

    def test_invalid_output(self):
        self.report["automatic_learning"] = True
        self.assertEqual(self.post().status_code,502)
        self.report["automatic_learning"] = False
        self.report["claims"][0]["status"] = "invented"
        self.assertEqual(self.post().status_code,502)
        self.response.read.side_effect = None
        self.response.read.return_value = b"not json"
        self.assertEqual(self.post().status_code,502)
        self.response.read.return_value = b"x"*(256*1024+1)
        self.assertEqual(self.post().status_code,502)

    def test_update_settings_forwards_partial_flags(self):
        result = self.post({"action": "update_settings",
                            "settings": {"enabled": True, "approval_required": False}})
        self.assertEqual(result.status_code, 200)
        req = self.opener.return_value.open.call_args.args[0]
        self.assertEqual(req.full_url, "http://127.0.0.1:8095/deputy/settings")
        self.assertEqual(req.get_header("Authorization"), "Bearer " + "x" * 32)
        self.assertEqual(json.loads(req.data),
                         {"settings": {"enabled": True, "approval_required": False}})

    def test_update_settings_rejects_invalid(self):
        for settings in ({"enabled": "yes"}, {"unknown_flag": True}, {}, {"enabled": 1}):
            result = self.post({"action": "update_settings", "settings": settings})
            self.assertEqual(result.status_code, 400, settings)
        self.opener.assert_not_called()
