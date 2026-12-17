# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from typing import cast
from unittest.mock import MagicMock

import pytest
from pytest_mock import MockerFixture

from aqt.qt import QMessageBox
from aqt.webview import AnkiWebPage


@pytest.fixture
def page() -> AnkiWebPage:
    page = cast(AnkiWebPage, MagicMock(spec=AnkiWebPage))
    return page


def test_alert_renders_plaintext(mocker: MockerFixture, mw, page: AnkiWebPage) -> None:
    mocker.patch.object(QMessageBox, "exec")
    show_info = mocker.patch("aqt.webview.showInfo")
    AnkiWebPage.javaScriptAlert(page, None, "foobar")
    show_info.assert_called_once()
    show_info.assert_called_with("foobar", textFormat="plain")


def test_confirm_renders_plaintext(
    mocker: MockerFixture, mw, page: AnkiWebPage
) -> None:
    mocker.patch.object(QMessageBox, "exec")
    ask_user = mocker.patch("aqt.webview.askUser")
    AnkiWebPage.javaScriptConfirm(page, None, "foobar")
    ask_user.assert_called_once()
    ask_user.assert_called_with("foobar", textFormat="plain")
