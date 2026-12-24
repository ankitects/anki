# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

"""Tests for mediasrv security utilities."""

from __future__ import annotations

import os
import tempfile
from pathlib import Path
from unittest import mock

import pytest

from anki.collection import OpChanges
from aqt import mediasrv
from aqt.mediasrv import (
    TRUSTED_PAGE_CSP,
    UNTRUSTED_MEDIA_CSP,
    BundledFileRequest,
    LegacyPage,
    LocalFileRequest,
    NotFound,
    PageContext,
    UnsafePathException,
    _extract_addon_request,
    _handle_builtin_file_request,
    _handle_local_file_request,
    _legacy_editor_content_security_policy,
    _untrusted_sveltekit_content_security_policy,
    ensure_safe_path,
    is_localhost_origin,
    legacy_page_data,
)
from aqt.webview import AnkiWebView


class TestEnsureSafePath:
    def setup_method(self) -> None:
        self.tmpdir = tempfile.mkdtemp()
        subdir = Path(self.tmpdir) / "sub"
        subdir.mkdir()
        (subdir / "file.txt").write_text("ok")

    def test_valid_subpath(self) -> None:
        result = ensure_safe_path(self.tmpdir, "sub/file.txt")
        assert result == os.path.join(os.path.realpath(self.tmpdir), "sub", "file.txt")

    def test_rejects_parent_traversal(self) -> None:
        with pytest.raises(UnsafePathException):
            ensure_safe_path(self.tmpdir, "../etc/passwd")

    def test_rejects_double_traversal(self) -> None:
        with pytest.raises(UnsafePathException):
            ensure_safe_path(self.tmpdir, "sub/../../etc/passwd")

    def test_rejects_absolute_path_escape(self) -> None:
        with pytest.raises(UnsafePathException):
            ensure_safe_path(self.tmpdir, "/etc/passwd")

    def test_rejects_base_dir_itself(self) -> None:
        with pytest.raises(UnsafePathException):
            ensure_safe_path(self.tmpdir, ".")

    def test_rejects_empty_path(self) -> None:
        with pytest.raises(UnsafePathException):
            ensure_safe_path(self.tmpdir, "")

    def test_accepts_pathlib_args(self) -> None:
        result = ensure_safe_path(Path(self.tmpdir), Path("sub/file.txt"))
        assert result.endswith(os.path.join("sub", "file.txt"))

    def test_normalizes_redundant_separators(self) -> None:
        result = ensure_safe_path(self.tmpdir, "sub///file.txt")
        assert result == os.path.join(os.path.realpath(self.tmpdir), "sub", "file.txt")

    def test_rejects_traversal_after_normalization(self) -> None:
        with pytest.raises(UnsafePathException):
            ensure_safe_path(self.tmpdir, "sub/../../../etc/passwd")


class TestIsLocalhostOrigin:
    @pytest.mark.parametrize(
        "origin",
        [
            "http://127.0.0.1:40000",
            "http://localhost:40000",
            "http://[::1]:40000",
            "https://127.0.0.1:40000",
            "https://localhost:40000",
            "https://[::1]:40000",
            "http://127.0.0.1",
            "http://localhost",
            "http://[::1]",
            "http://127.0.0.1/",
            "http://localhost/path",
        ],
    )
    def test_allowed_origins(self, origin: str) -> None:
        assert is_localhost_origin(origin) is True

    @pytest.mark.parametrize(
        "origin",
        [
            "http://evil.com",
            "http://127.0.0.1.evil.com",
            "http://localhost.evil.com",
            "http://evil.com:127.0.0.1",
            "http://notlocalhost:40000",
            "https://evil.com",
            "",
        ],
    )
    def test_rejected_origins(self, origin: str) -> None:
        assert is_localhost_origin(origin) is False


def _make_media_file(tmpdir: str, filename: str, content: bytes = b"test") -> str:
    path = os.path.join(tmpdir, filename)
    with open(path, "wb") as f:
        f.write(content)
    return filename


