# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from unittest.mock import MagicMock

import pytest

from aqt.main import AnkiQt
from aqt.qt import QCloseEvent, QWidget, sip


class SilentWindow(QWidget):
    silentlyClose = True


def make_main_window(top_level_widgets: list[QWidget]) -> MagicMock:
    mw = MagicMock()
    mw.app.topLevelWidgets.return_value = top_level_widgets
    return mw


def test_unclosed_widget_check_skips_window_deleted_while_closing_another(
    qapp,
) -> None:
    class WindowWithPrompt(SilentWindow):
        def closeEvent(self, evt: QCloseEvent | None) -> None:
            # stands in for a tooltip expiring while a save prompt is shown
            sip.delete(tooltip)

    window = WindowWithPrompt()
    tooltip = SilentWindow()
    last_window = SilentWindow()
    widgets: list[QWidget] = [window, tooltip, last_window]
    for widget in widgets:
        widget.show()

    AnkiQt._checkForUnclosedWidgets(make_main_window(widgets))

    assert sip.isdeleted(tooltip)
    assert not window.isVisible()
    assert not last_window.isVisible()


def test_unclosed_widget_check_only_reports_window_without_silently_close(
    qapp, capsys: pytest.CaptureFixture[str]
) -> None:
    silent_window = SilentWindow()
    other_window = QWidget()
    hidden_window = QWidget()
    silent_window.show()
    other_window.show()

    AnkiQt._checkForUnclosedWidgets(
        make_main_window([silent_window, other_window, hidden_window])
    )

    assert not silent_window.isVisible()
    assert other_window.isVisible()
    assert (
        capsys.readouterr().out == f"Window should have been closed: {other_window}\n"
    )
    other_window.close()
