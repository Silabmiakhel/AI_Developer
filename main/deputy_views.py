"""Staff-only bridge to the local Rust Deputy. No scientific logic here."""
import json
import os
import re
import urllib.error
import urllib.request
from urllib.parse import urlsplit

from django.core.exceptions import RequestDataTooBig
from django.http import JsonResponse
from django.views.decorators.cache import never_cache
from django.views.decorators.csrf import csrf_protect
from django.views.decorators.http import require_http_methods

MAX_BODY = 256 * 1024
APPROVAL_KEYS = (
    "teacher_authorized", "kb_evidence_verified",
    "validation_approved", "experiment_approved",
)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def _error(message, status):
    return JsonResponse({"ok": False, "error": message}, status=status)


def _staff(request):
    user = request.user
    return user.is_authenticated and user.is_active and (user.is_staff or user.is_superuser)


def _core_request(path, payload=None):
    # Never send the administrative credential to a remote host or a proxy.
    try:
        base = urlsplit(os.environ.get("MADAR_CORE_URL", "http://127.0.0.1:8095"))
        if (base.scheme != "http" or base.hostname not in ("127.0.0.1", "::1")
                or base.username is not None or base.password is not None
                or base.path not in ("", "/") or base.query or base.fragment):
            return _error("Local Deputy core configuration required", 503)
        port = base.port
        if not port:
            return _error("Local Deputy core port required", 503)
        host = "[::1]" if base.hostname == "::1" else "127.0.0.1"
        headers = {"Accept": "application/json"}
        data = None
        if payload is not None:
            token = os.environ.get("MADAR_DEPUTY_ADMIN_TOKEN", "")
            if len(token.encode("utf-8")) < 32 or not token.isascii() or any(c.isspace() or ord(c)<33 or ord(c)>126 for c in token):
                return _error("Deputy credential unavailable", 503)
            headers.update({"Authorization": "Bearer " + token, "Content-Type": "application/json"})
            data = json.dumps(payload, separators=(",", ":")).encode("utf-8")
            if len(data)>MAX_BODY:
                return _error("Cycle body too large", 400)
        req = urllib.request.Request(f"http://{host}:{port}{path}", data=data, headers=headers,
                                     method="POST" if data is not None else "GET")
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
        with opener.open(req, timeout=30) as response:
            raw = response.read(MAX_BODY + 1)
            if len(raw)>MAX_BODY:
                return _error("Invalid Deputy response", 502)
            result = json.loads(raw)
            if not isinstance(result, dict):
                return _error("Invalid Deputy response", 502)
            if payload is not None and payload.get("action") == "synthesize_typed":
                if not _valid_synthesis_report(result):
                    return _error("Invalid typed synthesis report", 502)
            return JsonResponse(result, status=response.status)
    except urllib.error.HTTPError as exc:
        status = exc.code if exc.code in (400, 403, 409, 503) else 502
        exc.close()
        return _error("Deputy core rejected request", status)
    except (OSError, ValueError, UnicodeError):
        return _error("Deputy core unavailable or invalid response", 502)


def _valid_synthesis_report(result):
    if result.get("ok") is not True or result.get("automatic_learning") is not False:
        return False
    summary, claims = result.get("summary"), result.get("claims")
    if not isinstance(summary, dict) or not isinstance(claims, list) or len(claims)>1024:
        return False
    def count(value):
        return type(value) is int and 0 <= value <= 1048576
    if any(not count(summary.get(k)) for k in (
        "books", "chunks", "evidence", "claims", "derived_from", "supports", "related_to", "contradicts"
    )) or summary["claims"] != len(claims):
        return False
    seen = set()
    for claim in claims:
        if not isinstance(claim, dict):
            return False
        identity = claim.get("claim_id")
        if not isinstance(identity, str) or not re.fullmatch(r"[0-9a-f]{128}", identity) or identity in seen:
            return False
        seen.add(identity)
        if claim.get("status") not in ("uncontested", "contested", "unsupported"):
            return False
        if any(not count(claim.get(k)) for k in (
            "supporting_books", "supporting_evidence", "direct_contradictions", "evidence_contradictions"
        )):
            return False
    return True