def _get_csp(response) -> str | None:
    return response.headers.get("Content-Security-Policy")


def _csp_directives(csp: str) -> dict[str, str]:
    directives = {}
    for part in csp.split(";"):
        name, _, value = part.strip().partition(" ")
        directives[name] = value
    return directives


class TestMediaFileCSP:
    """CSP headers on media file responses should block script execution."""

    @pytest.mark.parametrize("doctype", ["html", "svg"])
    def test_doc_has_csp_header(self, doctype: str) -> None:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmpdir:
            fname = _make_media_file(
                tmpdir, f"test.{doctype}", f"<{doctype}></{doctype}>".encode()
            )
            req = LocalFileRequest(root=tmpdir, path=fname)
            from aqt.mediasrv import app

            with app.test_request_context():
                resp = _handle_local_file_request(req)
            csp = _get_csp(resp)
            assert csp is not None, f"{doctype} response must have CSP header"

    def test_csp_blocks_connect_to_local_api(self) -> None:
        """Scripts must not be able to fetch() the local /_anki/ API.

        Even if script-src somehow gets relaxed in the future, connect-src
        should not allow http: (which includes http://127.0.0.1).
        """
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmpdir:
            fname = _make_media_file(tmpdir, "test.svg", b"<svg></svg>")
            req = LocalFileRequest(root=tmpdir, path=fname)
            from aqt.mediasrv import app

            with app.test_request_context():
                resp = _handle_local_file_request(req)
            csp = _get_csp(resp)
            assert csp is not None

            directives = _csp_directives(csp)
            connect_src = directives.get("connect-src", directives.get("default-src"))
            assert connect_src == "'none'", (
                f"CSP must not allow connections (enables local API access): {csp}"
            )

    def test_untrusted_media_is_sandboxed(self) -> None:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmpdir:
            fname = _make_media_file(tmpdir, "test.svg", b"<svg></svg>")
            req = LocalFileRequest(root=tmpdir, path=fname)
            from aqt.mediasrv import app

            with app.test_request_context():
                resp = _handle_local_file_request(req)
            csp = _get_csp(resp)
            assert csp == UNTRUSTED_MEDIA_CSP

            directives = _csp_directives(csp)
            assert directives["default-src"] == "'none'"
            assert directives["script-src"] == "'none'"
            assert directives["connect-src"] == "'none'"
            assert directives["object-src"] == "'none'"
            assert directives["frame-src"] == "'none'"
            assert directives["child-src"] == "'none'"
            assert directives["base-uri"] == "'none'"
            assert directives["form-action"] == "'none'"
            assert directives["sandbox"] == "allow-same-origin"
            assert "frame-ancestors" not in directives

    def test_untrusted_media_can_load_its_own_presentation(self) -> None:
        """Media embedded via <object>/<iframe> is a document of its own, and has to
        be able to load the stylesheets/images/fonts stored next to it."""
        directives = _csp_directives(UNTRUSTED_MEDIA_CSP)

        assert directives["style-src"] == "'self' 'unsafe-inline'"
        assert directives["img-src"] == "'self'"
        assert directives["font-src"] == "'self'"
        assert directives["media-src"] == "'self'"

        # ...but only passive resources, and only from our own server, so that
        # cards can neither execute code nor phone home
        for directive in ("script-src", "connect-src", "object-src", "frame-src"):
            assert directives[directive] == "'none'"
        for name, value in directives.items():
            assert not any(
                remote in value for remote in ("http:", "https:", "data:", "*")
            ), f"{name} must not allow remote sources: {value}"

    def test_trusted_local_file_does_not_get_untrusted_media_csp(self) -> None:
        """Add-on exports use LocalFileRequest too, but should not be sandboxed."""
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmpdir:
            fname = _make_media_file(tmpdir, "addon.html", b"<html></html>")
            req = LocalFileRequest(root=tmpdir, path=fname, untrusted=False)
            from aqt.mediasrv import app

            with app.test_request_context():
                resp = _handle_local_file_request(req)
            assert _get_csp(resp) is None


