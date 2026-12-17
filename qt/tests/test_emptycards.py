from collections.abc import Callable
from typing import cast
from unittest.mock import MagicMock

import pytest
from PyQt6.QtCore import Qt as PyQtQt
from PyQt6.QtTest import QTest
from PyQt6.QtWidgets import QWidget as PyQtWidget

from anki.collection import EmptyCardsReport
from aqt.emptycards import EmptyCardsDialog
from aqt.main import AnkiQt
from aqt.qt import (
    QApplication,
    QCheckBox,
    QDialog,
    QDialogButtonBox,
    QPushButton,
    QWidget,
)


def test_close_button_has_focus_and_enter_activates_focused_button(
    qapp: QApplication, monkeypatch: pytest.MonkeyPatch
) -> None:
    form = MagicMock()
    form.buttonBox = QDialogButtonBox(QDialogButtonBox.StandardButton.Close)
    form.keep_notes = QCheckBox()
    form.webview = MagicMock()

    def setup_ui(dialog: QDialog) -> None:
        form.buttonBox.setParent(dialog)
        form.keep_notes.setParent(dialog)

    form.setupUi.side_effect = setup_ui
    monkeypatch.setattr("aqt.emptycards.aqt.forms.emptycards.Ui_Dialog", lambda: form)

    translations = MagicMock()
    translations.empty_cards_window_title.return_value = "Empty Cards"
    translations.empty_cards_preserve_notes_checkbox.return_value = "Keep notes"
    translations.empty_cards_delete_button.return_value = "Delete"
    monkeypatch.setattr("aqt.emptycards.tr", translations)
    monkeypatch.setattr("aqt.emptycards.restoreGeom", lambda *_args: None)
    monkeypatch.setattr("aqt.emptycards.disable_help_button", lambda _dialog: None)
    monkeypatch.setattr("aqt.emptycards.saveGeom", lambda *_args: None)

    mw = cast(AnkiQt, QWidget())
    progress = MagicMock()
    taskman = MagicMock()
    setattr(mw, "garbage_collect_on_dialog_finish", MagicMock())
    setattr(mw, "progress", progress)
    setattr(mw, "taskman", taskman)
    report = EmptyCardsReport(
        report="",
        notes=[EmptyCardsReport.NoteWithEmptyCards(card_ids=[1])],
    )
    dialog = EmptyCardsDialog(mw, report)

    try:
        dialog.show()
        qapp.processEvents()

        close_button = form.buttonBox.button(QDialogButtonBox.StandardButton.Close)
        assert isinstance(close_button, QPushButton)
        close_clicked = MagicMock()
        close_button.clicked.connect(close_clicked)
        assert dialog.focusWidget() is close_button
        assert close_button.isDefault()
        assert not dialog._delete_button.isDefault()

        dialog._delete_button.setFocus()
        key_click = cast(Callable[[PyQtWidget, PyQtQt.Key], None], QTest.keyClick)
        key_click(dialog._delete_button, PyQtQt.Key.Key_Return)

        taskman.run_in_background.assert_called_once()
        progress.start.assert_called_once()

        close_button.setFocus()
        key_click(close_button, PyQtQt.Key.Key_Return)
        close_clicked.assert_called_once()
        taskman.run_in_background.assert_called_once()
    finally:
        dialog.close()
        qapp.processEvents()