def _selection(value):
    if not isinstance(value, dict):
        raise ValueError()
    result = {}
    for key in ("book_id", "approval_id"):
        item = value.get(key)
        if not isinstance(item, str) or not item or len(item.encode("utf-8"))>36 or item != item.strip():
            raise ValueError()
        result[key] = item
    return result


@never_cache
@csrf_protect
@require_http_methods(["GET", "POST"])
def deputy_admin(request):
    if not _staff(request):
        return _error("Staff access required", 403)
    if request.method == "GET":
        return _core_request("/deputy/settings")
    if request.content_type != "application/json":
        return _error("JSON required", 400)
    try:
        if int(request.META.get("CONTENT_LENGTH") or 0)>MAX_BODY:
            return _error("Cycle body too large", 400)
        raw = request.body
        if len(raw)>MAX_BODY:
            return _error("Cycle body too large", 400)
        data = json.loads(raw)
        if not isinstance(data, dict):
            raise ValueError()
        if data.get("action") == "update_settings":
            # Staff policy-flag update: partial booleans only, forwarded to
            # the token-gated Rust route which re-validates and persists
            # them as `deputy.*` KV settings. No cycle approval applies here;
            # staff + CSRF + the deputy bearer token are the controls.
            allowed = ("enabled", "automatic_learning", "weight_training",
                       "teacher_authorization_required", "kb_evidence_required",
                       "validation_required", "approval_required")
            settings = data.get("settings")
            if (not isinstance(settings, dict) or not settings
                    or any(key not in allowed or not isinstance(value, bool)
                           for key, value in settings.items())):
                return _error("Invalid deputy settings", 400)
            return _core_request("/deputy/settings", {"settings": settings})
        approval = data.get("approval")
        if not isinstance(approval, dict) or any(approval.get(k) is not True for k in APPROVAL_KEYS):
            return _error("Explicit cycle approval required", 403)
        action = data.get("action")
        if action not in (None, "synthesize_typed"):
            raise ValueError()
        if action == "synthesize_typed":
            if data.get("approved") is not True:
                return _error("Explicit synthesis approval required", 403)
            threshold = data.get("threshold_ppm", 900000)
            if type(threshold) is not int or not 1 <= threshold <= 1000000:
                raise ValueError()
            payload = {"action": action, "approved": True, "threshold_ppm": threshold,
                       "approval": {k: True for k in APPROVAL_KEYS}}
            if "selections" in data:
                if "book_id" in data or "approval_id" in data:
                    raise ValueError()
                items = data["selections"]
                if not isinstance(items, list) or not 1 <= len(items) <= 1024:
                    raise ValueError()
                selections = [_selection(item) for item in items]
                if len({item["book_id"].lower() for item in selections}) != len(selections):
                    raise ValueError()
                payload["selections"] = selections
            else:
                payload.update(_selection(data))
            return _core_request("/api/deputy/admin", payload)
        generation, limit = data.get("expected_generation"), data.get("limit")
        if type(generation) is not int or not 0<=generation<=9007199254740991:
            raise ValueError()
        if type(limit) is not int or not 1<=limit<=262144:
            raise ValueError()
        payload = {"expected_generation": generation, "limit": limit,
                   "approval": {k: True for k in APPROVAL_KEYS}}
        if "selections" in data:
            if "book_id" in data or "approval_id" in data:
                raise ValueError()
            items = data["selections"]
            if not isinstance(items, list) or not 1<=len(items)<=1024:
                raise ValueError()
            selections = [_selection(item) for item in items]
            if len({item["book_id"].lower() for item in selections}) != len(selections):
                raise ValueError()
            payload["selections"] = selections
            path = "/deputy/kb-multi-cycle"
        else:
            payload.update(_selection(data))
            path = "/deputy/kb-cycle"
    except (ValueError, UnicodeError, RecursionError, RequestDataTooBig):
        return _error("Invalid cycle fields", 400)
    return _core_request(path, payload)