class TestBrowserDebugging:
    origin = "http://192.0.2.1:40000"

    @pytest.fixture
    def client(self, monkeypatch):
        monkeypatch.setattr(mediasrv.app, "config", mediasrv.app.config.copy())
        monkeypatch.delenv("ANKI_DEBUG_PASSWORD", raising=False)
        monkeypatch.setenv("ANKI_API_HOST", "0.0.0.0")
        address = mock.Mock()
        address.toString.return_value = "192.0.2.1"
        address.isLoopback.return_value = False
        with mock.patch.object(
            mediasrv.QNetworkInterface, "allAddresses", return_value=[address]
        ):
            mediasrv._configure_browser_debugging("0.0.0.0", 40000)
        client = mediasrv.app.test_client()
        client.environ_base["REMOTE_ADDR"] = "192.0.2.2"
        return client

    @pytest.mark.parametrize("auth", [None, ("anki", "wrong")])
    def test_challenges_page_and_api_requests(self, client, auth) -> None:
        for response in (
            client.get("/editor/", base_url=self.origin, auth=auth),
            client.post("/_anki/newNote", base_url=self.origin, auth=auth),
        ):
            assert response.status_code == 401
            assert response.www_authenticate.type == "basic"

    @pytest.mark.parametrize("host", ["localhost", "127.0.0.1", "unknown.test"])
    def test_remote_client_cannot_claim_local_or_unknown_host(
        self, client, host
    ) -> None:
        assert client.get(f"http://{host}:40000/editor/").status_code == 403

    def test_editor_csp_uses_lan_origin(self, client, monkeypatch) -> None:
        mw = mock.Mock()
        mw.mediaServer.getPort.return_value = 40000
        monkeypatch.setattr(mediasrv.aqt, "mw", mw, raising=False)
        monkeypatch.setattr(mediasrv, "_builtin_data", lambda path: b"<html></html>")

        response = client.get(
            "/editor/",
            base_url=self.origin,
            auth=("anki", mediasrv.app.config["DEBUG_PASSWORD"]),
        )

        assert response.status_code == 200
        directives = _csp_directives(response.headers["Content-Security-Policy"])
        assert directives["base-uri"] == self.origin
        for path in ("_anki", "_app", "_addons"):
            assert f"{self.origin}/{path}/" in directives["script-src"].split()

    def test_authenticated_api_requires_matching_origin(
        self, client, monkeypatch
    ) -> None:
        monkeypatch.setattr(mediasrv, "_extract_request", lambda path: lambda: b"ok")

        def post(origin):
            return client.post(
                "/_anki/newNote",
                base_url=self.origin,
                auth=("anki", mediasrv.app.config["DEBUG_PASSWORD"]),
                headers={"Origin": origin},
                content_type="application/binary",
            )

        assert post("http://unknown.test:40000").status_code == 403
        assert post(self.origin).data == b"ok"

    def test_qt_still_requires_bearer_token(self, client, monkeypatch) -> None:
        monkeypatch.setattr(mediasrv.aqt, "mw", mock.Mock(), raising=False)
        monkeypatch.setattr(mediasrv, "_extract_request", lambda path: lambda: b"ok")
        client.environ_base["REMOTE_ADDR"] = "127.0.0.1"
        url = "http://127.0.0.1:40000/_anki/newNote"
        assert client.post(url, content_type="application/binary").status_code == 403
        headers = {"Authorization": f"Bearer {mediasrv._APIKEY}"}
        assert (
            client.post(url, headers=headers, content_type="application/binary").data
            == b"ok"
        )


class TestCheckDynamicRequestPermissions:
    """A missing Content-type header must abort(403), not raise KeyError."""

    def test_missing_content_type_header_aborts_403(self, monkeypatch) -> None:
        from unittest import mock

        from werkzeug.exceptions import Forbidden

        import aqt
        from aqt.mediasrv import _check_dynamic_request_permissions, app

        monkeypatch.setattr(aqt, "mw", mock.Mock(), raising=False)

        with app.test_request_context(method="POST"):
            with pytest.raises(Forbidden):
                _check_dynamic_request_permissions()


