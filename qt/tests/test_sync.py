# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from collections.abc import Callable
from concurrent.futures import Future
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock

from anki.errors import SyncError, SyncErrorKind
from anki.sync_pb2 import SyncAuth
from aqt.profiles import ProfileManager
from aqt.sync import handle_sync_error, sync_login


def open_profile(base: Path) -> ProfileManager:
    pm = ProfileManager(base)
    pm.setupMeta()
    pm.create("test")
    pm.load("test")
    return pm


def make_mw(pm: ProfileManager) -> MagicMock:
    mw = MagicMock()
    mw.pm = pm
    mw.col.sync_login.return_value = SyncAuth(hkey="saved-hkey")

    def with_progress(task: Callable[[], Any], on_done: Callable, **_: Any) -> None:
        fut: Future = Future()
        fut.set_result(task())
        on_done(fut)

    mw.taskman.with_progress.side_effect = with_progress
    return mw


def test_sync_login_persists_credentials_without_clean_shutdown(
    tmp_path: Path, monkeypatch: Any
) -> None:
    monkeypatch.setattr(
        "aqt.sync.get_id_and_pass_from_user",
        lambda mw, callback, username, password: callback(username, password),
    )
    pm = open_profile(tmp_path)
    on_success = MagicMock()

    sync_login(make_mw(pm), on_success, username="user", password="pass")

    on_success.assert_called_once()
    reopened = open_profile(tmp_path)
    auth = reopened.sync_auth()
    assert auth is not None
    assert auth.hkey == "saved-hkey"
    assert reopened.profile["syncUser"] == "user"


def test_handle_sync_error_persists_cleared_credentials_on_auth_error(
    tmp_path: Path, monkeypatch: Any
) -> None:
    monkeypatch.setattr("aqt.sync.show_warning", MagicMock())
    pm = open_profile(tmp_path)
    pm.set_sync_key("stale-hkey")
    pm.save()

    error = SyncError("bad auth", None, None, None, SyncErrorKind.AUTH)

    handle_sync_error(make_mw(pm), error)

    assert open_profile(tmp_path).sync_auth() is None