class TestEditorPageCSP:
    def test_editor_csp_does_not_block_user_embeds(self) -> None:
        csp = _legacy_editor_content_security_policy(port=12345)
        directives = _csp_directives(csp)

        assert directives["script-src"] == (
            "http://127.0.0.1:12345/_anki/ http://127.0.0.1:12345/_addons/"
        )
        assert "object-src" not in directives
        assert "frame-src" not in directives
        assert "child-src" not in directives
        assert "img-src" not in directives

    @pytest.mark.parametrize(
        "csp",
        [
            _legacy_editor_content_security_policy(port=12345),
            _untrusted_sveltekit_content_security_policy(12345, "'sha256-abc='"),
        ],
    )
    def test_editor_csp_blocks_navigation_and_framing(self, csp: str) -> None:
        """Field content must not navigate the editor webview via a form, and
        the editor itself must not be framed by other pages."""
        directives = _csp_directives(csp)
        assert directives["form-action"] == "'none'"
        assert directives["frame-ancestors"] == "'none'"

    @pytest.mark.parametrize(
        "csp",
        [
            _legacy_editor_content_security_policy(port=12345),
            _untrusted_sveltekit_content_security_policy(12345, "'sha256-abc='"),
        ],
    )
    def test_editor_csp_keeps_base_url_on_local_server(self, csp: str) -> None:
        """The page's API calls use root-relative URLs, so a <base> in field
        content must not be able to point them at another origin. The legacy
        editor injects its own same-origin <base>, so 'none' is not an option."""
        directives = _csp_directives(csp)
        assert directives["base-uri"] == "http://127.0.0.1:12345"

    def test_sveltekit_editor_csp_allows_render_script_hash(self) -> None:
        csp = _untrusted_sveltekit_content_security_policy(12345, "'sha256-abc='")
        directives = _csp_directives(csp)
        assert directives["script-src"].split() == [
            "http://127.0.0.1:12345/_anki/",
            "http://127.0.0.1:12345/_app/",
            "http://127.0.0.1:12345/_addons/",
            "'sha256-abc='",
        ]


class TestTrustedPageCSP:
    """Internal pages are only shown top-level. Refusing frame ancestors keeps
    note HTML in the editor from embedding them in the API-access profile
    (GHSA-jw6j-j4mf-8jgm)."""

    SVELTEKIT_INDEX = (
        b'<html><head><meta http-equiv="content-security-policy" '
        b"content=\"script-src 'self' 'sha256-abc='\"></head></html>"
    )

    def _mock_mw(self, monkeypatch) -> mock.Mock:
        import aqt

        mw = mock.Mock()
        mw.mediaServer.getPort.return_value = 12345
        monkeypatch.setattr(aqt, "mw", mw, raising=False)
        return mw

    def _serve_builtin(self, monkeypatch, request: BundledFileRequest, data: bytes):
        from aqt import mediasrv

        self._mock_mw(monkeypatch)
        monkeypatch.setattr(mediasrv, "_builtin_data", lambda path: data)
        with mediasrv.app.test_request_context():
            return _handle_builtin_file_request(request)

    def test_trusted_sveltekit_page_refuses_framing(self, monkeypatch) -> None:
        request = BundledFileRequest(
            "sveltekit/index.html", sveltekit_route="deck-options"
        )
        resp = self._serve_builtin(monkeypatch, request, self.SVELTEKIT_INDEX)
        assert _get_csp(resp) == TRUSTED_PAGE_CSP
        assert b"content-security-policy" not in resp.get_data()

    @pytest.mark.parametrize("route", ["editor", "image-occlusion"])
    def test_untrusted_sveltekit_page_refuses_framing(
        self, monkeypatch, route: str
    ) -> None:
        request = BundledFileRequest("sveltekit/index.html", sveltekit_route=route)
        resp = self._serve_builtin(monkeypatch, request, self.SVELTEKIT_INDEX)
        csp = _get_csp(resp)
        assert csp is not None
        directives = _csp_directives(csp)
        assert directives["form-action"] == "'none'"
        assert directives["frame-ancestors"] == "'none'"
        assert "'sha256-abc='" in directives["script-src"]

    def test_bundled_html_page_refuses_framing(self, monkeypatch) -> None:
        request = BundledFileRequest("pages/deckconfig.html")
        resp = self._serve_builtin(monkeypatch, request, b"<html></html>")
        assert _get_csp(resp) == TRUSTED_PAGE_CSP

    def test_bundled_asset_has_no_csp(self, monkeypatch) -> None:
        request = BundledFileRequest("js/foo.js")
        resp = self._serve_builtin(monkeypatch, request, b"console.log(1)")
        assert _get_csp(resp) is None

    @pytest.mark.parametrize(
        "context", [PageContext.REVIEWER, PageContext.PREVIEWER, PageContext.UNKNOWN]
    )
    def test_legacy_page_refuses_framing(self, monkeypatch, context) -> None:
        from aqt.mediasrv import app

        mw = self._mock_mw(monkeypatch)
        mw.mediaServer.get_page.return_value = LegacyPage("<html></html>", context)
        with app.test_request_context("/_anki/legacyPageData?id=1"):
            resp = legacy_page_data()
        assert _get_csp(resp) == TRUSTED_PAGE_CSP

    def test_legacy_editor_page_gets_editor_csp(self, monkeypatch) -> None:
        from aqt.mediasrv import app

        mw = self._mock_mw(monkeypatch)
        mw.mediaServer.get_page.return_value = LegacyPage(
            "<html></html>", PageContext.EDITOR
        )
        with app.test_request_context("/_anki/legacyPageData?id=1"):
            resp = legacy_page_data()
        assert _get_csp(resp) == _legacy_editor_content_security_policy(12345)


class TestAddonRequestExtraction:
    def _mock_mw(self, monkeypatch) -> mock.Mock:
        import aqt

        mw = mock.Mock()
        mw.addonManager.getWebExports.return_value = "bar"
        mw.addonManager.addonsFolder.return_value = "addons2"
        monkeypatch.setattr(aqt, "mw", mw, raising=False)
        return mw

    def test_only_addons_prefix_matched(self, monkeypatch) -> None:
        self._mock_mw(monkeypatch)
        assert _extract_addon_request("_addons/foo/bar") == LocalFileRequest(
            root="addons2", path="foo/bar", untrusted=False
        )
        assert _extract_addon_request("_anki/foo/bar") is None

    def test_no_fallback(self, monkeypatch) -> None:
        """If the prefix matches but other conditions don't apply (e.g., no pattern matches), NotFound should be returned."""
        mw = self._mock_mw(monkeypatch)

        # Add-on manager is not set
        manager = mw.addonManager
        del mw.addonManager
        assert isinstance(_extract_addon_request("_addons/foo/bar"), NotFound)
        mw.addonManager = manager

        # No subpath
        assert isinstance(_extract_addon_request("_addons/"), NotFound)

        # Empty add-on name
        assert isinstance(_extract_addon_request("_addons//bar"), NotFound)

        # No pattern
        mw.addonManager.getWebExports.return_value = ""
        assert isinstance(_extract_addon_request("_addons/foo/bar"), NotFound)

        # No matching pattern
        mw.addonManager.getWebExports.return_value = "bar"
        assert isinstance(_extract_addon_request("_addons/foo/baz"), NotFound)


class TestAddonPathTraversal:
    """/_addons/ URLs that match no add-on must not fall through to collection
    media."""

    def _get(self, monkeypatch, media_dir: str, url: str):
        import aqt
        from aqt.mediasrv import app

        mw = mock.Mock()
        mw.addonManager.getWebExports.return_value = None
        mw.col.media.dir.return_value = media_dir
        monkeypatch.setattr(aqt, "mw", mw, raising=False)
        client = app.test_client()
        return client.get(url, base_url="http://127.0.0.1:40000")

    def test_media_file_is_served_directly(self, monkeypatch) -> None:
        """Control: the file is reachable as plain media."""
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as media_dir:
            _make_media_file(media_dir, "file.js")
            resp = self._get(monkeypatch, media_dir, "/file.js")
            assert resp.status_code == 200

    @pytest.mark.parametrize(
        "url",
        [
            # encoded backslash
            "/_addons/..%5cfile.js",
            # encoded slash
            "/_addons/..%2ffile.js",
            "/_addons/..%2Ffile.js",
            "/_addons/%2e%2e%2ffile.js",
            "/_addons/foo/..%2f..%2ffile.js",
        ],
    )
    def test_encoded_traversal_does_not_reach_media(
        self, monkeypatch, url: str
    ) -> None:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as media_dir:
            _make_media_file(media_dir, "file.js")
            resp = self._get(monkeypatch, media_dir, url)
            assert resp.status_code == 404


class TestOpenLink:
    """Only https links are opened."""

    def _open_link(self, monkeypatch, url: str) -> mock.Mock:
        import aqt
        from anki import generic_pb2
        from aqt import mediasrv

        mw = mock.Mock()
        mw.taskman.run_on_main.side_effect = lambda fn: fn()
        monkeypatch.setattr(aqt, "mw", mw, raising=False)
        open_link_mock = mock.Mock()
        monkeypatch.setattr(mediasrv, "openLink", open_link_mock)
        with mediasrv.app.test_request_context(
            method="POST", data=generic_pb2.String(val=url).SerializeToString()
        ):
            mediasrv.open_link()
        return open_link_mock

    def test_opens_https_link(self, monkeypatch) -> None:
        url = "https://docs.ankiweb.net/"
        self._open_link(monkeypatch, url).assert_called_once_with(url)

    @pytest.mark.parametrize(
        "url",
        [
            "file:///etc/hosts",
            "http://example.com/",
            "javascript:alert(1)",
            "/_anki/legacyPageData?id=1",
            "",
        ],
    )
    def test_ignores_other_links(self, monkeypatch, url: str) -> None:
        self._open_link(monkeypatch, url).assert_not_called()


class TestOperationRouting:
    """Op changes from a webview request must not be echoed back to that webview."""

    def test_op_changes_are_attributed_to_originating_webview(self) -> None:
        changes = OpChanges(note_text=True)
        webview = mock.Mock()
        with (
            mock.patch("aqt.mw") as mw,
            mock.patch.object(mediasrv, "on_op_finished") as on_op_finished,
            mediasrv.app.test_request_context(
                method="POST",
                data=b"",
                headers={"Anki-Op-Changes": "1", "Anki-Webview-Id": "7"},
            ),
        ):
            mw.col._backend.update_notes_raw.return_value = changes.SerializeToString()
            mw.mediaServer.get_webview.side_effect = lambda id: (
                webview if id == "7" else None
            )
            mw.taskman.run_on_main.side_effect = lambda fn: fn()

            mediasrv.raw_backend_request("update_notes")()

        on_op_finished.assert_called_once_with(mw, changes, webview)

    def test_webview_does_not_receive_its_own_operations(self) -> None:
        webview = mock.Mock(spec=AnkiWebView)
        AnkiWebView.on_operation_did_execute(
            webview, OpChanges(note_text=True), webview
        )
        webview.eval.assert_not_called()

    def test_webview_receives_operations_from_elsewhere(self) -> None:
        webview = mock.Mock(spec=AnkiWebView)
        AnkiWebView.on_operation_did_execute(
            webview, OpChanges(note_text=True), object()
        )
        webview.eval.assert_called_once()
        assert "onOperationDidExecute" in webview.eval.call_args.args[0]
